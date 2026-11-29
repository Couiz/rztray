//! The sensor: lift-off distance ([`rzproto::catalog::Cap::Tracking`]),
//! sensor angle ([`rzproto::catalog::Cap::Rotation`]) and dynamic
//! sensitivity ([`rzproto::catalog::Cap::DynamicSensitivity`]), in one
//! card; each shows once read.

#[cfg(windows)]
use rzproto::Rotation;
use rzproto::{DynamicSensitivity, Tracking};

#[cfg(windows)]
use super::Ctx;
use crate::gfx::{colors, rect};
use crate::i18n::{self, t};
#[cfg(windows)]
use crate::model::sensor::{landing_below, SensorEdit};
use crate::model::DeviceView;
#[cfg(windows)]
use crate::settings::commit;
use crate::settings::widgets::{Ui, CONTROL_END};
use crate::settings::{right, Hit, State, Value, L};

/// The height of the tracking item: its choice, and a row or two under it.
fn tracking_height(t: &Tracking) -> i32 {
    100 + match t {
        Tracking::Disabled => 0,
        Tracking::Symmetric { .. } => 44,
        Tracking::Asymmetric { .. } => 84,
        Tracking::Other { .. } => 24,
    }
}

/// The sensor card from `top`; returns its bottom (`top` when nothing
/// was read).
pub fn draw(ui: &mut Ui, s: &State, v: &DeviceView, top: i32) -> i32 {
    let sensor = &v.sensor;
    let height = sensor.tracking.as_ref().map_or(0, tracking_height)
        + sensor.rotation.map_or(0, |_| 96)
        + sensor.dynamic.map_or(0, |_| 100);
    if height == 0 {
        return top;
    }
    let c = colors(s.theme);
    let text = t();
    ui.card(rect(L, top, right(), top + height));
    let mut y = top;
    let mut first = true;

    if let Some(tracking) = sensor.tracking {
        let mode = match tracking {
            Tracking::Disabled => Some(0),
            Tracking::Symmetric { .. } => Some(1),
            Tracking::Asymmetric { .. } => Some(2),
            Tracking::Other { .. } => None,
        };
        let x = ui.responsive_item(y, text.lift_off_distance, text.lift_off_desc, first);
        let cy = ui.control_top(y);
        let more = ui.segmented(
            rect(x, cy + 16, right() - 20, cy + 48),
            &text.lift_modes,
            mode,
            Hit::LiftMode,
        );
        // Under the modes, however many rows they take.
        let under = cy + more;
        let mut end = tracking_height(&tracking) - 100 + CONTROL_END + more;
        // What the chosen mode takes, under it, each behind its name: as
        // wide as the longest, at least the English 70.
        let w = [text.smart_height, text.lift_off, text.landing]
            .iter()
            .map(|l| ui.p.text_width(l, 12, 400))
            .max()
            .unwrap_or(0)
            + 10;
        let w = w.max(70);
        match tracking {
            Tracking::Symmetric { distance } => {
                let stacked = crate::settings::widgets::vertical_rows();
                let (choice_x, choice_y) = if stacked {
                    end += 48;
                    (x, under + 104)
                } else {
                    (x + w, under + 56)
                };
                ui.text(
                    text.smart_height,
                    rect(
                        x,
                        under + if stacked { 64 } else { 56 },
                        x + w,
                        under + if stacked { 84 } else { 88 },
                    ),
                    12,
                    400,
                    c.muted,
                );
                end += ui.segmented(
                    rect(choice_x, choice_y, right() - 20, choice_y + 32),
                    &text.distances,
                    Some(distance.clamp(1, 3) as usize - 1),
                    Hit::Distance,
                );
            }
            Tracking::Asymmetric { .. } => {
                ui.text(
                    text.lift_off,
                    rect(x, under + 56, x + w, under + 88),
                    12,
                    400,
                    c.muted,
                );
                ui.slider_row(s, x + w, right() - 20, under + 56, Value::Lift, true);
                ui.text(
                    text.landing,
                    rect(x, under + 96, x + w, under + 128),
                    12,
                    400,
                    c.muted,
                );
                ui.slider_row(s, x + w, right() - 20, under + 96, Value::Land, true);
            }
            Tracking::Other { mode, value } => {
                ui.text(
                    &i18n::set_elsewhere(mode, value),
                    rect(x, under + 56, right() - 20, under + 76),
                    12,
                    400,
                    c.muted,
                );
            }
            Tracking::Disabled => {}
        }
        y += ui.row(end);
        first = false;
    }

    if let Some(rotation) = sensor.rotation {
        let x = ui.responsive_item(y, text.sensor_angle, text.sensor_angle_desc, first);
        let cy = ui.control_top(y);
        ui.toggle(x, cy + 22, rotation.enabled, Hit::AngleOn, true);
        ui.slider_row(
            s,
            x + 52,
            right() - 20,
            cy + 16,
            Value::Angle,
            rotation.enabled,
        );
        y += ui.row(CONTROL_END);
        first = false;
    }

    if let Some(dynamic) = sensor.dynamic {
        let x = ui.responsive_item(y, text.dynamic, text.dynamic_desc, first);
        let cy = ui.control_top(y);
        let selected = DynamicSensitivity::NAMES
            .iter()
            .position(|(_, m)| *m == dynamic);
        let more = ui.segmented(
            rect(x, cy + 16, right() - 20, cy + 48),
            &text.dynamic_modes,
            selected,
            Hit::Dynamic,
        );
        let mut end = CONTROL_END;
        if selected.is_none() {
            ui.text(
                text.custom_curve,
                rect(x, cy + more + 56, right() - 20, cy + more + 76),
                12,
                400,
                c.muted,
            );
            end = 76;
        }
        y += ui.row(end + more);
    }
    ui.card_end(y)
}

/// Clicks on the sensor card.
#[cfg(windows)]
pub fn click(hit: Hit, c: &Ctx) {
    let edit = |e: SensorEdit| commit(e.into());
    let lift = c.lift;
    match hit {
        Hit::LiftMode(i) => edit(SensorEdit::Tracking(match i {
            0 => Tracking::Disabled,
            1 => Tracking::Symmetric {
                distance: lift.distance,
            },
            _ => Tracking::Asymmetric {
                lift_off: lift.lift.0,
                landing: landing_below(lift.lift.0, lift.lift.1),
            },
        })),
        Hit::Distance(i) => edit(SensorEdit::Tracking(Tracking::Symmetric {
            distance: i as u8 + 1,
        })),
        Hit::AngleOn => {
            if let Some(r) = c.view.sensor.rotation {
                edit(SensorEdit::Rotation(Rotation {
                    enabled: !r.enabled,
                    degrees: r.degrees,
                }));
            }
        }
        Hit::Dynamic(i) => edit(SensorEdit::Dynamic(DynamicSensitivity::NAMES[i].1)),
        _ => {}
    }
}
