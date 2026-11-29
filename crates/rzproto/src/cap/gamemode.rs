//! Game mode, in the three encodings of [`GameModeCmd`]:
//!
//! - `Led0300`: the game-mode LED (`03/00` and `03/80`, LED 8). It is all
//!   Synapse sends for game mode on the BlackWidow V3 Pro, and what
//!   openrazer calls game mode. The Win, Alt+Tab and Alt+F4 locks of
//!   those keyboards are Synapse software.
//! - `Selection5a`: newer keyboards (Huntsman V3, Reclusa) whose firmware
//!   applies the locks itself. Game mode is switched with the same LED;
//!   what it locks is the selection `00/5a` (`00/da` to read), kept per
//!   onboard profile, plus up to three custom key combos `00/5d` (`00/dd`)
//!   on the boards that have them.
//! - `Laptop08`: Blade laptops, the game-mode state `00/08` (`00/88`).
//!
//! Layout: docs/protocol.md section 3.11.

use std::fmt;

use super::{invalid, profiles, CapKind, Readings, SettingKey};
use crate::catalog::{Cap, GameModeCmd};
use crate::keyboard::Key;
use crate::session::Session;
use crate::{Error, Result};

pub(crate) mod cmd {
    use crate::proto::p25::Command;
    pub const LED_STATE_SET: Command = Command::new(0x03, 0x00, 3);
    pub const LED_STATE_GET: Command = Command::new(0x03, 0x80, 3);
    /// `[slot, sel, ext]`. Synapse sends the 2-byte form `[slot, sel]`
    /// when it leaves the combos alone.
    pub const SELECTION_SET: Command = Command::new(0x00, 0x5a, 3);
    pub const SELECTION_SET_SHORT: Command = Command::new(0x00, 0x5a, 2);
    /// `[slot]` -> `[slot, sel, ext]`.
    pub const SELECTION_GET: Command = Command::new(0x00, 0xda, 3);
    /// `[slot, (keys, id1, id2) x3]`.
    pub const COMBOS_SET: Command = Command::new(0x00, 0x5d, 10);
    pub const COMBOS_GET: Command = Command::new(0x00, 0xdd, 10);
    /// `[state, 0, 0, 0]`.
    pub const STATE_SET: Command = Command::new(0x00, 0x08, 4);
    pub const STATE_GET: Command = Command::new(0x00, 0x88, 4);
}

/// The storage byte of the LED-state commands: Synapse sends 0 for the
/// game-mode LED.
const GAME_STORE: u8 = 0x00;
/// The game-mode LED, lit while game mode is on.
pub(crate) const GAME_MODE_LED: u8 = 0x08;
/// The macro-recording LED.
pub(crate) const MACRO_LED: u8 = 0x07;

/// The number of custom key combos (`00/5d`).
pub const COMBOS: usize = 3;

// ---- values -----------------------------------------------------------------------

/// What game mode locks on a keyboard with the firmware selection
/// (`00/5a`), as the keyboard holds it for one onboard profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    /// Bits 0-1: the Win key lock, which Synapse always sets (3). Bit 2:
    /// Alt+Tab, bit 3: Alt+F4. The high nibble holds the settings for
    /// the Mac position of the mode switch; it is kept as read.
    pub sel: u8,
    /// Bits 1..3 enable custom combos 1..3. The other bits are kept.
    pub ext: u8,
}

impl Selection {
    /// The Win key lock: bits 0-1. Whether one bit alone means anything
    /// is not known, so it is always written as both.
    pub const WIN: u8 = 0x03;
    pub const ALT_TAB: u8 = 0x04;
    pub const ALT_F4: u8 = 0x08;

    pub fn win(self) -> bool {
        self.sel & Self::WIN == Self::WIN
    }

    pub fn alt_tab(self) -> bool {
        self.sel & Self::ALT_TAB != 0
    }

    pub fn alt_f4(self) -> bool {
        self.sel & Self::ALT_F4 != 0
    }

    /// Whether custom combo `i` (0-based) is locked.
    pub fn combo(self, i: usize) -> bool {
        i < COMBOS && self.ext & combo_bit(i) != 0
    }

    pub fn with_alt_tab(self, on: bool) -> Selection {
        Selection {
            sel: with_bit(self.sel, Self::ALT_TAB, on),
            ..self
        }
    }

