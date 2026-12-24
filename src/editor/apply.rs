//! The apply path: one change of a batch, checked and committed like the commands do it.
//!
//! It must run on the server thread. It reuses the command code's rules: the name rules
//! (`name_allowed`, case clashes), the coordinate and range limits (through [`super::json`]), the
//! edit lock, `persist.save` (queued, coalesced, atomic) and the engine refresh, so viewers see a
//! change at once. Permissions are the nodes of the equivalent commands.

use serde_json::{Value, json};

use super::json::{self, FieldError};
use super::revisions::Revisions;
use crate::commands::cx::{edit_guard, name_allowed, registry_name_taken};
use crate::config::Defaults;
use crate::contracts::{EngineControl, HologramEdit, Persist};
use crate::model::{ClickType, Hologram};
use crate::perms;

const H: &str = "dh.command.holograms.";
const L: &str = "dh.command.lines.";
const P: &str = "dh.command.pages.";

/// The error codes of a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Code {
    /// Field errors.
    Invalid,
    /// The stored revision differs.
    Conflict,
    /// The name is taken.
    Exists,
    /// No such hologram.
    Missing,
    /// The sender lacks a node.
    Forbidden,
    /// Too large.
    Limit,
}

impl Code {
    /// The word of the contract.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Code::Invalid => "invalid",
            Code::Conflict => "conflict",
            Code::Exists => "exists",
            Code::Missing => "missing",
            Code::Forbidden => "forbidden",
            Code::Limit => "limit",
        }
    }
}

/// A failed change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// The code.
    pub code: Code,
    /// What happened.
    pub message: String,
    /// Field errors (`invalid` and `limit`).
    pub fields: Vec<FieldError>,
}

impl Failure {
    fn new(code: Code, message: impl Into<String>) -> Failure {
        Failure {
            code,
            message: message.into(),
            fields: Vec::new(),
        }
    }

    fn field(path: &str, message: &str) -> Failure {
        Failure {
            code: Code::Invalid,
            message: message.to_owned(),
            fields: vec![FieldError {
                path: path.to_owned(),
                message: message.to_owned(),
            }],
        }
    }

    fn from_fields(fields: Vec<FieldError>) -> Failure {
        let only_limits =
            !fields.is_empty() && fields.iter().all(|f| f.message.contains("at most"));
        Failure {
            code: if only_limits {
                Code::Limit
            } else {
                Code::Invalid
            },
            message: if only_limits {
                "The hologram is larger than the editor allows.".to_owned()
            } else {
                "Some fields are not valid.".to_owned()
            },
            fields,
        }
    }

    fn missing(name: &str) -> Failure {
        Failure::new(Code::Missing, format!("Hologram `{name}` does not exist."))
    }

    fn exists(name: &str) -> Failure {
        Failure::new(
            Code::Exists,
            format!("A hologram named `{name}` exists already (names ignore case)."),
        )
    }

    fn forbidden(node: &str) -> Failure {
        Failure::new(Code::Forbidden, format!("You need the permission {node}."))
    }
}

/// What a change needs from the server.
pub struct ApplyEnv<'a> {
    /// The registry.
    pub registry: &'a dyn HologramEdit,
    /// File persistence.
    pub persist: &'a dyn Persist,
    /// The engine.
    pub engine: &'a dyn EngineControl,
    /// `defaults.*` of the configuration.
    pub defaults: &'a Defaults,
    /// `editor.allow-delete`.
    pub allow_delete: bool,
    /// Whether a world is loaded.
    pub world_exists: &'a dyn Fn(&str) -> bool,
    /// Whether the session owner has one node (always true for the console, false when the
    /// owner is offline). Group nodes and `dh.admin` are expanded by [`perms::has`].
    pub has_node: &'a dyn Fn(&str) -> bool,
    /// The revision table.
    pub revisions: &'a Revisions,
}

