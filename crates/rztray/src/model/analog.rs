//! Analog and Hall-effect keys ([`Cap::Analog`]): where keys press
//! (actuation), rapid trigger, continuous rapid trigger, Snap Tap, the
//! bottom dead zone and dual-key priority, as in `rzproto::cap::analog`.
//! Which of them a board has comes from its entry's [`AnalogMask`].
//!
//! Distances are kept in hundredths of a millimetre ([`Mm100`]), so the
//! values the sliders set and the values read compare exactly; rzproto
//! takes millimetres.
//!
//! Actuation and rapid trigger are set for every key at once (rzproto's
//! `ALL_KEYS`, third-generation boards) or key by key. A change to every
//! key also changes the keys set on their own, so its undo sets every key
//! back and then the keys that differed, as Synapse writes them.

use rzproto::cap::analog::{
    format_mm, DualKey, RapidTrigger, Scale, SnapMode, SnapPair, SnapTap, MAX_PAIRS,
};
use rzproto::catalog::{AnalogMask, Cap, DeviceInfo};
use rzproto::{CapKind, KbdLayout, Key, SettingKey};

use super::keys::{key_at, layout_keys, present_keys, KEY_COUNT};
use super::Edit;

/// A distance in hundredths of a millimetre.
pub type Mm100 = u16;

/// Hundredths of a millimetre to millimetres, for rzproto.
pub fn to_mm(v: Mm100) -> f32 {
    v as f32 / 100.0
}

/// Millimetres from rzproto to hundredths, rounded.
pub fn from_mm(mm: f32) -> Mm100 {
    (mm as f64 * 100.0).round().clamp(0.0, u16::MAX as f64) as Mm100
}

/// A distance typed into a field, in hundredths of a millimetre: `1.5`,
/// `1,5` or `1.5 mm` (`MM` and `Mm` too), put on the slider's steps and
/// within its range. `None` for text that is no number.
pub fn typed_mm(text: &str, scale: super::Scale) -> Option<i32> {
    let text = text.trim();
    // The unit's two letters are ASCII: the cut is between characters.
    let unit = text
        .len()
        .checked_sub(2)
        .filter(|&at| text.as_bytes()[at..].eq_ignore_ascii_case(b"mm"));
    let number = unit.map_or(text, |at| &text[..at]).trim().replace(',', ".");
    let mm: f32 = number.parse().ok().filter(|mm: &f32| mm.is_finite())?;
    let step = scale.step.max(1);
    let n = (from_mm(mm.max(0.0)) as i32 + step / 2) / step * step;
    Some(n.clamp(scale.min, scale.max))
}

/// A distance as the window shows it: `1.2 mm`.
pub fn mm_text(v: Mm100) -> String {
    format!("{} mm", crate::i18n::decimal(&format_mm(to_mm(v))))
}

/// The id of key `index` for rzproto, 0 (no key) for an index that names
/// none.
pub fn key_id(index: usize) -> u8 {
    key_at(index).map_or(0, |k| k.id)
}

/// A key's rapid trigger: on or off, and how far the key goes down again
/// to press (`press`) and comes up to let go (`release`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rapid {
    pub on: bool,
    pub press: Mm100,
    pub release: Mm100,
}

impl Rapid {
    pub fn of(r: RapidTrigger) -> Rapid {
        Rapid {
            on: r.on,
            press: from_mm(r.press),
            release: from_mm(r.release),
        }
    }

    pub fn to_rzproto(self) -> RapidTrigger {
        RapidTrigger {
            on: self.on,
            press: to_mm(self.press),
            release: to_mm(self.release),
        }
    }
}

/// The settings of each key, by [`key_at`] index, each `None` until read
/// (or when the key has none).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PerKey {
    /// Where each key presses.
    pub actuation: Vec<Option<Mm100>>,
    pub rapid: Vec<Option<Rapid>>,
}

impl PerKey {
    /// No key read yet.
    pub fn unread() -> PerKey {
        PerKey {
            actuation: vec![None; KEY_COUNT],
            rapid: vec![None; KEY_COUNT],
        }
    }

    pub fn actuation(&self, i: usize) -> Option<Mm100> {
        self.actuation.get(i).copied().flatten()
    }

    pub fn rapid(&self, i: usize) -> Option<Rapid> {
        self.rapid.get(i).copied().flatten()
    }
}