    pub fn with_alt_f4(self, on: bool) -> Selection {
        Selection {
            sel: with_bit(self.sel, Self::ALT_F4, on),
            ..self
        }
    }

    /// With custom combo `i` (0-based) locked or not.
    pub fn with_combo(self, i: usize, on: bool) -> Selection {
        if i >= COMBOS {
            return self;
        }
        Selection {
            ext: with_bit(self.ext, combo_bit(i), on),
            ..self
        }
    }
}

fn combo_bit(i: usize) -> u8 {
    1 << (i + 1)
}

fn with_bit(v: u8, bit: u8, on: bool) -> u8 {
    if on {
        v | bit
    } else {
        v & !bit
    }
}

/// `locks: win, alt+tab, combo 2`, or `locks: none`.
impl fmt::Display for Selection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut locks = Vec::new();
        if self.win() {
            locks.push("win".to_string());
        }
        if self.alt_tab() {
            locks.push("alt+tab".to_string());
        }
        if self.alt_f4() {
            locks.push("alt+f4".to_string());
        }
        for i in 0..COMBOS {
            if self.combo(i) {
                locks.push(format!("combo {}", i + 1));
            }
        }
        if locks.is_empty() {
            f.write_str("locks: none")
        } else {
            write!(f, "locks: {}", locks.join(", "))
        }
    }
}

/// One custom key combo of game mode: up to two keys, by firmware key id
/// (the ids of [`Key`], which are also the analog key ids).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Combo {
    keys: u8,
    ids: [u8; 2],
}

impl Combo {
    /// No keys: what Synapse writes for a combo that is off.
    pub const NONE: Combo = Combo {
        keys: 0,
        ids: [0, 0],
    };

    /// A combo of one or two keys.
    pub fn new(ids: &[u8]) -> Result<Combo> {
        match *ids {
            [] => Ok(Combo::NONE),
            [a] => Ok(Combo {
                keys: 1,
                ids: [a, 0],
            }),
            [a, b] => Ok(Combo {
                keys: 2,
                ids: [a, b],
            }),
            _ => invalid("a game-mode combo has one or two keys"),
        }
    }

    /// The key ids.
    pub fn ids(&self) -> &[u8] {
        &self.ids[..self.keys as usize]
    }

    fn encode(&self) -> [u8; 3] {
        [self.keys, self.ids[0], self.ids[1]]
    }

    /// From `[keys, id1, id2]`; a count past 2 is the keyboard's own
    /// business and is cut to 2, as Synapse would clamp it.
    fn decode(b: &[u8]) -> Combo {
        let keys = b[0].min(2);
        Combo {
            keys,
            ids: [b[1], if keys == 2 { b[2] } else { 0 }],
        }
    }
}

/// Key names joined with `+` (the id in hex for a key [`Key`] does not
/// name), or `none`.
impl fmt::Display for Combo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.keys == 0 {
            return f.write_str("none");
        }
        let names: Vec<String> = self
            .ids()
            .iter()
            .map(|&id| Key::from_id(id).map_or_else(|| format!("{id:#04x}"), |k| k.name.into()))
            .collect();
        f.write_str(&names.join("+"))
    }
}

// ---- encodings (no capability check) --------------------------------------------

/// Whether LED `led` is on (`03/80`).
pub(crate) fn led_80(s: &mut Session, led: u8) -> Result<bool> {
    Ok(s.query(cmd::LED_STATE_GET, &[GAME_STORE, led], 3)?[2] != 0)
}

pub(crate) fn set_led_00(s: &mut Session, led: u8, on: bool) -> Result<()> {
    s.command(cmd::LED_STATE_SET, &[GAME_STORE, led, on as u8])
        .map(drop)
}

/// The laptop game-mode state (`00/88`).
pub(crate) fn state_88(s: &mut Session) -> Result<bool> {
    Ok(s.query(cmd::STATE_GET, &[], 1)?[0] != 0)
}

pub(crate) fn set_state_08(s: &mut Session, on: bool) -> Result<()> {
    s.command(cmd::STATE_SET, &[on as u8, 0, 0, 0]).map(drop)
}