impl ApplyEnv<'_> {
    fn can(&self, node: &str) -> bool {
        perms::has(self.has_node, node)
    }

    fn need(&self, node: &str) -> Result<(), Failure> {
        if self.can(node) {
            Ok(())
        } else {
            Err(Failure::forbidden(node))
        }
    }

    fn sync(&self) {
        self.revisions.sync(self.registry);
    }

    fn revision_of(&self, name: &str) -> u64 {
        self.sync();
        self.revisions
            .of(name)
            .or_else(|| self.revisions.last_known(name))
            .unwrap_or(0)
    }

    fn save(&self, h: &Hologram) -> Result<(), Failure> {
        if !h.persistent {
            return Ok(());
        }
        self.persist
            .save(h)
            .map_err(|e| Failure::new(Code::Invalid, format!("Could not save `{}`: {e}", h.name)))
    }
}

/// Applies one change; returns the result object of the contract.
pub fn apply_change(env: &ApplyEnv<'_>, change: &Value) -> Value {
    let name_hint = change
        .get("name")
        .or_else(|| change.get("hologram").and_then(|h| h.get("name")))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    match run(env, change) {
        Ok((name, revision)) => json!({"ok": true, "name": name, "revision": revision}),
        Err(f) => {
            let mut o = json!({
                "ok": false, "name": name_hint, "error": f.code.word(), "message": f.message
            });
            if !f.fields.is_empty() {
                o["fields"] = Value::Array(f.fields.iter().map(FieldError::to_json).collect());
            }
            o
        }
    }
}

/// Applies a batch in order; each change stands on its own.
pub fn apply_all(env: &ApplyEnv<'_>, changes: &[Value]) -> Vec<Value> {
    changes.iter().map(|c| apply_change(env, c)).collect()
}

fn str_field<'a>(change: &'a Value, key: &str) -> Result<&'a str, Failure> {
    change
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| Failure::field(key, "is required and must be text"))
}

fn base_revision(change: &Value) -> Result<Option<u64>, Failure> {
    match change.get("baseRevision") {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .map(Some)
            .ok_or_else(|| Failure::field("baseRevision", "must be a whole number")),
    }
}

fn check_base(env: &ApplyEnv<'_>, change: &Value, name: &str) -> Result<(), Failure> {
    if let Some(base) = base_revision(change)? {
        let current = env.revision_of(name);
        if base != current {
            return Err(Failure::new(
                Code::Conflict,
                "Changed by someone else since you loaded it.",
            ));
        }
    }
    Ok(())
}

fn run(env: &ApplyEnv<'_>, change: &Value) -> Result<(String, u64), Failure> {
    let op = str_field(change, "op")?;
    env.sync();
    match op {
        "create" => create(env, change),
        "update" => update(env, change),
        "rename" => rename(env, change),
        "clone" => clone(env, change),
        "delete" => delete(env, change),
        "setEnabled" => set_enabled(env, change),
        _ => Err(Failure::field("op", "is not a known operation")),
    }
}

fn create(env: &ApplyEnv<'_>, change: &Value) -> Result<(String, u64), Failure> {
    let body = change
        .get("hologram")
        .ok_or_else(|| Failure::field("hologram", "is required"))?;
    let name = body
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| Failure::field("hologram.name", "is required and must be text"))?
        .to_owned();
    env.need(&format!("{H}create"))?;
    let h = json::hologram_from_json(body, &name, None, env.defaults, env.world_exists)
        .map_err(prefixed)?;
    {
        let _guard = edit_guard();
        if registry_name_taken(env.registry, &name, None) {
            return Err(Failure::exists(&name));
        }
        let inserted = env.registry.insert(h).map_err(|_| Failure::exists(&name))?;
        env.save(&inserted)?;
    }
    env.engine.refresh(&name);
    Ok((name.clone(), env.revision_of(&name)))
}

/// Field errors of a hologram inside `hologram`: the paths stay relative to the hologram, as in
/// the contract (`pages[0].lines[2].height`).
fn prefixed(fields: Vec<FieldError>) -> Failure {
    Failure::from_fields(fields)
}

