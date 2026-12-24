//! `PlaceholderResolver` over `services::resolve_placeholders`, and the installation of the full
//! colour pass with its LRU cache (work package WP2).
//!
//! The resolver may be slow: callers use it from the 1-tick task or a background task, never from
//! a packet listener (docs/ARCHITECTURE.md section 4). Text without two `%` never reaches the
//! host, and a failing call keeps the original text.

use std::sync::Arc;

use soulshale_plugin::prelude::*;
use soulshale_plugin::services;

use super::Registrar;
use crate::features::profiler::{self, metrics};
use crate::model::PlayerId;
use crate::runtime::Runtime;
use crate::text::color::CachedColors;
use crate::text::replace::GuardedResolver;

/// The host UUID of a player id.
fn uuid_of(id: PlayerId) -> Uuid {
    let (hi, lo) = id.to_parts();
    Uuid { hi, lo }
}

/// One host call: `None` when the host failed (the caller keeps the text).
fn resolve_host(viewer: Option<PlayerId>, text: &str) -> Option<String> {
    let _t = profiler::global().start_timer(metrics::PLACEHOLDER_RESOLVE);
    services::resolve_placeholders(viewer.map(uuid_of), text).ok()
}

/// Installs the host placeholder resolver and the cached full colour pass.
///
/// # Errors
/// Never fails today; the signature is the adapter contract.
pub fn register(_load: &mut Registrar<'_>, rt: &Arc<Runtime>) -> Result<()> {
    rt.resolver
        .set(Arc::new(GuardedResolver::new(resolve_host)));
    let size = rt.core.get().config.defaults.lru_cache_size.max(5) as usize;
    rt.colors.set(Arc::new(CachedColors::new(size)));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuid_round_trip() {
        let id = PlayerId::from_parts(0x0123_4567_89ab_cdef, 0xfedc_ba98_7654_3210);
        let u = uuid_of(id);
        assert_eq!((u.hi, u.lo), id.to_parts());
    }
}
