//! Mouse button mapping (class 02): `02/0c` and `02/8c`.
//!
//! Layout: docs/protocol.md section 3.6. The action encodings are
//! in [`crate::Action`].
//!
//! Controllers map their buttons with the same command; only they take
//! controller inputs (`pad NAME`, fn id 16).

use super::{invalid, CapKind, Readings, SettingKey};
use crate::action::{Action, Button, Layer};
use crate::catalog::{Cap, Category};
use crate::session::Session;
use crate::{Error, Result};

pub(crate) mod cmd {
    use crate::proto::p25::Command;
    pub const BUTTON_SET: Command = Command::new(0x02, 0x0c, 10);
    pub const BUTTON_GET: Command = Command::new(0x02, 0x8c, 10);
}

/// The onboard profile the mapping is read from and written to.
const PROFILE: u8 = 0x01;

// ---- encodings (no capability check) --------------------------------------------

/// What `button` does on `layer` (`02/8c`).
pub(crate) fn button_8c(s: &mut Session, button: Button, layer: Layer) -> Result<Action> {
    let d = s.query(cmd::BUTTON_GET, &[PROFILE, button.0, layer as u8], 5)?;
    let unexpected = || Error::Unexpected {
        cmd: cmd::BUTTON_GET,
        data: d.clone(),
    };
    // What another button holds must not be recorded as this one's. Byte
    // 2 of the response is not the layer (firmware 1.3 always says 1), so
    // it is not compared.
    if d[..2] != [PROFILE, button.0] {
        return Err(unexpected());
    }
    let (fn_id, len) = (d[3], d[4] as usize);
    let data = d.get(5..5 + len).ok_or_else(unexpected)?;
    // Fn 7, 9 and 12 decode as keyboard-only actions, which set_button
    // refuses: keep whatever the mouse holds (e.g. set by Synapse) raw,
    // so it can be written back as read.
    Ok(match Action::decode(fn_id, data) {
        Action::Profile(_) | Action::Power(_) | Action::Hypershift => Action::Raw {
            fn_id,
            data: data.to_vec(),
        },
        a => a,
    })
}

fn check_action(action: &Action) -> Result<()> {
    if matches!(
        action,
        Action::Profile(_) | Action::Power(_) | Action::Hypershift
    ) {
        return invalid("profile, power and Hypershift actions only work on the keyboard");
    }
    Ok(())
}

pub(crate) fn set_button_0c(
    s: &mut Session,
    button: Button,
    layer: Layer,
    action: &Action,
) -> Result<()> {
    check_action(action)?;
    let (fn_id, data) = action.encode();
    let mut args = vec![PROFILE, button.0, layer as u8, fn_id, data.len() as u8];
    args.extend_from_slice(&data);
    s.command(cmd::BUTTON_SET, &args).map(drop)
}

// ---- the session API ------------------------------------------------------------

/// Selector: `profile << 16 | layer << 8 | button id`.
pub fn key(button: Button, layer: Layer) -> SettingKey {
    SettingKey::new(
        CapKind::Buttons,
        (PROFILE as u32) << 16 | (layer as u32) << 8 | button.0 as u32,
    )
}

/// Checks that the entry has the button and the layer.
fn check(s: &Session, button: Button, layer: Layer) -> Result<()> {
    let Cap::Buttons {
        ids, hypershift, ..
    } = *s.need(CapKind::Buttons)?
    else {
        unreachable!()
    };
    if !ids.iter().any(|b| b.id == button.0) {
        return invalid(format!("this device has no button {:#04x}", button.0));
    }
    if layer == Layer::Hypershift && !hypershift {
        return invalid("this device has no Hypershift layer");
    }
    Ok(())
}

pub fn button(s: &mut Session, button: Button, layer: Layer) -> Result<Action> {
    check(s, button, layer)?;
    s.reading(key(button, layer), |s| button_8c(s, button, layer))
}

