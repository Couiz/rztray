//! The Audio page ([`rzproto::catalog::Cap::Audio`]): volume, the EQ
//! preset, noise cancelling, sidetone and its level, mic mute, do not
//! disturb, voice prompts and auto off in one card, and the custom EQ's
//! bands in a second. Which rows a device has is rzproto's family
//! dispatch's call (see [`crate::model::audio`]); each shows once read.

use rzproto::cap::audio::{AncMode, AutoOff, Level, Switch};

#[cfg(windows)]
use super::Ctx;
use crate::gfx::rect;
use crate::i18n::{self, t, AudioQuantity};
use crate::model::audio::{AudioEdit, AudioView};
use crate::model::{Change, DeviceView, Scale};
use crate::settings::widgets::{Ui, CONTROL_END, SWITCH_END};
#[cfg(windows)]
use crate::settings::{commit, menu, with};
use crate::settings::{right, Hit, State, Value, L};

/// A control of the audio cards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioHit {
    Switch(Switch),
    /// A preset, by index in the entry's presets.
    Preset(usize),
    /// The preset drop-down, for entries with many presets.
    PresetMenu,
    AutoOffOn,
    /// A noise cancelling mode, by index in `AncMode::NAMES`.
    AncMode(usize),
}

/// A number on an audio slider.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioValue {
    Level(Level),
    /// Auto off, in minutes.
    AutoOff,
    /// A custom EQ band, 0 the lowest, in dB.
    Band(u8),
    /// The noise cancelling level.
    Anc,
}

/// Presets up to this many are a row of choices; more are a drop-down.
const SEGMENTS_MAX: usize = 4;

/// One custom EQ band's row.
const BAND_ROW: i32 = 44;

/// The rows of the first card, each `true` when read: volume, EQ
/// preset, noise cancelling, sidetone, mic mute, do not disturb, voice
/// prompts, auto off.
fn rows(a: &AudioView) -> [bool; 8] {
    [
        a.volume.is_some() && a.volume_range.is_some(),
        a.preset.is_some(),
        a.anc.is_some() && a.anc_range.is_some(),
        a.sidetone.is_some() || (a.sidetone_level.is_some() && a.sidetone_range.is_some()),
        a.mic_mute.is_some(),
        a.dnd.is_some(),
        a.voice_prompts.is_some(),
        a.auto_off.is_some() && a.auto_off_range.is_some(),
    ]
}

/// The rows' heights: the switches alone are 72, noise cancelling (its
/// modes over its level) 112, the rest 96.
const ROW_HEIGHTS: [i32; 8] = [96, 96, ANC_ROW, 96, 72, 72, 72, 96];

const ANC_ROW: i32 = 112;

fn settings_height(a: &AudioView) -> i32 {
    rows(a)
        .iter()
        .zip(ROW_HEIGHTS)
        .filter(|(r, _)| **r)
        .map(|(_, h)| h)
        .sum()
}

/// Whether the custom EQ card shows.
fn bands_shown(a: &AudioView) -> bool {
    a.bands.is_some() && a.band_range.is_some()
}

fn bands_height(a: &AudioView) -> i32 {
    match a.bands {
        Some(b) if bands_shown(a) => 72 + BAND_ROW * b.len() as i32 + 8,
        _ => 0,
    }
}

/// The name of the preset with `id`.
fn preset_name(a: &AudioView, id: u8) -> String {
    match a.presets.iter().find(|p| p.id == id) {
        Some(p) => i18n::eq_preset_name(p.name),
        None => i18n::eq_preset_id(id),
    }
}

/// A row with a title, a description and a switch on the right; returns
/// its height.
fn toggle_row(
    ui: &mut Ui,
    y: i32,
    title: &str,
    desc: &str,
    on: bool,
    hit: Hit,
    first: bool,
) -> i32 {
    ui.switch_item(y, title, desc, first, on, hit, true);
    ui.row(SWITCH_END)
}