/// The analog settings as the window shows them, for one onboard profile.
/// A setting is `None` until read.
#[derive(Clone, Debug, PartialEq)]
pub struct AnalogView {
    /// The entry's features; none without [`Cap::Analog`].
    pub features: AnalogMask,
    /// How the entry encodes key travel; `None` without [`Cap::Analog`].
    pub travel: Option<Scale>,
    /// The onboard profile the settings are read from and written to.
    pub profile: u8,
    /// The raw bottom dead zone levels the entry takes, shallow to deep:
    /// only these, not the numbers between them.
    pub levels: Option<&'static [u8]>,
    /// Where every key presses, as last set for all of them.
    pub actuation: Option<Mm100>,
    /// Rapid trigger, as last set for every key.
    pub rapid: Option<Rapid>,
    pub continuous: Option<bool>,
    pub snap_tap: Option<SnapTap>,
    pub dead_zone: Option<u8>,
    pub dual_key: Option<DualKey>,
    /// Each key's actuation and rapid trigger: read with the page, in
    /// chunks, after the rest.
    pub keys: Option<PerKey>,
}

impl Default for AnalogView {
    fn default() -> Self {
        AnalogView {
            features: AnalogMask::NONE,
            travel: None,
            profile: 1,
            levels: None,
            actuation: None,
            rapid: None,
            continuous: None,
            snap_tap: None,
            dead_zone: None,
            dual_key: None,
            keys: None,
        }
    }
}

impl AnalogView {
    /// Nothing read yet, with the features and travel of `cap`.
    pub fn new(cap: Option<&Cap>) -> AnalogView {
        match cap {
            Some(
                c @ Cap::Analog {
                    features,
                    dead_zone,
                    ..
                },
            ) => AnalogView {
                features: *features,
                levels: *dead_zone,
                travel: rzproto::cap::analog::scale_of(c),
                ..AnalogView::default()
            },
            _ => AnalogView::default(),
        }
    }

    /// The change to the `i`th of the entry's dead zone levels, once the
    /// dead zone was read.
    pub fn pick_dead_zone(&self, i: usize) -> Option<AnalogEdit> {
        self.dead_zone?;
        let level = *self.levels?.get(i)?;
        Some(AnalogEdit::DeadZone {
            profile: self.profile,
            level,
        })
    }

    /// Which of the entry's dead zone levels is set, by index; `None` for
    /// a level the entry does not list.
    pub fn dead_zone_index(&self) -> Option<usize> {
        let level = self.dead_zone?;
        self.levels?.iter().position(|&l| l == level)
    }

    pub fn has(&self, f: AnalogMask) -> bool {
        self.features.contains(f)
    }

    /// Whether the board is set key by key (actuation or rapid trigger):
    /// those are read with the page.
    pub fn per_key(&self) -> bool {
        self.has(AnalogMask::ACTUATION) || self.has(AnalogMask::RAPID_TRIGGER)
    }

    /// Whether the board sets every key at once (third generation): the
    /// first generation keeps each key's actuation in its key record.
    pub fn sets_all(&self) -> bool {
        matches!(self.travel, Some(Scale::TwoByte { .. } | Scale::OneByte))
    }

    /// The points a key presses at, and the rapid-trigger sensitivities,
    /// in hundredths of a millimetre: the entry's travel.
    pub fn range(&self) -> Option<(Mm100, Mm100)> {
        let (lo, hi) = self.travel?.range();
        Some((from_mm(lo), from_mm(hi)))
    }

    /// Whether any setting was read.
    pub fn any_read(&self) -> bool {
        self.actuation.is_some()
            || self.rapid.is_some()
            || self.continuous.is_some()
            || self.snap_tap.is_some()
            || self.dead_zone.is_some()
            || self.dual_key.is_some()
            || self.keys.is_some()
    }
}

/// One analog change, on onboard profile `profile`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AnalogEdit {
    /// Where keys press: every key (`all`) first, then the keys listed
    /// (by [`key_at`] index).
    Actuation {
        profile: u8,
        all: Option<Mm100>,
        keys: Vec<(usize, Mm100)>,
    },
    /// Rapid trigger, the same way.
    Rapid {
        profile: u8,
        all: Option<Rapid>,
        keys: Vec<(usize, Rapid)>,
    },
    Continuous {
        profile: u8,
        on: bool,
    },
    SnapTap {
        profile: u8,
        v: SnapTap,
    },
    DeadZone {
        profile: u8,
        level: u8,
    },
    DualKey {
        profile: u8,
        v: DualKey,
    },
}

/// rzproto's numbers for the analog settings, in the selector its
/// write-after-read rule uses (`feature << 16 | profile << 8 | key`).
const ACTUATION: u32 = 1;
const RAPID: u32 = 2;
const CONTINUOUS: u32 = 3;
const SNAP_TAP: u32 = 4;
const DEAD_ZONE: u32 = 6;
const DUAL_KEY: u32 = 7;

