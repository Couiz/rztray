//! Key assignments ([`Cap::Keys`]): the action of each key of an onboard
//! profile, on the normal and the Hypershift layer. Keys are read on first
//! use and in chunks (200-odd reads, or 8 keys a request on boards that
//! read with `02/9e`), so the map arrives after the rest.
//!
//! Keys are numbered by their index in [`Key::ALL`], then the keypad keys
//! ([`KEYPAD_KEYS`]) after them: [`key_at`].

use rzproto::cap::keys::{layout_key_ids, KEYPAD_KEYS};
use rzproto::catalog::gen::keysets;
use rzproto::catalog::{Cap, Category, DeviceInfo};
use rzproto::{Action, KbdLayout, Key, Layer, SettingKey};

use super::{modifier_bit, scan_to_usage, Edit};
use crate::kbdpics::{self, Input, Picture, Shape};

/// How many keys the window can name: [`Key::ALL`], then [`KEYPAD_KEYS`].
pub const KEY_COUNT: usize = Key::ALL.len() + KEYPAD_KEYS.len();

/// `[layer][key]`, keys by [`key_at`] index, each `None` until read (keys
/// the layout lacks are never read).
pub type KeyMap = [Vec<Option<Action>>; 2];

/// The keys as the window shows them.
#[derive(Clone, Debug, PartialEq)]
pub struct KeysView {
    /// The layers the entry has (1 or 2); 0 without [`Cap::Keys`].
    pub layers: u8,
    /// The onboard profile in use; the keys shown and edited are its.
    pub profile: u8,
    /// `None` until the key read starts delivering.
    pub map: Option<KeyMap>,
}

impl Default for KeysView {
    fn default() -> Self {
        KeysView {
            layers: 0,
            profile: 1,
            map: None,
        }
    }
}

impl KeysView {
    /// Nothing read yet, for `cap`, or no keys for other capabilities.
    pub fn new(cap: Option<&Cap>) -> KeysView {
        match cap {
            Some(&Cap::Keys { layers, .. }) => KeysView {
                layers: layers.clamp(1, 2),
                ..KeysView::default()
            },
            _ => KeysView::default(),
        }
    }

    /// The action of key `index` on `layer`, when read.
    pub fn get(&self, layer: Layer, index: usize) -> Option<&Action> {
        self.map.as_ref()?[layer as usize].get(index)?.as_ref()
    }

    /// Whether the keys of the profile in use have been read.
    pub fn read(&self) -> bool {
        self.map.is_some()
    }
}

/// A map with no key read yet.
pub fn unread_map() -> KeyMap {
    std::array::from_fn(|_| vec![None; KEY_COUNT])
}

/// The key of index `i`: one of [`Key::ALL`], then of [`KEYPAD_KEYS`].
pub fn key_at(i: usize) -> Option<Key> {
    Key::ALL
        .get(i)
        .or_else(|| KEYPAD_KEYS.get(i.checked_sub(Key::ALL.len())?))
        .copied()
}

/// The index of the key with firmware id `id`; the keypad keys only on a
/// keypad (keyboards do not use their ids for them).
pub fn index_of_id(id: u8, keypad: bool) -> Option<usize> {
    if let Some(i) = Key::ALL.iter().position(|k| k.id == id) {
        return Some(i);
    }
    let i = KEYPAD_KEYS.iter().position(|k| k.id == id)?;
    keypad.then_some(Key::ALL.len() + i)
}

/// What key `i` does out of the box: its own key for the keys of
/// [`Key::ALL`], Hypershift for a keypad's Hypershift key. `None` for the
/// other keypad keys, whose defaults are not known.
pub fn home(i: usize) -> Option<Action> {
    if i < Key::ALL.len() {
        return Some(Key::ALL[i].default_action());
    }
    (key_at(i)?.name == "fn").then_some(Action::Hypershift)
}

/// Whether the device is a keypad: its key mapping is a keypad's, or the
/// catalog files it as one (the Tartarus Pro, whose keys are not mapped).
pub fn is_keypad(info: &DeviceInfo) -> bool {
    info.category == Category::Keypad || info.has(|c| matches!(c, Cap::Keys { keypad: true, .. }))
}