/// The selection of onboard profile `slot` (`00/da`), and whether the
/// answer held the `ext` byte. The answer is 3 bytes, 2 without `ext`, and Synapse reads it either way, so an answer
/// without `ext` is still a read: `ext` reads as 0, as in Synapse. That
/// 0 is not a value read from the keyboard, so [`set_selection`] never
/// takes it as the read-back of written combo bits. An answer that names
/// another slot is no read of this one.
pub(crate) fn selection_da(s: &mut Session, slot: u8) -> Result<(Selection, bool)> {
    let d = s.query(cmd::SELECTION_GET, &[slot], 2)?;
    echoes(cmd::SELECTION_GET, &d, slot)?;
    let ext = d.get(2).copied();
    Ok((
        Selection {
            sel: d[1],
            ext: ext.unwrap_or(0),
        },
        ext.is_some(),
    ))
}

/// Writes the selection of `slot` (`00/5a`): the 3-byte form when `ext`
/// changes, else the 2-byte form, as Synapse does.
pub(crate) fn set_selection_5a(s: &mut Session, slot: u8, v: Selection, ext: bool) -> Result<()> {
    if ext {
        s.command(cmd::SELECTION_SET, &[slot, v.sel, v.ext])
    } else {
        s.command(cmd::SELECTION_SET_SHORT, &[slot, v.sel])
    }
    .map(drop)
}

/// Fails unless the answer `d` starts with the slot that was asked for:
/// what another slot holds must not be recorded, or written back, as this
/// one's.
fn echoes(cmd: crate::Command, d: &[u8], slot: u8) -> Result<()> {
    if d[0] != slot {
        return Err(Error::Unexpected {
            cmd,
            data: d.to_vec(),
        });
    }
    Ok(())
}

/// The custom combos of `slot` (`00/dd`).
pub(crate) fn combos_dd(s: &mut Session, slot: u8) -> Result<[Combo; COMBOS]> {
    let d = s.query(cmd::COMBOS_GET, &[slot], 10)?;
    echoes(cmd::COMBOS_GET, &d, slot)?;
    Ok(std::array::from_fn(|i| Combo::decode(&d[1 + 3 * i..])))
}

pub(crate) fn set_combos_5d(s: &mut Session, slot: u8, combos: &[Combo; COMBOS]) -> Result<()> {
    let mut args = vec![slot];
    for c in combos {
        args.extend_from_slice(&c.encode());
    }
    s.command(cmd::COMBOS_SET, &args).map(drop)
}

// ---- the session API ------------------------------------------------------------

/// Setting selectors: 0 is game mode itself; `0x100 | slot` the selection
/// of an onboard profile, `0x200 | slot` its combos.
const GAME: SettingKey = SettingKey::of(CapKind::GameMode);

fn selection_key(slot: u8) -> SettingKey {
    SettingKey::new(CapKind::GameMode, 0x100 | slot as u32)
}

fn combos_key(slot: u8) -> SettingKey {
    SettingKey::new(CapKind::GameMode, 0x200 | slot as u32)
}

fn encoding(s: &Session) -> Result<GameModeCmd> {
    let Cap::GameMode { cmd } = *s.need(CapKind::GameMode)? else {
        unreachable!()
    };
    Ok(cmd)
}

pub fn game_mode(s: &mut Session) -> Result<bool> {
    match encoding(s)? {
        GameModeCmd::Led0300 | GameModeCmd::Selection5a => {
            s.reading(GAME, |s| led_80(s, GAME_MODE_LED))
        }
        GameModeCmd::Laptop08 => s.reading(GAME, state_88),
    }
}

/// Switches game mode. On keyboards with the firmware selection this is
/// the LED too, as Synapse sends it; what game mode locks is the
/// selection's business ([`set_selection`]).
pub fn set_game_mode(s: &mut Session, on: bool) -> Result<()> {
    let enc = encoding(s)?;
    s.may_write(GAME)?;
    match enc {
        GameModeCmd::Led0300 | GameModeCmd::Selection5a => {
            set_led_00(s, GAME_MODE_LED, on)?;
            s.kept(GAME, on, |s| led_80(s, GAME_MODE_LED))
        }
        GameModeCmd::Laptop08 => {
            set_state_08(s, on)?;
            s.kept(GAME, on, state_88)
        }
    }
}

/// Whether the entry has the firmware selection (`00/5a`): game mode
/// locks Alt+Tab, Alt+F4 and custom combos as the keyboard is told.
pub fn has_selection(s: &Session) -> bool {
    matches!(
        s.has(CapKind::GameMode),
        Some(Cap::GameMode {
            cmd: GameModeCmd::Selection5a
        })
    )
}

