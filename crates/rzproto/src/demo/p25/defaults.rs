//! Plausible answers to the 90-byte report reads of a device nothing was
//! written to yet: what a device fresh out of the box might say, so the
//! window shows realistic values instead of zeros.
//!
//! Each answer starts as the request's own arguments (the key: a profile,
//! an LED, a key id...) and puts the value where the read's decoder in
//! `cap/` takes it from.

use crate::cap::keys::KEYPAD_KEYS;
use crate::cap::{from_percent, from_percent_floor, polling};
use crate::catalog::{ByteOrder, Cap, Category, DeviceInfo, FanKind, PollingCmd};
use crate::proto::p25::Report;
use crate::{Action, Button, DpiAction, Effect, Key, MouseButton, PadInput};

/// The arguments `req` is answered with, from the first; `None` echoes
/// the request.
pub(super) fn answer(info: &DeviceInfo, req: &Report) -> Option<Vec<u8>> {
    let a = req.args;
    let mut out = a.to_vec();
    let cap = |f: fn(&Cap) -> bool| info.caps.iter().find(|c| f(c));
    let put = |out: &mut Vec<u8>, at: usize, bytes: &[u8]| {
        out[at..at + bytes.len()].copy_from_slice(bytes);
    };
    let o = &mut out;
    match (req.class, req.id) {
        // ---- identity ------------------------------------------------------------
        // Firmware 1.04.02 (short form 1.04).
        (0x00, 0x87) => put(o, 0, &[1, 4, 2, 0]),
        (0x00, 0x81) => put(o, 0, &[1, 4]),
        (0x00, 0x93) => put(o, 0, &[1, 2, 0, 0]),
        (0x00, 0x82) => put(o, 0, b"DEMO2611H0042"),
        // US layout, black edition.
        (0x00, 0x86) => put(o, 0, &[1, 0, 0]),

        // ---- power -----------------------------------------------------------------
        // Not charging; a charge per kind of device, so that several
        // devices show different ones (a mouse 80 %).
        (0x07, 0x80) => {
            let percent = match info.category {
                Category::Mouse => 80,
                Category::Keyboard | Category::Keypad => 45,
                _ => 62,
            };
            put(o, 0, &[0, from_percent(percent)]);
        }
        (0x07, 0x84) => put(o, 0, &[0, 0]),
        // Sleep after 5 minutes, auto sleep on.
        (0x07, 0x83) => {
            let order = match cap(|c| matches!(c, Cap::Sleep { .. })) {
                Some(&Cap::Sleep { order, .. }) => order,
                _ => ByteOrder::Big,
            };
            let secs: u16 = 300;
            let b = match order {
                ByteOrder::Big => secs.to_be_bytes(),
                ByteOrder::Little => secs.to_le_bytes(),
            };
            put(o, 0, &b);
        }
        (0x07, 0x88) => put(o, 1, &[1]),
        // Low battery warning at 15 %.
        (0x07, 0x81) => put(o, 0, &[from_percent(15)]),
        // Dim after 3 minutes.
        (0x07, 0x8b) => put(o, 1, &[1, 0, 180]),
        // Smart dimming on.
        (0x07, 0x93) => put(o, 1, &[1, 1]),
        // Adapter: 280 W, as recommended.
        (0x07, 0x8c) => put(o, 0, &[17, 17]),
        // Charge limit on, at 80 %.
        (0x07, 0x92) => put(o, 0, &[0x80 | 80]),
        // Link quality: green.
        (0x07, 0x96) => put(o, 0, &[4]),

        // ---- performance -----------------------------------------------------------
        // Up to five stages, the second active.
        (0x04, 0x86) => {
            let (min, max, n) = match cap(|c| matches!(c, Cap::Dpi { .. })) {
                Some(&Cap::Dpi {
                    min, max, stages, ..
                }) => (min, max, stages.clamp(1, 5)),
                _ => (100, 26000, 5),
            };
            let dpis: Vec<u16> = [400u16, 800, 1600, 3200, 6400]
                .iter()
                .take(n as usize)
                .map(|&d| d.clamp(min, max))
                .collect();
            put(o, 1, &[2.min(n), dpis.len() as u8]);
            for (i, d) in dpis.iter().enumerate() {
                let at = 3 + 7 * i;
                put(o, at, &[i as u8 + 1]);
                put(o, at + 1, &d.to_be_bytes());
                put(o, at + 3, &d.to_be_bytes());
            }
        }
        (0x04, 0x85) => {
            put(o, 1, &800u16.to_be_bytes());
            put(o, 3, &800u16.to_be_bytes());
        }
        // Polling: 1000 Hz, else the fastest the entry has.
        (0x00, 0x85) | (0x00, 0x8e) | (0x00, 0xc0) => {
            let (enc, rates) = match cap(|c| matches!(c, Cap::Polling { .. })) {
                Some(&Cap::Polling { cmd, rates }) => (cmd, rates),
                _ => (PollingCmd::Legacy05, &[1000u16][..]),
            };
            let hz = if rates.contains(&1000) {
                1000
            } else {
                rates.iter().copied().max().unwrap_or(1000)
            };
            let code = polling::code_of(enc, hz).unwrap_or(1);
            put(o, if req.id == 0x85 { 0 } else { 1 }, &[code]);
        }
        // Profiles: up to five slots filled, the first in use.
        (0x05, 0x84) => put(o, 0, &[1]),
        (0x05, 0x8a) | (0x05, 0x81) => {
            let slots = match cap(|c| matches!(c, Cap::Profiles { .. })) {
                Some(&Cap::Profiles { slots }) => slots,
                _ => 1,
            };
            if req.id == 0x8a {
                put(o, 0, &[slots]);
            } else {
                let n = slots.min(5);
                put(o, 0, &[n]);
                for i in 0..n {
                    put(o, 1 + i as usize, &[i + 1]);
                }
            }
        }

        // ---- sensor ----------------------------------------------------------------
        // Tracking on, symmetric lift-off at distance 2.
        (0x0b, 0x83) => put(o, 2, &[1]),
        (0x0b, 0x8b) => put(o, 2, &[1, 1]),

        // ---- buttons and keys ------------------------------------------------------
        (0x02, 0x8c) => put(o, 3, &encoded(&button_default(info, Button(a[1])))),
        (0x02, 0x8d) => put(o, 3, &encoded(&key_default(a[1]))),
        // `[profile, (id, layer, fn, len, data x5) x n]`.
        (0x02, 0x9e) => {
            for rec in o[1..].chunks_mut(9) {
                if rec.len() < 9 || rec[0] == 0 {
                    break;
                }
                let e = encoded(&key_default(rec[0]));
                let n = e.len().min(7);
                rec[2..2 + n].copy_from_slice(&e[..n]);
            }
        }
        // An analog-v1 key: actuation 2.0 mm, reset 1.8 mm, its own key.
        (0x02, 0x92) => {
            put(o, 3, &[61, 36]);
            put(o, 5, &encoded(&key_default(a[1])));
        }

        // ---- analog keys -----------------------------------------------------------
        // Actuation 1.5 mm, release 1.4 mm (16380 a millimetre).
        (0x02, 0x99) => {
            for rec in o[2..].chunks_mut(5) {
                if rec.len() < 5 || rec[0] == 0 {
                    break;
                }
                rec[1..3].copy_from_slice(&22932u16.to_be_bytes());
                rec[3..5].copy_from_slice(&24570u16.to_be_bytes());
            }
        }
        // Rapid trigger on, 0.3 mm both ways.
        (0x02, 0x9a) => {
            for rec in o[2..].chunks_mut(6) {
                if rec.len() < 6 || rec[0] == 0 {
                    break;
                }
                rec[1] = 1;
                rec[2..4].copy_from_slice(&4914u16.to_be_bytes());
                rec[4..6].copy_from_slice(&4914u16.to_be_bytes());
            }
        }
        // Continuous rapid trigger on; bottom dead zone "medium".
        (0x02, 0xa0) => put(o, 1, &[1]),
        (0x02, 0xa8) => put(o, 1, &[5]),

        // ---- scroll wheel ----------------------------------------------------------
        // Every wheel mode enabled; acceleration on at level 3; smart reel
        // on at level 2.
        (0x15, 0x8b) => put(o, 1, &[0x07]),
        (0x02, 0x96) => put(o, 1, &[1]),
        (0x02, 0xa2) => put(o, 1, &[3]),
        (0x02, 0x97) => put(o, 1, &[1]),
        (0x02, 0xa3) => put(o, 1, &[2]),

        // ---- lighting --------------------------------------------------------------
        // 70 % brightness, spectrum cycling.
        (0x0f, 0x84) => put(o, 2, &[from_percent_floor(70)]),
        (0x0f, 0x82) => {
            let e = Effect::Spectrum.encode().unwrap_or_default();
            put(o, 2, &e);
        }
        (0x03, 0x83) => put(o, 2, &[0xb3]),
        (0x03, 0x80) => put(o, 2, &[1]),
        (0x03, 0x81) => put(o, 2, &[0x44, 0xd6, 0x2c]),
        (0x03, 0x89) => {
            let ids: Vec<u8> = match cap(|c| matches!(c, Cap::Lighting { .. })) {
                Some(Cap::Lighting { regions, .. }) => regions.iter().map(|r| r.id).collect(),
                _ => Vec::new(),
            };
            put(o, 0, &[ids.len() as u8]);
            put(o, 1, &ids);
        }

        // ---- laptop and fans -------------------------------------------------------
        // The fan ids; balanced (else the entry's first mode); 3500 rpm
        // set, 3300 measured.
        (0x0d, 0x80) => {
            let fans = match cap(|c| matches!(c, Cap::Thermal { .. })) {
                Some(&Cap::Thermal { fans, .. }) => fans.max(1),
                _ => 2,
            };
            put(o, 0, &[fans]);
            for i in 0..fans {
                put(o, 1 + i as usize, &[i + 1]);
            }
        }
        (0x0d, 0x82) => match cap(|c| matches!(c, Cap::Thermal { .. } | Cap::Fans { .. })) {
            Some(Cap::Thermal { modes, .. }) => {
                let m = modes
                    .iter()
                    .find(|m| m.name.eq_ignore_ascii_case("balanced"))
                    .or(modes.first())
                    .map_or(0, |m| m.id);
                put(o, 2, &[m, 0]);
            }
            Some(Cap::Fans {
                kind: FanKind::Pwm,
                presets,
                ..
            }) => put(o, 2, &[presets.first().map_or(0, |p| p.id)]),
            _ => {}
        },
        (0x0d, 0x81) => match cap(|c| matches!(c, Cap::Fans { .. })) {
            Some(Cap::Fans {
                kind: FanKind::Pwm, ..
            }) => put(o, 4, &1100u16.to_be_bytes()),
            Some(Cap::Fans {
                kind: FanKind::CoreX,
                ..
            }) => put(o, 2, &1800u16.to_be_bytes()),
            _ => put(o, 2, &[35]),
        },
        (0x0d, 0x88) => put(o, 2, &[33]),
        (0x0d, 0x89) => put(o, 0, &[2, 1]),
        (0x0d, 0x8d) => put(o, 2, &[60]),
        (0x0d, 0x83) => put(o, 6, &[8, 0, 0, 0, 25]),
        (0x0d, 0x90) => put(o, 1, &[1, 40]),

        // ---- controller ------------------------------------------------------------
        (0x0c, 0x82) => put(o, 2, &[50]),
        (0x0c, 0x85) => put(o, 2, &[0, 8]),
        (0x0c, 0x93) => put(o, 2, &[0, 100]),
        (0x0c, 0x96) => put(o, 2, &[40, 1]),
        // Vibration at 60 %.
        (0x0c, 0x86) => put(o, 2, &[60]),

        // ---- audio -----------------------------------------------------------------
        (0x08, 0x86) => put(o, 1, &[65]),
        (0x18, 0x83) => put(o, 2, &[50]),
        (0x18, 0x84) => put(o, 2, &[1]),

        // ---- accessories -----------------------------------------------------------
        // ARGB: 24 LEDs on each port, 24 detected; external power.
        (0x0f, 0x88) => {
            for i in 0..a[0] as usize {
                put(o, 1 + 2 * i, &[26 + i as u8, 24]);
            }
        }
        (0x00, 0xb5) => {
            for i in 0..a[1] as usize {
                put(o, 2 + 2 * i, &24u16.to_be_bytes());
            }
        }
        (0x00, 0xb7) => put(o, 0, &[1]),
        // Haptics on, at the middle level.
        (0x16, 0xa5) => {
            let level = match cap(|c| matches!(c, Cap::Haptics { .. })) {
                Some(Cap::Haptics { levels }) => (levels.min + levels.max) / 2,
                _ => 1,
            };
            put(o, 0, &[1, level]);
        }
        // Dock: charging; LED sync and the charging effect on.
        (0x00, 0xbb) => put(o, 0, &[1]),
        (0x03, 0x8f) => put(o, 2, &[1]),
        (0x03, 0x90) => put(o, 0, &[1]),
        // OLED: 70 % brightness, dimmed after 5 minutes; animation 1 on
        // the home screen, three animations and two images enabled; every
        // dial mode on.
        (0x17, 0x83) => put(o, 0, &[70]),
        (0x17, 0x86) => put(o, 0, &[5]),
        (0x17, 0x82) => put(o, 1, &[1]),
        (0x17, 0x94) => put(o, 0, &[1, 1, 1]),
        (0x17, 0x95) => put(o, 0, &[1, 1]),
        (0x17, 0x81) => put(o, 1, &[1; 10]),

        _ => return None,
    }
    Some(out)
}

