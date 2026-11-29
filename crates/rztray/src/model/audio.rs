//! Audio ([`Cap::Audio`]): volume, the EQ preset and the custom EQ's
//! bands, noise cancelling, sidetone, mic mute, do not disturb, voice
//! prompts and auto off, the settings headsets, speakers and mics keep
//! on the device.
//!
//! Which of them an entry has is rzproto's call, not this file's:
//! [`audio::settings`] asks the entry's wire family (its catalog bits
//! and what the family encodes), so a family rzproto implements later
//! shows its settings here with no change to the window. Each value is
//! `None` until read, and the window shows a control only once its read
//! succeeded.
//!
//! Mic mute and noise cancelling come only with the families that
//! encode them (the 64-byte class/id reports so far). Mic mute is also the headset's own
//! state: its mute button changes it, so the page shows what the last
//! read found.
//!
//! Not here: what Synapse does through Windows or Razer's DLLs (THX, the
//! Windows endpoint volume, the Seiren mic mix).
//!
//! [`Cap::Audio`]: rzproto::catalog::Cap::Audio

use rzproto::cap::audio::{self, Anc, AncMode, AutoOff, Bands, Level, Setting, Switch};
use rzproto::catalog::{DeviceInfo, EqPreset, Span, TransportSpec};
use rzproto::{CapKind, SettingKey};

use super::Edit;

/// Whether rztray can talk to `info`'s audio: rzproto encodes at least
/// one of its settings, over HID (the 90-byte report or one of the audio report
/// families) or a serial port (the Kraken V3 Pro), both through a
/// session. Bluetooth LE has no session.
pub fn usable(info: &DeviceInfo) -> bool {
    matches!(
        info.transport,
        TransportSpec::Hid { .. } | TransportSpec::Serial { .. }
    ) && !audio::settings(info).is_empty()
}

/// Whether the flyout has a sidetone switch for `info`.
pub fn quick_sidetone(info: &DeviceInfo) -> bool {
    usable(info) && audio::offers(info, Setting::Switch(Switch::Sidetone))
}

/// The range of the volume the flyout sets for `info`: a speaker's own,
/// not a headset's (its volume is Windows').
pub fn quick_volume(info: &DeviceInfo) -> Option<Span<u8>> {
    (usable(info) && info.category == rzproto::Category::Speaker)
        .then(|| audio::level_range(info, Level::Volume))
        .flatten()
        .filter(|r| r.max > r.min)
}

/// The audio settings as the window shows them. A value is `None` until
/// read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AudioView {
    /// The settings the entry has, in [`Setting::ALL`] order; none when
    /// rztray cannot talk to its audio.
    pub settings: Vec<Setting>,
    /// The entry's hardware EQ presets.
    pub presets: &'static [EqPreset],
    pub volume_range: Option<Span<u8>>,
    pub sidetone_range: Option<Span<u8>>,
    /// Each custom EQ band's range, in dB.
    pub band_range: Option<Span<i8>>,
    /// In minutes.
    pub auto_off_range: Option<Span<u16>>,
    /// The noise cancelling levels.
    pub anc_range: Option<Span<u8>>,
    pub volume: Option<u8>,
    pub sidetone_level: Option<u8>,
    pub sidetone: Option<bool>,
    pub dnd: Option<bool>,
    pub voice_prompts: Option<bool>,
    pub mic_mute: Option<bool>,
    /// The active preset's id.
    pub preset: Option<u8>,
    pub bands: Option<Bands>,
    pub auto_off: Option<AutoOff>,
    pub anc: Option<Anc>,
}

impl AudioView {
    /// Nothing read yet, with the settings and ranges of `info`.
    pub fn new(info: &'static DeviceInfo) -> AudioView {
        if !usable(info) {
            return AudioView::default();
        }
        AudioView {
            settings: audio::settings(info),
            presets: audio::eq_presets(info),
            volume_range: audio::level_range(info, Level::Volume),
            sidetone_range: audio::level_range(info, Level::Sidetone),
            band_range: audio::band_range(info),
            auto_off_range: audio::auto_off_range(info),
            anc_range: audio::anc_range(info),
            ..AudioView::default()
        }
    }

