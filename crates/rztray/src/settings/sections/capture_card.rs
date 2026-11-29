//! The capture card ([`rzproto::catalog::Cap::Capture`], the Ripsaw HD),
//! a card on the Camera page: the volume and mute of each of its five
//! audio channels, then what its HDMI input received and its firmware
//! when the page was read (nothing polls them). Each row shows once read.

use rzproto::cap::capture::Channel;

#[cfg(windows)]
use super::Ctx;
use crate::gfx::{rect, text};
use crate::i18n::{self, t};
use crate::model::accessory::AccValue;
use crate::model::DeviceView;
#[cfg(windows)]
use crate::settings::commit;
use crate::settings::widgets::Ui;
use crate::settings::{right, Hit, State, Value, L};

/// A control of the capture card's card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureHit {
    /// A channel's mute, by index in [`Channel::ALL`].
    Mute(usize),
}

const ROW: i32 = 96;

fn height(v: &DeviceView) -> i32 {
    let c = &v.accessory.capture;
    let input = c.hdmi.is_some() || c.firmware.is_some();
    c.channels().len() as i32 * ROW + if input { ROW } else { 0 }
}

/// The card from `top`; returns its bottom (`top` when nothing was read).
pub fn draw(ui: &mut Ui, s: &State, v: &DeviceView, top: i32) -> i32 {
    let c = &v.accessory.capture;
    let h = height(v);
    if !c.any_read() || h == 0 {
        return top;
    }
    let text = t();
    ui.card(rect(L, top, right(), top + h));
    let (mut y, mut first) = (top, true);
    let x1 = right() - 20;

    for ch in c.channels() {
        let i = Channel::ALL.iter().position(|x| *x == ch).unwrap_or(0);
        let x = ui.responsive_item(
            y,
            text.capture_channels[i],
            text.capture_channel_descs[i],
            first,
        );
        let cy = ui.control_top(y);
        let mut end = 44;
        if c.volume(ch).is_some() {
            ui.slider_row(s, x, x1, cy + 12, Value::Acc(AccValue::Volume(ch)), true);
        }
        if let Some(muted) = c.muted(ch) {
            end = 84;
            ui.toggle(
                x,
                cy + 60,
                muted,
                Hit::CaptureCard(CaptureHit::Mute(i)),
                true,
            );
            ui.text(
                text.capture_muted,
                rect(x + 52, cy + 56, x1, cy + 84),
                13,
                400,
                ui.c.text,
            );
        }
        y += ui.row(end);
        first = false;
    }

    let mut lines = Vec::new();
    if let Some(h) = c.hdmi {
        lines.push(i18n::capture_hdmi_text(h));
    }
    if let Some(f) = c.firmware {
        lines.push(i18n::device_firmware(&f.to_string()));
    }
    if !lines.is_empty() {
        let x = ui.responsive_item(y, text.capture_input, text.capture_input_desc, first);
        let cy = ui.control_top(y);
        let value = lines.join(" · ");
        let n = ui.wrapped_lines(&value, 13, 400, x1 - x);
        ui.p.text(
            &value,
            rect(x, cy + 23, x1, cy + 27 + n * 18),
            13,
            400,
            ui.c.text,
            text::LEFT | text::WORD_BREAK,
        );
        y += ui.row(23 + n * 18);
    }
    ui.card_end(y)
}

/// Clicks on the mutes.
#[cfg(windows)]
pub fn click(hit: Hit, c: &Ctx) {
    let Hit::CaptureCard(CaptureHit::Mute(i)) = hit else {
        return;
    };
    let Some(&ch) = Channel::ALL.get(i) else {
        return;
    };
    if let Some(e) = c.view.accessory.capture.toggle_mute(ch) {
        commit(e.into());
    }
}
