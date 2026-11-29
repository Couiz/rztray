<img src="assets/icon.svg" width="64" height="64" alt="">

# rztray

A lightweight replacement for Razer Synapse on Windows. Set up your Razer mouse and keyboard from a tray icon: DPI, polling rate, lighting, buttons and keys, with the battery level always in view. Two small programs, with no installer, no runtime dependencies and no Razer driver. Settings are stored in the device, so they stay when rztray is not running.

No account, no telemetry. With no window open, rztray stays out of the way: it reads the battery once a minute (paused while a fullscreen app runs), and its only automatic network request is an update check, at most once a day, which you can turn off.

**[Download the latest release](../../releases/latest)**. Tested on the Razer Viper V4 Pro and the Razer BlackWidow V3 Pro; [other devices](#devices) are untested.

<img src="assets/screenshot.png" width="820" alt="rztray settings window showing DPI stages and polling rate for a Razer Viper V4 Pro, with both connected devices and their battery rings in the sidebar">

<details>
<summary>More screenshots: tray flyout, battery chart, mouse buttons, keyboard keys</summary>

<p><strong>Tray flyout</strong><br>
<img src="assets/flyout.png" width="300" alt="rztray tray flyout showing battery levels, DPI stage and polling rate for the mouse, and brightness and game mode for the keyboard"></p>

<p><strong>Battery history</strong><br>
<img src="assets/battery.png" width="820" alt="Battery card showing a 7-day charge level chart, last charge details, and estimated time left"></p>

<p><strong>Mouse buttons</strong><br>
<img src="assets/buttons.png" width="820" alt="Mouse Buttons page showing a diagram of the mouse with each button's assignment and remapping options for the Back button"></p>

<p><strong>Keyboard keys</strong><br>
<img src="assets/keys.png" width="820" alt="Keyboard Keys page showing the key map, the Normal and Hypershift layer tabs, remapping options for Caps Lock, and game mode"></p>

</details>

## Install

1. Download `rztray-X.Y.Z-windows-x64.zip` from the [latest release](../../releases/latest).
2. Unpack it to a folder of your own, e.g. `%LOCALAPPDATA%\Programs\rztray`, and run `rztray.exe`.
3. The exes are not code-signed, so Windows SmartScreen warns on first run: click **More info**, then **Run anyway**. You can [check the download](docs/install.md#checking-the-download) first.

Turn on **Start with Windows** on the **rztray settings** page to launch it at sign-in. rztray can [update itself](docs/install.md#updates), [remove what it left on your PC](docs/install.md#removing-rztray), and [run alongside Synapse](docs/install.md#coexisting-with-synapse), though the two can overwrite each other's settings.

## Using rztray

- **`rztray.exe`** sits in the tray with your battery level. Click it for quick toggles (DPI stage, polling rate, brightness, game mode), or open settings for lighting, sensor tuning, button and key remapping, and [battery history](docs/battery.md). English and Polish.
- **`rzctl.exe`** controls the same settings from the command line. In a terminal opened in the folder you unpacked:

```powershell
.\rzctl list                   # connected devices and their status
.\rzctl stage 2                # make the mouse's DPI stage 2 active
.\rzctl poll 1000              # set the polling rate (Hz)
.\rzctl kbd effect spectrum    # set the keyboard's lighting effect
.\rzctl --help                 # the rest of the commands
```

## Devices

Only the **Razer Viper V4 Pro** mouse and **Razer BlackWidow V3 Pro** keyboard have been tested on hardware, each by cable and through its dongle; the other 331 catalogued products are untested. On untested devices, a setting is read before it is written, only values within known limits are written, and it is read back afterwards, with [a few exceptions](docs/protocol.md#5-safety-rules-for-untested-devices); controls the device does not answer stay hidden. See [docs/devices.md](docs/devices.md).

To help test one, run `.\rzctl dump --out dump.txt` or click **Save diagnostics** on its **Power & device** (or **Device**) page, where shown, and attach the file to a [Device report](../../issues/new?template=device-report.yml). Both only read from the device and mask the serial number.

## Contributing

Dumps from untested devices help most. See [CONTRIBUTING.md](CONTRIBUTING.md), [docs/building.md](docs/building.md) for building from source, [docs/protocol.md](docs/protocol.md) for the wire protocol, and [SECURITY.md](SECURITY.md) for security reports. If rztray crashes, a bug report needs its [crash log](docs/install.md#if-rztray-crashes).

## Licence

MIT; see [LICENSE](LICENSE). Changes are in [CHANGELOG.md](CHANGELOG.md).

rztray is not affiliated with or endorsed by Razer; Razer and the product names are trademarks of their owners, used here only to say which hardware rztray works with.

Created in [T3 Code](https://t3.codes).