    pub fn level(&self, what: Level) -> Option<u8> {
        match what {
            Level::Volume => self.volume,
            Level::Sidetone => self.sidetone_level,
        }
    }

    pub fn level_range(&self, what: Level) -> Option<Span<u8>> {
        match what {
            Level::Volume => self.volume_range,
            Level::Sidetone => self.sidetone_range,
        }
    }

    pub fn level_mut(&mut self, what: Level) -> &mut Option<u8> {
        match what {
            Level::Volume => &mut self.volume,
            Level::Sidetone => &mut self.sidetone_level,
        }
    }

    pub fn switch(&self, what: Switch) -> Option<bool> {
        match what {
            Switch::Sidetone => self.sidetone,
            Switch::Dnd => self.dnd,
            Switch::VoicePrompts => self.voice_prompts,
            Switch::MicMute => self.mic_mute,
        }
    }

    pub fn switch_mut(&mut self, what: Switch) -> &mut Option<bool> {
        match what {
            Switch::Sidetone => &mut self.sidetone,
            Switch::Dnd => &mut self.dnd,
            Switch::VoicePrompts => &mut self.voice_prompts,
            Switch::MicMute => &mut self.mic_mute,
        }
    }

    /// Whether `what` was read.
    pub fn is_read(&self, what: Setting) -> bool {
        match what {
            Setting::Level(l) => self.level(l).is_some(),
            Setting::Switch(w) => self.switch(w).is_some(),
            Setting::EqPreset => self.preset.is_some(),
            Setting::EqBands => self.bands.is_some(),
            Setting::AutoOff => self.auto_off.is_some(),
            Setting::Anc => self.anc.is_some(),
        }
    }

    /// Whether any setting was read.
    pub fn any_read(&self) -> bool {
        self.settings.iter().any(|&w| self.is_read(w))
    }

    /// Where the active preset is in [`Self::presets`]; `None` for one
    /// the entry does not list.
    pub fn preset_index(&self) -> Option<usize> {
        let id = self.preset?;
        self.presets.iter().position(|p| p.id == id)
    }

    /// The switch flipped; `None` before it was read.
    pub fn toggle(&self, what: Switch) -> Option<AudioEdit> {
        self.switch(what).map(|on| AudioEdit::Switch(what, !on))
    }

    /// The auto-off time the slider shows: the one read when it is in
    /// the range, else the range's start. The device may hold anything
    /// while auto off is off.
    pub fn auto_off_minutes(&self) -> Option<u16> {
        let r = self.auto_off_range?;
        let a = self.auto_off?;
        Some(if r.contains(a.minutes) {
            a.minutes
        } else {
            r.min
        })
    }

    /// Auto off on or off, at the time shown.
    pub fn toggle_auto_off(&self) -> Option<AudioEdit> {
        let a = self.auto_off?;
        Some(AudioEdit::AutoOff(AutoOff {
            on: !a.on,
            minutes: if a.on {
                a.minutes
            } else {
                self.auto_off_minutes()?
            },
        }))
    }

    /// The cancelling level the slider shows: the one read, brought into
    /// the range (the device may hold anything while cancelling is off).
    pub fn anc_level(&self) -> Option<u8> {
        let r = self.anc_range?;
        Some(self.anc?.level.clamp(r.min, r.max))
    }

    /// Noise cancelling in `mode`. Turned on, it cancels at the level
    /// shown; off or ambient keep the level read, which the device holds
    /// for later.
    pub fn set_anc_mode(&self, mode: AncMode) -> Option<AudioEdit> {
        let now = self.anc?;
        let level = match mode {
            AncMode::On => self.anc_level()?,
            AncMode::Off | AncMode::Ambient => now.level,
        };
        Some(AudioEdit::Anc(Anc { mode, level }))
    }

    /// Noise cancelling on, at `level`; `None` before it was read.
    pub fn set_anc_level(&self, level: u8) -> Option<AudioEdit> {
        self.anc?;
        Some(AudioEdit::Anc(Anc {
            mode: AncMode::On,
            level,
        }))
    }

    /// The custom EQ with band `i` (0 the lowest) at `db`.
    pub fn set_band(&self, i: usize, db: i8) -> Option<AudioEdit> {
        let mut b = self.bands?;
        *b.get_mut(i)? = db;
        Some(AudioEdit::EqBands(b))
    }
}