/// The audio cards from `top`; returns the bottom of the last (`top`
/// when nothing was read).
pub fn draw(ui: &mut Ui, s: &State, v: &DeviceView, top: i32) -> i32 {
    let a = &v.audio;
    let text = t();
    let mut bottom = top;
    let h = settings_height(a);
    if h > 0 {
        ui.card(rect(L, top, right(), top + h));
        let shown = rows(a);
        let (mut y, mut first) = (top, true);

        if shown[0] {
            let x = ui.responsive_item(y, text.volume, text.volume_desc, first);
            let cy = ui.control_top(y);
            let id = Value::Audio(AudioValue::Level(Level::Volume));
            ui.slider_row(s, x, right() - 20, cy + 16, id, true);
            y += ui.row(CONTROL_END);
            first = false;
        }

        if let (true, Some(id)) = (shown[1], a.preset) {
            let x = ui.responsive_item(y, text.eq_preset, text.eq_preset_desc, first);
            let cy = ui.control_top(y);
            let r = rect(x, cy + 16, right() - 20, cy + 48);
            let n = a.presets.len();
            let mut end = CONTROL_END;
            if (1..=SEGMENTS_MAX).contains(&n) {
                let names: Vec<String> = a
                    .presets
                    .iter()
                    .map(|p| i18n::eq_preset_name(p.name))
                    .collect();
                let labels: Vec<&str> = names.iter().map(String::as_str).collect();
                end += ui.segmented(r, &labels, a.preset_index(), |i| {
                    Hit::Audio(AudioHit::Preset(i))
                });
            } else {
                // Many presets: a menu. None in the entry: only the id,
                // with nothing to pick from.
                let hit = Hit::Audio(AudioHit::PresetMenu);
                ui.dropdown(r, &preset_name(a, id), hit, n > 0);
            }
            y += ui.row(end);
            first = false;
        }

        if let (true, Some(anc)) = (shown[2], a.anc) {
            let x = ui.responsive_item(y, text.noise_cancelling, text.noise_cancelling_desc, first);
            let cy = ui.control_top(y);
            let r = rect(x, cy + 16, right() - 20, cy + 48);
            let selected = AncMode::NAMES.iter().position(|&(_, m)| m == anc.mode);
            let more = ui.segmented(r, &text.anc_modes, selected, |i| {
                Hit::Audio(AudioHit::AncMode(i))
            });
            let id = Value::Audio(AudioValue::Anc);
            let on = anc.mode == AncMode::On;
            ui.slider_row(s, x, right() - 20, cy + 60 + more, id, on);
            y += ui.row(92 + more);
            first = false;
        }

        if shown[3] {
            let id = Value::Audio(AudioValue::Level(Level::Sidetone));
            let level = a.sidetone_level.is_some() && a.sidetone_range.is_some();
            let hit = Hit::Audio(AudioHit::Switch(Switch::Sidetone));
            match a.sidetone {
                // The switch alone: at the card's edge, as the others.
                Some(on) if !level => {
                    y += toggle_row(ui, y, text.sidetone, text.sidetone_desc, on, hit, first);
                }
                Some(on) => {
                    let x = ui.responsive_item(y, text.sidetone, text.sidetone_desc, first);
                    let cy = ui.control_top(y);
                    ui.toggle(x, cy + 22, on, hit, true);
                    ui.slider_row(s, x + 52, right() - 20, cy + 16, id, on);
                    y += ui.row(CONTROL_END);
                }
                None => {
                    let x = ui.responsive_item(y, text.sidetone, text.sidetone_desc, first);
                    let cy = ui.control_top(y);
                    ui.slider_row(s, x, right() - 20, cy + 16, id, true);
                    y += ui.row(CONTROL_END);
                }
            }
            first = false;
        }

        let switches = [
            (
                a.mic_mute,
                text.mic_mute,
                text.mic_mute_desc,
                Switch::MicMute,
            ),
            (
                a.dnd,
                text.do_not_disturb,
                text.do_not_disturb_desc,
                Switch::Dnd,
            ),
            (
                a.voice_prompts,
                text.voice_prompts,
                text.voice_prompts_desc,
                Switch::VoicePrompts,
            ),
        ];
        for (on, title, desc, w) in switches {
            let Some(on) = on else { continue };
            let hit = Hit::Audio(AudioHit::Switch(w));
            y += toggle_row(ui, y, title, desc, on, hit, first);
            first = false;
        }

        if let (true, Some(off)) = (shown[7], a.auto_off) {
            let x = ui.responsive_item(y, text.auto_off, text.auto_off_desc, first);
            let cy = ui.control_top(y);
            ui.toggle(x, cy + 22, off.on, Hit::Audio(AudioHit::AutoOffOn), true);
            let id = Value::Audio(AudioValue::AutoOff);
            ui.slider_row(s, x + 52, right() - 20, cy + 16, id, off.on);
            y += ui.row(CONTROL_END);
        }
        bottom = ui.card_end(y);
    }

    if let (true, Some(bands)) = (bands_shown(a), a.bands) {
        let top = if h > 0 { bottom + 12 } else { top };
        let h = bands_height(a);
        ui.card(rect(L, top, right(), top + h));
        ui.item_beside(top, text.custom_eq, text.custom_eq_desc, true, right() - 20);
        let head = ui.row(0).max(72);
        for i in 0..bands.len() {
            let y = top + head + BAND_ROW * i as i32;
            ui.text(
                &i18n::eq_band(i + 1),
                rect(L + 20, y, L + 120, y + 32),
                13,
                400,
                ui.c.text,
            );
            let id = Value::Audio(AudioValue::Band(i as u8));
            ui.slider_row(s, L + 120, right() - 20, y, id, true);
        }
        bottom = ui.card_end(top + head + BAND_ROW * bands.len() as i32 + 8);
    }
    bottom
}