fn update(env: &ApplyEnv<'_>, change: &Value) -> Result<(String, u64), Failure> {
    let name = str_field(change, "name")?.to_owned();
    let body = change
        .get("hologram")
        .ok_or_else(|| Failure::field("hologram", "is required"))?;
    let Some(old) = env.registry.get(&name) else {
        return Err(Failure::missing(&name));
    };
    check_base(env, change, &name)?;
    let new = json::hologram_from_json(body, &name, Some(&old), env.defaults, env.world_exists)
        .map_err(prefixed)?;
    for node in required_nodes(&old, &new) {
        env.need(&node)?;
    }
    {
        let _guard = edit_guard();
        let updated = env
            .registry
            .update(&name, &mut |h| *h = new.clone())
            .map_err(|_| Failure::missing(&name))?;
        env.save(&updated)?;
    }
    if new.enabled {
        env.engine.refresh(&name);
    } else {
        env.engine.hide_everywhere(&name);
    }
    Ok((name.clone(), env.revision_of(&name)))
}

fn rename(env: &ApplyEnv<'_>, change: &Value) -> Result<(String, u64), Failure> {
    let old = str_field(change, "name")?.to_owned();
    let new = str_field(change, "newName")?.to_owned();
    env.need(&format!("{H}rename"))?;
    if env.registry.get(&old).is_none() {
        return Err(Failure::missing(&old));
    }
    check_base(env, change, &old)?;
    if !name_allowed(&new) {
        return Err(Failure::field(
            "newName",
            "must be letters, digits, `_` and `-`, at most 128, and not a reserved file name",
        ));
    }
    if old == new || registry_name_taken(env.registry, &new, Some(&old)) {
        return Err(Failure::exists(&new));
    }
    let mut save_error = None;
    {
        let _guard = edit_guard();
        let renamed = env.registry.rename(&old, &new).map_err(|e| match e {
            crate::contracts::EditError::NotFound(_) => Failure::missing(&old),
            _ => Failure::exists(&new),
        })?;
        if let Err(e) = env.persist.delete(&old) {
            save_error = Some(Failure::new(
                Code::Invalid,
                format!("Could not remove the old file: {e}"),
            ));
        }
        if let Err(f) = env.save(&renamed) {
            save_error = Some(f);
        }
    }
    env.engine.hide_everywhere(&old);
    env.engine.refresh(&new);
    match save_error {
        Some(f) => Err(f),
        None => Ok((new.clone(), env.revision_of(&new))),
    }
}

fn clone(env: &ApplyEnv<'_>, change: &Value) -> Result<(String, u64), Failure> {
    let source = str_field(change, "name")?.to_owned();
    let new = str_field(change, "newName")?.to_owned();
    env.need(&format!("{H}clone"))?;
    let Some(src) = env.registry.get(&source) else {
        return Err(Failure::missing(&source));
    };
    if !name_allowed(&new) {
        return Err(Failure::field(
            "newName",
            "must be letters, digits, `_` and `-`, at most 128, and not a reserved file name",
        ));
    }
    let mut copy = (*src).clone();
    copy.name.clone_from(&new);
    copy.persistent = true;
    copy.enabled = true;
    {
        let _guard = edit_guard();
        if registry_name_taken(env.registry, &new, None) {
            return Err(Failure::exists(&new));
        }
        let inserted = env
            .registry
            .insert(copy)
            .map_err(|_| Failure::exists(&new))?;
        env.save(&inserted)?;
    }
    env.engine.refresh(&new);
    Ok((new.clone(), env.revision_of(&new)))
}

fn delete(env: &ApplyEnv<'_>, change: &Value) -> Result<(String, u64), Failure> {
    let name = str_field(change, "name")?.to_owned();
    env.need(&format!("{H}delete"))?;
    if !env.allow_delete {
        return Err(Failure::new(
            Code::Forbidden,
            "Deleting is switched off (editor.allow-delete).",
        ));
    }
    if env.registry.get(&name).is_none() {
        return Err(Failure::missing(&name));
    }
    check_base(env, change, &name)?;
    let mut failure = None;
    {
        let _guard = edit_guard();
        if env.registry.remove(&name).is_none() {
            return Err(Failure::missing(&name));
        }
        if let Err(e) = env.persist.delete(&name) {
            failure = Some(Failure::new(
                Code::Invalid,
                format!("Could not delete the file of `{name}`: {e}"),
            ));
        }
    }
    env.engine.hide_everywhere(&name);
    match failure {
        Some(f) => Err(f),
        None => Ok((name.clone(), env.revision_of(&name))),
    }
}