/// A value for every key (when set), then values for some keys, by index.
type Values<T> = (Option<T>, Vec<(usize, T)>);

/// The values of `all` and `keys` from `cur` and `each`: what undoes a
/// change to every key (`all` set) or to some keys. `None` when a value
/// it needs was not read.
fn current_of<T: Copy + PartialEq>(
    all: Option<T>,
    keys: &[(usize, T)],
    cur: Option<T>,
    each: Option<&Vec<Option<T>>>,
) -> Option<Values<T>> {
    let at = |i: usize| each.and_then(|e| e.get(i).copied().flatten());
    if all.is_some() {
        let cur = cur?;
        // The keys that differ from every key's value, in key order.
        let differ = each
            .map(|e| {
                e.iter()
                    .enumerate()
                    .filter_map(|(i, v)| Some((i, (*v)?)))
                    .filter(|&(_, v)| v != cur)
                    .collect()
            })
            .unwrap_or_default();
        return Some((Some(cur), differ));
    }
    let keys = keys
        .iter()
        .map(|&(i, _)| at(i).map(|c| (i, c)))
        .collect::<Option<Vec<_>>>()?;
    Some((None, keys))
}

/// Puts `all`, then `keys`, into the values read.
fn set_each<T: Copy>(all: Option<T>, keys: &[(usize, T)], each: &mut [Option<T>]) {
    if let Some(a) = all {
        for v in each.iter_mut().flatten() {
            *v = a;
        }
    }
    for &(i, k) in keys {
        if let Some(Some(v)) = each.get_mut(i) {
            *v = k;
        }
    }
}

impl AnalogEdit {
    pub fn profile(&self) -> u8 {
        match *self {
            AnalogEdit::Actuation { profile, .. }
            | AnalogEdit::Rapid { profile, .. }
            | AnalogEdit::Continuous { profile, .. }
            | AnalogEdit::SnapTap { profile, .. }
            | AnalogEdit::DeadZone { profile, .. }
            | AnalogEdit::DualKey { profile, .. } => profile,
        }
    }

    /// The setting it changes, as rzproto names them: a change to every
    /// key names rzproto's `ALL_KEYS`, one to some keys the first.
    pub fn key(&self) -> SettingKey {
        let one = |all: bool, first: Option<usize>| {
            if all {
                rzproto::cap::analog::ALL_KEYS
            } else {
                first.map_or(0, key_id)
            }
        };
        let (feature, key) = match self {
            AnalogEdit::Actuation { all, keys, .. } => {
                (ACTUATION, one(all.is_some(), keys.first().map(|k| k.0)))
            }
            AnalogEdit::Rapid { all, keys, .. } => {
                (RAPID, one(all.is_some(), keys.first().map(|k| k.0)))
            }
            AnalogEdit::Continuous { .. } => (CONTINUOUS, 0),
            AnalogEdit::SnapTap { .. } => (SNAP_TAP, 0),
            AnalogEdit::DeadZone { .. } => (DEAD_ZONE, 0),
            AnalogEdit::DualKey { .. } => (DUAL_KEY, 0),
        };
        SettingKey::new(
            CapKind::Analog,
            feature << 16 | (self.profile() as u32) << 8 | key as u32,
        )
    }

    /// Puts this change, written, into keys being read from `profile`: a
    /// key read before the write would show its old value. Keys not read
    /// yet are left alone.
    pub fn patch(&self, keys: &mut PerKey, profile: u8) {
        if self.profile() != profile {
            return;
        }
        match self {
            AnalogEdit::Actuation { all, keys: k, .. } => set_each(*all, k, &mut keys.actuation),
            AnalogEdit::Rapid { all, keys: k, .. } => set_each(*all, k, &mut keys.rapid),
            _ => {}
        }
    }
}

impl Edit for AnalogEdit {
    type Target = AnalogView;

    fn apply(&self, v: &mut AnalogView) {
        if self.profile() != v.profile {
            return;
        }
        match self {
            AnalogEdit::Actuation { all, .. } => {
                if let (Some(a), Some(cur)) = (all, v.actuation.as_mut()) {
                    *cur = *a;
                }
            }
            AnalogEdit::Rapid { all, .. } => {
                if let (Some(a), Some(cur)) = (all, v.rapid.as_mut()) {
                    *cur = *a;
                }
            }
            AnalogEdit::Continuous { on, .. } => {
                if let Some(c) = v.continuous.as_mut() {
                    *c = *on;
                }
            }
            AnalogEdit::SnapTap { v: new, .. } => {
                if let Some(c) = v.snap_tap.as_mut() {
                    *c = new.clone();
                }
            }
            AnalogEdit::DeadZone { level, .. } => {
                if let Some(c) = v.dead_zone.as_mut() {
                    *c = *level;
                }
            }
            AnalogEdit::DualKey { v: new, .. } => {
                if let Some(c) = v.dual_key.as_mut() {
                    *c = new.clone();
                }
            }
        }
        let profile = v.profile;
        if let Some(keys) = v.keys.as_mut() {
            self.patch(keys, profile);
        }
    }