/// The keys of [`Key::ALL`] the layout has, by index.
pub fn layout_keys(layout: KbdLayout) -> Vec<usize> {
    (0..Key::ALL.len())
        .filter(|i| layout.has(Key::ALL[*i]))
        .collect()
}

/// Whether a keyboard product keeps its hand-drawn picture
/// ([`crate::kbdmap`]): the BlackWidow V3 Pro. Other keyboards draw from
/// the generated pictures ([`crate::kbdpics`]), laid out by our templates.
pub fn hand_drawn(product: u16) -> bool {
    product == rzproto::KBD_PID_WIRED
}

/// The generated picture of a keyboard or keypad, for the `[layout code,
/// edition]` it reported (`00/86`). A keypad has one layout, whatever it
/// reports: its first picture.
pub fn picture(info: &DeviceInfo, edition: (u8, u8)) -> Option<&'static Picture> {
    let product = info.product;
    if hand_drawn(product) {
        return None;
    }
    kbdpics::picture(product, edition.1, edition.0).or_else(|| {
        if !is_keypad(info) {
            return None;
        }
        let layout = kbdpics::layouts(product, edition.1)
            .chain(kbdpics::layouts(product, 0))
            .next()?;
        kbdpics::picture(product, edition.1, layout)
    })
}

/// The catalog's key set (firmware ids) for what `00/86` reported, as
/// `rzproto::cap::keys::device_keys` picks it: a keypad without one for
/// its layout takes its product's first.
pub fn key_set(info: &DeviceInfo, edition: Option<(u8, u8)>) -> Option<&'static [u8]> {
    let product = info.product;
    if let Some(ids) = edition.and_then(|(layout, ed)| layout_key_ids(product, ed, layout)) {
        return Some(ids);
    }
    if !is_keypad(info) {
        return None;
    }
    let &(.., set) = keysets::INDEX.iter().find(|&&(p, ..)| p == product)?;
    Some(keysets::KEY_SETS[set as usize])
}

/// The keys a keyboard or keypad has, by [`key_at`] index: the ones to
/// read. The BlackWidow V3 Pro: the keys of its layout, as before. Others:
/// the catalog's key set for the layout and edition `00/86` reported, else
/// the keys on their picture, else the keys of the layout.
pub fn present_keys(info: &DeviceInfo, edition: Option<(u8, u8)>, layout: KbdLayout) -> Vec<usize> {
    if hand_drawn(info.product) {
        return layout_keys(layout);
    }
    let keypad = is_keypad(info);
    let mut keys: Vec<usize> = match key_set(info, edition) {
        Some(ids) => ids
            .iter()
            .filter_map(|&id| index_of_id(id, keypad))
            .collect(),
        None => match edition.and_then(|e| picture(info, e)) {
            Some(p) => p
                .keys
                .iter()
                .filter_map(|k| picture_key_index(p, &[], k.input))
                .collect(),
            None => return layout_keys(layout),
        },
    };
    keys.sort_unstable();
    keys.dedup();
    keys
}

/// The key of [`Key::ALL`] a picture's key is, by index: matched by the
/// HID usage its scan code types. `None` for keys the firmware cannot
/// remap and keys Windows does not see (macro keys, Fn).
pub fn key_index(input: Input) -> Option<usize> {
    let Input::Scan(code) = input else {
        return None;
    };
    let (scan, prefix) = (code as u8, code >> 8);
    let usage = match (prefix, scan) {
        // The catalog's plain 0x45 is Num Lock (Pause is E1 1D 45), where
        // Windows input reports Num Lock extended.
        (0, 0x45) => 0x53,
        // The Japanese and Korean keys.
        (0, 0x73) => 0x87,
        (0, 0x70) => 0x88,
        (0, 0x7d) => 0x89,
        (0, 0x79) => 0x8a,
        (0, 0x7b) => 0x8b,
        (0, 0xf2) => 0x90,
        (0, 0xf1) => 0x91,
        _ => match prefix {
            0 | 0xe0 => {
                let extended = prefix == 0xe0;
                match modifier_bit(scan, extended) {
                    // Left Ctrl is usage 0xe0, then one per modifier bit.
                    Some(bit) => 0xe0 + bit.trailing_zeros() as u8,
                    None => scan_to_usage(scan, extended)?,
                }
            }
            // Pause: E1 1D 45.
            0xe1 if scan == 0x1d => 0x48,
            _ => return None,
        },
    };
    Key::ALL.iter().position(|k| k.usage == usage)
}