/// One change to the audio settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioEdit {
    Level(Level, u8),
    Switch(Switch, bool),
    /// A preset id.
    EqPreset(u8),
    EqBands(Bands),
    AutoOff(AutoOff),
    Anc(Anc),
}

impl AudioEdit {
    /// The setting it changes.
    pub fn setting(&self) -> Setting {
        match *self {
            AudioEdit::Level(l, _) => Setting::Level(l),
            AudioEdit::Switch(w, _) => Setting::Switch(w),
            AudioEdit::EqPreset(_) => Setting::EqPreset,
            AudioEdit::EqBands(_) => Setting::EqBands,
            AudioEdit::AutoOff(_) => Setting::AutoOff,
            AudioEdit::Anc(_) => Setting::Anc,
        }
    }

    /// The setting as rzproto's write-after-read rule names it: one
    /// selector per setting, in rzproto's numbering.
    pub fn key(&self) -> SettingKey {
        let sel = match self.setting() {
            Setting::Level(Level::Volume) => 1,
            Setting::Level(Level::Sidetone) => 2,
            Setting::Switch(Switch::Sidetone) => 3,
            Setting::Switch(Switch::Dnd) => 4,
            Setting::Switch(Switch::VoicePrompts) => 5,
            Setting::EqPreset => 6,
            Setting::EqBands => 7,
            Setting::AutoOff => 8,
            Setting::Switch(Switch::MicMute) => 9,
            Setting::Anc => 10,
        };
        SettingKey::new(CapKind::Audio, sel)
    }

    /// Whether the flyout holds this setting for this device.
    pub fn in_snapshot(&self, info: Option<&DeviceInfo>) -> bool {
        matches!(self, AudioEdit::Switch(Switch::Sidetone, _))
            || matches!(self, AudioEdit::Level(Level::Volume, _)
                if info.and_then(quick_volume).is_some())
    }
}

/// Sets `slot` to `value` when it was read.
fn set<T>(slot: &mut Option<T>, value: T) {
    if let Some(now) = slot.as_mut() {
        *now = value;
    }
}

impl Edit for AudioEdit {
    type Target = AudioView;

    fn apply(&self, v: &mut AudioView) {
        match *self {
            AudioEdit::Level(l, n) => set(v.level_mut(l), n),
            AudioEdit::Switch(w, on) => set(v.switch_mut(w), on),
            AudioEdit::EqPreset(id) => set(&mut v.preset, id),
            AudioEdit::EqBands(b) => set(&mut v.bands, b),
            AudioEdit::AutoOff(a) => set(&mut v.auto_off, a),
            AudioEdit::Anc(a) => set(&mut v.anc, a),
        }
    }