    /// Unread, or for another profile: `self`, so there is nothing to
    /// change or undo.
    fn current(&self, v: &AnalogView) -> AnalogEdit {
        if self.profile() != v.profile {
            return self.clone();
        }
        let profile = v.profile;
        let each = v.keys.as_ref();
        let current = match self {
            AnalogEdit::Actuation { all, keys, .. } => {
                current_of(*all, keys, v.actuation, each.map(|k| &k.actuation))
                    .map(|(all, keys)| AnalogEdit::Actuation { profile, all, keys })
            }
            AnalogEdit::Rapid { all, keys, .. } => {
                current_of(*all, keys, v.rapid, each.map(|k| &k.rapid))
                    .map(|(all, keys)| AnalogEdit::Rapid { profile, all, keys })
            }
            AnalogEdit::Continuous { .. } => v
                .continuous
                .map(|on| AnalogEdit::Continuous { profile, on }),
            AnalogEdit::SnapTap { .. } => v
                .snap_tap
                .clone()
                .map(|v| AnalogEdit::SnapTap { profile, v }),
            AnalogEdit::DeadZone { .. } => v
                .dead_zone
                .map(|level| AnalogEdit::DeadZone { profile, level }),
            AnalogEdit::DualKey { .. } => v
                .dual_key
                .clone()
                .map(|v| AnalogEdit::DualKey { profile, v }),
        };
        current.unwrap_or_else(|| self.clone())
    }
}

/// A millimetre slider of the Analog page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slider {
    /// Every key's actuation point.
    All,
    /// The selected key's actuation point.
    Key,
    RapidPressAll,
    RapidReleaseAll,
    RapidPressKey,
    RapidReleaseKey,
}

impl AnalogView {
    /// The sliders' range: the entry's travel, in steps of 0.1 mm.
    pub fn scale(&self) -> super::Scale {
        match self.range() {
            Some((lo, hi)) => super::Scale {
                min: lo as i32,
                max: hi as i32,
                step: 10,
                log: false,
            },
            None => super::Scale::linear(0, 0),
        }
    }

    /// Rapid trigger `r` switched on or off, its sensitivities moved into
    /// the entry's travel: a board may hold values it was never given (0),
    /// which rzproto does not write.
    pub fn rapid_toggled(&self, r: Rapid) -> Rapid {
        let (lo, hi) = self.range().unwrap_or((0, Mm100::MAX));
        Rapid {
            on: !r.on,
            press: r.press.clamp(lo, hi),
            release: r.release.clamp(lo, hi),
        }
    }

    /// What `slider` shows, with key `key` selected; `None` until read.
    pub fn slider(&self, key: usize, slider: Slider) -> Option<Mm100> {
        let each = self.keys.as_ref();
        match slider {
            Slider::All => self.actuation,
            Slider::Key => each?.actuation(key),
            Slider::RapidPressAll => self.rapid.map(|r| r.press),
            Slider::RapidReleaseAll => self.rapid.map(|r| r.release),
            Slider::RapidPressKey => each?.rapid(key).map(|r| r.press),
            Slider::RapidReleaseKey => each?.rapid(key).map(|r| r.release),
        }
    }

    /// The change `slider` makes when set to `n`, with key `key`
    /// selected; `None` for a value not read.
    pub fn slider_edit(&self, key: usize, slider: Slider, n: Mm100) -> Option<AnalogEdit> {
        let profile = self.profile;
        let all = |r: Rapid| AnalogEdit::Rapid {
            profile,
            all: Some(r),
            keys: Vec::new(),
        };
        let one = |r: Rapid| AnalogEdit::Rapid {
            profile,
            all: None,
            keys: vec![(key, r)],
        };
        let key_rapid = || self.keys.as_ref()?.rapid(key);
        Some(match slider {
            Slider::All => AnalogEdit::Actuation {
                profile,
                all: Some(n),
                keys: Vec::new(),
            },
            Slider::Key => AnalogEdit::Actuation {
                profile,
                all: None,
                keys: vec![(key, n)],
            },
            Slider::RapidPressAll => all(Rapid {
                press: n,
                ..self.rapid?
            }),
            Slider::RapidReleaseAll => all(Rapid {
                release: n,
                ..self.rapid?
            }),
            Slider::RapidPressKey => one(Rapid {
                press: n,
                ..key_rapid()?
            }),
            Slider::RapidReleaseKey => one(Rapid {
                release: n,
                ..key_rapid()?
            }),
        })
    }
}