/// [`key_index`] for a key of `pic` on a board with the keys `present`
/// ([`present_keys`]). Scan code 0x2B is one of two keys: the one the
/// board's key set has (the firmware's id for it), else the backslash
/// above Enter on ANSI boards and the key left of Enter on the others.
pub fn picture_key_index(pic: &Picture, present: &[usize], input: Input) -> Option<usize> {
    if input == Input::Scan(0x2b) {
        let by_name = |name: &str| Key::ALL.iter().position(|k| k.name == name);
        let (backslash, hash) = (by_name("backslash")?, by_name("non-us-hash")?);
        return Some(
            match (present.contains(&backslash), present.contains(&hash)) {
                (true, false) => backslash,
                (false, true) => hash,
                _ if pic.shape == Shape::Ansi => backslash,
                _ => hash,
            },
        );
    }
    key_index(input)
}

/// One key assignment, on onboard profile `profile`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyEdit {
    pub profile: u8,
    pub layer: Layer,
    /// The key, by [`key_at`] index.
    pub index: usize,
    pub action: Action,
}

impl KeyEdit {
    /// The same selector rzproto's write-after-read rule uses.
    pub fn key(&self) -> SettingKey {
        let id = key_at(self.index).map_or(0, |k| k.id);
        rzproto::cap::keys::key(self.profile, id, self.layer)
    }

    fn slot<'a>(&self, map: &'a mut KeyMap) -> Option<&'a mut Action> {
        map[self.layer as usize].get_mut(self.index)?.as_mut()
    }

    /// Puts this change, written, into keys being read from `profile`: a
    /// key read before the write would show its old action. Keys of
    /// another profile and keys not read yet are left alone.
    pub fn patch(&self, map: &mut KeyMap, profile: u8) {
        if self.profile == profile {
            if let Some(a) = self.slot(map) {
                *a = self.action.clone();
            }
        }
    }
}

impl Edit for KeyEdit {
    type Target = KeysView;

    fn apply(&self, v: &mut KeysView) {
        if self.profile == v.profile {
            if let Some(map) = v.map.as_mut() {
                self.patch(map, self.profile);
            }
        }
    }