/// Fails unless the entry has the selection and `slot` is one of its
/// onboard profiles (1 on a keyboard without profiles).
fn need_selection(s: &Session, slot: u8) -> Result<()> {
    if !has_selection(s) {
        s.need(CapKind::GameMode)?;
        return Err(Error::Unsupported(format!(
            "{} has no firmware game-mode locks",
            s.info().name
        )));
    }
    let slots = match s.has(CapKind::Profiles) {
        Some(Cap::Profiles { slots }) => *slots,
        _ => 1,
    };
    if !(1..=slots).contains(&slot) {
        return invalid(format!("profile must be 1..={slots}"));
    }
    Ok(())
}

/// The onboard profile the selection is read from and written to by
/// default: the active one, or 1 on a keyboard without profiles.
pub fn active_slot(s: &mut Session) -> Result<u8> {
    if s.has(CapKind::Profiles).is_some() {
        profiles::active(s)
    } else {
        Ok(1)
    }
}

/// What game mode locks in onboard profile `slot`.
pub fn selection(s: &mut Session, slot: u8) -> Result<Selection> {
    need_selection(s, slot)?;
    s.reading(selection_key(slot), |s| {
        selection_da(s, slot).map(|(v, _)| v)
    })
}

/// Sets what game mode locks in onboard profile `slot`. Like Synapse, it
/// reads the selection again to keep the Mac half (the high nibble) as
/// the keyboard holds it, and always sets the Win key lock. The combo
/// bits go out (the 3-byte form) only when they change, and are then
/// verified only by a read-back that holds them: one without `ext` fails
/// with [`Error::NotKept`].
pub fn set_selection(s: &mut Session, slot: u8, want: Selection) -> Result<()> {
    need_selection(s, slot)?;
    let key = selection_key(slot);
    s.may_write(key)?;
    let (cur, _) = s.reading(key, |s| selection_da(s, slot))?;
    let new = Selection {
        sel: (cur.sel & 0xf0) | (want.sel & 0x0f) | Selection::WIN,
        ext: want.ext,
    };
    let with_ext = new.ext != cur.ext;
    set_selection_5a(s, slot, new, with_ext)?;
    let ext = |v: Selection, read: bool| (read || !with_ext).then_some(v.ext);
    s.kept(key, (new.sel, ext(new, true)), |s| {
        selection_da(s, slot).map(|(v, read)| (v.sel, ext(v, read)))
    })
}

/// The custom combos of onboard profile `slot`. Only some keyboards with
/// the selection have them; on the others the read fails.
pub fn combos(s: &mut Session, slot: u8) -> Result<[Combo; COMBOS]> {
    need_selection(s, slot)?;
    s.reading(combos_key(slot), |s| combos_dd(s, slot))
}

/// Writes the custom combos of `slot`. Whether game mode locks each one
/// is a bit of the selection ([`Selection::with_combo`]): Synapse writes
/// the combos first, then the selection.
pub fn set_combos(s: &mut Session, slot: u8, combos: &[Combo; COMBOS]) -> Result<()> {
    need_selection(s, slot)?;
    let key = combos_key(slot);
    s.may_write(key)?;
    set_combos_5d(s, slot, combos)?;
    s.kept(key, *combos, |s| combos_dd(s, slot))
}

