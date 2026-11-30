# The device protocol, as rztray implements it

This document describes how rzproto, the library under rztray and rzctl, talks to Razer devices: how a device is reached on Windows, the frames on the wire, the commands each capability sends, and the rules that protect devices nobody has tested. It is written from the code in [`crates/rzproto`](../crates/rzproto); where this text and the code disagree, the code is right.

[openrazer](https://github.com/openrazer/openrazer)'s public documentation of the Razer protocol was consulted first. Nothing here is copied from it.

Which devices each part applies to is in [devices.md](devices.md). Two markers are used throughout:

- **Verified**: checked on hardware, on the Razer Viper V4 Pro mouse (`1532:00E5` on its cable, `1532:00E6` through its dongle) or the Razer BlackWidow V3 Pro keyboard (`1532:025A` on its cable, `1532:025C` through its dongle). The text says which of the two.
- **From data**: implemented from data, with no hardware check. Every frame layout marked this way is believed right but has not been seen working on a device.

Notation: a command is written `class/id` in hex, e.g. `00/87`. Command classes and ids are always hex, also in prose ("class 0f"), and so are report ids, byte strings and bytes written as two hex digits in code (`1F`, `0a`, `04 00 87`). Every other number is decimal: sizes, lengths, offsets, counts, ranges, and codes written as plain numbers, such as button and action numbers, effect ids and statuses. Where a value could be read either way, the text says "decimal" or writes the hex value as `0x…`. "BE16" is a 16-bit big-endian number.

## Contents

1. [Transport](#1-transport)
2. [The 90-byte report](#2-the-90-byte-report)
3. [Command families](#3-command-families)
4. [Other wire families](#4-other-wire-families)
5. [Safety rules for untested devices](#5-safety-rules-for-untested-devices)

## 1. Transport

### 1.1 No Razer driver needed

Razer devices expose their configuration interface as an ordinary HID top-level collection, served by Windows' own HID class driver. Any user-mode program can open it and send HID feature reports with `HidD_SetFeature` and `HidD_GetFeature` from `hid.dll`; rzproto does exactly that ([`io/platform/windows/hid.rs`](../crates/rzproto/src/io/platform/windows/hid.rs)). Razer's kernel drivers are not needed and not used. **Verified** on both devices.

### 1.2 Finding devices

`io::enumerate()` ([`io/mod.rs`](../crates/rzproto/src/io/mod.rs)) lists every HID device interface with vendor id `1532`:

1. SetupDi enumerates the HID interface class. Paths are parsed for the vendor and product id, the USB interface (`MI_NN`) and the collection (`COLNN`); Bluetooth LE and classic HID paths are recognised too ([`io/path.rs`](../crates/rzproto/src/io/path.rs)).
2. Each collection is opened with access 0, which sends nothing to the device, and `HidP_GetCaps` gives its usage page, usage and input, output and feature report lengths (report id included).
3. Collections are grouped into devices by product id and the device's container id (`DEVPKEY_Device_ContainerId`), so two identical mice are two devices. A collection without a container id is grouped by its USB device node instead (the ancestor `USB\VID_1532&PID_xxxx\…` in the device tree).
4. The product id is looked up in the catalog. A Razer product id the catalog does not know is still listed, as unknown.

Cameras, COM ports and Bluetooth LE GATT services the catalog knows are joined to their devices from their own SetupDi listings (sections [1.5](#15-bluetooth-le) to [1.7](#17-serial-ports)). None of this sends anything to a device.

### 1.3 The configuration collection

A device has several collections; commands go through one of them, the channel. `Session::open` ([`session.rs`](../crates/rzproto/src/session.rs), function `choose`) picks it:

1. The candidates are the collections whose feature report is exactly as long as the entry's frame: 91 bytes (report id plus 90) for the standard frame.
2. If the catalog entry names an interface and a candidate is on it, that one is used. Verified entries accept only their interface: `MI_03` on the Viper V4 Pro, `MI_02` on the BlackWidow V3 Pro.
3. Otherwise, if only one candidate fits, it is used.
4. Otherwise each candidate is sent the firmware read `00/81` and the first that answers with status OK is used.

The handle is opened for reading and writing, or with access 0 when Windows refuses that; feature reports work either way.

### 1.4 Output and input reports

Some families (most audio devices, the AIO cooler, ARGB frames) send commands as HID output reports and answer with input reports. The collection is then opened overlapped ([`io/platform/windows/hid.rs`](../crates/rzproto/src/io/platform/windows/hid.rs), `HidReportIo`):

- Before a request, `HidD_FlushQueue` drops the input reports that queued since the last one.
- The request goes out with `WriteFile` (cancelled after 1 s if the device does not take it) or, for families that need a control transfer, `HidD_SetOutputReport`. Reports are padded with zeros to the collection's output report length, because Windows takes no other length.
- The answer is read with an overlapped `ReadFile` under a per-request timeout (cancelled with `CancelIoEx` when it runs out), or polled with `HidD_GetInputReport` by families that poll a status report. Each family's matcher decides which input report answers the request (an echoed opcode, transaction id or report id); others are skipped.
- These channels never read in the background: their input reports are read only while a request waits for its answer. (Hardware events are another matter, section [1.11](#111-hardware-events).)

All of these families are **from data**.

### 1.5 Bluetooth LE

A device connected over Bluetooth LE has no feature reports. rzproto reaches it through a vendor GATT service with the Win32 Bluetooth LE API (`BluetoothApis.dll`), not WinRT ([`io/ble.rs`](../crates/rzproto/src/io/ble.rs)):

- Windows registers every GATT service of a paired device as a device interface whose class is the service's UUID; SetupDi finds it and `CreateFile` opens it. Only devices paired with Windows and connected are found.
- `BluetoothGATTGetCharacteristics` names the characteristics, `BluetoothGATTSetCharacteristicValue` writes a request, and `BluetoothGATTRegisterEvent` delivers notifications. A request registers for notifications before it writes and unregisters after its answer: nothing listens between requests.
- Two framings travel this way: the 8-byte-header GATT framing (section [4.9](#49-8-byte-header-gatt-framing-bluetooth-le)) and the audio opcode set of the Kitty Bluetooth headsets (section [4.3](#43-the-audio-opcode-set)).

**From data**; the Windows code is untested on hardware.

### 1.6 Cameras

Webcams have no Razer configuration channel. Their standard UVC controls (brightness, contrast, saturation, sharpness, gamma, white balance, backlight compensation, gain, power-line frequency, exposure, focus, zoom, pan, tilt) are kernel-streaming properties of the camera's capture filter, read and written with `IOCTL_KS_PROPERTY` through `DeviceIoControl` on the interface Windows registers in `KSCATEGORY_VIDEO_CAMERA` ([`io/ks.rs`](../crates/rzproto/src/io/ks.rs)). The request and the answer are `KSPROPERTY_VIDEOPROCAMP_S` or `KSPROPERTY_CAMERACONTROL_S` (40 bytes: property set GUID, id and flags, then value, auto/manual flags and capabilities); ranges and defaults come from the basic-support query. Each request has a 2 s timeout. No DirectShow, Media Foundation or COM. Vendor extension-unit controls are not implemented. **From data.**

### 1.7 Serial ports

One headset, the Kraken V3 Pro, talks over a virtual COM port instead of HID ([`io/serial.rs`](../crates/rzproto/src/io/serial.rs)). Enumeration finds the port in the Ports setup class by its USB vendor and product id without opening it. A session opens it (`\\.\COMn`, 115200 baud, 8N1, DTR and RTS on), bounds each read with `COMMTIMEOUTS`, reads only while a request waits, and closes it with the session. A COM port has one owner at a time: while another program holds it, opening fails. **From data.**

### 1.8 DualLink dongles

A HyperSpeed DualLink receiver can carry a mouse and a keyboard at once ([`io/duallink.rs`](../crates/rzproto/src/io/duallink.rs)). Windows sees one USB device, the product id of the dongle both are paired to, and both devices answer on its configuration collection. The dongle routes a request by bit 7 of the transaction id: set for the keyboard (`0x80 | n`), clear for the mouse.

- `io::enumerate()` does not ask the dongle anything. Discovery, `io::duallink::discover`, which rzctl runs on the enumerated devices (`io::enumerate_paired()` is the same two steps in one call), opens each HyperSpeed DualLink dongle in a read-only session, sends it two reads, `00/bf` (the paired product ids) and `00/c5` (the primary one), and lists the second device after the first. No setting is changed.
- A Turret receiver always carries its mouse and one keyboard, whose transaction ids are `0xF0 | n`; the keyboard is added without any traffic.
- A device reached through another device's dongle uses the dongle's collection and lock and is always treated as untested.

The two verified dongles (`00E6`, `025C`) are not DualLink dongles in the catalog and are driven as single devices. **From data.**

### 1.9 Taking turns: the device lock

rztray and rzctl can run at the same time. If both talked to a device at once, one could read the answer to the other's command. Every session therefore holds a named mutex per device while it is open ([`io/lock.rs`](../crates/rzproto/src/io/lock.rs), [`io/platform/windows/lock.rs`](../crates/rzproto/src/io/platform/windows/lock.rs)):

- The name is `Local\rzproto-` plus a name fixed for the verified products (`viper-v4-pro`, `blackwidow-v3-pro`), else the product id in four hex digits (`Local\rzproto-00c0`). Every link of a product (cable, dongle, Bluetooth) shares it; both devices on a DualLink dongle take the dongle's.
- A session waits up to 5 s for the mutex, then fails with "another program has been using the device for too long". A mutex abandoned by a process that exited is taken over.

### 1.10 Coexisting with Synapse

Razer Synapse, if it is installed and running, talks to the same collection and does not take this lock. rzproto cannot prevent the two from interleaving; it detects it instead:

- An answer whose class and id are not the request's fails with "sent `cc/ii` but got a response for `cc/ii`; is another program (Synapse?) using the device?" (`Error::Mismatch`). The command is not retried; running it again usually works.
- On entries whose transaction ids roll (section [2.2](#22-transaction-ids)), an answer that does not echo the request's id fails the same way (`Error::TidMismatch`).
- rztray treats both errors, like a timeout or a busy device, as "the device did not answer" rather than as a refused setting.

**Driver mode.** Devices on the 90-byte report have a device mode, read with `00/84` and set with `00/04 [mode, 0]`: `00` normal, `03` driver. Synapse puts devices in driver mode while it runs. In driver mode the BlackWidow V3 Pro waits for the host: its lighting freezes and the Fn keys do nothing. Synapse sets normal mode when it quits; if it was killed, the keyboard stays in driver mode. rztray never sets driver mode; it shows the mode and offers to set it back (`rzctl kbd mode normal`, or the button on the Lighting page). On untested devices rzproto refuses any mode but normal (`cap::identity::set_device_mode`). Reading the mode is verified on both devices.

### 1.11 Hardware events

A device of the 90-byte report says on its own when something changed on it, in a 16-byte input report with id `05` on a collection beside the configuration collection ([`io/events.rs`](../crates/rzproto/src/io/events.rs)):

| Byte | Meaning |
|---|---|
| 0 | `05`, the report id |
| 1 | the event: `02` the DPI changed |
| 2..3 | DPI X, big-endian |
| 4..5 | DPI Y, big-endian |

Pressing the DPI button of the Viper V4 Pro with stages 400, 800 and 1600 sends `05 02 01 90 01 90`, `05 02 03 20 03 20`, `05 02 06 40 06 40` in turn. It does so in normal mode, with no Synapse running and no driver mode.

The collection is a generic desktop one without a usage (page `0001`, usage `00`) with 16-byte input reports: on the Viper V4 Pro's dongle `MI_01`, `COL06`. `COL05` has the same shape (key reports, id `04`), so rzproto listens on every collection of that shape and takes only the reports it understands. Synapse's code names more events (`01` profile, `08` brightness, `09` wireless and others); rzproto reads none of them yet.

rzproto waits for them with one overlapped `ReadFile` per collection and a single wait on all of them ([`io/platform/windows/events.rs`](../crates/rzproto/src/io/platform/windows/events.rs)): the thread runs only when the device sends a report. Nothing is sent to the device and its lock is not taken, so listening never gets in the way of a request, of rzctl or of Synapse. rztray keeps one such thread per connected device and puts the DPI the device names into what it shows, without asking the device.

**Verified** on the Viper V4 Pro, on its cable and through its dongle (the reports were captured through the dongle; on the cable rztray was seen to follow the button); the format is the same in Synapse's code for every device of the 90-byte report (**from data**).

## 2. The 90-byte report

Most devices are configured with one report format, the 90-byte command report ([`proto/p25.rs`](../crates/rzproto/src/proto/p25.rs)). On the two verified devices and on most others it is HID feature report 0: a 91-byte buffer, the report id `00` followed by 90 bytes.

### 2.1 Layout

Offsets are into the 90 bytes after the report id.

| Offset | Size | Field | Request | Answer |
|---|---|---|---|---|
| 0 | 1 | status | `00` | see [2.3](#23-status) |
| 1 | 1 | transaction id | see [2.2](#22-transaction-ids) | echoes the request's |
| 2 | 2 | remaining packets | `00 00` | ignored |
| 4 | 1 | protocol type | `00` | ignored |
| 5 | 1 | data size | the command's argument count | the answer's data size |
| 6 | 1 | command class | | echoes the request's |
| 7 | 1 | command id | bit 7 set for a read | echoes the request's |
| 8 | 80 | arguments | zero-padded | the answer's data |
| 88 | 1 | checksum | XOR of bytes 2 to 87 | the same, checked |
| 89 | 1 | reserved | `00` | ignored |

- A request whose arguments do not fit is refused before anything is sent.
- The data size is the command's: rzproto sends a fixed size per command (listed in the tables below), which may be larger than the arguments it sets. The size is command-specific and, for a read, need not equal the length of the answer: the class 18 audio reads `18/80`, `18/81` and `18/90` are sent with size 2 and answered with 4, 12 and 3 bytes (section [3.19](#319-audio-over-the-90-byte-report)).
- A read is a command whose id has bit 7 set (`Command::is_read`). A write's id is usually the read's with bit 7 clear (`04/86` reads what `04/06` writes), with exceptions noted per family.
- The answer's data are the first `size` bytes of the arguments. rzproto checks that an answer holds at least the bytes it decodes (`Session::query`), else the read fails with "unexpected response".

### 2.2 Transaction ids

`TidPolicy` in [`catalog/mod.rs`](../crates/rzproto/src/catalog/mod.rs), counters in `TidCounter` ([`proto/p25.rs`](../crates/rzproto/src/proto/p25.rs)):

- **Fixed**: the same id on every request, and the answer's id is not checked. The verified devices use this: `1F` for the Viper V4 Pro on both links and for the BlackWidow V3 Pro on its cable, `9F` for the BlackWidow V3 Pro through its dongle. **Verified.**
- **Rolling** `{ or, wrap }`: a counter `0, 1, ..., wrap - 1, 0, ...` per device, each sent as `counter | or`. Every untested entry on the 90-byte report uses `wrap` 31 (ids 0 to 30), with `or` 0, or `80` on keyboard dongles that a mouse can share. The answer must echo the id (section [1.10](#110-coexisting-with-synapse)). **From data.**
- **Per group**: a policy per command or class, each with its own counter. The receiver docks and dongles use `E0 | n` for every command but the pairing commands `00/41` and `00/46`, which use plain `n`. **From data.**

### 2.3 Status

| Value | Meaning | rzproto |
|---|---|---|
| `00` | new: no answer yet | waits and reads again |
| `01` | busy | waits and reads again |
| `02` | OK | the answer |
| `03` | failed | error |
| `04` | timeout: through a dongle, the device is off or asleep | error |
| `05` | not supported | error |

Any status but OK fails the command (`Session::command`). A dongle answers busy until the device behind it has replied over the radio, and timeout when the device is off or asleep; both are seen through the Viper V4 Pro's dongle.

### 2.4 Checksum

XOR of bytes 2 to 87 (status, transaction id and the reserved byte are left out), stored at byte 88 (`CrcSpec::STANDARD`). rzproto sets it on requests and checks it on every answer; an answer with a bad checksum fails with "response has a bad checksum". Frames of other lengths have their own range and position (section [2.6](#26-frame-variants)).

### 2.5 Timing

`P25::exchange` ([`proto/p25.rs`](../crates/rzproto/src/proto/p25.rs)): send the request with `HidD_SetFeature`, wait `first_ms`, then read the answer with `HidD_GetFeature` up to `attempts` times, `step_ms` apart, while it is busy or new.

| Timing | first_ms | step_ms | attempts | Used by |
|---|---|---|---|---|
| `Timing::WIRED` | 5 | 10 | 100 | cables, both verified devices included |
| `Timing::DONGLE` | 30 | 30 | 50 | dongles and Bluetooth, both verified dongles included |
| `Timing::DUALLINK` | 25 | 25 | 60 | DualLink dongles |

A few untested entries carry their own values (first wait up to 100 ms, up to 100 attempts). After the last attempt the request fails as busy, so a wired request gives up after about one second and a dongle request after about 1.5 s. Each read is checked, in this order: checksum, class and id echo, transaction id echo (rolling ids only), then status. A wrong class or id ends the exchange with an error at once; it is not retried. **Verified** for the wired and dongle timing.

**When the answer arrives, and why it is not read sooner.** Measured on the Viper V4 Pro's dongle (`00E6`) with the mouse awake at 4000 Hz, firmware 1.4.1.0, reads only ([`tests/live_timing.rs`](../crates/rzproto/tests/live_timing.rs), which says how to run it), in microseconds after `HidD_SetFeature` returned. **Verified.**

| What | Exchanges | Result |
|---|---|---|
| Answer there at a first read after 8 ms | 300 | 205 of 300 |
| Answer there at a first read after 10, 12, 13, 14, 15, 16, 18, 20 or 30 ms | 300 each | 300 of 300 each; no read failed, none returned another command's answer |
| When the read that returned the answer was asked, reading every 1 ms | 300 | min 8292, median 9807, p95 10894, p99 11411, max 11487 |
| The same, reading back to back (which delays the answer) | 600 | min 8999, median 10272 to 10869, p95 11754 to 12384, p99 12394 to 12766, max 13006 |
| The same request again after one whose answer was never read, first read after 1, 2, 3 or 5 ms | 300 each | OK at the first read in 300 of 300 each: the old answer, sooner than any answer arrives; a second OK, the new answer, followed in all |
| The same, first read after 7 ms | 300 | OK at the first read in 300; a second OK followed in 291 |
| The same, first read after 15 ms | 300 | one OK, at the first read, in 300: by then the new answer had replaced the old one |

What the dongle holds, from the same runs:

- For up to 0.5 ms after the request (the last such read was asked 0.5 ms after it and returned 1.0 ms after it, in 1500 exchanges) a read still returns the report of the request before: busy, with that request's class and id, once its answer was read.
- The answer is handed out once: the read after the one that returned it says busy again.
- An answer that was never read (the exchange was given up) stays until it is read or the next answer replaces it. When the same request is sent again, a read returns that old answer, OK, at any time before the new answer arrives (the rows above: at 1 to 7 ms in every exchange). With the mouse's fixed transaction id it cannot be told from the new one.
- Reads that follow each other without a pause sometimes fail with `ERROR_GEN_FAILURE` (87 of about 31,600 reads, between 0 and 11 ms after the request). With 1 ms or more between reads none of 6453 did, apart from 3 asked within 2 µs of the request.

So an awake mouse answers well before the first read at 30 ms, and a read of the answer 15 ms after the request would halve an exchange (tried: 16.2 ms a read instead of 31, `rzctl status` 0.29 s instead of 0.50 s, `rzctl dump` 0.60 s instead of 1.09 s). It was not adopted. The third point is why: whenever the new answer is late (the mouse asleep or slow), an earlier read finds an answer that an exchange before left unread, and takes it for the new one. The read at 30 ms has the same weakness with twice the margin, and making the earlier read safe needs the engine to know that nothing unread is left and nothing late is on its way, which a fixed transaction id does not let it know. Two attempts at such a rule were reviewed and both had a hole; the branch `opt/early-read` keeps them.

### 2.6 Frame variants

The same layout travels in other report ids and lengths on some untested devices (`P25Frame` in [`catalog/mod.rs`](../crates/rzproto/src/catalog/mod.rs)). The arguments shrink to what fits between the 8-byte header and the 2 bytes after them.

| Report id | Length after the id | Checksum: XOR of | at | Devices |
|---|---|---|---|---|
| `00` | 90 | 2..=87 | 88 | almost every device, both verified ones included |
| `04`, `0A` | 90 | 2..=87 | 88 | controllers |
| `07`, `10` | 90 | 2..=87 | 88 | some audio devices, a chair |
| `07`, `08` | 63 | 2..=60 | 61 | short-report headsets |
| `07` | 64 | 0..=61 | 62 | short-report headsets |
| `08` | 64 | 2..=61 | 62 | short-report headsets |

All variants but the first row are **from data**.

### 2.7 A worked example

Reading the firmware version (`00/87`, 4 data bytes) from a wired device with fixed transaction id `1F`. The answer is synthetic: it shows firmware 1.5.0.0, not a real unit's readout.

Request, as passed to `HidD_SetFeature` (91 bytes; the zeros from byte 9 of the buffer to the checksum are left out):

```
buffer offset  0   1   2   3   4   5   6   7   8   9 ... 88  89  90
report         id  0   1   2   3   4   5   6   7   8 ... 87  88  89
               00  00  1f  00  00  00  04  00  87  00 ... 00  83  00
```

Byte 88 of the report is `04 ^ 00 ^ 87 = 83`: the XOR of the size, class and id, every other byte from 2 to 87 being zero.

Answer, as read with `HidD_GetFeature` after 5 ms:

```
00  02  1f  00 00  00  04  00  87  01 05 00 00  00 ... 00  87  00
id  st  tid            size cls id  data (4)                crc
```

Status `02` (OK), the class and id echoed, data `01 05 00 00`, checksum `04 ^ 87 ^ 01 ^ 05 = 87`. rzproto decodes it as firmware 1.5.0.0 (`cap::identity::firmware_87`).

## 3. Command families

One section per capability family in [`crates/rzproto/src/cap/`](../crates/rzproto/src/cap). Each table lists what rzproto sends: command, data size, the arguments it puts in the request, and what the answer holds. "→" separates the request's arguments from the answer's data. A family's commands, ranges and encodings for a particular device come from its catalog entry.

Many commands take a storage or profile byte first. `01` is the device's live settings (also called profile 1); rzproto reads and writes there unless the table says otherwise.

### 3.1 Identity (class 00)

Every device on the 90-byte report has these commands ([`cap/identity.rs`](../crates/rzproto/src/cap/identity.rs)). The reads are **verified** on both devices (`00/93` through the dongles), except `00/81`, which rzproto sends only when choosing between candidate collections, as a fallback when an untested device refuses `00/87`, and in dumps.

| Command | Size | Arguments → answer | Meaning |
|---|---|---|---|
| `00/87` | 4 | → `[a, b, c, d]` | firmware version a.b.c.d |
| `00/81` | 2 | → `[major, minor]` | short firmware version; untested devices fall back to it when `00/87` is refused |
| `00/93` | 4 | → `[a, b, c, d]` | the dongle's own firmware; answers only through a dongle |
| `00/82` | 22 | → ASCII, NUL-padded | serial number |
| `00/86` | 3 | → `[layout, edition, …]` | keyboard layout code, and edition (0 black, 128 white, others colour variants) |
| `00/84` | 2 | → `[mode, 0]` | device mode: `00` normal, `03` driver |
| `00/04` | 2 | `[mode, 0]` | sets the device mode (section [1.10](#110-coexisting-with-synapse)) |

The layout code is `0x80 |` the code on Mac layouts. Codes 0, 1, 2, 5, 8, 11, 19 and 21 are ANSI-shaped, 9 is Korean (ANSI with two more keys), 12 Japanese, every other one ISO (`KbdLayout::from_code` in [`keyboard.rs`](../crates/rzproto/src/keyboard.rs)). rzproto uses it to know which keys a keyboard has.

Dumps mask the serial number except its last four characters, in the decoded value and the raw frames alike (`cap::identity::mask_serial`).

### 3.2 Power and battery (class 07)

[`cap/power.rs`](../crates/rzproto/src/cap/power.rs). The battery, sleep and low-battery commands are **verified** on both devices; dimming on the keyboard; the rest is from data.

| Command | Size | Arguments → answer | Meaning |
|---|---|---|---|
| `07/80` | 2 | → `[0, level]` | battery level, 0 to 255 (shown as a percentage, rounded to nearest) |
| `07/84` | 2 | → `[0, status]` | charging. Mouse: 0 or 1. Keyboard: 1 charging, 4 fast charging; 5 full and 6 at the charge limit count as not charging |
| `07/83` | 2 | → seconds, BE16 | idle time before sleep |
| `07/03` | 2 | seconds, BE16 | sets it |
| `07/88` | 2 | `[0]` → `[0, on]` | auto sleep on or off (keyboard) |
| `07/08` | 2 | `[0, on]` | sets it; rzproto sends it before `07/03` |
| `07/81` | 1 | → `[byte]` | low-battery threshold, 0 to 255 |
| `07/01` | 1 | `[byte]` | sets it |
| `07/8b` | 5 | `[0]` → `[0, on, seconds BE16, level]` | dim the backlight on battery (keyboard) |
| `07/0b` | 5 | `[0, on, seconds BE16, level]` | sets it |
| `07/93`, `07/13` | 3 | `[profile, on, level]` | smart dimming: level 0 half, 1 quarter, 2 off; profile 1 |
| `07/95` | 1 | → `[on]` | low-power state (read only; the same id with 3 bytes is the dongle LEDs, section [3.12](#312-dongle-leds-and-link-quality)) |
| `00/b9` | 1 | → `[code]` | a Naga's side plate (0 none, then 2, 7, 12 or 6 buttons for codes 1 to 4), or a keyboard's wrist rest (1 attached); read only |
| `00/b7` | 1 | → `[on]` | a wrist rest's external power; read only |

Encodings on the verified devices:

| | Viper V4 Pro | BlackWidow V3 Pro |
|---|---|---|
| Sleep | seconds, 60 to 900, always on | minutes (sent as seconds, read back rounded up), 15 to 60, or off |
| Low-battery threshold | 5 to 100 % | 5 to 24 % |
| Percent to byte | `(p * 255 + 50) / 100` (half up) | the same |
| Dimming | none | 1 to 15 minutes, to level `14` (20 %); off sends `on` 0 with 1 minute |

The keyboard's threshold stops at 24 % because 25 % would encode as `40`, outside the `0C..3F` range rzproto keeps it in. Other entries may round up instead (`Rounding::Ceil`), or store the sleep time little-endian (`ByteOrder::Little`).

### 3.3 DPI (class 04)

[`cap/dpi.rs`](../crates/rzproto/src/cap/dpi.rs). The stage table is **verified** on the Viper V4 Pro; the single-value form is from data.

| Command | Size | Arguments → answer | Meaning |
|---|---|---|---|
| `04/86` | 80 | `[profile]` → `[profile, active, n, {stage, X BE16, Y BE16, 0, 0} × n]` | the stage table; `active` and the stage numbers are 1-based in the answer |
| `04/06` | 3 + 7n | `[profile, active, n, {stage, X BE16, Y BE16, 0, 0} × n]` | sets it; `active` is 1-based, the stage numbers 0-based |
| `04/85` | 7 | `[profile]` → `[profile, X BE16, Y BE16, 0, 0]` | a single DPI value |
| `04/05` | 7 | `[profile, X BE16, Y BE16, 0, 0]` | sets it |

On the Viper V4 Pro: 1 to 5 stages, 100 to 50000 DPI in steps of 1, X and Y independent. Setting one DPI value replaces the table with a single active stage. Other entries give their own range, step, stage count and whether X and Y may differ. Writes go to profile 1, then to the active onboard profile when the device has several and another one is in use (that profile is read first and skipped when it already holds the table).

### 3.4 Polling rate (class 00)

[`cap/polling.rs`](../crates/rzproto/src/cap/polling.rs). Three encodings; the entry names one. `00/40` is **verified** on the Viper V4 Pro; the others are from data.

| Encoding | Read | Write | Code |
|---|---|---|---|
| `00/40` | `00/c0` size 2: `[1]` → `[1, code]` | `00/40` size 2: `[1, code]` | 8000 / rate: `01` 8000, `02` 4000, `04` 2000, `08` 1000, `10` 500, `20` 250, `40` 125 Hz |
| `00/0e` | `00/8e` size 2: `[profile]` → `[profile, code]` | `00/0e` size 2: `[profile, code]` | 1000 / rate: 1, 2, 3, 4, 5, 8, 10 for 1000, 500, 333, 250, 200, 125, 100 Hz |
| `00/05` | `00/85` size 1: → `[code]` | `00/05` size 1: `[code]` | as `00/0e`, no profile |

The Viper V4 Pro takes 125, 500, 1000, 2000, 4000 and 8000 Hz. Per-profile encodings write profile 1, then the active profile, as DPI does.

### 3.5 Sensor (class 0b)

[`cap/sensor.rs`](../crates/rzproto/src/cap/sensor.rs). Only the smart-tracking engine of the Viper V4 Pro is implemented; the others fail as not implemented. **Verified** on the Viper V4 Pro.

The tracking commands start with `[0, 4]` (calibration class 0, sensor 4).

| Command | Size | Arguments → answer | Meaning |
|---|---|---|---|
| `0b/83` | 3 | `[0, 4]` → `[0, 4, on]` | smart tracking on or off |
| `0b/03` | 3 | `[0, 4, on]` | sets it |
| `0b/8b` | 4 | `[0, 4]` → `[0, 4, mode, value]` | lift mode: 1 one distance (`value` + 1 is 1 to 3), 4 separate lift-off and landing distances |
| `0b/0b` | 4 | `[0, 4, mode, value]` | sets it (`value` 0 with mode 4) |
| `0b/85` | 10 | `[0, 4]` → `[0, 4, ?, lift-off − 1, landing − 1, …]` | the asymmetric distances |
| `0b/05` | 10 | `[0, 4, lift-off − 1, landing − 1]` | sets them |
| `0b/94` | 3 | `[1]` → `[1, on, degrees]` | sensor rotation; degrees are signed (two's complement) |
| `0b/14` | 3 | `[1, on, degrees]` | sets it; −44 to 44 on the Viper V4 Pro |
| `0b/90` | 2 | `[1]` → `[1, on]` | dynamic sensitivity on or off |
| `0b/10` | 2 | `[1, on]` | sets it |
| `0b/91` | 2 | `[1]` → `[1, mode]` | its curve: 0 classic, 1 natural, 2 jump, 3 a custom curve |
| `0b/11` | 2 | `[1, mode]` | sets it (not a custom curve) |

The read `0b/85` has one byte more before the distances than the write `0b/05`: never write a read's data back as it came. The distances are sent less one. Ranges: one distance 1 to 3; lift-off 2 to 26 and landing 1 to 25, landing below lift-off. Setting tracking sends `0b/03 [0, 4, 1]`, then `0b/0b`, then (for separate distances) `0b/05`; turning it off sends only `0b/03 [0, 4, 0]`. Dynamic sensitivity sends `0b/10 [1, 1]` then `0b/11`; off sends only `0b/10 [1, 0]`.

### 3.6 Buttons (class 02)

[`cap/buttons.rs`](../crates/rzproto/src/cap/buttons.rs), actions in [`action.rs`](../crates/rzproto/src/action.rs). **Verified** on the Viper V4 Pro, both layers.

| Command | Size | Arguments → answer |
|---|---|---|
| `02/8c` | 10 | `[profile, button, layer]` → `[profile, button, ?, fn, len, data…]` |
| `02/0c` | 10 | `[profile, button, layer, fn, len, data…]` (up to 5 data bytes) |

Profile is 1; layer 0 is normal, 1 Hypershift. Byte 2 of the answer is not the layer (the Viper V4 Pro, firmware 1.3, always answers 1 there); rzproto ignores it, and takes an answer as a read only when it names the profile and button asked for (likewise the profile and key of section [3.7](#37-keys-class-02), where the third byte of a single-key answer is not compared either, and the slot of the game-mode selection and combos). The Viper V4 Pro's buttons: `01` left, `02` right, `03` middle, `04` back, `05` forward, `09` wheel up, `0A` wheel down, `60` the DPI button underneath.

Actions, shared with the keys of section [3.7](#37-keys-class-02):

| fn (decimal) | Data | Action |
|---|---|---|
| 0 | none | disabled |
| 1 | `[button]` | a mouse button: 1 left, 2 right, 3 middle, 4 back, 5 forward, 9 and 10 wheel up and down, 104 and 105 wheel left and right |
| 2 | `[modifiers, usage]` | a key: HID modifier bits and keyboard usage |
| 6 | `[1]` up, `[2]` down, `[6]` cycle up, `[7]` cycle down, `[5, X BE16, Y BE16]` hold for that DPI | DPI |
| 7 | `[1]` next, `[2]` previous, `[3, id]` profile id, `[4]` cycle up, `[5]` cycle down | switch onboard profile (keyboards) |
| 9 | `[81]` power, `[82]` sleep, `[83]` wake | system power key (keyboards) |
| 10 | usage BE16 | a consumer-page usage (volume, media keys) |
| 11 | `[1]` | double click |
| 12 | `[1]` | Hypershift while held (keyboards) |
| 13 | `[modifiers, usage, period BE16]` | key turbo; period in ms is 1000 / rate |
| 14 | `[button, period BE16]` | mouse button turbo |
| 16 | `[input]` | a controller input (controllers only) |

The `fn` numbers and the mouse button numbers in this table are decimal: `fn` 10 is the byte `0A` and `fn` 16 the byte `10`.

Anything else (macros, for instance) is kept as raw bytes, so a mapping can be read and written back unchanged. Profile, power and Hypershift actions are refused on mice; DPI actions are refused on keyboards.

### 3.7 Keys (class 02)

[`cap/keys.rs`](../crates/rzproto/src/cap/keys.rs). `02/8d` and `02/0d` are **verified** on the BlackWidow V3 Pro; the batch and analog forms are from data.

| Command | Size | Arguments → answer | Used by |
|---|---|---|---|
| `02/8d` | 10 | `[profile, key, layer]` → `[profile, key, layer, fn, len, data…]` | most keyboards |
| `02/0d` | 10 | `[profile, key, layer, fn, len, data…]` | most keyboards, and the third analog generation |
| `02/9e` | 80 | `[profile, {key, layer, 0 × 7} × n]` → `[profile, {key, layer, fn, len, data × 5} × n]`, n ≤ 8 | third analog generation (read) |
| `02/92` | 10 | `[profile, key, layer]` → `[profile, key, layer, actuation × 2, fn, len, data…]` | first analog generation (read) |
| `02/12` | 10 | `[profile, key, layer, actuation × 2, fn, len, data…]`, at most 3 data bytes | first analog generation (write) |

The profile is the onboard slot (1 to 4 on the BlackWidow V3 Pro); rztray and rzctl default to the one in use. Key ids are the firmware's key-position numbers, not HID usages: 1 is the key left of 1, 2 to 11 the digits, 16 Tab, 30 Caps Lock, 44 left Shift, 58 left Ctrl, 61 Space, 110 Esc, 112 to 123 F1 to F12 (`Key::ALL` in [`keyboard.rs`](../crates/rzproto/src/keyboard.rs) lists the 111 keys the BlackWidow V3 Pro can remap, with the HID usage each sends by default). The Windows keys, Fn, the media keys and the roller cannot be remapped in that keyboard. Which keys exist depends on the layout code of `00/86` (ISO and Japanese boards have the keys left of Enter and right of left Shift, ANSI and Korean boards the one above Enter, Japanese and Korean boards their IME keys).

### 3.8 Onboard profiles (class 05)

[`cap/profiles.rs`](../crates/rzproto/src/cap/profiles.rs). `05/81`, `05/84` and `05/04` are **verified** on the BlackWidow V3 Pro; the rest is from data.

| Command | Size | Arguments → answer | Meaning |
|---|---|---|---|
| `05/8a` | 1 | → `[n]` | slots the firmware has |
| `05/81` | 80 | → `[count, id…]` | the slots that hold a profile |
| `05/84` | 1 | → `[id]` | the profile in use |
| `05/04` | 1 | `[id]` | switches to it |
| `05/02` | 1 | `[id]` | creates profile `id` |
| `05/03` | 1 | `[id]` | deletes it |
| `05/0b` | 1 | `[id]` | resets it to the firmware's defaults |
| `05/88` | chunk + 5 | `[id, offset BE16, 0, 0]` → `[id, offset BE16, size BE16, bytes…]` | a profile's name block, read in chunks of 64; never written |

Slot 1 always exists. rzproto switches only to slots that `05/81` lists.

### 3.9 Lighting, class 0f

[`cap/light0f.rs`](../crates/rzproto/src/cap/light0f.rs), effects in [`effect.rs`](../crates/rzproto/src/effect.rs). Brightness and effects are **verified** on the BlackWidow V3 Pro, region 0.

| Command | Size | Arguments → answer | Meaning |
|---|---|---|---|
| `0f/84` | 3 | `[1, region]` → `[1, region, value]` | brightness 0 to 255 |
| `0f/04` | 3 | `[1, region, value]` | sets it; value is `floor(percent × 255 / 100)` |
| `0f/82` | 80 | `[1, region]` → `[1, region, effect…]` | the stored effect |
| `0f/02` | 2 + effect | `[1, region, effect…]` | sets it |
| `0f/80` | 80 | → `{region, update rate, data type, x, y} × n` | the regions the device has |
| `0f/81` | 80 | `[region]` → `[region, effect id…]` | the effects a region can show |

The BlackWidow V3 Pro has one region, 0. Other entries name their regions (1 scroll wheel, 4 logo, 5 backlight, `0A` underglow and so on); entries that name none use region 0 and accept the ids `0f/80` lists. On untested devices, region 0's brightness is read through the first region `0f/80` lists, and an effect the entry does not list is refused. Some devices keep no brightness: rzproto then scales the effect's colours instead (each channel times the percentage, rounded up).

An effect is `[effect, flags, rate, n, rgb × n]`:

| Effect | id (decimal) | Bytes | Notes |
|---|---|---|---|
| off | 0 | `00 00 00 00` | |
| static | 1 | `01 00 00 01 RR GG BB` | |
| breathing | 2 | `02 F 00 n rgb…` | F 1 one colour, 2 two colours, 3 random (n 0) |
| spectrum | 3 | `03 00 00 00` | |
| wave | 4 | `04 D R 00` | D 1 right, 2 left; R `4B` slow, `28` medium, `0F` fast (75, 40 and 15 decimal) |
| reactive | 5 | `05 00 S 01 rgb` | S 3 slow, 2 medium, 1 fast: how long a key stays lit |
| ripple | 6 | `06 00 28 01 rgb` | |
| starlight | 7 | `07 F S n rgb…` | F as breathing, S as reactive |
| custom frame | 8 | `08 …` | the device shows frames a program sends; rzctl and rztray do not offer it as an effect (ARGB ports are switched to it before a frame, section [3.17](#317-docks-fans-argb-chairs)) |
| wheel | 12 | `0c D 28 00` | D as wave |

### 3.10 Lighting, class 03

[`cap/light03.rs`](../crates/rzproto/src/cap/light03.rs): older mice, older keyboards, single-LED devices and laptop keyboards. **From data.**

| Command | Arguments → answer | Meaning |
|---|---|---|
| `03/0a` | `[effect, …]`, 1 to 9 bytes | the effect of every LED at once; no read |
| `03/0d` | `[1, 1, effect, rgb…]` | sent before `03/0a` by mice whose brightness the host applies |
| `03/0b` | `[FF, row, start, end, rgb…]`, at most 22 LEDs | one row of a custom frame |
| `03/0c` | `[start, end, rgb…]`, at most 26 LEDs | a custom frame on a one-row LED bar |
| `03/83`, `03/03` | `[1, led, value]` | brightness of one LED |
| `03/80`, `03/00` | `[store, led, on]` | an LED on or off |
| `03/82`, `03/02` | `[1, led, effect]` | an LED's own effect: 0 static, 2 breathing, 4 spectrum |
| `03/81`, `03/01` | `[1, led, r, g, b]` | an LED's own colour |
| `03/89` | → `[count, led id…]` | the LED ids the device has |

Frames are shown with `03/0a [5, 0]` on most devices, or as their rows arrive on some laptops; one laptop variant sends its frame rows to a second collection without reading answers. Laptop backlight brightness is LED 5 in 6.25 % steps.

### 3.11 Game mode

[`cap/gamemode.rs`](../crates/rzproto/src/cap/gamemode.rs). The LED form is **verified** on the BlackWidow V3 Pro; the others are from data.

| Encoding | Commands | Meaning |
|---|---|---|
| LED | `03/80` size 3: `[0, 8]` → `[0, 8, on]`; `03/00` size 3: `[0, 8, on]` | the game-mode LED (LED 8); on the BlackWidow V3 Pro this is game mode. LED 7 is the macro-recording LED (read only) |
| Selection | `00/da` size 3: `[slot]` → `[slot, sel, ext]`; `00/5a` size 3 or 2 | what game mode locks, per onboard profile: bits 0–1 the Windows key (written as both), bit 2 Alt+Tab, bit 3 Alt+F4; `ext` bits 1–3 enable custom combos 1–3 |
| Combos | `00/dd`, `00/5d` size 10: `[slot, {keys, id1, id2} × 3]` | up to three custom key combos of one or two keys (key ids as in section [3.7](#37-keys-class-02)) |
| Laptop | `00/88`, `00/08` size 4: `[state, 0, 0, 0]` | the laptop's game mode |

On the BlackWidow V3 Pro rzproto sets only the LED; key locks are sent only to keyboards whose entry has the selection encoding.

### 3.12 Dongle LEDs and link quality

[`cap/dongle.rs`](../crates/rzproto/src/cap/dongle.rs). `07/95`, `07/15` and `07/96` are **verified** through the Viper V4 Pro's dongle.

| Command | Size | Arguments → answer | Meaning |
|---|---|---|---|
| `07/95` | 3 | → `[led1, led2, led3]` | what the dongle's three LEDs show: 0 off, 1 battery, 2 link quality, 3 polling rate, 4 DPI stage |
| `07/15` | 3 | `[led1, led2, led3]` | sets them |
| `07/96` | 1 | → `[q]` | link quality: 1 red, 2 orange, 3 yellow, 4 green |
| `07/90`, `07/10` | 1 | `[mode]` | a single indicator LED (other dongles, some keyboards): 1 connection, 2 battery level, 3 low-battery warning |

### 3.13 Scroll wheel

[`cap/scroll.rs`](../crates/rzproto/src/cap/scroll.rs). **From data.** Every command's arguments are `[profile, value]`, profile 1.

| Read | Write | Setting |
|---|---|---|
| `02/94` | `02/14` | tactile or free-spinning wheel |
| `02/96` | `02/16` | scroll acceleration on or off |
| `02/a2` | `02/22` | acceleration level |
| `02/97` | `02/17` (size 80) | smart reel on or off |
| `02/a3` | `02/23` | smart reel threshold |
| `02/b0` | `02/30` | wheel mode on wheels with three modes (tactile, free spin, micro steps) |
| `15/8b` | `15/0b` | the modes the wheel's mode button cycles through; written before every `02/30` |

### 3.14 Analog keys

[`cap/analog.rs`](../crates/rzproto/src/cap/analog.rs). **From data.**

| Command | Size | Arguments |
|---|---|---|
| `02/99`, `02/19` | 2 + 5n | `[0, profile, {key, release BE16, press BE16} × n]`, n ≤ 15: actuation points |
| `02/9a`, `02/1a` | 2 + 6n | `[0, profile, {key, on, release BE16, press BE16} × n]`, n ≤ 13: rapid trigger |
| `02/a0`, `02/20` | 2 | `[profile, on]`: continuous rapid trigger |
| `02/a7`, `02/27` | 15 | `[profile, n, on, {key1, key2, mode} × n]`, n ≤ 4: Snap Tap pairs |
| `02/ac`, `02/2c` | 11 | `[profile, n, on, {key, usage} × n]`, n ≤ 4: single-key Snap Tap |
| `02/a8`, `02/28` | 2 | `[profile, level]`: bottom dead zone, only the raw levels the entry lists |
| `02/b1`, `02/31` | 7 | `[profile, n, on, key × 4]`: dual-key priority |

Travel is two big-endian bytes, 16380 per millimetre (1638 = 0.1 mm), up to the entry's travel (4.0 mm, or 2.8 mm on the low-profile board). Key 255 in `02/19` and `02/1a` means every key. The first analog generation keeps a key's actuation in its key record instead (`02/92`, `02/12`, section [3.7](#37-keys-class-02)), one byte from 1.5 to 3.6 mm.

### 3.15 OLED (class 17)

[`cap/oled.rs`](../crates/rzproto/src/cap/oled.rs): the screen and dial of the BlackWidow V4 Pro 75%. **From data.** Reads are the write with bit 7 set.

| Write | Setting |
|---|---|
| `17/0d`, `17/02` | home screen item and its parameters |
| `17/14`, `17/15` | enabled animation and picture slots |
| `17/03` | screen brightness, 0 to 100 % |
| `17/04` | time back to the home screen |
| `17/06` | minutes before dimming, 0 never |
| `17/12` | low-battery warning, percent, 0 off |
| `17/16` | screensaver |
| `17/0c` | roller direction |

Read only: `17/85` language, `17/93` low-power mode, `17/80` and `17/81` the dial's active and enabled modes. Uploading pictures, animations and fonts uses another interface and is not implemented.

### 3.16 Laptops

[`cap/thermal.rs`](../crates/rzproto/src/cap/thermal.rs) and [`cap/laptop.rs`](../crates/rzproto/src/cap/laptop.rs). **From data**; no laptop has been tried.

| Read | Write | Arguments | Setting |
|---|---|---|---|
| `0d/80` | | | fan ids |
| `0d/82` | `0d/02` | `[1, fan, mode, manual]` | performance mode, automatic or fixed fan speed |
| `0d/81` | `0d/01` | `[1, fan, rpm / 100]` | fixed fan speed |
| `0d/87` | `0d/07` | `[1, 1 (CPU) or 2 (GPU), level]` | custom mode levels |
| `0d/89` | `0d/09` | `[0, mode]` | GPU mode |
| `0d/88` | | | measured fan speed |
| `07/92` | `07/12` | `[on << 7 \| percent]` | battery charge limit |
| `07/8f` | `07/0f` | `[bits]` | power-control bits |
| `07/8c` | | | adapter wattage |
| `02/86` | `02/06` | `[1, mode]` | Fn key mode |
| `00/d9` | `00/59` | `[0, 1, on]` | touchpad LED |
| | `18/04` | `[0, led, muted]` | speaker and mic mute LEDs; no read exists |
| `0f/98` | `0f/18` | `[0, off]` | boot animation |
| `0d/8e` | `0d/0e` | `[mode]` | mini-LED panel mode |

### 3.17 Docks, fans, ARGB, chairs

**From data**; none of these devices has been tried.

| Family | Commands |
|---|---|
| Docks ([`cap/dock.rs`](../crates/rzproto/src/cap/dock.rs)) | `00/bb` charging state of the docked device (raw byte); `00/bf` paired devices; `03/8f`, `03/0f [1, led, on]` dock LED follows the device; `03/90`, `03/10 [on]` charging effect. Pairing commands are not sent. |
| Fans ([`cap/fans.rs`](../crates/rzproto/src/cap/fans.rs)) | PWM controller: `0d/02 [1, fan, mode, 0]`, then `0d/0d [1, fan, percent]` in manual mode (4); `0d/81` measured speed. Cooling pad: `0d/90`, `0d/10 [controller, mode, rpm / 50]`, 500 to 2700 rpm (rzproto's own limit). Core X: `0d/02` and `0d/01 [0, fan, rpm BE16]` (6 bytes) within the range `0d/83` reports. |
| ARGB controllers ([`cap/argb.rs`](../crates/rzproto/src/cap/argb.rs)) | Port n is class 0f region `0x19 + n`. `0f/88`, `0f/08` LED count per port; `00/b5` detected LEDs; `07/8e` power faults; `00/b7` external power; `00/c4`, `00/44` auto-detection. Per-LED frames go to a second collection: `[report id, 04 (84 on the last port), port, port, 0, last LED, rgb…]`, 5 ms apart. |
| Chairs ([`cap/haptics.rs`](../crates/rzproto/src/cap/haptics.rs), [`cap/ledframe.rs`](../crates/rzproto/src/cap/ledframe.rs)) | `16/a5`, `16/25 [on, level]` haptic intensity, level 1 to the entry's highest. The Soma Pro's per-LED frame is one output report on a second collection: `[17, 00 84 00 01 00 57, rgb…, 0…]` with one RGB triple for each of its 176 (decimal) LEDs. |
| AIO cooler | its own 64-byte reports, section [4.8](#48-the-aio-coolers-64-byte-reports) |

### 3.18 Controllers (class 0c)

[`cap/controller.rs`](../crates/rzproto/src/cap/controller.rs). **From data.** The frame is the 90-byte report in feature report `04` or `0A`. The prefix each request carries is in the table; the answer repeats it before the value. Profile is 1; side is 1 left, 2 right.

| Read | Write | Prefix | Value |
|---|---|---|---|
| `0c/82` | `0c/02` | `[profile, side]` | stick sensitivity |
| `0c/85` | `0c/05` | `[profile, side]` | dead zone BE16, soft bumper BE16, delta BE16, one byte |
| `0c/86` | `0c/06` | `[profile, motor]`, motor 5 to 8 | vibration 0 to 100 |
| `0c/92` | `0c/12` | `[profile, side]` | 0 standard, 1 circular |
| `0c/93` | `0c/13` | `[profile, side]` | analog trigger range: start, end |
| `0c/95` | `0c/15` | `[profile, side]` | trigger mode: 0 analog, 1 digital |
| `0c/96` | `0c/16` | `[profile, side]` | digital trigger: actuation point, rapid trigger |
| `0c/97` | `0c/17` | `[profile]` | ignore d-pad diagonals |
| `0c/9b` | `0c/1b` | `[profile]` | SOCD cleaning mode, 0 to 4 |
| `0c/9c` | `0c/1c` | `[profile]` | 0 safe, 1 standard |
| `00/d3` | `00/53` | none: the read has no arguments and answers `[mode]`, the write is `[mode]` | USB mode: 0 HID, 1 Xbox, 2 XInput (the controller reconnects, so it is not read back) |

### 3.19 Audio over the 90-byte report

[`cap/audio_p25.rs`](../crates/rzproto/src/cap/audio_p25.rs). **From data.**

| Device kind | Commands |
|---|---|
| Speakers and microphones (class 08) | `08/86`, `08/06 [profile, volume]`; `08/82`, `08/02 [profile, preset]` EQ preset; profile 0 |
| Short-report headsets (class 18) | `18/84`, `18/04` and `18/83`, `18/03 [profile, 3, value]` sidetone on/off and level; `18/85`, `18/05 [profile, on]` do not disturb; `18/80`, `18/00 [profile, 1, 0, preset]` EQ preset; `18/81`, `18/01 [profile, 1, band…]` (ten bands); `18/90`, `18/10 [1, 0, on]` mic-mute voice prompt |
| Auto off | `07/88`, `07/08 [profile, on, …]` and `07/83`, `07/03` seconds BE16 |

## 4. Other wire families

Devices that do not use the 90-byte report. Every family here is **from data**: none has been checked on hardware. Each lists its frame as [`crates/rzproto/src/proto/`](../crates/rzproto/src/proto) builds it.

### 4.1 64-byte class/id reports

[`proto/p40.rs`](../crates/rzproto/src/proto/p40.rs): Barracuda V2 Pro, Hammerhead V3, Mako, Kraken V4 X Sensa. A 64-byte report including the id; after the id:

```
[0] status  [1] tid  [2..3] remaining  [4..5] size BE16
[6] class   [7] id   [8..60] arguments  [61] XOR of 2..=60  [62] 0
```

Feature report 2 or 7, or the same frame as output report 2 answered by input report 2 (status `0A`, 10 decimal, there marks a notification). The transaction id is `(device type << 5) | n`, n counting 1 to 31, unless the entry has its own. Answers echo the id, class and id; status 0 and 1 mean wait. The answer's checksum is not checked. The audio commands are class 18 (EQ, sidetone, mic mute, do not disturb, noise cancelling, voice prompts) and class 07 (auto off, battery, charging) ([`cap/audio_p40.rs`](../crates/rzproto/src/cap/audio_p40.rs)).

### 4.2 Routed audio output reports

[`proto/p40out.rs`](../crates/rzproto/src/proto/p40out.rs): Kraken V4 and V4 Pro, Kraken Kitty V3 Pro, Barracuda X Chroma, BlackShark V2 HyperSpeed, BlackShark V3 and V3 Pro. Output report 2, 64 bytes with the id:

```
[0] 02  [1] 00 status  [2] tid  [3..6] 0  [6] size  [7] class  [8] id
[9] route  [10..] payload  [62] XOR of 0..=61  [63] 0
```

Carrying the audio opcode set, class and id are 0, the payload is the command and the size its length plus one. The route is `80` for a command the dongle forwards to the headset, `00` on the cable. The transaction id is `60` on most models; one model counts `61` to `7F`. The answer is input report 2 with the status at `[1]` (`02` OK), the id echoed at `[2]` and the reply's `[op, 1]` at `[10..12]`. The Kraken V4 Pro has further modes on the same report for class 00 and 0f commands, haptics (class 16) and OLED settings (class 17), and OLED images on report `0A`.

### 4.3 The audio opcode set

[`proto/audio_op.rs`](../crates/rzproto/src/proto/audio_op.rs), [`cap/audio_op.rs`](../crates/rzproto/src/cap/audio_op.rs). A command is `[opcode, dir, len, args…]`: `dir` 0 in a request, 1 in its reply, `len` the bytes after the header. A read sends `[op, 0, 0]` and is answered `[op, 1, n, value × n]`; a write sends `[op, 0, n, args × n]` and is answered `[op, 1, 1, status]`. A write's opcode is usually its read's with bit 7 set. It travels in three framings:

- **Macronix "PA"** ([`proto/mxic.rs`](../crates/rzproto/src/proto/mxic.rs)): BlackShark V2 Pro (2023), Barracuda Pro and Barracuda. Output report 2 of 64 bytes, `[02, 80, n+5, 00, 00, 'P', 'A', type, 00, n, command…]` (type `08`, or `0E` for remote-mode commands); the first Barracuda dongles use report 1 and a shorter header. After a write, input report 2 is polled: `'O'` accepted, `'F'` failed, else the write is sent again. Replies are `'P' 'I'` sub-frames in input reports. No checksum, no transaction id. Every command but the remote-mode ones is preceded by "set remote mode" (`[e1]` with argument 1), which changes the dongle's state and is therefore never sent in a read-only session. Outside one it goes out before reads too, with no read first and no read back: an exception listed in section [5](#5-safety-rules-for-untested-devices).
- **Routed audio output reports**: section [4.2](#42-routed-audio-output-reports).
- **Bluetooth LE** ([`proto/kitty.rs`](../crates/rzproto/src/proto/kitty.rs)): the Kitty Bluetooth headsets. Service `416d656c-2d52-617a-6572-424c4501f40a`; the command alone, written to characteristic `416d0000-…`, answered as one notification of `416d0001-…`. Notifications `[record, 2, len, data…]` are the headset's own events and are skipped. A request with no answer in time is sent once more 30 ms later.

### 4.4 Kraken 37-byte reports

Older Kraken headsets. Every request is an output report of 37 bytes; its report id picks the function: `04` memory access (`[04, op, len, addr BE16, data…]`: `20` read EEPROM, `00` read RAM, `40` write RAM; answered by input report `05`), `40` lighting (answered by `41`), `70` sidetone (`71`), `60` haptics (`61`), `31`/`32` mic noise cancellation (`30`), `50` the surround LED. Answers are 33-byte input reports, matched by report id and, where there is one, the echoed sub-command. No transaction id; no checksum except on haptics. There is no EEPROM write, and only the RAM writes of the settings rzproto implements are built.

### 4.5 Avnera feature report FF

[`proto/avnera.rs`](../crates/rzproto/src/proto/avnera.rs): Nari, Nari Ultimate, Nari Essential, BlackShark V2 Pro (2020). One 65-byte feature report, id `FF`: `[FF, 0A, 00, command…, args…]`, zero-padded; a command starts with `FD` (read) or `FF` (write). A read's answer is polled as feature report `FF` every 100 ms until it holds the expected header (starting `FE`). Writes have no answer. No checksum, no transaction id.

### 4.6 Kraken V3 Pro over serial

[`proto/nxp.rs`](../crates/rzproto/src/proto/nxp.rs). Requests are 28-byte vendor HCI commands in H4 framing: `01 f3 ff 18 DEST DIR CMD ARGS SUM`, `DEST` 2 headset or 4 dock, `DIR` `20` get or `21` set; the last byte makes bytes 7 to 27 sum to 0. Answers are HCI events (type 4) whose bytes 7 to 9 repeat destination, direction and command, data from byte 10. Commands: `20` firmware, `21` serial, `22` edition, `23` hardware id, `24` battery, `25` sidetone, `26` auto off.

### 4.7 Ripsaw HD capture card

[`proto/ripsaw.rs`](../crates/rzproto/src/proto/ripsaw.rs), [`cap/capture.rs`](../crates/rzproto/src/cap/capture.rs). Feature report `5A` of 17 bytes: the command at byte 1, arguments from byte 7. Every request is followed by a get of the same report; the answer's data start at byte 6. No checksum, no transaction id. Before its first request to a card, a session sends an initialisation report once: the report id and the chip vendor's name in ASCII, as Synapse does when it opens the card. It is a handshake, not a read, and carries no setting; a read-only session sends it too (section [5](#5-safety-rules-for-untested-devices)). Settings: five audio channels' volume (0 to 100) and mute, the HDMI input's status, firmware, serial and edition.

### 4.8 The AIO cooler's 64-byte reports

The Hanbo AIO ([`cap/aio.rs`](../crates/rzproto/src/cap/aio.rs)). A request is output report 0 of 64 bytes: `[command, 1, payload…]`. The answer is an input report `[command + 1, 2, data…]`; other input reports (hardware events) are skipped. Most writes answer a status byte, 1 done; LED writes get no answer. Pump mode `14 [mode, duty]` and fan mode `22 [mode, duty]`, with the duty cycle limited to 20 to 100 % by rzproto. No checksum, no transaction id.

### 4.9 8-byte-header GATT framing (Bluetooth LE)

[`proto/p30.rs`](../crates/rzproto/src/proto/p30.rs), [`ble.rs`](../crates/rzproto/src/ble.rs). Service `52401523-f97c-7f90-0e7f-6c6f4e36db1c`, requests written to `…1524…`, answers as notifications of `…1525…`. An 8-byte header and the data, no checksum:

| Byte | Request | Answer |
|---|---|---|
| 0 | transaction id | echoed |
| 1..3 | data length, 24-bit little-endian | answer's data length |
| 4 | class (its own numbering: 00 firmware, 01 device, 05 power, 10 lighting…) | |
| 5 | id, bit 7 set on reads | |
| 6, 7 | two arguments | byte 7: status, `02` OK |
| 8.. | data | data |

Older firmware takes the header in one write and the data in 20-byte writes, and answers with a header notification followed by data notifications; newer firmware answers in one notification. A variant with its own service writes the length big-endian. rzproto reads only firmware, serial number and battery over it so far; a request with no answer, or answered busy or failed, is sent once more after 30 ms.

### 4.10 Audio Mixer

The Audio Mixer's collection (output reports `03`, `04`, `07` and `13`, state in input report `12`) is recognised and opened, but no setting is implemented.

## 5. Safety rules for untested devices

Every catalog entry has a status: verified or untested. The rules below hold on every untested entry, in rzproto itself ([`session.rs`](../crates/rzproto/src/session.rs), [`ledger.rs`](../crates/rzproto/src/ledger.rs)), so rzctl and rztray get them alike. A device reached through another device's DualLink dongle always counts as untested (`Session::is_verified`).

**Read before write.** Each setting is a `SettingKey`: the capability and a selector within it (button and layer, key and layer, profile, region, fan…). A read that succeeds records its key in the device's ledger; a read that fails removes it (`Session::reading`). A write whose key is not in the ledger fails with "… was not read from this untested device, so it is not written" (`Error::NotRead`) before anything is sent (`Session::may_write`). rzctl therefore reads every setting before it writes it and prints the old value, and rztray shows only the controls whose read succeeded.

The ledger is per process and per device: product id plus the device's container id, shared by every session on that device. Without a container id it is the path of the collection the session talks through, so what was read through one collection allows writes through that one only. rztray drops the ledgers of devices that disappeared after each enumeration (`ledger::retain`); rzctl's end with the process.

**Ranges from the entry.** Values are checked against the entry before anything is sent: DPI range, step and stage count, polling rates, sleep and low-battery ranges, rotation range, regions and effects, button and key ids, profile slots, the analog boards' dead-zone levels, and so on. Where the entry has no range, rzproto uses its own conservative limits: 500 to 2700 rpm for the cooling pad (`cap::fans::PAD_RPM`) and a 20 to 100 % duty cycle for the AIO cooler (`cap::aio::AIO_DUTY`).

**Read back after write.** After a write, the setting is read again and compared with what was written; a difference fails with "the device did not keep …: it reads back another value" (`Error::NotKept`, `Session::kept`).

**The exceptions** are the writes the firmware has no read for, and one whose read rzproto cannot use (`Unreadable` in [`session.rs`](../crates/rzproto/src/session.rs)). All but the last row go through `Session::may_write_unreadable`, which still refuses them in read-only mode and still needs the named read first. The Core X's fan speed goes through the ordinary `Session::may_write` instead, so it needs a read of the fan's setting first, and is read back in part:

| Write | Read needed first | Read back |
|---|---|---|
| Class 03 whole-device effect (`03/0a`) | the LED id list `03/89`, or the main LED's brightness | no |
| A custom lighting frame (class 03 rows, the Soma Pro's frame, ARGB ports) | the lighting effect, or the class 03 probe above | no |
| A laptop's mute LEDs (`18/04`) | none: they only show the host's mute state | no |
| A controller's USB mode (`00/53`) | the USB mode | no: the controller leaves the bus |
| Resetting a profile to the firmware's defaults (`05/0b`) | the profile list | no |
| The Macronix dongles' "set remote mode" (`e1 01`, section [4.3](#43-the-audio-opcode-set)) | none: it goes out before every other command, reads included | no |
| The Core X's fixed fan speed (`0d/01`) | the fan's setting, as for any write | only its manual mode; the speed is not compared |

"Set remote mode" is the only write that is sent without being asked for: Synapse sends it before each command to these dongles, so rzproto does too, and a read of the battery sends it first. The dongle has a "get remote mode" command (`e0`), but Synapse never sends it and the layout of its answer is not known, so rzproto neither reads the mode first nor reads it back.

**Device mode.** On untested devices only normal mode can be set (section [1.10](#110-coexisting-with-synapse)).

**Read-only sessions.** `rzctl dump` and rztray's **Save diagnostics** open read-only sessions (`Session::set_read_only`): any request that is not a read fails with "read-only session: … not sent" (`Error::ReadOnly`) before any I/O. On the 90-byte report a read is a command id with bit 7 set; the other families mark their requests as reads or writes (the Macronix "set remote mode" counts as a write, so a read-only session reads nothing from those dongles). One request that is not a read is sent in a read-only session: the Ripsaw HD's initialisation report (section [4.7](#47-ripsaw-hd-capture-card)), a fixed handshake that carries no setting and that the card's reads need. `--probe` adds a fixed list of read commands (`dump::PROBE_READS`, and the GATT framing's own).

**Raw commands.** `rzctl raw CLASS ID SIZE [BYTE...]` sends a 90-byte report as given. It skips the read-before-write rule (and prints a warning on untested devices) but not read-only mode.

**Verified entries** skip read-before-write and read-back, so the bytes they send never change: [`crates/rzproto/tests/golden_frames.rs`](../crates/rzproto/tests/golden_frames.rs) checks every frame the two verified products are sent, byte for byte. Their values are still checked against their ranges.