    /// Unread, or for another profile: `self`, so there is nothing to
    /// change or undo.
    fn current(&self, v: &KeysView) -> KeyEdit {
        let held = if self.profile == v.profile {
            v.get(self.layer, self.index)
        } else {
            None
        };
        KeyEdit {
            action: held.unwrap_or(&self.action).clone(),
            ..self.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::History;

    fn edit(profile: u8, layer: Layer, index: usize) -> KeyEdit {
        KeyEdit {
            profile,
            layer,
            index,
            action: Action::DoubleClick,
        }
    }

    fn view() -> KeysView {
        let info = rzproto::catalog::by_pid(rzproto::KBD_PID_WIRED).unwrap();
        let mut v = KeysView::new(info.caps.iter().find(|c| matches!(c, Cap::Keys { .. })));
        let mut map = unread_map();
        for layer in &mut map {
            for i in layout_keys(KbdLayout::Iso) {
                layer[i] = Some(Key::ALL[i].default_action());
            }
        }
        v.map = Some(map);
        v
    }

    fn index(name: &str) -> usize {
        Key::ALL.iter().position(|k| k.name == name).unwrap()
    }

    #[test]
    fn picture_keys_match_by_scan_code() {
        assert_eq!(key_index(Input::Scan(0x01)), Some(index("esc")));
        assert_eq!(key_index(Input::Scan(0x1e)), Some(index("a")));
        assert_eq!(key_index(Input::Scan(0x1d)), Some(index("lctrl")));
        assert_eq!(key_index(Input::Scan(0xe01d)), Some(index("rctrl")));
        assert_eq!(key_index(Input::Scan(0x36)), Some(index("rshift")));
        assert_eq!(key_index(Input::Scan(0xe038)), Some(index("ralt")));
        assert_eq!(key_index(Input::Scan(0xe048)), Some(index("up")));
        assert_eq!(key_index(Input::Scan(0x45)), Some(index("numlock")));
        assert_eq!(key_index(Input::Scan(0x7d)), Some(index("yen")));
        assert_eq!(key_index(Input::Scan(0x7b)), Some(index("muhenkan")));
        let iso = kbdpics::picture(0x02a6, 0, 6).unwrap();
        let ansi = kbdpics::picture(0x02a6, 0, 1).unwrap();
        let hash = Input::Scan(0x2b);
        assert_eq!(
            picture_key_index(iso, &[], hash),
            Some(index("non-us-hash"))
        );
        assert_eq!(picture_key_index(ansi, &[], hash), Some(index("backslash")));
        // The key set decides when it has one of the two.
        let (bs, nh) = (index("backslash"), index("non-us-hash"));
        assert_eq!(picture_key_index(iso, &[bs], hash), Some(bs));
        assert_eq!(picture_key_index(ansi, &[nh], hash), Some(nh));
        assert_eq!(picture_key_index(ansi, &[bs, nh], hash), Some(bs));
        assert_eq!(key_index(Input::Scan(0xe11d)), Some(index("pause")));
        assert_eq!(key_index(Input::Razer(32)), None, "a macro key");
        assert_eq!(key_index(Input::Scan(0xe030)), None, "volume up");
    }

    fn entry(pid: u16) -> &'static DeviceInfo {
        rzproto::catalog::by_pid(pid).unwrap()
    }

    #[test]
    fn present_keys_follow_the_key_sets() {
        // The BlackWidow V3 Pro: its layout, whatever the catalog says.
        for pid in [rzproto::KBD_PID_WIRED, rzproto::KBD_PID_DONGLE] {
            let bw = entry(pid);
            assert!(hand_drawn(bw.product));
            assert!(!is_keypad(bw));
            assert_eq!(
                present_keys(bw, Some((6, 0)), KbdLayout::Iso),
                layout_keys(KbdLayout::Iso)
            );
            assert!(picture(bw, (1, 0)).is_none());
        }
        // The Huntsman V3 Pro, US: the catalog's keys, the ANSI backslash
        // among them, and the same as rzproto reads.
        let h = entry(0x02a6);
        let keys = present_keys(h, Some((1, 0)), KbdLayout::Ansi);
        assert!(keys.contains(&index("esc")) && keys.contains(&index("backslash")));
        assert!(!keys.contains(&index("non-us-backslash")));
        assert!(keys.windows(2).all(|w| w[0] < w[1]));
        let ids = layout_key_ids(0x02a6, 0, 1).unwrap();
        let want: Vec<u8> = keys.iter().map(|&i| key_at(i).unwrap().id).collect();
        assert!(want.iter().all(|id| ids.contains(id)));
        // Nothing for that layout: the layout's keys.
        assert_eq!(
            present_keys(h, Some((250, 0)), KbdLayout::Iso),
            layout_keys(KbdLayout::Iso)
        );
        assert_eq!(
            present_keys(h, None, KbdLayout::Ansi),
            layout_keys(KbdLayout::Ansi)
        );
    }

    #[test]
    fn keypads_have_their_own_keys() {
        // The Tartarus V2 Pro: its Hypershift, profile and keymap keys and
        // the thumbstick (the arrow keys' ids), whatever layout it reports.
        let t = entry(0x02eb);
        assert!(is_keypad(t));
        for reported in [Some((1, 0)), Some((6, 0)), None] {
            let keys = present_keys(t, reported, KbdLayout::Ansi);
            for name in ["fn", "profile-cycle", "keymap-cycle", "stick-button"] {
                let i = Key::ALL.len() + KEYPAD_KEYS.iter().position(|k| k.name == name).unwrap();
                assert!(keys.contains(&i), "{name} {reported:?}");
            }
            assert!(keys.contains(&index("up")) && keys.contains(&index("a")));
            assert!(!keys.contains(&index("f1")), "{reported:?}");
        }
        assert!(picture(t, (6, 0)).is_some(), "its one picture");
        // Keyboards never name the keypad keys.
        assert_eq!(index_of_id(217, false), None);
        assert_eq!(index_of_id(217, true), Some(Key::ALL.len() + 1));
        assert_eq!(index_of_id(31, false), Some(index("a")));
        // The index space: Key::ALL, then the keypad keys.
        assert_eq!(key_at(index("a")).unwrap().name, "a");
        assert_eq!(key_at(Key::ALL.len()).unwrap().name, "fn");
        assert_eq!(key_at(KEY_COUNT), None);
        assert_eq!(unread_map()[0].len(), KEY_COUNT);
        assert_eq!(home(Key::ALL.len()), Some(Action::Hypershift));
        assert_eq!(home(Key::ALL.len() + 1), None, "not known");
        assert_eq!(
            home(index("a")),
            Some(Key::ALL[index("a")].default_action())
        );
        // The Tartarus Pro maps no keys, but is a keypad.
        assert!(is_keypad(entry(0x0244)));
    }

    #[test]
    fn layers_come_from_the_entry() {
        let v = view();
        assert_eq!((v.layers, v.profile), (2, 1));
        assert_eq!(KeysView::new(None).layers, 0);
        assert!(!KeysView::new(None).read());
        let ansi = layout_keys(KbdLayout::Ansi);
        assert!(ansi.contains(&index("backslash")));
        assert!(!ansi.contains(&index("non-us-backslash")));
    }

    #[test]
    fn undo_and_redo() {
        let mut v = view();
        let old = v.get(Layer::Hypershift, 3).cloned().unwrap();
        let mut h = History::<KeyEdit>::default();
        let w = h.apply(&mut v, edit(1, Layer::Hypershift, 3)).unwrap();
        assert_eq!(w.before.action, old);
        assert_eq!(v.get(Layer::Hypershift, 3), Some(&Action::DoubleClick));
        assert_ne!(v.get(Layer::Normal, 3), Some(&Action::DoubleClick));
        h.undo(&mut v);
        assert_eq!(v.get(Layer::Hypershift, 3), Some(&old));
        h.redo(&mut v);
        assert_eq!(v.get(Layer::Hypershift, 3), Some(&Action::DoubleClick));
    }

    #[test]
    fn unread_keys_and_other_profiles_change_nothing() {
        let mut h = History::<KeyEdit>::default();
        let mut v = KeysView {
            map: None,
            ..view()
        };
        assert_eq!(
            h.apply(&mut v, edit(1, Layer::Normal, 0)),
            None,
            "not read yet"
        );
        let mut v = view();
        let before = v.clone();
        assert_eq!(
            h.apply(&mut v, edit(2, Layer::Normal, 0)),
            None,
            "profile 2"
        );
        // A key the ISO layout lacks (backslash) was never read.
        let backslash = Key::ALL.iter().position(|k| k.name == "backslash").unwrap();
        assert_eq!(h.apply(&mut v, edit(1, Layer::Normal, backslash)), None);
        assert_eq!(
            h.apply(&mut v, edit(1, Layer::Normal, 999)),
            None,
            "no such key"
        );
        assert_eq!(v, before);
    }

    #[test]
    fn writes_patch_keys_being_read() {
        let mut map = unread_map();
        map[1][2] = Some(Action::Disabled);
        map[0][2] = Some(Action::Disabled);
        // Another profile: nothing changes.
        edit(2, Layer::Hypershift, 2).patch(&mut map, 1);
        assert_eq!(map[1][2], Some(Action::Disabled));
        edit(1, Layer::Hypershift, 2).patch(&mut map, 1);
        assert_eq!(map[1][2], Some(Action::DoubleClick));
        assert_eq!(map[0][2], Some(Action::Disabled));
        // Not read yet: it stays unread (the read brings the new action).
        edit(1, Layer::Normal, 5).patch(&mut map, 1);
        assert_eq!(map[0][5], None);
        // Out of range: ignored.
        edit(1, Layer::Normal, 999).patch(&mut map, 1);
    }

    #[test]
    fn key_is_rzprotos_selector() {
        let e = edit(3, Layer::Hypershift, 0);
        assert_eq!(
            e.key(),
            rzproto::cap::keys::key(3, Key::ALL[0].id, Layer::Hypershift)
        );
        assert_ne!(e.key(), edit(1, Layer::Hypershift, 0).key(), "per profile");
    }
}
