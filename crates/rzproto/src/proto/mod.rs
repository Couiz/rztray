//! Wire protocols, one file per family (docs/protocol.md, sections 2
//! and 4).
//!
//! Each HID family other than the 90-byte report names its channel collection in
//! its own file ([`FamilyChannel`], `CHANNEL`), so a session can open its
//! entries and everything about the family stays in that file. The family's
//! requests go through [`crate::session::Port`].

use crate::catalog::{HidChannel, OpFraming};
use crate::io::Shape;
use crate::session::Probe;

pub mod aio64;
pub mod audio_op;
pub mod avnera;
pub mod kitty;
pub mod kraken37;
pub mod mxic;
pub mod nxp;
pub mod p25;
pub mod p30;
pub mod p40;
pub mod p40out;
pub mod ripsaw;

/// How a session finds a HID family's channel collection (docs/protocol.md,
/// section 1.4), for the families other than the 90-byte report.
#[derive(Clone, Copy, Debug)]
pub struct FamilyChannel {
    /// The family, in messages.
    pub name: &'static str,
    /// What the collection must offer.
    pub shape: Shape,
    /// A read that only the family's collection answers, sent to each
    /// collection that fits when several do and none is on the entry's
    /// interface. `None`: the best fit is taken without asking.
    pub probe: Option<Probe>,
}

/// The Audio Mixer: output reports 3, 4, 7 and 0x13, its state in input
/// report 0x12 of 16 bytes. It has no family
/// file: its device settings are not implemented (docs/protocol.md, section 4.10).
const MIXER: FamilyChannel = FamilyChannel {
    name: "Audio Mixer reports",
    shape: Shape::output_input(1, 16),
    probe: None,
};

/// The channel of a HID family other than the 90-byte report. `None` for
/// the 90-byte report, which has its own engine ([`p25::P25`]).
pub fn family_channel(channel: &HidChannel) -> Option<FamilyChannel> {
    Some(match *channel {
        HidChannel::P25 { .. } => return None,
        HidChannel::P40 { io, .. } => p40::channel(io),
        HidChannel::AudioOp { framing, .. } => match framing {
            OpFraming::Plain => audio_op::CHANNEL,
            OpFraming::Mxic | OpFraming::MxicT1 => mxic::CHANNEL,
            OpFraming::P40Out => p40out::CHANNEL,
        },
        HidChannel::Kraken37 => kraken37::CHANNEL,
        HidChannel::Avnera => avnera::CHANNEL,
        HidChannel::Ripsaw => ripsaw::CHANNEL,
        HidChannel::Aio64 => aio64::CHANNEL,
        HidChannel::Mixer => MIXER,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{self, TransportSpec};

    #[test]
    fn every_hid_family_in_the_catalog_has_a_channel() {
        for d in catalog::all() {
            if let TransportSpec::Hid { channel, .. } = d.transport {
                let fam = family_channel(&channel);
                match channel {
                    HidChannel::P25 { .. } => assert!(fam.is_none()),
                    _ => {
                        let fam = fam.unwrap();
                        assert!(fam.shape.feature > 0 || fam.shape.reports(), "{}", d.name);
                    }
                }
            }
        }
    }
}