/// Clicks on the switches and the presets.
#[cfg(windows)]
pub fn click(hit: Hit, c: &Ctx) {
    let Hit::Audio(hit) = hit else { return };
    let a = &c.view.audio;
    let edit = match hit {
        AudioHit::Switch(w) => a.toggle(w),
        AudioHit::AutoOffOn => a.toggle_auto_off(),
        AudioHit::AncMode(i) => AncMode::NAMES.get(i).and_then(|&(_, m)| a.set_anc_mode(m)),
        AudioHit::Preset(i) => a.presets.get(i).map(|p| AudioEdit::EqPreset(p.id)),
        AudioHit::PresetMenu => {
            let names: Vec<String> = a
                .presets
                .iter()
                .map(|p| i18n::eq_preset_name(p.name))
                .collect();
            let labels: Vec<&str> = names.iter().map(String::as_str).collect();
            let picked = menu(Hit::Audio(hit), &labels, a.preset_index());
            // The view may have changed while the menu was open.
            let still = with(|s| s.pane()?.view.as_ref()?.audio.preset).flatten();
            match (picked, still) {
                (Some(i), Some(_)) => a.presets.get(i).map(|p| AudioEdit::EqPreset(p.id)),
                _ => None,
            }
        }
    };
    if let Some(e) = edit {
        commit(e.into());
    }
}

// ---- the sliders (see `Value::Audio`) ------------------------------------------------

/// The slider's range; empty before the setting was read.
pub fn scale(a: AudioValue, v: Option<&DeviceView>) -> Scale {
    let v = v.map(|v| &v.audio);
    let r = match a {
        AudioValue::Level(l) => v
            .and_then(|v| v.level_range(l))
            .map(|r| (r.min as i32, r.max as i32)),
        AudioValue::AutoOff => v
            .and_then(|v| v.auto_off_range)
            .map(|r| (r.min as i32, r.max as i32)),
        AudioValue::Band(_) => v
            .and_then(|v| v.band_range)
            .map(|r| (r.min as i32, r.max as i32)),
        AudioValue::Anc => v
            .and_then(|v| v.anc_range)
            .map(|r| (r.min as i32, r.max as i32)),
    };
    r.map_or(Scale::linear(0, 0), |(lo, hi)| Scale::linear(lo, hi))
}

