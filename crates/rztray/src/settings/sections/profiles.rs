//! Onboard profiles ([`rzproto::catalog::Cap::Profiles`]): one tile per
//! slot, a radio dot on those that can be chosen, filled for the profile
//! in use; a click on a saved profile switches to it. Shown once the
//! profile in use was read.

use rzproto::catalog::{Cap, PollingCmd};
use rzproto::CapKind;

#[cfg(windows)]
use super::Ctx;
use crate::gfx::{colors, mix, rect, text_on};
use crate::i18n::{self, t};
#[cfg(windows)]
use crate::model::profiles::ProfileEdit;
use crate::model::profiles::Slot;
use crate::model::DeviceView;
#[cfg(windows)]
use crate::settings::commit;
use crate::settings::widgets::Ui;
use crate::settings::{right, Hit, State, L};

/// A slot's tile: lower than a DPI stage's, which it is not.
const TILE: i32 = 52;

/// The profiles card from `top`; returns its bottom (`top` when the
/// profile in use was not read).
pub fn draw(ui: &mut Ui, s: &State, v: &DeviceView, top: i32) -> i32 {
    let pv = &v.profiles;
    if pv.active.is_none() || pv.slots == 0 {
        return top;
    }
    let c = colors(s.theme);
    let text = t();
    let inner = right() - 20 - (L + 20);
    let desc_lines = ui.wrapped_lines(text.profiles_desc, 12, 400, inner);
    let tiles = top + 46 + 18 * desc_lines;
    let bottom = tiles + TILE + 20;
    ui.card(rect(L, top, right(), bottom));
    ui.text(
        text.profiles,
        rect(L + 20, top + 14, right() - 20, top + 34),
        14,
        600,
        c.text,
    );
    ui.muted(
        text.profiles_desc,
        rect(L + 20, top + 36, right() - 20, tiles - 8),
    );

    // One of them is in use, as one polling rate is: the same radio dot
    // on the slots that can be switched to. The others are dimmed.
    let n = pv.slots as i32;
    let gap = 8;
    let w = (inner - gap * (n - 1)) / n;
    let dim = mix(c.card, c.muted, 0.6);
    for (i, id) in pv.ids().enumerate() {
        let x = L + 20 + i as i32 * (w + gap);
        let r = rect(x, tiles, x + w, tiles + TILE);
        let slot = pv.slot(id);
        let hit = Hit::Profile(i);
        let can = pv.can_switch(id);
        let active = slot == Slot::InUse;
        let fill = if active || (can && ui.hovered(hit)) {
            c.hover
        } else if can {
            c.control
        } else {
            c.card
        };
        ui.p.round(r, fill, if active { c.accent } else { c.border });
        let mut left = r.left + 12;
        if active || can {
            let dot = rect(r.left + 10, r.top + 19, r.left + 24, r.top + 33);
            if active {
                ui.p.ellipse(dot, Some(c.accent), None);
                ui.p.ellipse(
                    rect(dot.left + 4, dot.top + 4, dot.right - 4, dot.bottom - 4),
                    Some(text_on(c.accent)),
                    None,
                );
            } else {
                ui.p.ellipse(dot, None, Some(c.muted));
            }
            left = dot.right + 8;
        }
        // The profile's name (its number without one), and under it
        // what the slot holds.
        let number = i18n::profile(id);
        let name = pv.name(id).unwrap_or(&number);
        let state = match slot {
            Slot::InUse => text.profile_in_use,
            Slot::Saved => "",
            Slot::Empty => text.profile_empty,
            Slot::Unknown => "",
        };
        let name_r = if state.is_empty() {
            rect(left, r.top, r.right - 6, r.bottom)
        } else {
            rect(left, r.top + 7, r.right - 6, r.top + 27)
        };
        let (name_color, state_color) = match (active, can) {
            (true, _) => (c.text, c.accent),
            (false, true) => (c.text, c.muted),
            (false, false) => (c.muted, dim),
        };
        ui.text(name, name_r, 13, if active { 600 } else { 400 }, name_color);
        ui.text(
            state,
            rect(left, r.top + 27, r.right - 6, r.top + 43),
            11,
            if active { 600 } else { 400 },
            state_color,
        );
        if can {
            ui.hit(r, hit);
        }
    }
    bottom
}

