//! The SDK adapter: the only folder (besides `lib.rs`) that touches the Soulshale SDK.
//!
//! This file holds the plugin value, the permission registration and [`register_all`]. Every
//! other file of this folder is the adapter of one work package and exposes
//! `pub fn register(load, rt) -> Result<()>`; `docs/ARCHITECTURE.md` lists the owners.

use std::sync::Arc;

pub mod clicks;
pub mod commands;
pub mod displays;
pub mod editor;
pub mod events;
pub mod features;
pub mod items;
pub mod packets;
pub mod players;
pub mod provider;
pub mod reload;
pub mod resolver;
pub mod world;

use soulshale_plugin::prelude::*;
use soulshale_plugin::{Concurrent, Load};

use crate::perms::{self, NodeDefault};
use crate::runtime::Runtime;

/// The plugin value the host keeps.
#[derive(Clone)]
pub struct DecentHolograms {
    /// Shared runtime objects (core state, registry, sessions, backend slot).
    pub runtime: Arc<Runtime>,
}

fn default_of(d: NodeDefault) -> PermissionDefault {
    match d {
        NodeDefault::True => PermissionDefault::True,
        NodeDefault::Op => PermissionDefault::Op,
    }
}

/// Registers every permission node; returns how many.
///
/// # Errors
/// When the host refuses a node.
pub fn register_permissions(load: &mut Load<DecentHolograms, Concurrent>) -> Result<usize> {
    let nodes = perms::all_nodes();
    for n in &nodes {
        load.permission(&n.node, default_of(n.default))?;
    }
    Ok(nodes.len())
}

/// The registration type every adapter file uses.
pub type Registrar<'a> = Load<DecentHolograms, Concurrent>;

/// Registers everything the adapters need: events, listeners, commands, services. Called once
/// from `load`, after the permissions. Each call is one work package's entry point.
///
/// # Errors
/// When the host refuses a registration.
pub fn register_all(load: &mut Registrar<'_>, rt: &Arc<Runtime>) -> Result<()> {
    // Persistence and worlds first: everything else reads holograms through the registry.
    world::register(load, rt)?;
    // Services the engine consumes.
    players::register(load, rt)?;
    resolver::register(load, rt)?;
    items::register(load, rt)?;
    packets::register(load, rt)?;
    reload::startup(rt);
    // The engine and everything that triggers it.
    events::register(load, rt)?;
    clicks::register(load, rt)?;
    displays::register(load, rt)?;
    features::register(load, rt)?;
    provider::register(load, rt)?;
    reload::install(rt);
    editor::register(load, rt)?;
    // Commands last: they need every service in its slot.
    commands::register(load, rt)?;
    Ok(())
}
