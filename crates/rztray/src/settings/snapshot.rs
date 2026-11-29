//! Values changed outside the settings window.

use super::{dpi_model, Pane};
use crate::devices::Snapshot;
use rzproto::CapKind;

/// What the tray shows of a device (DPI stages, polling rate, brightness,
/// performance mode, game mode, a headset's sidetone), changed in the
/// flyout or on the device itself. Such a change clears undo and redo:
/// their entries hold values from before it, and Ctrl+Z would quietly
/// write over what was set elsewhere.
pub(super) fn snapshot_changed(p: &mut Pane, snap: &Snapshot) {
    // Read under other links: another unit's values, maybe.
    if p.pending > 0 || p.loading || snap.gen != p.dev.gen {
        return;
    }
    let region = p.dev.quick.brightness;
    let Some(v) = p.view.as_mut() else { return };
    let mut outside = false;
    if let (Some(t), Some(now)) = (snap.stages.as_ref(), v.dpi.stages.as_mut()) {
        if t != now {
            *now = t.clone();
            p.separate_xy |= dpi_model::xy_differ(t);
            // Not the stages a tile asked about.
            p.remove_asked = None;
            outside = true;
        }
    }
    if let (Some(hz), Some(now)) = (snap.polling, v.polling.hz.as_mut()) {
        if hz != *now {
            *now = hz;
            outside = true;
        }
    }
    let lit = region.and_then(|r| v.lighting.regions.iter_mut().find(|x| x.region.id == r));
    if let (Some(b), Some(now)) = (snap.brightness, lit.and_then(|r| r.brightness.as_mut())) {
        if b != *now {
            *now = b;
            outside = true;
        }
    }
    // A performance mode set in the flyout, which runs the fans
    // automatically.
    if let (Some(Some(m)), Some(perf)) = (snap.perf_mode, v.thermal.perf.as_mut()) {
        if perf.mode() != Some(m) {
            for f in &mut perf.fans {
                f.mode = m;
                f.manual = false;
            }
            outside = true;
        }
    }
    // A game mode the settings read missed is filled in, quietly.
    if let Some(g) = snap
        .game_mode
        .filter(|g| Some(*g) != v.game_mode && v.has(CapKind::GameMode))
    {
        outside |= v.game_mode.is_some();
        v.game_mode = Some(g);
    }
    // A headset's sidetone switched in the flyout.
    if let (Some(on), Some(now)) = (snap.sidetone, v.audio.sidetone.as_mut()) {
        if on != *now {
            *now = on;
            outside = true;
        }
    }
    // A speaker's volume set in the flyout.
    if let (Some(level), Some(now)) = (snap.volume, v.audio.volume.as_mut()) {
        if level != *now {
            *now = level;
            outside = true;
        }
    }
    if outside {
        p.history.clear();
        p.saved = false;
        p.outside = true;
    }
}
