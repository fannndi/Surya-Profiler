//! Optional global display scale (`wm size` + `wm density`).
//!
//! Exact 20:9 presets only; density is part of the preset and controls the
//! dp layout (not performance). Default OFF, system-wide, restored on Service
//! OFF/exit. Per-app render scale still applies on top (product of buffers).

use super::SyncCtx;

mod presets;
mod state;
mod wm;

pub(crate) use state::{release, sync_with, DisplayState};

/// Sync with a write-ahead persistence callback.
pub(crate) fn sync_ctx_with<F>(st: &mut DisplayState, ctx: &SyncCtx, persist: F) -> bool
where
    F: FnMut(&DisplayState) -> Result<(), String>,
{
    sync_with(st, &ctx.display_scale, persist)
}