    /// Unread: `self`, so there is nothing to change or undo.
    fn current(&self, v: &AudioView) -> AudioEdit {
        use AudioEdit as E;
        match *self {
            E::Level(l, _) => v.level(l).map_or(*self, |n| E::Level(l, n)),
            E::Switch(w, _) => v.switch(w).map_or(*self, |on| E::Switch(w, on)),
            E::EqPreset(_) => v.preset.map_or(*self, E::EqPreset),
            E::EqBands(_) => v.bands.map_or(*self, E::EqBands),
            E::AutoOff(_) => v.auto_off.map_or(*self, E::AutoOff),
            E::Anc(_) => v.anc.map_or(*self, E::Anc),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::History;
    use rzproto::catalog::{self, Cap};

    fn entry(pid: u16) -> &'static DeviceInfo {
        catalog::by_pid(pid).unwrap()
    }

    /// The BlackShark V3 X (class 18 on the 90-byte report), everything read.
    fn headset() -> AudioView {
        let mut v = AudioView::new(entry(0x057c));
        v.preset = Some(v.presets[0].id);
        v.sidetone = Some(false);
        v.sidetone_level = Some(40);
        v.dnd = Some(false);
        v.voice_prompts = Some(true);
        v.auto_off = Some(AutoOff {
            on: false,
            minutes: 0,
        });
        v
    }

    #[test]
    fn the_entry_and_its_family_decide_the_settings() {
        // Nommo Chroma: volume only.
        let nommo = AudioView::new(entry(0x0517));
        assert_eq!(nommo.settings, [Setting::Level(Level::Volume)]);
        assert_eq!(nommo.volume_range, Some(Span::new(0, 100)));
        assert_eq!(nommo.sidetone_range, None);
        // BlackShark V3 X: what rzproto's dispatch gives, presets included.
        let bs = entry(0x057c);
        let v = AudioView::new(bs);
        assert_eq!(v.settings, audio::settings(bs));
        assert!(v.settings.contains(&Setting::Switch(Switch::Dnd)));
        assert!(!v.settings.contains(&Setting::Level(Level::Volume)));
        assert_eq!(v.presets, audio::eq_presets(bs));
        assert!(!v.presets.is_empty());
        assert!(!v.any_read(), "nothing read yet");
        // Kraken Kitty V3: custom EQ bands.
        let kitty = AudioView::new(entry(0x05b6));
        assert!(kitty.settings.contains(&Setting::EqBands));
        assert_eq!(kitty.band_range, Some(Span::new(-6, 6)));
        // The verified devices have no audio.
        for pid in [
            rzproto::PID_WIRED,
            rzproto::PID_DONGLE,
            rzproto::KBD_PID_WIRED,
            rzproto::KBD_PID_DONGLE,
        ] {
            assert_eq!(AudioView::new(entry(pid)), AudioView::default());
            assert!(!usable(entry(pid)) && !quick_sidetone(entry(pid)));
        }
    }

    #[test]
    fn usable_follows_the_dispatch() {
        for info in catalog::all() {
            let audio = info.caps.iter().any(|c| matches!(c, Cap::Audio { .. }));
            let session = matches!(
                info.transport,
                TransportSpec::Hid { .. } | TransportSpec::Serial { .. }
            );
            assert_eq!(
                usable(info),
                audio && session && !audio::settings(info).is_empty(),
                "{}",
                info.name
            );
            if !session {
                // Bluetooth LE: no session, so no audio page yet.
                assert_eq!(AudioView::new(info), AudioView::default(), "{}", info.name);
            }
            if quick_sidetone(info) {
                assert!(AudioView::new(info)
                    .settings
                    .contains(&Setting::Switch(Switch::Sidetone)));
            }
        }
        assert!(usable(entry(0x0517)), "speakers on the 90-byte report");
        assert!(quick_sidetone(entry(0x057c)), "a class-18 headset");
        assert!(!quick_sidetone(entry(0x0517)), "no sidetone on a speaker");
        // The Kraken V3 Pro over its serial port, cable and dongle:
        // sidetone in five steps and auto off.
        for pid in [0x052c, 0x052d] {
            let v = AudioView::new(entry(pid));
            assert!(usable(entry(pid)) && quick_sidetone(entry(pid)));
            assert_eq!(
                v.settings,
                [
                    Setting::Switch(Switch::Sidetone),
                    Setting::Level(Level::Sidetone),
                    Setting::AutoOff
                ]
            );
            assert_eq!(v.sidetone_range, Some(Span::new(1, 5)));
        }
    }

    #[test]
    fn mic_mute_and_anc_where_the_family_encodes_them() {
        // The 64-byte class/id reports: the Kraken V4 X Sensa mutes its mic, the Barracuda
        // V2 Pro and the Hammerhead V3 cancel noise.
        let sensa = AudioView::new(entry(0x059f));
        assert_eq!(sensa.settings, [Setting::Switch(Switch::MicMute)]);
        assert_eq!(sensa.anc_range, None);
        let barracuda = AudioView::new(entry(0x0593));
        assert!(barracuda.settings.contains(&Setting::Anc));
        assert_eq!(barracuda.anc_range, Some(Span::new(1, 10)));
        let hammerhead = AudioView::new(entry(0x05b9));
        assert_eq!(hammerhead.settings, [Setting::EqBands, Setting::Anc]);
        // Class 18 on the 90-byte report does not encode them.
        let bs = AudioView::new(entry(0x057c));
        assert!(!bs.settings.contains(&Setting::Anc));
        assert!(!bs.settings.contains(&Setting::Switch(Switch::MicMute)));
        // Hidden until read.
        assert!(!sensa.any_read() && !barracuda.any_read());
        assert_eq!(barracuda.set_anc_mode(AncMode::On), None);
        assert_eq!(barracuda.set_anc_level(3), None);
        assert_eq!(sensa.toggle(Switch::MicMute), None);
        // Every entry: the window's settings are rzproto's.
        for info in catalog::all() {
            let v = AudioView::new(info);
            if usable(info) {
                assert_eq!(v.settings, audio::settings(info), "{}", info.name);
                assert_eq!(v.anc_range, audio::anc_range(info), "{}", info.name);
            }
        }
    }

    #[test]
    fn mic_mute_flips_and_undoes() {
        let mut v = AudioView::new(entry(0x059f));
        v.mic_mute = Some(false);
        assert!(v.any_read());
        let mut h = History::<AudioEdit>::default();
        let e = v.toggle(Switch::MicMute).unwrap();
        assert_eq!(e, AudioEdit::Switch(Switch::MicMute, true));
        let w = h.apply(&mut v, e).unwrap();
        assert_eq!(w.before, AudioEdit::Switch(Switch::MicMute, false));
        assert_eq!(v.mic_mute, Some(true));
        h.undo(&mut v);
        assert_eq!(v.mic_mute, Some(false));
    }

    #[test]
    fn anc_modes_and_level() {
        let mut v = AudioView::new(entry(0x0593));
        // Off, with a level the device keeps outside the range.
        v.anc = Some(Anc {
            mode: AncMode::Off,
            level: 0,
        });
        assert!(v.is_read(Setting::Anc));
        assert_eq!(v.anc_level(), Some(1), "brought into the range");
        // On: at the level shown, so rzproto's range check passes.
        assert_eq!(
            v.set_anc_mode(AncMode::On),
            Some(AudioEdit::Anc(Anc {
                mode: AncMode::On,
                level: 1
            }))
        );
        // Ambient keeps the level read.
        assert_eq!(
            v.set_anc_mode(AncMode::Ambient),
            Some(AudioEdit::Anc(Anc {
                mode: AncMode::Ambient,
                level: 0
            }))
        );
        let mut h = History::<AudioEdit>::default();
        let before = v.clone();
        let on = v.set_anc_level(7).unwrap();
        h.apply(&mut v, on);
        assert_eq!(
            v.anc,
            Some(Anc {
                mode: AncMode::On,
                level: 7
            })
        );
        assert_eq!(v.anc_level(), Some(7));
        let off = v.set_anc_mode(AncMode::Off).unwrap();
        h.apply(&mut v, off);
        assert_eq!(
            v.anc,
            Some(Anc {
                mode: AncMode::Off,
                level: 7
            })
        );
        h.undo(&mut v);
        h.undo(&mut v);
        assert_eq!(v, before);
    }

    #[test]
    fn undo_and_redo() {
        let mut v = headset();
        let mut h = History::<AudioEdit>::default();
        assert_eq!(h.apply(&mut v, AudioEdit::Switch(Switch::Dnd, false)), None);
        let e = v.toggle(Switch::Sidetone).unwrap();
        h.apply(&mut v, e);
        h.apply(&mut v, AudioEdit::Level(Level::Sidetone, 70));
        let last = v.presets.last().unwrap().id;
        h.apply(&mut v, AudioEdit::EqPreset(last));
        assert_eq!(v.sidetone, Some(true));
        assert_eq!(v.sidetone_level, Some(70));
        assert_eq!(v.preset_index(), Some(v.presets.len() - 1));
        assert_eq!(
            h.undo(&mut v).map(|w| w.change),
            Some(AudioEdit::EqPreset(v.presets[0].id))
        );
        h.undo(&mut v);
        h.undo(&mut v);
        assert_eq!(v, headset());
        h.redo(&mut v);
        assert_eq!(v.sidetone, Some(true));
    }

    #[test]
    fn unread_settings_change_nothing() {
        let mut v = AudioView::new(entry(0x057c));
        let before = v.clone();
        let mut h = History::<AudioEdit>::default();
        for e in [
            AudioEdit::Level(Level::Volume, 10),
            AudioEdit::Switch(Switch::Sidetone, true),
            AudioEdit::EqPreset(1),
            AudioEdit::EqBands([1; audio::BANDS]),
            AudioEdit::AutoOff(AutoOff {
                on: true,
                minutes: 20,
            }),
        ] {
            assert_eq!(h.apply(&mut v, e), None, "{e:?}");
        }
        assert_eq!(v, before);
        assert_eq!(v.toggle(Switch::Dnd), None);
        assert_eq!(v.toggle_auto_off(), None);
        assert_eq!(v.set_band(0, 3), None);
    }

    #[test]
    fn auto_off_turns_on_in_range() {
        let mut v = headset();
        let r = v.auto_off_range.unwrap();
        // Off with 0 minutes stored: on starts at the range's start.
        let on = v.toggle_auto_off().unwrap();
        assert_eq!(
            on,
            AudioEdit::AutoOff(AutoOff {
                on: true,
                minutes: r.min
            })
        );
        let mut h = History::<AudioEdit>::default();
        h.apply(&mut v, on);
        assert_eq!(v.auto_off_minutes(), Some(r.min));
        // Off keeps the time.
        h.apply(
            &mut v,
            AudioEdit::AutoOff(AutoOff {
                on: true,
                minutes: r.max,
            }),
        );
        assert_eq!(
            v.toggle_auto_off(),
            Some(AudioEdit::AutoOff(AutoOff {
                on: false,
                minutes: r.max
            }))
        );
        h.undo(&mut v);
        h.undo(&mut v);
        assert_eq!(v, headset());
    }

    #[test]
    fn bands_change_one_at_a_time() {
        let mut v = AudioView::new(entry(0x05b6));
        v.bands = Some([0; audio::BANDS]);
        let e = v.set_band(9, -4).unwrap();
        let mut want = [0; audio::BANDS];
        want[9] = -4;
        assert_eq!(e, AudioEdit::EqBands(want));
        assert_eq!(v.set_band(audio::BANDS, 1), None, "no such band");
        let mut h = History::<AudioEdit>::default();
        let w = h.apply(&mut v, e).unwrap();
        assert_eq!(w.before, AudioEdit::EqBands([0; audio::BANDS]));
        assert_eq!(v.bands, Some(want));
        assert!(v.any_read());
    }

    #[test]
    fn keys_and_snapshot() {
        let all = [
            AudioEdit::Level(Level::Volume, 0),
            AudioEdit::Level(Level::Sidetone, 0),
            AudioEdit::Switch(Switch::Sidetone, true),
            AudioEdit::Switch(Switch::Dnd, true),
            AudioEdit::Switch(Switch::VoicePrompts, true),
            AudioEdit::EqPreset(0),
            AudioEdit::EqBands([0; audio::BANDS]),
            AudioEdit::AutoOff(AutoOff {
                on: false,
                minutes: 0,
            }),
            AudioEdit::Switch(Switch::MicMute, true),
            AudioEdit::Anc(Anc {
                mode: AncMode::On,
                level: 5,
            }),
        ];
        // One key per setting, numbered as rzproto numbers them (volume,
        // sidetone level, sidetone, do not disturb, voice prompts, preset,
        // bands, auto off, mic mute, ANC).
        for (i, e) in all.iter().enumerate() {
            assert_eq!(e.key(), SettingKey::new(CapKind::Audio, i as u32 + 1));
        }
        for w in Setting::ALL {
            assert_eq!(all.iter().filter(|e| e.setting() == w).count(), 1, "{w}");
        }
        let in_snapshot: Vec<bool> = all.iter().map(|e| e.in_snapshot(None)).collect();
        assert_eq!(
            in_snapshot,
            [false, false, true, false, false, false, false, false, false, false]
        );
    }
}

#[test]
fn only_quick_speaker_volume_is_snapshot_held() {
    for info in rzproto::catalog::all() {
        assert_eq!(
            AudioEdit::Level(Level::Volume, 60).in_snapshot(Some(info)),
            quick_volume(info).is_some(),
            "{}",
            info.name
        );
        assert!(!AudioEdit::Level(Level::Sidetone, 60).in_snapshot(Some(info)));
    }
}
