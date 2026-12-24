//! Turns changes of the hologram registry into the API events `register`, `unregister`,
//! `enable` and `disable`.
//!
//! The commands, the features, the world sync and `/dh reload` all edit the registry directly,
//! so the events are derived from the registry instead of being fired by each editor: the
//! 1-tick task of the engine compares the registry with the last look every few ticks and fires
//! what changed (from a task, never from inside a handler of this plugin: ARCHITECTURE section 4).

#[cfg(test)]
mod edge_e_changes;

use std::collections::HashMap;

use crate::api::ApiEvent;

/// How often (in ticks) the registry is compared.
pub const CHECK_PERIOD: u64 = 5;

/// Remembers the last look at the registry.
#[derive(Debug, Default)]
pub struct RegistryEvents {
    last: Option<HashMap<String, bool>>,
}

impl RegistryEvents {
    /// Compares `now` (name and enabled flag of every hologram) with the last look and returns the
    /// events in the order `unregister`, `register`, `enable`, `disable`, each sorted by name. The
    /// first look only records the state.
    pub fn diff(&mut self, now: &[(String, bool)]) -> Vec<ApiEvent> {
        let current: HashMap<String, bool> = now.iter().cloned().collect();
        let Some(last) = self.last.replace(current.clone()) else {
            return Vec::new();
        };
        let mut unregister: Vec<&String> =
            last.keys().filter(|n| !current.contains_key(*n)).collect();
        let mut register: Vec<&String> =
            current.keys().filter(|n| !last.contains_key(*n)).collect();
        let mut enable = Vec::new();
        let mut disable = Vec::new();
        for (n, on) in &current {
            match last.get(n) {
                Some(was) if was != on => {
                    if *on {
                        enable.push(n);
                    } else {
                        disable.push(n);
                    }
                }
                _ => {}
            }
        }
        unregister.sort();
        register.sort();
        enable.sort();
        disable.sort();
        let mut out = Vec::new();
        out.extend(unregister.into_iter().map(|n| ApiEvent::Unregister {
            hologram: n.clone(),
        }));
        out.extend(register.into_iter().map(|n| ApiEvent::Register {
            hologram: n.clone(),
        }));
        out.extend(enable.into_iter().map(|n| ApiEvent::Enable {
            hologram: n.clone(),
        }));
        out.extend(disable.into_iter().map(|n| ApiEvent::Disable {
            hologram: n.clone(),
        }));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(items: &[(&str, bool)]) -> Vec<(String, bool)> {
        items.iter().map(|(n, e)| ((*n).to_owned(), *e)).collect()
    }

    #[test]
    fn the_first_look_is_silent() {
        let mut r = RegistryEvents::default();
        assert!(r.diff(&state(&[("a", true)])).is_empty());
        assert!(r.diff(&state(&[("a", true)])).is_empty());
    }

    #[test]
    fn register_unregister_enable_disable_in_order() {
        let mut r = RegistryEvents::default();
        r.diff(&state(&[("a", true), ("b", false), ("c", true)]));
        let ev = r.diff(&state(&[("b", true), ("c", false), ("d", true)]));
        assert_eq!(
            ev,
            vec![
                ApiEvent::Unregister {
                    hologram: "a".into()
                },
                ApiEvent::Register {
                    hologram: "d".into()
                },
                ApiEvent::Enable {
                    hologram: "b".into()
                },
                ApiEvent::Disable {
                    hologram: "c".into()
                },
            ]
        );
    }

    #[test]
    fn a_rename_is_unregister_plus_register() {
        let mut r = RegistryEvents::default();
        r.diff(&state(&[("old", true)]));
        let ev = r.diff(&state(&[("new", true)]));
        assert_eq!(ev.len(), 2);
        assert_eq!(ev[0].name(), "decentholograms:unregister");
        assert_eq!(ev[1].name(), "decentholograms:register");
    }
}