/// The firmware ids of the keys a board has, for Snap Tap and dual-key
/// priority: the keys of its layout (any, while it is not known).
pub fn board_ids(
    info: &DeviceInfo,
    edition: Option<(u8, u8)>,
    layout: Option<KbdLayout>,
) -> Vec<u8> {
    let keys = match layout {
        Some(l) => present_keys(info, edition, l),
        None => layout_keys(KbdLayout::Iso),
    };
    keys.into_iter().map(key_id).filter(|&id| id != 0).collect()
}

/// The firmware id of a key of [`Key::ALL`], by name.
fn id_of(name: &str) -> Option<u8> {
    Key::ALL.iter().find(|k| k.name == name).map(|k| k.id)
}

/// The first of the keys named `wanted` that `board` has and `taken`
/// lacks, else the first such key of `board`.
pub fn first_free(board: &[u8], wanted: &[&str], taken: &[u8]) -> Option<u8> {
    let free = |id: &u8| !taken.contains(id);
    wanted
        .iter()
        .filter_map(|name| id_of(name))
        .find(|id| board.contains(id) && free(id))
        .or_else(|| board.iter().copied().find(free))
}

/// The ids Snap Tap's pairs use, but the slot `skip` (pair, second key).
pub fn snap_ids(st: &SnapTap, skip: Option<(usize, bool)>) -> Vec<u8> {
    let mut ids = Vec::new();
    for (n, p) in st.pairs.iter().enumerate() {
        if skip != Some((n, false)) {
            ids.push(p.first);
        }
        if skip != Some((n, true)) {
            ids.push(p.second);
        }
    }
    ids
}

/// Snap Tap switched on or off. On with no pair is not a setting
/// rzproto writes: `None` then.
pub fn snap_toggled(st: &SnapTap) -> Option<SnapTap> {
    (st.on || !st.pairs.is_empty()).then(|| SnapTap {
        on: !st.on,
        ..st.clone()
    })
}

/// Snap Tap with a pair more, of keys `board` has and no pair uses (A
/// and D if free), the last key pressed winning; `None` when it has
/// [`MAX_PAIRS`] or no two keys are free.
pub fn snap_with_pair(st: &SnapTap, board: &[u8]) -> Option<SnapTap> {
    if st.pairs.len() >= MAX_PAIRS {
        return None;
    }
    let mut taken = snap_ids(st, None);
    let first = first_free(board, &["a", "left"], &taken)?;
    taken.push(first);
    let second = first_free(board, &["d", "right"], &taken)?;
    let mut new = st.clone();
    new.pairs.push(SnapPair {
        first,
        second,
        mode: SnapMode::Last,
    });
    Some(new)
}

/// Snap Tap without pair `n`; off when none is left.
pub fn snap_without(st: &SnapTap, n: usize) -> Option<SnapTap> {
    if n >= st.pairs.len() {
        return None;
    }
    let mut new = st.clone();
    new.pairs.remove(n);
    new.on &= !new.pairs.is_empty();
    Some(new)
}

/// Dual-key priority with a key more that `board` has (W, A, S, D first);
/// `None` when it has [`MAX_PAIRS`] or no key is free.
pub fn dual_with_key(d: &DualKey, board: &[u8]) -> Option<DualKey> {
    if d.keys.len() >= MAX_PAIRS {
        return None;
    }
    let mut new = d.clone();
    new.keys
        .push(first_free(board, &["w", "a", "s", "d"], &d.keys)?);
    Some(new)
}