pub fn set_button(s: &mut Session, button: Button, layer: Layer, action: &Action) -> Result<()> {
    check(s, button, layer)?;
    check_action(action)?;
    if action.pad_input().is_some() && s.info().category != Category::Controller {
        return invalid("controller inputs only work on controllers");
    }
    let k = key(button, layer);
    s.may_write(k)?;
    set_button_0c(s, button, layer, action)?;
    // Compare encodings: a raw action and its decoded form are one mapping.
    s.kept(k, action.encode(), |s| {
        button_8c(s, button, layer).map(|a| a.encode())
    })
}

pub fn dump(s: &mut Session, cap: &Cap, out: &mut Readings) {
    let Cap::Buttons {
        ids, hypershift, ..
    } = *cap
    else {
        return;
    };
    let layers: &[Layer] = if hypershift {
        &[Layer::Normal, Layer::Hypershift]
    } else {
        &[Layer::Normal]
    };
    for b in ids {
        for &layer in layers {
            let name = format!("button {} ({:#04x}) {layer:?}", b.name, b.id);
            out.read(s, name, |s| {
                button(s, Button(b.id), layer).map(|a| a.to_string())
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::MouseButton;
    use crate::cap::testing::{self, TEST_MOUSE};

    #[test]
    fn checks_buttons_and_layers_from_the_entry() {
        let fake = testing::fake();
        fake.answer(0x02, 0x8c, &[1, 0x60, 1, 6, 1, 6]);
        let mut s = testing::session(&TEST_MOUSE, &fake);
        assert!(matches!(
            button(&mut s, Button(0x05), Layer::Normal),
            Err(Error::InvalidArgument(_))
        ));
        assert!(matches!(
            button(&mut s, Button(0x60), Layer::Hypershift),
            Err(Error::InvalidArgument(_))
        ));
        assert!(fake.sent().is_empty());
        let a = button(&mut s, Button(0x60), Layer::Normal).unwrap();
        assert_eq!(a, Action::Dpi(crate::action::DpiAction::CycleUp));
        // Another button was not read.
        assert!(matches!(
            set_button(&mut s, Button(0x01), Layer::Normal, &Action::DoubleClick),
            Err(Error::NotRead(_))
        ));
        fake.remember_writes(true);
        set_button(
            &mut s,
            Button(0x60),
            Layer::Normal,
            &Action::Mouse(MouseButton::Middle),
        )
        .unwrap();
        assert_eq!(
            fake.sent_lines()[1],
            "02/0c [new] n=10 01600001010300000000"
        );
    }

    #[test]
    fn an_answer_for_another_button_is_no_read() {
        let middle = Action::Mouse(MouseButton::Middle);
        // Another button's mapping, then another profile's.
        for sel in [[1, 0x01], [2, 0x60]] {
            let answer = |tail: &[u8]| [&sel[..], tail].concat();
            let fake = testing::fake();
            fake.answer(0x02, 0x8c, &answer(&[1, 6, 1, 6]));
            let mut s = testing::session(&TEST_MOUSE, &fake);
            assert!(matches!(
                button(&mut s, Button(0x60), Layer::Normal),
                Err(Error::Unexpected { .. })
            ));
            assert!(s.ledger().keys().is_empty());
            assert!(matches!(
                set_button(&mut s, Button(0x60), Layer::Normal, &middle),
                Err(Error::NotRead(_))
            ));
            // The read-back of a write must name the button too.
            fake.answer(0x02, 0x8c, &[1, 0x60, 1, 6, 1, 6]);
            button(&mut s, Button(0x60), Layer::Normal).unwrap();
            fake.answer(0x02, 0x8c, &answer(&[1, 1, 1, 3]));
            assert!(matches!(
                set_button(&mut s, Button(0x60), Layer::Normal, &middle),
                Err(Error::Unexpected { .. })
            ));
            assert!(s.ledger().keys().is_empty());
        }
    }
}
