# Changelog

All notable changes to rztray are written down here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the versions
follow [Semantic Versioning](https://semver.org/). The release notes on
GitHub are the section of the released version.

## [Unreleased]

### Added

- Installing an update with one click: **Install** beside "Release notes"
  downloads the release from github.com, checks it against its
  `SHA256SUMS`, replaces rztray's program files and starts rztray again.
  The download follows GitHub's redirect only to GitHub's own file hosts,
  and each file is checked again on disk just before it replaces the old
  one.
- `rzctl --version` (or `-V`) prints rzctl's version.
- A battery chart: a **Battery** card on Power & device shows the level over
  the last 24 hours, 7 days or 30 days, the last charge (when, from and to
  what level, how long) and what was used since, with an estimate of the
  time left once there is enough to tell. Charging is drawn in its own
  colour; time without a reading (the PC off, rztray closed, the device
  asleep, a fullscreen game, a read that failed) is a dashed line between
  the two known levels, never a guess. rztray records what its battery
  reads say, one small file per device in `%LOCALAPPDATA%\rztray` (tens of
  KB for a year, never more than 250 KB; "Remove rztray from this PC"
  deletes them). The file belongs to the device that told its serial
  number, so the cable and the dongle of one device share a history and
  two devices of one model never do. A device that tells none (over
  Bluetooth, for one) has its chart for as long as it stays connected and
  rztray runs, and nothing of it is stored.
- The DPI button of the mouse shows at once: rztray listens for what the
  mouse reports on its own, so the flyout and the settings window follow
  the stage the button picked, with no Refresh. Listening asks the mouse
  nothing and runs only when it reports something.
- A **+** after the flyout's DPI stages, while the mouse has room for
  another one: it opens the settings on the stage table, where stages are
  added, set and removed.

### Changed

- The settings window reads a device when it is first shown: opening the
  window reads the device it opens on, not every connected one, and the
  tray reads only its battery right after the window read it, not its
  settings a second time. Until a
  device is opened, its card in the sidebar says what the tray knows of it
  (DPI and polling rate, the brightness of a device with one lit zone).
- rztray's own settings (start with Windows, the update check, the language,
  the tray icon, removing rztray) have a page of their own, **rztray
  settings**, under a line below the device's pages in the sidebar. Power &
  device keeps only the device's settings. The tray menu's "rztray X.Y.Z is
  available" opens that page.
- The settings window no longer marks devices as untested (the badge on
  their card and the note on top of their pages): which devices are verified
  is in docs/devices.md.
- The windows look like Windows 11: text in Segoe UI Variable and icons from
  Segoe Fluent Icons where Windows has them (Segoe UI and Segoe MDL2 Assets
  elsewhere), and rounded corners, circles, the battery ring and the mouse
  picture have smooth edges. Semibold text is a real semibold, no longer a
  thickened regular.
- The tray icon is the charge in sharp digits of its own, with a bar under
  them for each device that has a battery (up to three, the device of the
  digits first), coloured by charge: no more coloured square. It follows the
  taskbar's light or dark mode.

- The tray menu has a row for every device rztray talks to, with its name:
  clicking it opens that device's settings. The greyed battery lines are
  gone from the menu; the charge is in the icon, its tooltip and the flyout.
- A scroll bar at the right edge of the settings window while a page is
  taller than the window: it shows how far the page is scrolled and can be
  dragged. The wheel scrolls as before.
- "Tray icon shows" is a list that names the connected devices with a
  battery, then **Lowest battery**: the icon can follow one device,
  whatever kind it is. Until one is picked the list shows the device the
  icon is on: the mouse, else the keyboard, else the lowest battery, which
  is also what the icon shows while the picked device is not connected.
  The "Keyboard" choice is gone; where it was picked, the icon is back on
  that default.
- The flyout has no Refresh button (it reads the devices when it opens, and
  the tray menu keeps Refresh): "More settings" takes the whole row.
- In Polish, "Uruchamiaj z systemem Windows" is "Uruchamiaj z systemem".

### Fixed

- `rzctl` keeps a product's links separate when several devices share a link
  kind, so wireless selection or fallback cannot write to another unit.
- `rzctl stages` rejects lists above the device's stage limit before sending
  requests, including 256 or 512 values that previously caused a panic.
- "Start with Windows" follows rztray when its folder is moved: an entry
  that names an exe that is no longer there is corrected the next time
  rztray starts.

## [0.1.0] - 2026-11-11

The first public release: a lightweight replacement for Razer Synapse, two
small Windows programs that need neither Synapse nor the Razer driver. They
talk to the devices through the standard Windows HID API, and the settings
are stored in the device.

### Added

- `rztray.exe`: a tray icon with the battery level, a flyout for what you
  change often (DPI stage, polling rate, brightness, game mode) and a
  settings window for the rest. English and Polish. With the window closed it
  only reads the battery once a minute.
- `rzctl.exe`: the same settings from the command line (`rzctl --help` lists
  every command, `rzctl list` the connected devices).
- Tried on the Razer Viper V4 Pro mouse (`1532:00E5`, `00E6` through the
  dongle) and the Razer BlackWidow V3 Pro keyboard (`1532:025A`, `025C`).
- Other catalogued products are marked untested: on those, a setting is read
  before it is written, only values within the device's ranges are written,
  and the setting is read back afterwards. The exceptions are a few writes the
  firmware has no read for, listed in the README's Devices section.
- `rzctl dump` and **Save diagnostics** write a read-only report of a device
  (serial number masked) to attach to an issue.
- **Remove rztray from this PC** deletes the autostart entry, the settings
  and the crash log that rztray left behind.
