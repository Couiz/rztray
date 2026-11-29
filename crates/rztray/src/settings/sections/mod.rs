//! One file per capability: it draws the capability's controls and handles
//! their clicks. [`editor`] is the button and key editor that Buttons and
//! Keys share, [`app`] the app's own settings on their own page,
//! [`battery`] the battery history's card on Power & device,
//! [`diagnostics`] the untested devices' Save diagnostics.
//!
//! [`draw_page`] lays out the sections [`super::pages`] lists for the open
//! page; [`click`] hands a click to every section of the page (each hit
//! belongs to one).

pub mod accessory;
pub mod aio;
pub mod analog;
pub mod app;
pub mod argb;
pub mod audio;
pub mod battery;
pub mod buttons;
pub mod camera;
pub mod capture_card;
pub mod controller;
pub mod diagnostics;
pub mod dock;
pub mod dongle;
pub mod dpi;
pub mod editor;
pub mod fans;
pub mod gamemode;
pub mod haptics;
pub mod identity;
pub mod info;
pub mod keys;
pub mod laptop;
pub mod lighting;
pub mod mode;
pub mod oled;
pub mod pad_buttons;
pub mod polling;
pub mod power;
pub mod power_extras;
pub mod profiles;
pub mod scroll;
pub mod sensor;
pub mod thermal;

use rzproto::{Action, CapKind};

use super::pages::{self, Page, Section};
use super::widgets::Ui;
#[cfg(windows)]
use super::Hit;
use super::{right, Pane, State, L, TOP};
use crate::gfx::rect;
use crate::i18n::t;
use crate::model::sensor::LiftMemory;
use crate::model::DeviceView;
use app::{app_height, draw_app_settings};

/// The open device as a click finds it, copied out of the window state:
/// the handlers may open menus or dialogs that run their own loops.
pub struct Ctx {
    pub view: DeviceView,
    pub page: Page,
    pub separate_xy: bool,
    pub lift: LiftMemory,
    /// The selected button's or key's action, when read.
    pub action: Option<Action>,
    /// What it does out of the box, when known.
    pub home: Option<Action>,
}

pub(super) fn error_band(ui: &mut Ui, error: &str, top: i32) -> i32 {
    let h = ui.wrapped_lines(error, 13, 400, right() - L - 40) * 18 + 68;
    ui.card(rect(L, top, right(), top + h));
    ui.p.fill(rect(L, top, L + 3, top + h), ui.c.bad);
    ui.p.text(
        error,
        rect(L + 20, top + 12, right() - 20, top + h - 48),
        13,
        400,
        ui.c.text,
        crate::gfx::text::WORD_BREAK,
    );
    ui.button(
        t().try_again,
        rect(L + 20, top + h - 42, L + 180, top + h - 10),
        super::Hit::Refresh,
    );
    ui.card_end(top + h);
    top + h + 12
}

/// Draws the open page of a device that has been read: its sections one
/// under the other, 12 apart. Power & device is one card. The app's page
/// is drawn by [`app_card`], read or not.
pub fn draw_page(ui: &mut Ui, s: &State, p: &Pane, v: &DeviceView) {
    let sections = pages::sections_on(v.info, p.page);
    let mut top = TOP - s.scroll;
    if let Some(error) = p.device_error.as_ref().or(p.load_error.as_ref()) {
        top = error_band(ui, error, top);
    }
    if p.page == Page::Power {
        // The battery is the tray's to read, not a section of the entry:
        // its card shows for every device whose battery rztray reads.
        let top = if p.dev.has_battery() {
            battery::draw(ui, s, &p.dev, top) + 12
        } else {
            top
        };
        let end = power_page(ui, s, v, &sections, top);
        diagnostics::draw(ui, p, end + 12);
        return;
    }
    // Nothing on the page answered its read. The keys (and each analog
    // key's settings) come later (their page says it is reading them),
    // once the layout is known.
    let read = pages::kinds(v.info)
        .into_iter()
        .filter(|&k| pages::page_in(v.info, k) == Some(p.page))
        .any(|k| {
            v.shown(k)
                || (k == CapKind::Keys && v.identity.layout.is_some())
                || (k == CapKind::Analog && analog::reads_keys(v))
        });
    if !read {
        ui.muted(t().page_unread, rect(L, top, right(), top + 40));
        return;
    }
    let mut y = top;
    let mut note_drawn = false;
    for section in sections {
        if !note_drawn && profiles::note_before(v, section) {
            if let Some(note) = profiles::note(v) {
                let h = ui.wrapped_lines(note, 12, 400, right() - L - 32) * 18;
                ui.text("ⓘ", rect(L, y, L + 24, y + 22), 14, 400, ui.c.muted);
                ui.muted(note, rect(L + 28, y, right(), y + h + 2));
                y += h + 12;
                note_drawn = true;
            }
        }
        let end = match section {
            Section::Dpi => dpi::draw(ui, s, p, v, y),
            Section::Polling => polling::draw(ui, s, v, y),
            Section::Profiles => profiles::draw(ui, s, v, y),
            Section::Sensor => sensor::draw(ui, s, v, y),
            Section::Buttons => buttons::draw(ui, s, p, v, y),
            Section::Keys => keys::draw(ui, s, p, v, y),
            Section::DeviceMode => mode::draw(ui, v, y),
            Section::Lighting => lighting::draw(ui, s, v, y),
            Section::GameMode => gamemode::draw(ui, v, y),
            Section::Thermal => thermal::draw(ui, s, v, y),
            Section::Laptop => laptop::draw(ui, s, v, y),
            Section::Scroll => scroll::draw(ui, s, v, y),
            Section::Analog => analog::draw(ui, s, p, v, y),
            Section::Oled => oled::draw(ui, s, v, y),
            Section::Dock => dock::draw(ui, s, v, y),
            Section::Fans => fans::draw(ui, s, v, y),
            Section::Haptics => haptics::draw(ui, v, y),
            Section::Argb => argb::draw(ui, s, v, y),
            Section::Aio => aio::draw(ui, s, v, y),
            Section::Controller => controller::draw(ui, s, v, y),
            Section::Camera => camera::draw(ui, s, v, y),
            Section::CaptureCard => capture_card::draw(ui, s, v, y),
            Section::Audio => audio::draw(ui, s, v, y),
            Section::Power
            | Section::PowerExtras
            | Section::Dongle
            | Section::Identity
            | Section::App => y,
        };
        if end > y {
            y = end + 12;
        }
    }
}