/// What the card says about the settings on this page that are kept per
/// profile: DPI, and the polling rate unless it is the one-for-all `00/05`.
/// rzproto reads them from profile 1 and writes profile 1 and the profile
/// in use; the card says where a change goes.
pub(super) fn note(v: &DeviceView) -> Option<&'static str> {
    if v.profiles.active.is_none() || v.profiles.slots == 0 {
        return None;
    }
    let text = t();
    let dpi = v.shown(CapKind::Dpi);
    let polling = v.shown(CapKind::Polling)
        && !matches!(
            v.cap(CapKind::Polling),
            Some(Cap::Polling {
                cmd: PollingCmd::Legacy05,
                ..
            })
        );
    match (dpi, polling) {
        (true, true) => Some(text.profiles_note),
        (true, false) => Some(text.profiles_note_dpi),
        (false, true) => Some(text.profiles_note_polling),
        (false, false) => None,
    }
}

pub(super) fn note_before(v: &DeviceView, section: crate::settings::pages::Section) -> bool {
    use crate::settings::pages::Section;
    match section {
        Section::Dpi => v.shown(CapKind::Dpi),
        Section::Polling => !v.shown(CapKind::Dpi) && v.shown(CapKind::Polling),
        _ => false,
    }
}

/// Clicks on the slots.
#[cfg(windows)]
pub fn click(hit: Hit, c: &Ctx) {
    if let Hit::Profile(i) = hit {
        let id = i as u8 + 1;
        if c.view.profiles.can_switch(id) {
            commit(ProfileEdit(id).into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::pages::{self, Page, Section};
    #[test]
    fn demo_profile_pages_get_one_note_before_the_first_saved_card() {
        let _lang = i18n::lock_lang();
        for lang in [i18n::Lang::En, i18n::Lang::Pl] {
            i18n::set(lang);
            for pid in crate::settings::tests::DEMO_PIDS {
                let info = rzproto::catalog::by_pid(pid).unwrap();
                let Some(mut v) = crate::settings::tests::view_of(info) else {
                    continue;
                };
                if v.profiles.active.is_none() || v.profiles.slots == 0 {
                    continue;
                }
                // The generic fake cannot answer every polling encoding; the
                // demo has a successful rate read for these devices.
                if v.has(CapKind::Polling) {
                    v.polling.hz = Some(1000);
                }
                let sections = pages::sections_on(info, Page::Performance);
                let positions = sections
                    .iter()
                    .enumerate()
                    .filter(|(_, section)| note_before(&v, **section))
                    .collect::<Vec<_>>();
                assert_eq!(positions.len(), 1, "{}", info.name);
                let dpi = v.dpi.stages.is_some();
                assert_eq!(
                    *positions[0].1,
                    if dpi { Section::Dpi } else { Section::Polling }
                );
                // Pin the demo's expected copy independently of note()'s
                // capability/command selection logic.
                let expected = match pid {
                    0x00e2 => t().profiles_note,
                    0x02cf | 0x02b3 | 0x02eb => t().profiles_note_polling,
                    _ => panic!("add an explicit profile-note expectation for {}", info.name),
                };
                assert_eq!(note(&v), Some(expected), "{}", info.name);
                if dpi {
                    let mut single = v.clone();
                    single.dpi.limits.as_mut().unwrap().single = true;
                    assert!(note_before(&single, Section::Dpi));
                    assert!(!note_before(&single, Section::Polling));
                    assert_eq!(note(&single), Some(expected));
                }
            }
        }
    }
}
