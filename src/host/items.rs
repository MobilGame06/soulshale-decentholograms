//! `ItemResolver` over the SDK item API and head textures (work package WP7).
//!
//! The resolution itself is pure ([`crate::text::content::ContentResolver`]); this file installs
//! it into `rt.items` with the two host-bound parts: the placeholder hook
//! (`services::resolve_placeholders`) and the log sink, loads the optional `heads.yml`
//! (HeadDatabase id to Base64 texture) from the data folder, and gives the host's entity sizes
//! to the entity table. It also reads the item in a player's hand for `<HAND>`.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use soulshale_plugin::prelude::*;

use super::Registrar;
use crate::runtime::Runtime;
use crate::text::content::names::{self, EntitySize};
use crate::text::content::resolver::{PlaceholderHook, VISUAL_COMPONENTS, WarnSink, hand_content};
use crate::text::content::snbt::quote;
use crate::text::content::{ContentResolver, HeadTable, allowed_entity_names};

/// The file with HeadDatabase ids, in the plugin's data folder.
pub const HEADS_FILE: &str = "heads.yml";

static RESOLVER: OnceLock<Arc<ContentResolver>> = OnceLock::new();

fn heads_path() -> Option<PathBuf> {
    soulshale_plugin::data_dir()
        .ok()
        .map(|d| d.join(HEADS_FILE))
}

/// Reads `heads.yml` (missing file: no heads); problems are logged.
fn load_heads() -> HeadTable {
    let Some(path) = heads_path() else {
        return HeadTable::empty();
    };
    match crate::store::repo::read_text(&path) {
        Ok(text) => {
            let (table, warnings) = HeadTable::from_yaml(&text);
            for w in warnings {
                soulshale_plugin::warn!("{w}");
            }
            table
        }
        Err(crate::store::StoreError::Io(_, e)) if e.kind() == std::io::ErrorKind::NotFound => {
            HeadTable::empty()
        }
        Err(e) => {
            soulshale_plugin::warn!("cannot read {HEADS_FILE}: {e}");
            HeadTable::empty()
        }
    }
}

/// Asks the host for the size of every entity type a line may show.
fn host_entity_sizes() -> Vec<(String, EntitySize)> {
    let mut out = Vec::new();
    for name in allowed_entity_names() {
        let id = name.to_ascii_lowercase();
        let Ok(key) = Key::of(&format!("minecraft:{id}")) else {
            continue;
        };
        if let Ok(info) = soulshale_plugin::raw::data::entity_type(key.raw()) {
            out.push((
                id,
                EntitySize {
                    width: info.width,
                    height: info.height,
                },
            ));
        }
    }
    out
}

/// Reads `heads.yml` again (after `/dh reload`); returns the number of heads.
pub fn reload_heads() -> usize {
    let table = load_heads();
    let n = table.len();
    if let Some(r) = RESOLVER.get() {
        r.set_heads(table);
    }
    n
}

/// Installs the item resolver.
///
/// # Errors
/// Never in practice; the signature is the adapter's.
pub fn register(_load: &mut Registrar<'_>, rt: &Arc<Runtime>) -> Result<()> {
    names::install_host_sizes(host_entity_sizes());
    let hook: PlaceholderHook = Arc::new(|text, viewer| {
        let id = viewer.and_then(|n| Player::find(n).ok()).map(|p| p.uuid());
        soulshale_plugin::services::resolve_placeholders(id, text)
            .unwrap_or_else(|_| text.to_owned())
    });
    let warn: WarnSink = Arc::new(|m| soulshale_plugin::warn!("{m}"));
    let resolver = Arc::new(
        ContentResolver::new()
            .with_heads(load_heads())
            .with_placeholders(hook)
            .with_warn(warn),
    );
    let _ = RESOLVER.set(resolver.clone());
    rt.items.set(resolver);
    Ok(())
}

/// The `#ICON:` content for `<HAND>`: the item in the main hand of `player` (an empty hand gives
/// `#ICON: STONE`). Call it from a command handler, on the player's owner.
#[must_use]
pub fn held_item_content(ctx: &Ctx<'_>, player: Uuid) -> String {
    let Ok(stack) = ctx.player(player).entity().slot("mainhand") else {
        return hand_content("");
    };
    if stack.is_empty() {
        return hand_content("");
    }
    let Ok(kind) = stack.kind().and_then(|k| k.name()) else {
        return hand_content("");
    };
    let mut components = String::new();
    let wanted = VISUAL_COMPONENTS.iter().chain(std::iter::once(&"profile"));
    for name in wanted {
        let Ok(value) = stack.component(name) else {
            continue;
        };
        if value.trim().is_empty() {
            continue;
        }
        if !components.is_empty() {
            components.push(',');
        }
        components.push_str(&quote(&format!("minecraft:{name}")));
        components.push(':');
        components.push_str(&value);
    }
    hand_content(&format!(
        "{{id:{},components:{{{components}}}}}",
        quote(&kind)
    ))
}