/// Power & device: the power settings, smart dimming and what the device
/// reports and the dongle's lights in one card, then what the device is.
/// Returns the card's bottom.
fn power_page(ui: &mut Ui, s: &State, v: &DeviceView, sections: &[Section], top: i32) -> i32 {
    let has = |x| sections.contains(&x);
    let rows = if has(Section::Power) {
        power::height(v)
    } else {
        0
    } + if has(Section::PowerExtras) {
        power_extras::height(v)
    } else {
        0
    } + if has(Section::Dongle) {
        dongle::height(v)
    } else {
        0
    };
    let bottom = top + rows + identity::height(ui, v);
    ui.card(rect(L, top, right(), bottom));
    let (mut y, mut first) = (top, true);
    if has(Section::Power) {
        (y, first) = power::draw(ui, s, v, y, first);
    }
    if has(Section::PowerExtras) {
        (y, first) = power_extras::draw(ui, v, y, first);
    }
    if has(Section::Dongle) {
        (y, first) = dongle::draw(ui, s, v, y, first);
    }
    identity::draw(ui, v, y, first);
    ui.card_end(y + identity::height(ui, v))
}

/// The app's settings: their page, and under the message when no device
/// is connected or the selected one cannot be talked to.
pub fn app_card(ui: &mut Ui, s: &State, top: i32) {
    ui.card(rect(L, top, right(), top + app_height(s)));
    let end = draw_app_settings(ui, s, top, true);
    ui.card_end(end);
}

/// A click on the open page's controls.
#[cfg(windows)]
pub fn click(hit: Hit, c: &Ctx) {
    for section in pages::sections_on(c.view.info, c.page) {
        match section {
            Section::Dpi => dpi::click(hit, c),
            Section::Polling => polling::click(hit, c),
            Section::Profiles => profiles::click(hit, c),
            Section::Sensor => sensor::click(hit, c),
            Section::Buttons => buttons::click(hit, c),
            Section::Keys => keys::click(hit, c),
            Section::DeviceMode => mode::click(hit),
            Section::Lighting => lighting::click(hit, c),
            Section::GameMode => gamemode::click(hit, c),
            Section::Thermal => thermal::click(hit, c),
            Section::Laptop => laptop::click(hit, c),
            Section::Power => power::click(hit, c),
            Section::PowerExtras => power_extras::click(hit, c),
            Section::Scroll => scroll::click(hit, c),
            Section::Analog => analog::click(hit, c),
            Section::Oled => oled::click(hit, c),
            Section::Dock => dock::click(hit, c),
            Section::Fans => fans::click(hit, c),
            Section::Haptics => haptics::click(hit, c),
            Section::Argb => argb::click(hit, c),
            Section::Aio => aio::click(hit, c),
            Section::Controller => controller::click(hit, c),
            Section::Camera => camera::click(hit, c),
            Section::CaptureCard => capture_card::click(hit, c),
            Section::Audio => audio::click(hit, c),
            Section::Dongle => dongle::click(hit, c),
            // Handled by the window: they are the same on every device.
            Section::App | Section::Identity => {}
        }
    }
}
