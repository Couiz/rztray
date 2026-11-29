//! Help: the usage text, and `rzctl SELECTOR help`, the commands one
//! device supports with its entry's ranges.

use rzproto::catalog::{HidChannel, Status, TransportSpec};
use rzproto::{CapKind, Link};

use crate::cmd::{self, ble, camera, cap_of};
use crate::select::{self, Row};
use crate::{outln, CliResult, Host, Io};

pub const USAGE: &str = "\
usage: rzctl [SELECTOR] [--wired | --wireless] <command> [args]
       rzctl -d SELECTOR <command> [args]
       rzctl list
       rzctl [SELECTOR] help
       rzctl dump [SELECTOR | all] [--out FILE] [--probe] [--full-serial]
       rzctl --help | --version

Without arguments a command shows the current value; with arguments it sets it.
Without a command rzctl shows the status of the mouse, or of every device when
no mouse is connected.

Devices:

  list                         the connected Razer devices, numbered
  SELECTOR                     a number from list (2 or #2), a product id
                               (00e6 or 0x00e6), a category (mouse, keyboard or
                               kbd, headset...) when only one is connected, or
                               part of the name (viper); -d SELECTOR when it
                               could be read as a command
  --wired, --wireless          use the device's cable or its dongle
  help                         after a selector: the commands that device
                               supports, with its ranges
  dump [SELECTOR | all]        read-only diagnostics for us, for devices that
                               are untested; --out FILE writes them to a file,
                               --probe also tries every read command we know,
                               --full-serial leaves the serial number unmasked

Without a selector a command goes to the first device that has the setting: the
mouse, then the keyboard, then the rest. Untested devices (see list) have each
setting read before it is written, and rzctl prints the value it had.

Mouse (Viper V4 Pro):

  status                       everything below at once
  battery                      charge level and charging state
  dpi [DPI]                    set a single DPI stage, e.g. 1600 or 1600x800
  stages [DPI...]              show or replace the DPI stage table (up to 5)
  stage <N>                    make stage N active
  poll [HZ]                    polling rate: 125 500 1000 2000 4000 8000
  sleep [SECONDS]              idle time before sleep, 60..900 (or 5m, 300s)
  low-battery [PERCENT]        low-power threshold, 5..100
  tracking [off|N|LIFT/LAND]   smart tracking 1..3, asymmetric e.g. 3/2, or off
  rotation [DEGREES | off]     sensor angle, -44..44
  dynamic [off|classic|natural|jump]
                               dynamic sensitivity (acceleration)
  button [NAME [ACTION]] [--hypershift]
                               button assignments; NAME is one of
                               left right middle back forward wheel-up
                               wheel-down bottom
  leds [MODE MODE MODE]        dongle LEDs: off battery link polling dpi
  mode [normal | driver]       device mode (Synapse sets driver)
  raw <CLASS> <ID> <SIZE> [BYTE...]
                               send a raw command (hex) and print the reply

Button actions:
  off | left | right | middle | back | forward | wheel-up | wheel-down
  wheel-left | wheel-right | double-click
  key <COMBO>                  e.g. key ctrl+shift+t, key f13
  turbo <BUTTON> <RATE>        repeat a mouse button RATE times per second
  turbo-key <COMBO> <RATE>
  dpi-up | dpi-down | dpi-cycle-up | dpi-cycle-down | dpi-clutch <DPI>
  media <NAME | 0xUSAGE>       volume-up volume-down mute play-pause next
                               previous stop calculator mail browser explorer

Keyboard (BlackWidow V3 Pro), after kbd:
  status                       everything below at once
  battery                      charge level and charging state
  brightness [PERCENT]         backlight, 0..100
  effect [EFFECT]              hardware lighting effect, one of
                                 off | spectrum | static RRGGBB
                                 breathing [RRGGBB [RRGGBB] | random]
                                 wave [left|right] [slow|medium|fast]
                                 reactive RRGGBB [SPEED] | ripple RRGGBB
                                 starlight [RRGGBB [RRGGBB] | random] [SPEED]
                                 wheel [left|right]
  game-mode [on | off]         game mode (the game-mode LED)
  sleep [MINUTES | off]        sleep on battery after 15..60 minutes
  dim [MINUTES | off]          dim the backlight on battery after 1..15 minutes
  low-battery [PERCENT]        low-power threshold, 5..24
  profile [N]                  onboard profile in use, 1..4
  profiles                     the profile slots: active, filled or empty
  key [NAME [ACTION]] [--hypershift] [--profile N]
                               key assignments in an onboard profile (default:
                               the active one); NAME as listed by keys
  keys                         list the key names
  mode [normal | driver]       device mode (Synapse sets driver while it runs)
  raw <CLASS> <ID> <SIZE> [BYTE...]

Key actions: everything a mouse button takes but DPI, plus
  profile-next | profile-previous | profile-cycle-up | profile-cycle-down
  profile <N> | power <power | sleep | wake> | hypershift

Camera (Kiyo):
  camera                       every control: value, range and default
  camera CONTROL [VALUE | auto | manual | default]
                               show or set one: brightness contrast saturation
                               sharpness gamma white-balance backlight gain
                               power-line (off 50 60 auto) exposure focus zoom
                               pan tilt; auto lets the camera set white
                               balance, exposure or focus. Most cameras forget
                               these settings when unplugged.

Capture card (Ripsaw HD):
  capture                      the HDMI input, and each audio channel's volume
                               and mute
  capture volume [CHANNEL [PERCENT]]
                               volume 0..100; CHANNEL is mic speaker hdmi pc
                               pc-mic
  capture mute CHANNEL [on | off]
  capture info                 firmware, serial number and edition

Other devices: rzctl list, then rzctl <number> help.
";

/// One help line: the command and its arguments in a 29-column field,
/// then the text; a long command gets a line of its own.
fn help_line(io: &mut Io, usage: &str, text: &str) {
    if usage.chars().count() < 29 {
        outln!(io, "  {usage:<29}{text}");
    } else {
        outln!(io, "  {usage}");
        outln!(io, "  {:<29}{text}", "");
    }
}

fn link_name(l: Link) -> &'static str {
    match l {
        Link::Wired => "cable",
        Link::Dongle => "dongle",
        Link::Bluetooth => "Bluetooth",
    }
}