fn set_enabled(env: &ApplyEnv<'_>, change: &Value) -> Result<(String, u64), Failure> {
    let name = str_field(change, "name")?.to_owned();
    let on = change
        .get("enabled")
        .and_then(Value::as_bool)
        .ok_or_else(|| Failure::field("enabled", "is required and must be true or false"))?;
    env.need(&format!("{H}{}", if on { "enable" } else { "disable" }))?;
    let Some(old) = env.registry.get(&name) else {
        return Err(Failure::missing(&name));
    };
    check_base(env, change, &name)?;
    if old.enabled != on {
        {
            let _guard = edit_guard();
            let updated = env
                .registry
                .update(&name, &mut |h| h.enabled = on)
                .map_err(|_| Failure::missing(&name))?;
            env.save(&updated)?;
        }
        if on {
            env.engine.refresh(&name);
        } else {
            env.engine.hide_everywhere(&name);
        }
    }
    Ok((name.clone(), env.revision_of(&name)))
}

/// The command nodes an update needs: one per kind of difference between the stored and the
/// new hologram (the commands that would make the same change).
#[must_use]
pub fn required_nodes(old: &Hologram, new: &Hologram) -> Vec<String> {
    let mut n: Vec<String> = Vec::new();
    let mut want = |prefix: &str, name: &str| {
        let node = format!("{prefix}{name}");
        if !n.contains(&node) {
            n.push(node);
        }
    };
    if old.location.world != new.location.world
        || old.location.x != new.location.x
        || old.location.y != new.location.y
        || old.location.z != new.location.z
    {
        want(H, "move");
    }
    if old.facing != new.facing {
        want(H, "setfacing");
    }
    if old.down_origin != new.down_origin {
        want(H, "downorigin");
    }
    if old.display_range != new.display_range {
        want(H, "setdisplayrange");
    }
    if old.update_range != new.update_range {
        want(H, "setupdaterange");
    }
    if old.update_interval != new.update_interval {
        want(H, "setupdateinterval");
    }
    if old.permission != new.permission {
        want(H, "setpermission");
    }
    flag_nodes(&mut want, H, old.flags, new.flags);
    if old.enabled != new.enabled {
        want(H, if new.enabled { "enable" } else { "disable" });
    }
    match new.pages.len().cmp(&old.pages.len()) {
        std::cmp::Ordering::Greater => want(P, "add"),
        std::cmp::Ordering::Less => want(P, "remove"),
        std::cmp::Ordering::Equal => {}
    }
    for (op, np) in old.pages.iter().zip(&new.pages) {
        for ct in ClickType::ALL {
            let a = op.actions.get(&ct).map_or(&[][..], Vec::as_slice);
            let b = np.actions.get(&ct).map_or(&[][..], Vec::as_slice);
            if a == b {
                continue;
            }
            if b.len() >= a.len() {
                want(P, "addaction");
            }
            if b.len() <= a.len() {
                want(
                    P,
                    if b.is_empty() {
                        "clearactions"
                    } else {
                        "removeaction"
                    },
                );
            }
        }
        match np.lines.len().cmp(&op.lines.len()) {
            std::cmp::Ordering::Greater => want(L, "add"),
            std::cmp::Ordering::Less => want(L, "remove"),
            std::cmp::Ordering::Equal => {}
        }
        for (ol, nl) in op.lines.iter().zip(&np.lines) {
            if ol.content != nl.content {
                want(L, "set");
            }
            if ol.height != nl.height {
                want(L, "height");
            }
            if ol.offset_x != nl.offset_x {
                want(L, "offsetx");
            }
            if ol.offset_z != nl.offset_z {
                want(L, "offsetz");
            }
            if ol.facing != nl.facing {
                want(L, "setfacing");
            }
            if ol.permission != nl.permission {
                want(L, "setpermission");
            }
            flag_nodes(&mut want, L, ol.flags, nl.flags);
        }
    }
    n
}

