//! Soulshale DecentHolograms: holograms for Soulshale, a Rust re-implementation of the behaviour
//! and file formats of DecentHolograms (written from its documentation, not from its code).
//!
//! Status 0.1.0: every feature is implemented and unit tested; live verification on a server is
//! pending (see `README.md` and `docs/testing/LIVE-TEST.md`).
//!
//! Pure, unit-tested modules: [`model`], [`config`], [`lang`], [`store`], [`text`], [`render`],
//! [`engine`], [`commands`], [`perms`], [`api`], [`bungee`], [`sound`], [`features`], [`convert`],
//! [`plugin`], [`contracts`], [`runtime`], [`editor`]. SDK wiring: [`host`] and this file.

#![forbid(unsafe_code)]

pub mod api;
pub mod bungee;
pub mod commands;
pub mod config;
pub mod contracts;
pub mod convert;
pub mod editor;
pub mod engine;
pub mod features;
pub mod host;
pub mod lang;
pub mod model;
pub mod perms;
pub mod plugin;
pub mod render;
pub mod runtime;
pub mod sound;
pub mod store;
pub mod text;

use std::sync::Arc;

use soulshale_plugin::prelude::*;
use soulshale_plugin::{Concurrent, ConcurrentPlugin, data_dir};

use crate::host::DecentHolograms;
use crate::plugin::Core;
use crate::runtime::Runtime;

impl ConcurrentPlugin for DecentHolograms {
    fn load(load: &mut Load<Self, Concurrent>) -> Result<Self> {
        let core = match data_dir() {
            // While the host reports no world yet the probe answers "loaded", so nothing is
            // deferred by mistake; files of worlds that are really missing wait for `WorldLoad`.
            Ok(dir) => Core::load(&dir, &host::world::SdkWorlds),
            Err(e) => {
                soulshale_plugin::warn!("no data folder ({e}); nothing is read or saved");
                Core::in_memory()
            }
        };
        for w in &core.warnings {
            soulshale_plugin::warn!("{w}");
        }
        let permissions = host::register_permissions(load)?;
        let runtime = Arc::new(Runtime::new(Arc::new(core)));
        host::register_all(load, &runtime)?;
        soulshale_plugin::info!("{}", runtime.core.get().startup_line(permissions));
        Ok(DecentHolograms { runtime })
    }

    fn disable(&self, _ctx: &Ctx<'_>) -> Result<()> {
        // Viewers keep client side entities until they are told to drop them; then the queued
        // saves are written.
        host::reload::shutdown(&self.runtime);
        Ok(())
    }
}

soulshale_plugin::export_plugin!(concurrent DecentHolograms);
