//! Lookups over every table: the hand-written verified entries first, then
//! the generated ones (which skip the verified PIDs).

use super::{gen, verified, DeviceInfo, DualLink};

fn tables() -> [&'static [DeviceInfo]; 7] {
    [
        verified::DEVICES,
        gen::mice::DEVICES,
        gen::keyboards::DEVICES,
        gen::laptops::DEVICES,
        gen::accessories::DEVICES,
        gen::audio::DEVICES,
        gen::other::DEVICES,
    ]
}

/// Every entry, verified ones first.
pub fn all() -> impl Iterator<Item = &'static DeviceInfo> {
    tables().into_iter().flatten()
}

/// The entry of a product id.
pub fn by_pid(pid: u16) -> Option<&'static DeviceInfo> {
    all().find(|d| d.pid == pid)
}

/// What a DualLink dongle carries, when `pid` is one. Only generated
/// entries are: the verified dongles are driven as before the catalog.
pub fn dual_link(pid: u16) -> Option<DualLink> {
    [gen::mice::DUAL_LINK, gen::keyboards::DUAL_LINK]
        .into_iter()
        .flatten()
        .find(|(p, _)| *p == pid)
        .map(|&(_, d)| d)
}

/// The product of every entry, each once, in table order.
pub fn products() -> impl Iterator<Item = u16> {
    let mut seen = Vec::new();
    all().filter_map(move |d| {
        if seen.contains(&d.product) {
            None
        } else {
            seen.push(d.product);
            Some(d.product)
        }
    })
}

/// The entries (links) of one product: cable, dongle, Bluetooth.
pub fn links(product: u16) -> impl Iterator<Item = &'static DeviceInfo> {
    all().filter(move |d| d.product == product)
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::*;

    #[test]
    fn no_pid_twice() {
        let mut pids: Vec<u16> = all().map(|d| d.pid).collect();
        let n = pids.len();
        pids.sort_unstable();
        pids.dedup();
        assert_eq!(pids.len(), n, "a PID appears in two entries");
    }

    #[test]
    fn finds_the_verified_devices() {
        for (pid, link) in [
            (0x00e5, Link::Wired),
            (0x00e6, Link::Dongle),
            (0x025a, Link::Wired),
            (0x025c, Link::Dongle),
            (0x025b, Link::Bluetooth),
        ] {
            let d = by_pid(pid).unwrap();
            assert_eq!(d.pid, pid);
            assert_eq!(d.link, link);
        }
        assert!(by_pid(0xffff).is_none());
    }

    #[test]
    fn groups_links_by_product() {
        assert_eq!(
            links(0x00e5).map(|d| d.pid).collect::<Vec<_>>(),
            [0x00e5, 0x00e6]
        );
        assert_eq!(
            links(0x025a).map(|d| d.pid).collect::<Vec<_>>(),
            [0x025a, 0x025c, 0x025b]
        );
        let products: Vec<u16> = super::products().collect();
        assert!(products.contains(&0x00e5) && products.contains(&0x025a));
        let mut unique = products.clone();
        unique.dedup();
        assert_eq!(unique, products);
    }

    /// Facts every entry must satisfy, whichever table it comes from.
    #[test]
    fn entries_are_sane() {
        for d in all() {
            let who = format!("{:04x} {}", d.pid, d.name);
            assert!(!d.name.is_empty(), "{who}: no name");
            assert!(
                links(d.product).any(|p| p.pid == d.product),
                "{who}: product {:04x} has no entry",
                d.product
            );
            if d.is_verified() {
                assert!(d.lock.is_some(), "{who}: verified without a lock name");
            }
            if let Some((frame, _, timing)) = d.p25() {
                assert!(frame.check().is_ok(), "{who}: bad frame");
                assert!(timing.attempts > 0, "{who}: no attempts");
            }
            if matches!(d.transport, TransportSpec::Unsupported(_)) {
                assert!(d.caps.is_empty(), "{who}: unsupported with caps");
            }
            for c in d.caps {
                match *c {
                    Cap::Dpi { min, max, step, .. } => {
                        assert!(min <= max && step > 0, "{who}: bad DPI range")
                    }
                    Cap::Polling { rates, .. } => assert!(
                        !rates.is_empty() && rates.windows(2).all(|w| w[0] < w[1]),
                        "{who}: polling rates not ascending"
                    ),
                    Cap::Sleep { range, .. } => assert!(range.min <= range.max, "{who}"),
                    Cap::LowBattery { range, .. } => {
                        assert!(range.min <= range.max && range.max <= 100, "{who}")
                    }
                    Cap::Rotation { range } => assert!(range.min <= range.max, "{who}"),
                    _ => {}
                }
            }
        }
    }
}
