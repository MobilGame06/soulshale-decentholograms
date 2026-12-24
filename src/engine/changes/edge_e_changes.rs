//! Edge cases of the registry change events (audit area E).

use super::*;

fn state(items: &[(&str, bool)]) -> Vec<(String, bool)> {
    items.iter().map(|(n, e)| ((*n).to_owned(), *e)).collect()
}

#[test]
fn an_empty_registry_is_a_valid_first_look() {
    let mut r = RegistryEvents::default();
    assert!(r.diff(&[]).is_empty());
    let ev = r.diff(&state(&[("a", true)]));
    assert_eq!(ev.len(), 1);
    assert_eq!(ev[0].name(), "decentholograms:register");
}

#[test]
fn duplicates_in_the_input_do_not_double_fire() {
    let mut r = RegistryEvents::default();
    r.diff(&[]);
    let ev = r.diff(&state(&[("a", true), ("a", true), ("a", false)]));
    assert_eq!(ev.len(), 1);
}

#[test]
fn a_flip_and_flip_back_between_looks_is_silent() {
    let mut r = RegistryEvents::default();
    r.diff(&state(&[("a", true)]));
    assert!(r.diff(&state(&[("a", true)])).is_empty());
    // disable then enable between two looks leaves no trace; two looks see two events.
    assert_eq!(r.diff(&state(&[("a", false)])).len(), 1);
    assert_eq!(r.diff(&state(&[("a", true)])).len(), 1);
}

#[test]
fn deleting_and_recreating_between_looks_is_silent_but_a_toggle_is_seen() {
    let mut r = RegistryEvents::default();
    r.diff(&state(&[("a", true)]));
    assert!(r.diff(&state(&[("a", true)])).is_empty());
    let ev = r.diff(&state(&[("a", false)]));
    assert_eq!(ev[0].name(), "decentholograms:disable");
}

#[test]
fn a_big_registry_produces_one_event_per_change_sorted() {
    let mut r = RegistryEvents::default();
    r.diff(&[]);
    let names: Vec<(String, bool)> = (0..5_000).map(|i| (format!("h{i:05}"), true)).collect();
    let ev = r.diff(&names);
    assert_eq!(ev.len(), 5_000);
    let order: Vec<String> = ev.iter().map(|e| e.fields()[0].1.clone()).collect();
    let mut sorted = order.clone();
    sorted.sort();
    assert_eq!(order, sorted);
    assert!(r.diff(&names).is_empty());
    assert_eq!(r.diff(&[]).len(), 5_000);
}

#[test]
fn the_check_period_is_positive() {
    const { assert!(CHECK_PERIOD >= 1) };
}