/// Dual-key priority without its key `n`.
pub fn dual_without(d: &DualKey, n: usize) -> Option<DualKey> {
    if n >= d.keys.len() {
        return None;
    }
    let mut new = d.clone();
    new.keys.remove(n);
    Some(new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::History;
    use rzproto::cap::analog::{SnapMode, SnapPair};

    fn entry(pid: u16) -> &'static rzproto::catalog::DeviceInfo {
        rzproto::catalog::by_pid(pid).unwrap()
    }

    fn cap(pid: u16) -> Option<&'static Cap> {
        entry(pid).caps.iter().find(|c| c.kind() == CapKind::Analog)
    }

    /// The Huntsman V3 Pro with everything read: every key at 1.5 mm,
    /// key 3 at 2.0 mm, rapid trigger off.
    fn view() -> AnalogView {
        let mut v = AnalogView::new(cap(0x02a6));
        v.actuation = Some(150);
        let off = Rapid {
            on: false,
            press: 30,
            release: 30,
        };
        v.rapid = Some(off);
        v.continuous = Some(false);
        let mut k = PerKey::unread();
        for i in [0, 1, 2, 3, 5] {
            k.actuation[i] = Some(150);
            k.rapid[i] = Some(off);
        }
        k.actuation[3] = Some(200);
        v.keys = Some(k);
        v
    }

    fn act(all: Option<Mm100>, keys: &[(usize, Mm100)]) -> AnalogEdit {
        AnalogEdit::Actuation {
            profile: 1,
            all,
            keys: keys.to_vec(),
        }
    }

    #[test]
    fn features_and_ranges_come_from_the_entry() {
        let v = AnalogView::new(cap(0x02a6));
        assert!(v.per_key() && v.sets_all());
        assert!(v.has(AnalogMask::RAPID_TRIGGER));
        assert_eq!(v.range(), Some((10, 400)), "0.1 to 4.0 mm");
        assert!(!v.any_read());
        // The low-profile board goes 2.8 mm deep.
        assert_eq!(AnalogView::new(cap(0x02e6)).range(), Some((10, 280)));
        // The first generation: 1.5 to 3.6 mm, key by key.
        let v1 = entry(0x0266);
        let v = AnalogView::new(v1.caps.iter().find(|c| c.kind() == CapKind::Analog));
        assert_eq!(v.travel, Some(Scale::V1));
        assert!(v.per_key() && !v.sets_all());
        assert_eq!(v.range(), Some((150, 360)));
        // No analog keys.
        let v = AnalogView::new(None);
        assert_eq!((v.features, v.range()), (AnalogMask::NONE, None));
        assert!(!v.per_key());
        let _guard = crate::i18n::lock_lang();
        crate::i18n::set(crate::i18n::Lang::En);
        assert_eq!(mm_text(120), "1.2 mm");
        assert_eq!(from_mm(1.2), 120);
        assert_eq!(from_mm(to_mm(35)), 35);
    }

    #[test]
    fn every_key_at_once_is_undone_key_by_key() {
        let mut v = view();
        let mut h = History::<AnalogEdit>::default();
        let w = h.apply(&mut v, act(Some(120), &[])).unwrap();
        // The undo sets every key back, then the one that differed.
        assert_eq!(w.before, act(Some(150), &[(3, 200)]));
        assert_eq!(v.actuation, Some(120));
        let k = v.keys.as_ref().unwrap();
        assert_eq!(k.actuation(3), Some(120));
        assert_eq!(k.actuation(5), Some(120));
        assert_eq!(k.actuation(4), None, "not read: stays so");
        let w = h.undo(&mut v).unwrap();
        assert_eq!(w.change, act(Some(150), &[(3, 200)]));
        assert_eq!(v, view());
        h.redo(&mut v);
        assert_eq!(v.keys.as_ref().unwrap().actuation(3), Some(120));
        // The same value on every key: nothing to write.
        let mut v = view();
        v.keys.as_mut().unwrap().actuation[3] = Some(150);
        assert_eq!(h.apply(&mut v, act(Some(150), &[])), None);
    }

    #[test]
    fn one_key_at_a_time() {
        let mut v = view();
        let mut h = History::<AnalogEdit>::default();
        let w = h.apply(&mut v, act(None, &[(1, 250)])).unwrap();
        assert_eq!(w.before, act(None, &[(1, 150)]));
        assert_eq!(v.actuation, Some(150), "every key's value stays");
        assert_eq!(v.keys.as_ref().unwrap().actuation(1), Some(250));
        // A key not read, or another profile: nothing changes.
        assert_eq!(h.apply(&mut v, act(None, &[(4, 250)])), None);
        let other = AnalogEdit::Actuation {
            profile: 2,
            all: None,
            keys: vec![(1, 300)],
        };
        assert_eq!(h.apply(&mut v, other), None);
        // Rapid trigger on one key.
        let on = Rapid {
            on: true,
            press: 20,
            release: 40,
        };
        let r = AnalogEdit::Rapid {
            profile: 1,
            all: None,
            keys: vec![(2, on)],
        };
        h.apply(&mut v, r).unwrap();
        assert_eq!(v.keys.as_ref().unwrap().rapid(2), Some(on));
        assert!(!v.rapid.unwrap().on);
        h.undo(&mut v);
        assert!(!v.keys.as_ref().unwrap().rapid(2).unwrap().on);
    }

    #[test]
    fn dead_zone_offers_only_the_listed_levels() {
        let mut v = AnalogView::new(cap(0x02e4));
        assert_eq!(v.levels, Some(&[3u8, 5, 8][..]));
        assert_eq!(v.pick_dead_zone(0), None, "unread");
        v.dead_zone = Some(5);
        assert_eq!(v.dead_zone_index(), Some(1));
        let picked: Vec<u8> = (0..4)
            .filter_map(|i| match v.pick_dead_zone(i) {
                Some(AnalogEdit::DeadZone { level, .. }) => Some(level),
                _ => None,
            })
            .collect();
        assert_eq!(picked, [3, 5, 8]);
        // A level read from the board that the entry does not list is
        // shown as none of them.
        v.dead_zone = Some(4);
        assert_eq!(v.dead_zone_index(), None);
        let lp = AnalogView::new(cap(0x02e6));
        assert_eq!(lp.levels, Some(&[10u8, 12, 14][..]));
    }

    #[test]
    fn unread_settings_change_nothing() {
        let mut v = AnalogView::new(cap(0x02a6));
        let mut h = History::<AnalogEdit>::default();
        assert_eq!(h.apply(&mut v, act(Some(120), &[])), None);
        assert_eq!(h.apply(&mut v, act(None, &[(1, 120)])), None);
        let dz = AnalogEdit::DeadZone {
            profile: 1,
            level: 8,
        };
        assert_eq!(h.apply(&mut v, dz.clone()), None);
        v.dead_zone = Some(5);
        let w = h.apply(&mut v, dz).unwrap();
        assert_eq!(
            w.before,
            AnalogEdit::DeadZone {
                profile: 1,
                level: 5
            }
        );
        assert_eq!(v.dead_zone, Some(8));
    }

    #[test]
    fn snap_tap_and_dual_keys() {
        let mut v = view();
        v.snap_tap = Some(SnapTap::default());
        v.dual_key = Some(DualKey::default());
        let mut h = History::<AnalogEdit>::default();
        let pairs = SnapTap {
            on: true,
            pairs: vec![SnapPair {
                first: 31,
                second: 33,
                mode: SnapMode::Last,
            }],
        };
        let e = AnalogEdit::SnapTap {
            profile: 1,
            v: pairs.clone(),
        };
        h.apply(&mut v, e).unwrap();
        assert_eq!(v.snap_tap, Some(pairs));
        let d = AnalogEdit::DualKey {
            profile: 1,
            v: DualKey {
                on: true,
                keys: vec![17],
            },
        };
        h.apply(&mut v, d).unwrap();
        h.undo(&mut v);
        assert_eq!(v.dual_key, Some(DualKey::default()));
        h.undo(&mut v);
        assert_eq!(v.snap_tap, Some(SnapTap::default()));
    }

    #[test]
    fn writes_patch_keys_being_read() {
        let mut k = PerKey::unread();
        k.actuation[1] = Some(150);
        k.actuation[2] = Some(200);
        act(Some(100), &[(2, 300)]).patch(&mut k, 1);
        assert_eq!(k.actuation(1), Some(100));
        assert_eq!(k.actuation(2), Some(300));
        assert_eq!(k.actuation(3), None, "read later");
        // Another profile: nothing changes.
        act(Some(50), &[]).patch(&mut k, 2);
        assert_eq!(k.actuation(1), Some(100));
        // Out of range: ignored.
        act(None, &[(KEY_COUNT + 5, 50)]).patch(&mut k, 1);
    }

    #[test]
    fn keys_are_rzprotos_selectors() {
        let all = act(Some(100), &[]).key();
        assert_eq!(all.kind, CapKind::Analog);
        assert_ne!(all, act(None, &[(1, 100)]).key());
        let d = AnalogEdit::DeadZone {
            profile: 2,
            level: 3,
        };
        assert_ne!(
            d.key(),
            AnalogEdit::DeadZone {
                profile: 1,
                level: 3
            }
            .key()
        );
    }

    fn id(name: &str) -> u8 {
        id_of(name).unwrap()
    }

    #[test]
    fn sliders_make_changes() {
        let mut v = view();
        let on = Rapid {
            on: true,
            press: 10,
            release: 20,
        };
        v.keys.as_mut().unwrap().rapid[2] = Some(on);
        assert_eq!(v.slider(3, Slider::Key), Some(200));
        assert_eq!(v.slider(4, Slider::Key), None, "not read");
        assert_eq!(v.slider(2, Slider::RapidReleaseKey), Some(20));
        assert_eq!(v.slider(0, Slider::RapidPressAll), Some(30));
        assert_eq!(
            v.slider_edit(2, Slider::RapidPressKey, 50),
            Some(AnalogEdit::Rapid {
                profile: 1,
                all: None,
                keys: vec![(2, Rapid { press: 50, ..on })],
            })
        );
        assert_eq!(
            v.slider_edit(2, Slider::All, 120),
            Some(act(Some(120), &[]))
        );
        assert_eq!(
            v.slider_edit(9, Slider::Key, 120),
            Some(act(None, &[(9, 120)])),
            "an edit History drops: the key was not read"
        );
        assert_eq!(v.slider_edit(4, Slider::RapidPressKey, 50), None);
        let blank = Rapid {
            on: false,
            press: 0,
            release: 500,
        };
        assert_eq!(
            v.rapid_toggled(blank),
            Rapid {
                on: true,
                press: 10,
                release: 400
            }
        );
        let sc = v.scale();
        assert_eq!((sc.min, sc.max, sc.step), (10, 400, 10));
        assert_eq!(sc.value(sc.pos(123)), 120, "0.1 mm steps");
        assert_eq!(AnalogView::default().scale().max, 0);
        v.rapid = None;
        assert_eq!(v.slider_edit(0, Slider::RapidReleaseAll, 50), None);
    }

    #[test]
    fn new_pairs_and_keys_avoid_keys_in_use() {
        let h = entry(0x02a6);
        let board = board_ids(h, Some((1, 0)), Some(KbdLayout::Ansi));
        assert!(board.contains(&id("a")) && board.contains(&id("w")));
        let st = snap_with_pair(&SnapTap::default(), &board).unwrap();
        assert_eq!((st.pairs[0].first, st.pairs[0].second), (id("a"), id("d")));
        assert_eq!(st.pairs[0].mode, SnapMode::Last);
        assert!(!st.on, "added off, as it was");
        let st = snap_with_pair(&st, &board).unwrap();
        assert_eq!(
            (st.pairs[1].first, st.pairs[1].second),
            (id("left"), id("right"))
        );
        let st = snap_with_pair(&st, &board).unwrap();
        let st = snap_with_pair(&st, &board).unwrap();
        let mut ids = snap_ids(&st, None);
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 8, "no key twice");
        assert_eq!(snap_with_pair(&st, &board), None, "four at most");
        assert_eq!(snap_ids(&st, Some((0, true))).len(), 7);
        // Switching on needs a pair; removing the last one turns it off.
        assert_eq!(snap_toggled(&SnapTap::default()), None);
        let mut one = snap_with_pair(&SnapTap::default(), &board).unwrap();
        one = snap_toggled(&one).unwrap();
        assert!(one.on);
        assert_eq!(snap_without(&one, 0), Some(SnapTap::default()));
        assert_eq!(snap_without(&one, 1), None);
        // Dual-key priority.
        let d = dual_with_key(&DualKey::default(), &board).unwrap();
        assert_eq!(d.keys, [id("w")]);
        let d = dual_with_key(&d, &board).unwrap();
        assert_eq!(d.keys, [id("w"), id("a")]);
        assert_eq!(dual_without(&d, 0).unwrap().keys, [id("a")]);
        assert_eq!(dual_without(&d, 5), None);
        // A board without the keys asked for: its first free ones.
        assert_eq!(first_free(&[7, 9], &["w"], &[7]), Some(9));
        assert_eq!(first_free(&[7], &["w"], &[7]), None);
    }

    #[test]
    fn typed_millimetres_land_on_the_sliders_steps() {
        let scale = crate::model::Scale {
            min: 10,
            max: 400,
            step: 10,
            log: false,
        };
        assert_eq!(typed_mm("1.5", scale), Some(150));
        assert_eq!(typed_mm(" 1,5 mm ", scale), Some(150));
        assert_eq!(typed_mm("1.5 MM", scale), Some(150));
        assert_eq!(typed_mm("1.5Mm", scale), Some(150));
        assert_eq!(typed_mm("mm", scale), None);
        assert_eq!(typed_mm("1.5 \u{b5}m", scale), None);
        assert_eq!(typed_mm("1.26", scale), Some(130));
        assert_eq!(typed_mm("0", scale), Some(10), "not under the range");
        assert_eq!(typed_mm("9", scale), Some(400), "not over it");
        assert_eq!(typed_mm("-2", scale), Some(10));
        assert_eq!(typed_mm("abc", scale), None);
        assert_eq!(typed_mm("", scale), None);
        assert_eq!(typed_mm("inf", scale), None);
    }
}