/// The value the slider shows.
pub fn value(a: AudioValue, v: Option<&DeviceView>, scale: Scale) -> i32 {
    let v = v.map(|v| &v.audio);
    let n = match a {
        AudioValue::Level(l) => v.and_then(|v| v.level(l)).map(i32::from),
        AudioValue::AutoOff => v.and_then(|v| v.auto_off_minutes()).map(i32::from),
        AudioValue::Band(i) => v
            .and_then(|v| v.bands)
            .and_then(|b| b.get(i as usize).copied())
            .map(i32::from),
        AudioValue::Anc => v.and_then(|v| v.anc_level()).map(i32::from),
    };
    n.map_or(scale.min, |n| n.clamp(scale.min, scale.max))
}

/// The number's text in its field.
pub fn text(a: AudioValue, n: i32) -> String {
    match a {
        AudioValue::Level(_) | AudioValue::Anc => n.to_string(),
        AudioValue::AutoOff => format!("{n} min"),
        AudioValue::Band(_) => i18n::decibels(n),
    }
}

/// What the range message calls it.
pub fn quantity(a: AudioValue) -> AudioQuantity {
    match a {
        AudioValue::Level(Level::Volume) => AudioQuantity::Volume,
        AudioValue::Level(Level::Sidetone) => AudioQuantity::Sidetone,
        AudioValue::AutoOff => AudioQuantity::Minutes,
        AudioValue::Band(_) => AudioQuantity::Decibels,
        AudioValue::Anc => AudioQuantity::Cancelling,
    }
}

/// Whether its field takes a minus sign.
pub fn signed(a: AudioValue) -> bool {
    matches!(a, AudioValue::Band(_))
}

