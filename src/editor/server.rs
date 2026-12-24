//! The listener: one accept thread and one short-lived thread per connection (at most 16 at
//! once). The accept thread also expires idle sessions and ends itself when the last one is gone.

use std::io::{self, Read};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::api;
use super::http::{self, ReqError, Response};
use super::service::Shared;

/// Why the listener did not start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartError {
    /// Another program holds the port.
    InUse,
    /// Any other error (text).
    Other(String),
}

/// A running listener.
pub struct ServerHandle {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
    addr: SocketAddr,
}

impl ServerHandle {
    /// The bound address.
    #[must_use]
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// The bound port.
    #[must_use]
    pub fn port(&self) -> u16 {
        self.addr.port()
    }

    /// Ends the listener and waits (a few seconds at most) for the connection threads.
    pub fn stop(mut self) {
        self.shared.shutdown.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        let until = Instant::now() + self.shared.tuning.stop_wait;
        while self.shared.active.load(Ordering::SeqCst) > 0 && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

/// Binds and starts the accept thread.
///
/// # Errors
/// [`StartError`] when the address cannot be used or the thread cannot start.
pub fn start(shared: Arc<Shared>, bind: &str, port: u16) -> Result<ServerHandle, StartError> {
    let listener = TcpListener::bind((bind, port)).map_err(|e| {
        if e.kind() == io::ErrorKind::AddrInUse {
            StartError::InUse
        } else {
            StartError::Other(e.to_string())
        }
    })?;
    listener
        .set_nonblocking(true)
        .map_err(|e| StartError::Other(e.to_string()))?;
    let addr = listener
        .local_addr()
        .map_err(|e| StartError::Other(e.to_string()))?;
    let s = Arc::clone(&shared);
    let thread = std::thread::Builder::new()
        .name("dh-editor-accept".to_owned())
        .spawn(move || accept_loop(&listener, &s))
        .map_err(|e| StartError::Other(e.to_string()))?;
    Ok(ServerHandle {
        shared,
        thread: Some(thread),
        addr,
    })
}

struct ActiveGuard(Arc<Shared>);

impl Drop for ActiveGuard {
    fn drop(&mut self) {
        self.0.active.fetch_sub(1, Ordering::SeqCst);
    }
}

fn accept_loop(listener: &TcpListener, shared: &Arc<Shared>) {
    let mut last_sweep = Instant::now();
    loop {
        if shared.shutdown.load(Ordering::SeqCst) {
            break;
        }
        if last_sweep.elapsed() >= Duration::from_secs(1) {
            last_sweep = Instant::now();
            let mut sessions = shared.sessions();
            sessions.expire(Instant::now());
            if sessions.is_empty() {
                // Decided under the lock: `open` checks the flag under the same lock.
                shared.stopped.store(true, Ordering::SeqCst);
                break;
            }
        }
        match listener.accept() {
            Ok((stream, _)) => dispatch(shared, stream),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(15));
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
    shared.stopped.store(true, Ordering::SeqCst);
}

fn dispatch(shared: &Arc<Shared>, stream: TcpStream) {
    let _ = stream.set_nonblocking(false);
    let now = shared.active.fetch_add(1, Ordering::SeqCst) + 1;
    let guard = ActiveGuard(Arc::clone(shared));
    if now > shared.tuning.max_connections {
        refuse(stream);
        return;
    }
    let s = Arc::clone(shared);
    let spawned = std::thread::Builder::new()
        .name("dh-editor-conn".to_owned())
        .spawn(move || {
            let _guard = guard;
            serve(&s, stream);
        });
    // On a failed spawn the closure (and so the guard) is dropped: the count goes back.
    drop(spawned);
}

fn refuse(mut stream: TcpStream) {
    let _ = stream.set_write_timeout(Some(Duration::from_secs(1)));
    let r = Response::error(503, "busy", "too many connections");
    let _ = http::write_response(&mut stream, &r);
    let _ = stream.shutdown(Shutdown::Write);
    drain(&stream, Duration::from_millis(40));
    let _ = stream.shutdown(Shutdown::Both);
}

/// A stream whose reads stop at a deadline.
struct Deadlined<'a> {
    stream: &'a TcpStream,
    deadline: Instant,
}

impl Read for Deadlined<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let left = self.deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::Error::from(io::ErrorKind::TimedOut));
        }
        self.stream.set_read_timeout(Some(left))?;
        (&*self.stream).read(buf)
    }
}

fn serve(shared: &Arc<Shared>, stream: TcpStream) {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_write_timeout(Some(shared.tuning.read_timeout));
    let deadline = Instant::now() + shared.tuning.read_timeout;
    let mut reader = Deadlined {
        stream: &stream,
        deadline,
    };
    let response = match http::read_request(&mut reader, deadline) {
        Ok(req) => {
            let handled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                api::handle(shared, &req)
            }));
            handled.unwrap_or_else(|_| Response::error(500, "internal", "internal error"))
        }
        Err(ReqError::Closed) => {
            let _ = stream.shutdown(Shutdown::Both);
            return;
        }
        Err(e) => Response::error(e.status(), "bad_request", e.message()),
    };
    let mut out = &stream;
    let _ = http::write_response(&mut out, &response);
    let _ = stream.shutdown(Shutdown::Write);
    drain(&stream, Duration::from_millis(250));
    let _ = stream.shutdown(Shutdown::Both);
}

/// Reads and drops what the client still sends (a little, for a little while), so closing the
/// socket does not reset the connection before the client has read the answer.
fn drain(stream: &TcpStream, limit: Duration) {
    let until = Instant::now() + limit;
    let mut left = 256 * 1024usize;
    let mut buf = [0u8; 4096];
    let mut s = stream;
    while left > 0 {
        let wait = until.saturating_duration_since(Instant::now());
        if wait.is_zero() || stream.set_read_timeout(Some(wait)).is_err() {
            break;
        }
        match s.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => left = left.saturating_sub(n),
        }
    }
}