fn flag_nodes(
    want: &mut dyn FnMut(&str, &str),
    prefix: &str,
    old: crate::model::FlagSet,
    new: crate::model::FlagSet,
) {
    if new.iter().any(|f| !old.contains(f)) {
        want(prefix, "addflag");
    }
    if old.iter().any(|f| !new.contains(f)) {
        want(prefix, "removeflag");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::cx::testing::Fixture;
    use crate::contracts::HologramView;

    struct Rig {
        f: Fixture,
        revisions: Revisions,
    }

    impl Rig {
        fn new() -> Rig {
            let f = Fixture::new().with_holo("shop");
            let r = Revisions::default();
            r.sync(&f.registry);
            Rig { f, revisions: r }
        }

        fn run_with(
            &self,
            has: &dyn Fn(&str) -> bool,
            allow_delete: bool,
            change: &Value,
        ) -> Value {
            let world = |w: &str| w == "world" || w == "nether";
            let env = ApplyEnv {
                registry: &self.f.registry,
                persist: &self.f.persist,
                engine: &self.f.engine,
                defaults: &self.f.config.defaults,
                allow_delete,
                world_exists: &world,
                has_node: has,
                revisions: &self.revisions,
            };
            apply_change(&env, change)
        }

        fn run(&self, change: &Value) -> Value {
            self.run_with(&|_| true, true, change)
        }

        fn body(&self, name: &str) -> Value {
            let h = self.f.holo(name);
            json::hologram_to_json(&h, 1)
        }
    }

    fn new_body(name: &str) -> Value {
        json!({"name": name, "location": {"world": "world", "x": 1.0, "y": 2.0, "z": 3.0},
               "pages": [{"lines": [{"content": "hi"}]}]})
    }

    fn code(v: &Value) -> &str {
        v["error"].as_str().unwrap_or("")
    }

    #[test]
    fn create_inserts_saves_and_refreshes() {
        let rig = Rig::new();
        let r = rig.run(&json!({"op": "create", "hologram": new_body("fresh")}));
        assert_eq!(r["ok"], json!(true), "{r}");
        assert_eq!(r["name"], json!("fresh"));
        assert_eq!(r["revision"], json!(1));
        assert!(rig.f.registry.get("fresh").is_some());
        assert_eq!(rig.f.saved(), vec!["fresh"]);
        assert!(rig.f.calls().contains(&"refresh fresh".to_owned()));
    }

    #[test]
    fn create_refuses_clashes_and_bad_names() {
        let rig = Rig::new();
        let r = rig.run(&json!({"op": "create", "hologram": new_body("SHOP")}));
        assert_eq!(code(&r), "exists", "{r}");
        for bad in ["a b", "CON", "lpt1", "x.y"] {
            let r = rig.run(&json!({"op": "create", "hologram": new_body(bad)}));
            assert_eq!(code(&r), "invalid", "{bad}: {r}");
            assert!(r["fields"][0]["path"] == json!("name"), "{r}");
        }
        assert_eq!(rig.f.registry.len(), 1);
        assert!(rig.f.saved().is_empty());
    }

    #[test]
    fn create_checks_world_and_coordinates() {
        let rig = Rig::new();
        let mut b = new_body("a");
        b["location"]["world"] = json!("nowhere");
        let r = rig.run(&json!({"op": "create", "hologram": b}));
        assert_eq!(r["fields"][0]["path"], json!("location.world"));
        let mut b = new_body("a");
        b["location"]["y"] = json!(30_000_001.0);
        let r = rig.run(&json!({"op": "create", "hologram": b}));
        assert_eq!(r["fields"][0]["path"], json!("location.y"));
    }

    #[test]
    fn oversize_holograms_are_a_limit_error() {
        let rig = Rig::new();
        let mut b = new_body("big");
        b["pages"] = json!(
            (0..=json::MAX_PAGES)
                .map(|_| json!({"lines": []}))
                .collect::<Vec<_>>()
        );
        let r = rig.run(&json!({"op": "create", "hologram": b}));
        assert_eq!(code(&r), "limit", "{r}");
    }

    #[test]
    fn update_replaces_the_hologram_and_bumps_the_revision() {
        let rig = Rig::new();
        let mut b = rig.body("shop");
        b["pages"][0]["lines"][0]["content"] = json!("changed");
        b["displayRange"] = json!(10);
        let r = rig.run(&json!({"op": "update", "name": "shop", "baseRevision": 1, "hologram": b}));
        assert_eq!(r["ok"], json!(true), "{r}");
        assert_eq!(r["revision"], json!(2));
        let h = rig.f.holo("shop");
        assert_eq!(h.pages[0].lines[0].content, "changed");
        assert_eq!(h.display_range, 10);
        assert_eq!(h.name, "shop");
        assert_eq!(rig.f.saved(), vec!["shop"]);
    }

    #[test]
    fn a_stale_base_revision_is_a_conflict_and_changes_nothing() {
        let rig = Rig::new();
        // A command changes the hologram behind the editor's back.
        rig.f
            .registry
            .update("shop", &mut |h| h.enabled = false)
            .unwrap();
        let mut b = rig.body("shop");
        b["enabled"] = json!(true);
        let r = rig.run(&json!({"op": "update", "name": "shop", "baseRevision": 1, "hologram": b}));
        assert_eq!(code(&r), "conflict", "{r}");
        assert!(!rig.f.holo("shop").enabled);
        assert!(rig.f.saved().is_empty());
        // With the current revision it goes through.
        let r = rig.run(&json!({"op": "update", "name": "shop", "baseRevision": 2, "hologram": b}));
        assert_eq!(r["ok"], json!(true), "{r}");
    }

    #[test]
    fn missing_holograms_are_reported_per_operation() {
        let rig = Rig::new();
        for change in [
            json!({"op": "update", "name": "zz", "hologram": new_body("zz")}),
            json!({"op": "rename", "name": "zz", "newName": "yy"}),
            json!({"op": "clone", "name": "zz", "newName": "yy"}),
            json!({"op": "delete", "name": "zz"}),
            json!({"op": "setEnabled", "name": "zz", "enabled": true}),
        ] {
            assert_eq!(code(&rig.run(&change)), "missing", "{change}");
        }
    }

    #[test]
    fn rename_follows_the_command_rules() {
        let rig = Rig::new();
        rig.f
            .registry
            .insert(crate::model::Hologram::new(
                "other",
                crate::model::Location::new("world", 0.0, 0.0, 0.0),
                &rig.f.config.defaults,
            ))
            .unwrap();
        let r = rig.run(&json!({"op": "rename", "name": "shop", "newName": "OTHER"}));
        assert_eq!(code(&r), "exists");
        let r = rig.run(&json!({"op": "rename", "name": "shop", "newName": "shop"}));
        assert_eq!(code(&r), "exists");
        let r = rig.run(&json!({"op": "rename", "name": "shop", "newName": "bad name"}));
        assert_eq!(code(&r), "invalid");
        assert_eq!(r["fields"][0]["path"], json!("newName"));
        let r = rig.run(&json!({"op": "rename", "name": "shop", "newName": "Shop"}));
        assert_eq!(r["ok"], json!(true), "case only change allowed: {r}");
        let r = rig.run(&json!({"op": "rename", "name": "Shop", "newName": "store"}));
        assert_eq!(r["ok"], json!(true), "{r}");
        assert_eq!(r["name"], json!("store"));
        assert!(rig.f.registry.get("store").is_some() && rig.f.registry.get("Shop").is_none());
        assert!(
            rig.f
                .persist
                .deleted
                .lock()
                .unwrap()
                .contains(&"Shop".to_owned())
        );
        let calls = rig.f.calls();
        assert!(
            calls.contains(&"hide Shop".to_owned()) && calls.contains(&"refresh store".to_owned())
        );
    }

    #[test]
    fn clone_copies_under_a_new_name() {
        let rig = Rig::new();
        let r = rig.run(&json!({"op": "clone", "name": "shop", "newName": "shop2"}));
        assert_eq!(r["ok"], json!(true), "{r}");
        assert_eq!(rig.f.holo("shop2").pages, rig.f.holo("shop").pages);
        assert_eq!(
            code(&rig.run(&json!({"op": "clone", "name": "shop", "newName": "SHOP2"}))),
            "exists"
        );
        assert_eq!(
            code(&rig.run(&json!({"op": "clone", "name": "shop", "newName": "nul"}))),
            "invalid"
        );
    }

    #[test]
    fn delete_removes_the_file_and_hides_the_hologram() {
        let rig = Rig::new();
        let r = rig.run(&json!({"op": "delete", "name": "shop", "baseRevision": 1}));
        assert_eq!(r["ok"], json!(true), "{r}");
        assert!(rig.f.registry.get("shop").is_none());
        assert_eq!(rig.f.persist.deleted.lock().unwrap().clone(), vec!["shop"]);
        assert!(rig.f.calls().contains(&"hide shop".to_owned()));
    }

    #[test]
    fn delete_can_be_switched_off() {
        let rig = Rig::new();
        let r = rig.run_with(&|_| true, false, &json!({"op": "delete", "name": "shop"}));
        assert_eq!(code(&r), "forbidden", "{r}");
        assert!(rig.f.registry.get("shop").is_some());
    }

    #[test]
    fn set_enabled_toggles_and_is_idempotent() {
        let rig = Rig::new();
        let r = rig.run(&json!({"op": "setEnabled", "name": "shop", "enabled": false}));
        assert_eq!(r["ok"], json!(true));
        assert!(!rig.f.holo("shop").enabled);
        assert!(rig.f.calls().contains(&"hide shop".to_owned()));
        let before = rig.f.saved().len();
        let r = rig.run(&json!({"op": "setEnabled", "name": "shop", "enabled": false}));
        assert_eq!(r["ok"], json!(true));
        assert_eq!(rig.f.saved().len(), before, "no save for a no-op");
        assert_eq!(
            code(&rig.run(&json!({"op": "setEnabled", "name": "shop"}))),
            "invalid"
        );
    }

    #[test]
    fn a_failing_change_does_not_stop_the_others() {
        let rig = Rig::new();
        let world = |_: &str| true;
        let none = |_: &str| true;
        let env = ApplyEnv {
            registry: &rig.f.registry,
            persist: &rig.f.persist,
            engine: &rig.f.engine,
            defaults: &rig.f.config.defaults,
            allow_delete: true,
            world_exists: &world,
            has_node: &none,
            revisions: &rig.revisions,
        };
        let results = apply_all(
            &env,
            &[
                json!({"op": "delete", "name": "ghost"}),
                json!({"op": "create", "hologram": new_body("b")}),
                json!({"op": "fly"}),
                json!({"op": "setEnabled", "name": "shop", "enabled": false}),
            ],
        );
        let codes: Vec<&str> = results
            .iter()
            .map(|r| r["error"].as_str().unwrap_or("ok"))
            .collect();
        assert_eq!(codes, vec!["missing", "ok", "invalid", "ok"]);
        assert_eq!(results[2]["fields"][0]["path"], json!("op"));
    }

    #[test]
    fn permissions_are_the_nodes_of_the_commands() {
        let rig = Rig::new();
        let only = |n: &'static str| move |x: &str| x == n;
        let r = rig.run_with(
            &only("dh.command.holograms.create"),
            true,
            &json!({"op": "create", "hologram": new_body("a")}),
        );
        assert_eq!(r["ok"], json!(true), "{r}");
        for (op, node) in [
            (
                json!({"op": "delete", "name": "shop"}),
                "dh.command.holograms.delete",
            ),
            (
                json!({"op": "rename", "name": "shop", "newName": "x"}),
                "dh.command.holograms.rename",
            ),
            (
                json!({"op": "clone", "name": "shop", "newName": "x"}),
                "dh.command.holograms.clone",
            ),
            (
                json!({"op": "setEnabled", "name": "shop", "enabled": false}),
                "dh.command.holograms.disable",
            ),
            (
                json!({"op": "create", "hologram": new_body("q")}),
                "dh.command.holograms.create",
            ),
        ] {
            let denied = rig.run_with(&|_| false, true, &op);
            assert_eq!(code(&denied), "forbidden", "{op}");
            assert!(
                denied["message"].as_str().unwrap().contains(node),
                "{denied}"
            );
        }
        // The wiki spelling, a group node, dh.command and dh.admin all grant.
        for n in [
            "dh.command.hologram.delete",
            "dh.command.holograms",
            "dh.command",
            "dh.admin",
        ] {
            let r = rig.run_with(
                &only(n),
                true,
                &json!({"op": "clone", "name": "shop", "newName": format!("c{}", n.len())}),
            );
            assert_eq!(
                r["ok"],
                json!(n == "dh.command.holograms" || n == "dh.command" || n == "dh.admin"),
                "{n}: {r}"
            );
        }
        assert!(rig.f.registry.get("shop").is_some());
    }

    #[test]
    fn update_needs_the_node_of_each_kind_of_change() {
        let rig = Rig::new();
        let mut facing_only = rig.body("shop");
        facing_only["facing"] = json!(90.0);
        let only = |n: &'static str| move |x: &str| x == n;
        let r = rig.run_with(
            &only("dh.command.holograms.setfacing"),
            true,
            &json!({"op": "update", "name": "shop", "hologram": facing_only}),
        );
        assert_eq!(r["ok"], json!(true), "{r}");
        // A line text change with only the facing node is refused and nothing is written.
        let mut text = rig.body("shop");
        text["pages"][0]["lines"][0]["content"] = json!("hacked");
        let before = rig.f.holo("shop");
        let r = rig.run_with(
            &only("dh.command.holograms.setfacing"),
            true,
            &json!({"op": "update", "name": "shop", "hologram": text}),
        );
        assert_eq!(code(&r), "forbidden");
        assert!(
            r["message"]
                .as_str()
                .unwrap()
                .contains("dh.command.lines.set")
        );
        assert_eq!(rig.f.holo("shop"), before);
        let r = rig.run_with(
            &only("dh.command.lines"),
            true,
            &json!({"op": "update", "name": "shop", "hologram": text}),
        );
        assert_eq!(r["ok"], json!(true), "{r}");
    }

    #[test]
    fn required_nodes_cover_the_kinds_of_difference() {
        let rig = Rig::new();
        let old = (*rig.f.holo("shop")).clone();
        assert!(required_nodes(&old, &old).is_empty());
        let mut n = old.clone();
        n.location.x += 1.0;
        n.pages[0].lines[0].height = 1.0;
        n.pages[0].lines[0]
            .flags
            .insert(crate::model::flags::Flag::DisableUpdating);
        let first = n.pages[0].lines[0].clone();
        n.pages[0].lines.push(first);
        n.pages.push(n.pages[0].clone());
        n.pages[0]
            .actions
            .insert(ClickType::Left, vec![crate::model::Action::None]);
        let nodes = required_nodes(&old, &n);
        for want in [
            "dh.command.holograms.move",
            "dh.command.lines.height",
            "dh.command.lines.addflag",
            "dh.command.lines.add",
            "dh.command.pages.add",
            "dh.command.pages.addaction",
        ] {
            assert!(nodes.iter().any(|x| x == want), "{want} in {nodes:?}");
        }
        let mut shrink = n.clone();
        shrink.pages[0].actions.clear();
        let nodes = required_nodes(&n, &shrink);
        assert!(nodes.iter().any(|x| x == "dh.command.pages.clearactions"));
    }

    #[test]
    fn updates_to_other_people_s_changes_are_visible_through_revisions() {
        let rig = Rig::new();
        rig.f
            .registry
            .update("shop", &mut |h| h.down_origin = true)
            .unwrap();
        let r = rig
            .run(&json!({"op": "setEnabled", "name": "shop", "enabled": true, "baseRevision": 2}));
        assert_eq!(r["ok"], json!(true), "{r}");
        assert_eq!(r["revision"], json!(2));
    }

    #[test]
    fn bad_requests_name_the_field() {
        let rig = Rig::new();
        let r = rig.run(&json!({"name": "shop"}));
        assert_eq!(r["fields"][0]["path"], json!("op"));
        let r = rig.run(&json!({"op": "update", "hologram": {}}));
        assert_eq!(r["fields"][0]["path"], json!("name"));
        let r = rig.run(&json!({"op": "update", "name": "shop", "baseRevision": "x", "hologram": rig.body("shop")}));
        assert_eq!(r["fields"][0]["path"], json!("baseRevision"));
        let r = rig.run(&json!({"op": "create"}));
        assert_eq!(r["fields"][0]["path"], json!("hologram"));
    }

    #[test]
    fn a_save_failure_is_reported() {
        let rig = Rig::new();
        *rig.f.persist.fail.lock().unwrap() = true;
        let r = rig.run(&json!({"op": "create", "hologram": new_body("fails")}));
        assert_eq!(code(&r), "invalid");
        assert!(r["message"].as_str().unwrap().contains("disk full"));
    }
}