/// The commands a device supports, from its entries: a command is listed
/// when one of the device's links has its capability, with that link's
/// ranges (and the link named when only some links have it). A verb counts
/// the links [`select::target`] sends it to.
pub fn device_help(io: &mut Io, row: &Row, link: Option<Link>) {
    let links = select::on_link(row, link);
    let pids: Vec<String> = links
        .iter()
        .map(|f| format!("{:04X} ({})", f.pid, link_name(f.link)))
        .collect();
    outln!(io, "{}: {}", row.name(), pids.join(", "));
    let infos: Vec<_> = links.iter().filter_map(|f| select::entry(f)).collect();
    if infos.is_empty() {
        outln!(io, "rzctl cannot talk to this device.");
        return;
    }
    for f in &links {
        if let Some(TransportSpec::Unsupported(why)) = f.info.map(|i| i.transport) {
            outln!(io, "{:04X}: not supported: {why}", f.pid);
        }
    }
    if infos.iter().any(|i| i.status != Status::Verified) {
        outln!(
            io,
            "Untested: its settings come from Synapse. Each one is read before it is written, and"
        );
        outln!(io, "rzctl dump writes a read-only report you can send us.");
    }
    outln!(io);
    // The links rzctl talks to for a verb of `cap` (`select::talks`:
    // the audio families' only for the verbs they encode).
    let talking = |cap: Option<CapKind>| -> Vec<_> {
        links
            .iter()
            .filter(|f| select::entry(f).is_some_and(|i| select::talks(i, cap)))
            .collect()
    };
    // The verbs without a capability (status, raw) read the 90-byte report
    // commands.
    let p25: Vec<_> = links
        .iter()
        .filter(|f| select::entry(f).is_some_and(|i| i.p25().is_some()))
        .collect();
    // The Hanbo AIO's 64-byte family, the devices on Bluetooth LE and
    // the Kitty headsets answer status too, not the other 90-byte report
    // verbs without a capability (raw).
    let with_status: Vec<_> = links
        .iter()
        .filter(|f| {
            ble::is_ble(f)
                || select::entry(f).is_some_and(|i| {
                    i.p25().is_some()
                        || rzproto::cap::audio::kitty::is_kitty(i)
                        || matches!(
                            i.transport,
                            TransportSpec::Hid {
                                channel: HidChannel::Aio64,
                                ..
                            }
                        )
                })
        })
        .collect();
    // Cameras answer only the camera verb, the capture card only the
    // capture verb; over Bluetooth only status and battery work.
    let cameras: Vec<_> = links.iter().filter(|f| camera::is_camera(f)).collect();
    let mut listed = false;
    for v in cmd::verbs() {
        let usage = format!("{} {}", v.name, v.args);
        let usage = usage.trim_end();
        let others;
        let openable = match v.cap {
            Some(CapKind::Camera) => &cameras,
            None if v.name == "status" => &with_status,
            None => &p25,
            Some(_) => {
                others = talking(v.cap);
                &others
            }
        };
        match v.cap {
            None if !openable.is_empty() => {
                help_line(io, usage, &(v.help)(None));
                listed = true;
            }
            None => {}
            Some(kind) => {
                let with: Vec<_> = openable
                    .iter()
                    .filter_map(|f| {
                        let info = f.info?;
                        let cap = cap_of(info, kind)?;
                        Some((f.link, cmd::entry_help(v, info, cap)))
                    })
                    // Audio help is per entry: a link whose entry lacks
                    // the verb's setting does not have the verb.
                    .filter(|(_, text)| kind != CapKind::Audio || !text.is_empty())
                    .collect();
                let Some((_, text)) = with.first() else {
                    continue;
                };
                let mut text = text.clone();
                // An empty help: the device lacks the verb's feature.
                if text.is_empty() {
                    continue;
                }
                if with.len() < openable.len() {
                    let only: Vec<&str> = with.iter().map(|(l, _)| link_name(*l)).collect();
                    text.push_str(&format!(" ({} only)", only.join(", ")));
                }
                help_line(io, usage, &text);
                listed = true;
            }
        }
    }
    if !listed {
        outln!(io, "rzctl has no commands for this device yet.");
    }
}

/// `rzctl SELECTOR help`.
pub fn device(host: &mut dyn Host, io: &mut Io, selector: &str, link: Option<Link>) -> CliResult {
    let rows = select::rows(host.devices()?);
    let t = select::target(&rows, Some(selector), link, None)?;
    device_help(io, t.row, link);
    Ok(())
}