pub fn dump(s: &mut Session, cap: &Cap, out: &mut Readings) {
    out.read(s, "game mode", |s| {
        game_mode(s).map(|on| if on { "on" } else { "off" }.to_string())
    });
    if let Cap::GameMode {
        cmd: GameModeCmd::Selection5a,
    } = cap
    {
        out.read(s, "game mode locks", |s| {
            let slot = active_slot(s)?;
            let key = selection_key(slot);
            need_selection(s, slot)?;
            let (v, read) = s.reading(key, |s| selection_da(s, slot))?;
            Ok(if read {
                format!("profile {slot}: {v} ({:#04x} {:#04x})", v.sel, v.ext)
            } else {
                format!("profile {slot}: {v} ({:#04x}, no ext byte)", v.sel)
            })
        });
        out.read(s, "game mode combos", |s| {
            let slot = active_slot(s)?;
            let c = combos(s, slot)?;
            let list: Vec<String> = c
                .iter()
                .enumerate()
                .map(|(i, c)| format!("{} {c}", i + 1))
                .collect();
            Ok(format!("profile {slot}: {}", list.join(", ")))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cap::testing::{self, TEST_KBD, TEST_MOUSE};
    use crate::catalog::DeviceInfo;
    use crate::Error;

    /// A keyboard with the firmware selection and three profiles.
    static TEST_KBD_5A: DeviceInfo = DeviceInfo {
        pid: 0xfff2,
        caps: &[
            Cap::GameMode {
                cmd: GameModeCmd::Selection5a,
            },
            Cap::Profiles { slots: 3 },
        ],
        ..TEST_KBD
    };

    /// The same keyboard without profiles.
    static TEST_KBD_5A_SINGLE: DeviceInfo = DeviceInfo {
        pid: 0xfff3,
        caps: &[Cap::GameMode {
            cmd: GameModeCmd::Selection5a,
        }],
        ..TEST_KBD
    };

    /// A laptop with the game-mode state.
    static TEST_LAPTOP: DeviceInfo = DeviceInfo {
        pid: 0xfff4,
        name: "Test Laptop",
        category: crate::catalog::Category::Laptop,
        caps: &[Cap::GameMode {
            cmd: GameModeCmd::Laptop08,
        }],
        ..TEST_KBD
    };

    #[test]
    fn game_mode_led() {
        let fake = testing::fake();
        fake.answer(0x03, 0x80, &[0, 8, 1]);
        let mut s = testing::session(&TEST_KBD, &fake);
        assert!(game_mode(&mut s).unwrap());
        fake.remember_writes(true);
        set_game_mode(&mut s, false).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "03/80 [new] n=3 000800",
                "03/00 [new] n=3 000800",
                "03/80 [new] n=3 000800"
            ]
        );
        let mut m = testing::session(&TEST_MOUSE, &testing::fake());
        assert!(matches!(game_mode(&mut m), Err(Error::Unsupported(_))));
        // No selection on the LED-only keyboard.
        assert!(!has_selection(&s));
        assert!(matches!(selection(&mut s, 1), Err(Error::Unsupported(_))));
        assert!(matches!(
            set_selection(&mut s, 1, Selection { sel: 3, ext: 0 }),
            Err(Error::Unsupported(_))
        ));
    }

    #[test]
    fn selection_keyboards_switch_with_the_led() {
        let fake = testing::fake();
        fake.answer(0x03, 0x80, &[0, 8, 0]);
        let mut s = testing::session(&TEST_KBD_5A, &fake);
        assert!(!game_mode(&mut s).unwrap());
        fake.remember_writes(true);
        set_game_mode(&mut s, true).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "03/80 [new] n=3 000800",
                "03/00 [new] n=3 000801",
                "03/80 [new] n=3 000800"
            ]
        );
        assert!(game_mode(&mut s).unwrap());
    }

    #[test]
    fn selection_bits() {
        let v = Selection {
            sel: 0x53,
            ext: 0x01,
        };
        assert!(v.win() && !v.alt_tab() && !v.alt_f4());
        assert_eq!(v.to_string(), "locks: win");
        let v = v.with_alt_tab(true).with_alt_f4(true).with_combo(2, true);
        assert_eq!((v.sel, v.ext), (0x5f, 0x09));
        assert_eq!(v.to_string(), "locks: win, alt+tab, alt+f4, combo 3");
        let v = v
            .with_alt_tab(false)
            .with_combo(2, false)
            .with_combo(3, true);
        assert_eq!((v.sel, v.ext), (0x5b, 0x01));
        assert_eq!(Selection { sel: 0, ext: 0 }.to_string(), "locks: none");
    }

    #[test]
    fn selection_keeps_the_mac_half_and_the_win_lock() {
        let fake = testing::fake();
        fake.answer(0x05, 0x84, &[2]);
        fake.answer(0x00, 0xda, &[2, 0x73, 0x00]);
        let mut s = testing::session(&TEST_KBD_5A, &fake);
        assert!(has_selection(&s));
        let slot = active_slot(&mut s).unwrap();
        assert_eq!(slot, 2);
        let v = selection(&mut s, slot).unwrap();
        assert_eq!(v, Selection { sel: 0x73, ext: 0 });
        assert!(matches!(
            selection(&mut s, 4),
            Err(Error::InvalidArgument(_))
        ));
        // The writes before a read of their slot are refused.
        assert!(matches!(
            set_selection(&mut s, 1, v),
            Err(Error::NotRead(_))
        ));

        fake.clear_log();
        fake.remember_writes(true);
        // Alt+F4 on, without the Win bits: they are put back, and the
        // high nibble comes from the keyboard. ext is unchanged, so the
        // 2-byte form goes out; the read-back sees the same byte.
        fake.answer(0x00, 0xda, &[2, 0x73, 0x00]);
        set_selection(&mut s, 2, Selection { sel: 0x08, ext: 0 }).unwrap();
        let sent = fake.sent_lines();
        assert_eq!(sent[0], "00/da [new] n=3 020000");
        assert_eq!(sent[1], "00/5a [new] n=2 027b");
        assert_eq!(sent.len(), 3);
        // remember_writes keeps only the 2 bytes sent: the read-back is
        // [2, 0x7b] with ext 0, as written.
        assert_eq!(selection(&mut s, 2).unwrap().sel, 0x7b);

        // A combo bit change sends the 3-byte form.
        fake.clear_log();
        let v = selection(&mut s, 2).unwrap().with_combo(0, true);
        set_selection(&mut s, 2, v).unwrap();
        assert_eq!(fake.sent_lines()[2], "00/5a [new] n=3 027b02");
        assert_eq!(selection(&mut s, 2).unwrap().ext, 0x02);
    }

    #[test]
    fn a_selection_answer_without_ext_reads_but_verifies_no_combos() {
        // Synapse reads the 2-byte answer, ext as 0: so do we.
        let fake = testing::fake();
        fake.answer_exact(0x00, 0xda, &[2, 0x73]);
        let mut s = testing::session(&TEST_KBD_5A, &fake);
        assert_eq!(
            selection(&mut s, 2).unwrap(),
            Selection { sel: 0x73, ext: 0 }
        );
        // A change of the locks only: the 2-byte form, verified by sel.
        fake.clear_log();
        fake.remember_writes(true);
        set_selection(&mut s, 2, Selection { sel: 0x77, ext: 0 }).unwrap();
        assert_eq!(fake.sent_lines()[1], "00/5a [new] n=2 0277");
        // Combo bits written, read back without ext: not verified.
        fake.remember_writes(false);
        fake.clear_log();
        fake.answer_exact(0x00, 0xda, &[2, 0x77]);
        assert!(matches!(
            set_selection(
                &mut s,
                2,
                Selection {
                    sel: 0x77,
                    ext: 0x02
                }
            ),
            Err(Error::NotKept(_))
        ));
        assert_eq!(fake.sent_lines()[1], "00/5a [new] n=3 027702");
        // An answer without even sel is no read.
        fake.answer_exact(0x00, 0xda, &[2]);
        assert!(matches!(
            selection(&mut s, 2),
            Err(Error::Unexpected { .. })
        ));
    }

    #[test]
    fn an_answer_for_another_slot_is_no_read() {
        let fake = testing::fake();
        // Slot 3's selection and combos, answered to a request for slot 2.
        fake.answer(0x00, 0xda, &[3, 0xf3, 0x0e]);
        fake.answer(0x00, 0xdd, &[3, 2, 60, 16, 0, 0, 0, 0, 0, 0]);
        let mut s = testing::session(&TEST_KBD_5A, &fake);
        assert!(matches!(
            selection(&mut s, 2),
            Err(Error::Unexpected { .. })
        ));
        assert!(matches!(
            super::combos(&mut s, 2),
            Err(Error::Unexpected { .. })
        ));
        assert!(s.ledger().keys().is_empty());
        let none = [Combo::NONE; COMBOS];
        let v = Selection { sel: 0x0f, ext: 0 };
        assert!(matches!(
            set_selection(&mut s, 2, v),
            Err(Error::NotRead(_))
        ));
        assert!(matches!(
            set_combos(&mut s, 2, &none),
            Err(Error::NotRead(_))
        ));

        // Read, then the keyboard answers the read before the write for
        // another slot: nothing is written from it, and the read is gone.
        fake.answer(0x00, 0xda, &[2, 0x73, 0x00]);
        selection(&mut s, 2).unwrap();
        fake.answer(0x00, 0xda, &[3, 0xf3, 0x0e]);
        fake.clear_log();
        assert!(matches!(
            set_selection(&mut s, 2, v),
            Err(Error::Unexpected { .. })
        ));
        assert_eq!(fake.sent_lines(), ["00/da [new] n=3 020000"]);
        assert!(s.ledger().keys().is_empty());

        // A read-back that names another slot does not confirm the write.
        fake.answer(0x00, 0xdd, &[2, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        super::combos(&mut s, 2).unwrap();
        fake.answer(0x00, 0xdd, &[3, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert!(matches!(
            set_combos(&mut s, 2, &none),
            Err(Error::Unexpected { .. })
        ));
        assert!(s.ledger().keys().is_empty());
    }

    #[test]
    fn selection_on_a_keyboard_without_profiles_is_slot_1() {
        let fake = testing::fake();
        fake.answer(0x00, 0xda, &[1, 0x03, 0x00]);
        let mut s = testing::session(&TEST_KBD_5A_SINGLE, &fake);
        assert_eq!(active_slot(&mut s).unwrap(), 1);
        assert!(fake.sent().is_empty());
        assert!(selection(&mut s, 1).unwrap().win());
        assert!(matches!(
            selection(&mut s, 2),
            Err(Error::InvalidArgument(_))
        ));
    }

    #[test]
    fn combos() {
        assert_eq!(Combo::new(&[]).unwrap(), Combo::NONE);
        assert!(matches!(
            Combo::new(&[1, 2, 3]),
            Err(Error::InvalidArgument(_))
        ));
        assert_eq!(Combo::new(&[58, 38]).unwrap().to_string(), "lctrl+k");
        assert_eq!(Combo::new(&[127]).unwrap().to_string(), "0x7f");
        assert_eq!(Combo::NONE.to_string(), "none");

        let fake = testing::fake();
        // Combo 1 alt+tab, combo 2 one key, combo 3 none, then a count
        // past 2 that is cut.
        fake.answer(0x00, 0xdd, &[1, 2, 60, 16, 1, 31, 99, 0, 0, 0]);
        let mut s = testing::session(&TEST_KBD_5A, &fake);
        let c = super::combos(&mut s, 1).unwrap();
        assert_eq!(c[0].ids(), [60, 16]);
        assert_eq!(c[1].ids(), [31]);
        assert_eq!(c[2], Combo::NONE);
        fake.answer(0x00, 0xdd, &[1, 7, 1, 2, 0, 0, 0, 0, 0, 0]);
        assert_eq!(super::combos(&mut s, 1).unwrap()[0].ids(), [1, 2]);

        fake.clear_log();
        fake.remember_writes(true);
        let want = [Combo::NONE, Combo::new(&[58, 38]).unwrap(), Combo::NONE];
        set_combos(&mut s, 1, &want).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "00/5d [new] n=10 01000000023a26000000",
                "00/dd [new] n=10 01000000000000000000"
            ]
        );
        assert_eq!(super::combos(&mut s, 1).unwrap(), want);
    }

    #[test]
    fn laptop_game_mode_state() {
        let fake = testing::fake();
        fake.answer(0x00, 0x88, &[1, 0, 0, 0]);
        let mut s = testing::session(&TEST_LAPTOP, &fake);
        assert!(game_mode(&mut s).unwrap());
        fake.remember_writes(true);
        set_game_mode(&mut s, false).unwrap();
        assert_eq!(
            fake.sent_lines(),
            [
                "00/88 [new] n=4 00000000",
                "00/08 [new] n=4 00000000",
                "00/88 [new] n=4 00000000"
            ]
        );
        assert!(!game_mode(&mut s).unwrap());
        assert!(matches!(selection(&mut s, 1), Err(Error::Unsupported(_))));
    }

    #[test]
    fn dump_reads_the_selection_of_the_active_profile() {
        let fake = testing::fake();
        fake.answer(0x03, 0x80, &[0, 8, 1]);
        fake.answer(0x05, 0x84, &[3]);
        fake.answer(0x00, 0xda, &[3, 0x07, 0x04]);
        fake.answer(0x00, 0xdd, &[3, 0, 0, 0, 2, 58, 38, 0, 0, 0]);
        let mut s = testing::session(&TEST_KBD_5A, &fake);
        s.set_read_only(true);
        let mut out = Readings::default();
        dump(&mut s, &TEST_KBD_5A.caps[0], &mut out);
        let lines: Vec<String> = out
            .items
            .iter()
            .map(|r| format!("{}: {}", r.name, r.value.as_ref().unwrap()))
            .collect();
        assert_eq!(
            lines,
            [
                "game mode: on",
                "game mode locks: profile 3: locks: win, alt+tab, combo 2 (0x07 0x04)",
                "game mode combos: profile 3: 1 none, 2 lctrl+k, 3 none",
            ]
        );
    }
}