/// The change that sets it to `n`, in range; `None` before it was read.
pub fn change(a: AudioValue, n: i32, v: &DeviceView) -> Option<Change> {
    let au = &v.audio;
    let e = match a {
        AudioValue::Level(l) => {
            au.level(l)?;
            AudioEdit::Level(l, u8::try_from(n).ok()?)
        }
        AudioValue::AutoOff => {
            au.auto_off?;
            AudioEdit::AutoOff(AutoOff {
                on: true,
                minutes: u16::try_from(n).ok()?,
            })
        }
        AudioValue::Band(i) => au.set_band(i as usize, i8::try_from(n).ok()?)?,
        // Moving the level turns cancelling on, as auto off's time does.
        AudioValue::Anc => au.set_anc_level(u8::try_from(n).ok()?)?,
    };
    Some(e.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rzproto::catalog::by_pid;

    /// BlackShark V3 X, read: sidetone, presets, auto off.
    fn headset() -> DeviceView {
        let mut v = DeviceView::new(by_pid(0x057c).unwrap());
        let a = &mut v.audio;
        a.sidetone = Some(true);
        a.sidetone_level = Some(30);
        a.preset = Some(a.presets[1].id);
        a.dnd = Some(false);
        a.auto_off = Some(AutoOff {
            on: false,
            minutes: 0,
        });
        v
    }

    #[test]
    fn rows_show_once_read() {
        let v = headset();
        assert_eq!(
            rows(&v.audio),
            [false, true, false, true, false, true, false, true]
        );
        assert_eq!(settings_height(&v.audio), 96 + 96 + 72 + 96);
        assert_eq!(bands_height(&v.audio), 0, "the entry has no bands");
        let fresh = DeviceView::new(v.info);
        assert_eq!(settings_height(&fresh.audio), 0);
        // Kraken Kitty V3: ten bands.
        let mut k = DeviceView::new(by_pid(0x05b6).unwrap());
        assert_eq!(bands_height(&k.audio), 0, "not read");
        k.audio.bands = Some([0; rzproto::cap::audio::BANDS]);
        assert_eq!(bands_height(&k.audio), 72 + 10 * BAND_ROW + 8);
    }

    #[test]
    fn sliders_follow_the_ranges() {
        let v = headset();
        let side = AudioValue::Level(Level::Sidetone);
        let sc = scale(side, Some(&v));
        let r = v.audio.sidetone_range.unwrap();
        assert_eq!((sc.min, sc.max), (r.min as i32, r.max as i32));
        assert_eq!(value(side, Some(&v), sc), 30);
        // Auto off is off with 0 stored: the slider sits at the start.
        let off = scale(AudioValue::AutoOff, Some(&v));
        assert_eq!(
            value(AudioValue::AutoOff, Some(&v), off),
            v.audio.auto_off_range.unwrap().min as i32
        );
        // Moving it turns auto off on.
        assert_eq!(
            change(AudioValue::AutoOff, 20, &v),
            Some(
                AudioEdit::AutoOff(AutoOff {
                    on: true,
                    minutes: 20
                })
                .into()
            )
        );
        assert_eq!(
            change(side, 55, &v),
            Some(AudioEdit::Level(Level::Sidetone, 55).into())
        );
        // Unread: no slider range, no change.
        let vol = AudioValue::Level(Level::Volume);
        assert_eq!(scale(vol, Some(&v)), Scale::linear(0, 0));
        assert_eq!(change(vol, 10, &v), None);
        assert_eq!(change(AudioValue::Band(0), 1, &v), None);
        assert_eq!(text(AudioValue::Band(0), -3), "-3 dB");
        assert_eq!(text(AudioValue::AutoOff, 15), "15 min");
        assert!(signed(AudioValue::Band(2)) && !signed(vol));
        assert_eq!(quantity(vol), AudioQuantity::Volume);
    }

    #[test]
    fn mic_mute_and_anc_rows_show_once_read() {
        use rzproto::cap::audio::Anc;
        // Barracuda V2 Pro (the 64-byte class/id reports): noise cancelling.
        let mut v = DeviceView::new(by_pid(0x0593).unwrap());
        assert_eq!(settings_height(&v.audio), 0, "nothing read");
        v.audio.anc = Some(Anc {
            mode: AncMode::Ambient,
            level: 4,
        });
        assert!(rows(&v.audio)[2]);
        assert_eq!(settings_height(&v.audio), ANC_ROW);
        let id = AudioValue::Anc;
        let sc = scale(id, Some(&v));
        assert_eq!((sc.min, sc.max), (1, 10));
        assert_eq!(value(id, Some(&v), sc), 4);
        assert_eq!(text(id, 4), "4");
        assert_eq!(quantity(id), AudioQuantity::Cancelling);
        // Moving the level turns cancelling on.
        assert_eq!(
            change(id, 7, &v),
            Some(
                AudioEdit::Anc(Anc {
                    mode: AncMode::On,
                    level: 7
                })
                .into()
            )
        );
        // Kraken V4 X Sensa: mic mute, a switch row.
        let mut k = DeviceView::new(by_pid(0x059f).unwrap());
        assert_eq!(settings_height(&k.audio), 0);
        assert_eq!(change(id, 3, &k), None, "no noise cancelling");
        k.audio.mic_mute = Some(true);
        assert_eq!(
            rows(&k.audio),
            [false, false, false, false, true, false, false, false]
        );
        assert_eq!(settings_height(&k.audio), 72);
        // The mode names follow rzproto's order.
        assert_eq!(AncMode::NAMES.map(|(_, m)| m)[1], AncMode::On);
    }

    #[test]
    fn bands_take_negative_values() {
        let mut v = DeviceView::new(by_pid(0x05b6).unwrap());
        v.audio.bands = Some([0; rzproto::cap::audio::BANDS]);
        let b = AudioValue::Band(3);
        let sc = scale(b, Some(&v));
        assert_eq!((sc.min, sc.max), (-6, 6));
        assert_eq!(value(b, Some(&v), sc), 0);
        let mut want = [0; rzproto::cap::audio::BANDS];
        want[3] = -5;
        assert_eq!(change(b, -5, &v), Some(AudioEdit::EqBands(want).into()));
        assert_eq!(change(AudioValue::Band(10), 1, &v), None);
    }
}
