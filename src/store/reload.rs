//! Replacing the content of the registry with what is on disk (`/dh reload`).

use super::repo::Scan;
use crate::contracts::{EditError, HologramEdit};

/// What a reload did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Reloaded {
    /// Holograms now in the registry.
    pub loaded: usize,
    /// Files waiting for their world.
    pub deferred: usize,
    /// Names that were registered before and are gone now (deleted files, temporary holograms,
    /// holograms of worlds that are not loaded): the engine must remove them from the viewers.
    pub removed: Vec<String>,
    /// Names that are in the registry after the reload (all of them may have changed: the engine
    /// must re-render them).
    pub present: Vec<String>,
    /// Problems to log.
    pub warnings: Vec<String>,
}

/// Swaps the registry content for the holograms of `scan`. The registry is never empty in
/// between: present names are replaced in place, new ones inserted, vanished ones removed last.
pub fn apply(registry: &dyn HologramEdit, scan: Scan) -> Reloaded {
    let before = registry.names();
    let mut report = Reloaded {
        warnings: scan.warnings,
        deferred: scan.deferred.values().map(Vec::len).sum(),
        ..Reloaded::default()
    };
    for h in scan.holograms {
        let name = h.name.clone();
        if report.present.contains(&name) {
            report.warnings.push(format!(
                "{name}: a hologram with this name was loaded already, skipped"
            ));
            continue;
        }
        let result = if registry.get(&name).is_some() {
            registry.update(&name, &mut |x| *x = h.clone()).map(|_| ())
        } else {
            registry.insert(h).map(|_| ())
        };
        match result {
            Ok(()) => report.present.push(name),
            Err(e @ (EditError::AlreadyExists(_) | EditError::InvalidName(_))) => {
                report.warnings.push(format!("{name}: not registered: {e}"));
            }
            Err(e) => report.warnings.push(format!("{name}: {e}")),
        }
    }
    for name in before {
        if !report.present.contains(&name) {
            registry.remove(&name);
            report.removed.push(name);
        }
    }
    report.loaded = report.present.len();
    report.present.sort();
    report.removed.sort();
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Defaults;
    use crate::contracts::{HologramView, MemoryRegistry};
    use crate::model::{Hologram, Location};

    fn h(name: &str, text: &str) -> Hologram {
        let d = Defaults::default();
        let mut h = Hologram::new(name, Location::new("w", 0.0, 0.0, 0.0), &d);
        h.pages[0].lines[0].content = text.to_owned();
        h
    }

    #[test]
    fn replaces_updates_inserts_and_removes() {
        let r = MemoryRegistry::default();
        r.insert(h("keep", "old")).unwrap();
        r.insert(h("gone", "x")).unwrap();
        let temp = {
            let mut t = h("temp", "t");
            t.persistent = false;
            t
        };
        r.insert(temp).unwrap();
        let scan = Scan {
            holograms: vec![h("keep", "new"), h("fresh", "f")],
            ..Scan::default()
        };
        let rep = apply(&r, scan);
        assert_eq!(rep.loaded, 2);
        assert_eq!(rep.present, vec!["fresh", "keep"]);
        assert_eq!(rep.removed, vec!["gone", "temp"]);
        assert_eq!(r.get("keep").unwrap().pages[0].lines[0].content, "new");
        assert_eq!(r.names(), vec!["fresh", "keep"]);
    }

    #[test]
    fn deferred_files_are_counted() {
        let r = MemoryRegistry::default();
        let mut scan = Scan::default();
        scan.deferred.insert(
            "end".into(),
            vec![super::super::repo::Deferred {
                name: "a".into(),
                path: "a.yml".into(),
            }],
        );
        assert_eq!(apply(&r, scan).deferred, 1);
    }

    #[test]
    fn a_duplicate_in_the_scan_is_reported_not_fatal() {
        let r = MemoryRegistry::default();
        let scan = Scan {
            holograms: vec![h("a", "1"), h("a", "2")],
            ..Scan::default()
        };
        let rep = apply(&r, scan);
        assert_eq!(rep.loaded, 1);
        assert!(r.get("a").is_some());
    }
}