fn encoded(action: &Action) -> Vec<u8> {
    let (fn_id, data) = action.encode();
    let mut v = vec![fn_id, data.len() as u8];
    v.extend_from_slice(&data);
    v
}

/// What a button does out of the box: a controller's its own input, a
/// mouse's its own click, the others cycle the DPI stages.
fn button_default(info: &DeviceInfo, b: Button) -> Action {
    if info.category == Category::Controller {
        return Action::pad(PadInput(b.0));
    }
    match b {
        Button::LEFT => Action::Mouse(MouseButton::Left),
        Button::RIGHT => Action::Mouse(MouseButton::Right),
        Button::MIDDLE => Action::Mouse(MouseButton::Middle),
        Button::BACK => Action::Mouse(MouseButton::Back),
        Button::FORWARD => Action::Mouse(MouseButton::Forward),
        Button::WHEEL_UP => Action::Mouse(MouseButton::WheelUp),
        Button::WHEEL_DOWN => Action::Mouse(MouseButton::WheelDown),
        Button(0x34) => Action::Mouse(MouseButton::WheelLeft),
        Button(0x35) => Action::Mouse(MouseButton::WheelRight),
        _ => Action::Dpi(DpiAction::CycleUp),
    }
}

/// What a key does out of the box: its own key.
fn key_default(id: u8) -> Action {
    match Key::ALL
        .iter()
        .chain(KEYPAD_KEYS.iter())
        .find(|k| k.id == id)
    {
        Some(k) if k.usage != 0 => Action::Key {
            modifiers: 0,
            usage: k.usage,
        },
        _ => Action::Disabled,
    }
}
