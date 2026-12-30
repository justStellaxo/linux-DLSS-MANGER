//! PCI addresses and the mapping from device id to chip.

use serde::{Deserialize, Serialize};

pub const NVIDIA: u16 = 0x10de;

/// Converts any full PCI address, including the NVML form
/// `00000000:01:00.0`, to the sysfs form `0000:01:00.0`.
/// Short addresses without a domain are rejected.
pub fn normalize_pci(address: &str) -> Option<String> {
    let mut parts = address.trim().split(':');
    let (domain, bus, rest) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let (device, function) = rest.split_once('.')?;
    let hex = |s: &str, min: usize, max: usize| {
        ((min..=max).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_hexdigit()))
            .then(|| u32::from_str_radix(s, 16).ok())
            .flatten()
    };
    let domain = hex(domain, 4, 8).filter(|v| *v <= 0xffff)?;
    let bus = hex(bus, 2, 2)?;
    let device = hex(device, 2, 2).filter(|v| *v < 32)?;
    let function = hex(function, 1, 1).filter(|v| *v < 8)?;
    Some(format!("{domain:04x}:{bus:02x}:{device:02x}.{function}"))
}

/// The unlock modules compare the whole string, so only this form has an effect.
pub(crate) fn is_sysfs_form(address: &str) -> bool {
    normalize_pci(address).is_some_and(|n| n.eq_ignore_ascii_case(address))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Generation {
    Turing,
    Ampere,
    Ada,
    Blackwell,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chip {
    pub name: &'static str,
    pub generation: Generation,
    pub mobile: bool,
}

use Generation::*;

/// NVIDIA hands out display device ids in blocks of 128 per chip. Each entry is
/// the start of such a block; Hopper is the only chip listed with two.
/// Checked against pci.ids 2026.02.12 by a test.
const BLOCKS: &[(u16, &str, Generation)] = &[
    (0x1e00, "TU102", Turing),
    (0x1e80, "TU104", Turing),
    (0x1f00, "TU106", Turing),
    (0x1f80, "TU117", Turing),
    (0x2080, "GA100", Ampere),
    (0x2180, "TU116", Turing),
    (0x2200, "GA102", Ampere),
    (0x2300, "GH100", Other),
    (0x2380, "GH100", Other),
    (0x2400, "GA103", Ampere),
    (0x2480, "GA104", Ampere),
    (0x2500, "GA106", Ampere),
    (0x2580, "GA107", Ampere),
    (0x2680, "AD102", Ada),
    (0x2700, "AD103", Ada),
    (0x2780, "AD104", Ada),
    (0x2800, "AD106", Ada),
    (0x2880, "AD107", Ada),
    (0x2900, "GB100", Blackwell),
    (0x2980, "GB102", Blackwell),
    (0x2b00, "GB10B", Blackwell),
    (0x2b80, "GB202", Blackwell),
    (0x2c00, "GB203", Blackwell),
    (0x2d00, "GB206", Blackwell),
    (0x2d80, "GB207", Blackwell),
    (0x2e00, "GB20B", Blackwell),
    (0x2f00, "GB205", Blackwell),
    (0x3180, "GB110", Blackwell),
    (0x3200, "GB112", Blackwell),
    (0x3300, "GB120", Blackwell),
];

/// Id ranges that pci.ids lists only with laptop chips or laptop names.
const MOBILE: &[(u16, u16)] = &[
    (0x1e90, 0x1eae),
    (0x1eb5, 0x1eb6),
    (0x1ed0, 0x1ef5),
    (0x1f10, 0x1f36),
    (0x1f50, 0x1f76),
    (0x1f91, 0x1fa1),
    (0x1fb0, 0x1fb0),
    (0x1fb2, 0x1fbc),
    (0x1fd9, 0x1fdd),
    (0x1ff9, 0x1ff9),
    (0x2191, 0x2192),
    (0x21d1, 0x21d1),
    (0x2420, 0x2460),
    (0x249c, 0x24a4),
    (0x24b6, 0x24bb),
    (0x24dc, 0x24e0),
    (0x2520, 0x2523),
    (0x2560, 0x2563),
    (0x25a0, 0x25a2),
    (0x25a5, 0x25ac),
    (0x25b5, 0x25b5),
    (0x25b8, 0x25ec),
    (0x2717, 0x2770),
    (0x27a0, 0x27a0),
    (0x27ba, 0x27fb),
    (0x2820, 0x2878),
    (0x28a0, 0x28a3),
    (0x28b8, 0x28f8),
    (0x2c18, 0x2c19),
    (0x2c38, 0x2c39),
    (0x2c58, 0x2c79),
    (0x2d18, 0x2d19),
    (0x2d39, 0x2d79),
    (0x2d98, 0x2df9),
    (0x2f18, 0x2f58),
];

/// Chip of an NVIDIA display device, `None` before Turing and for ids outside
/// the known blocks.
pub fn chip_of(device: u16) -> Option<Chip> {
    let (_, name, generation) = *BLOCKS.iter().find(|b| b.0 == device & !0x7f)?;
    Some(Chip {
        name,
        generation,
        mobile: MOBILE.iter().any(|r| (r.0..=r.1).contains(&device)),
    })
}

/// Looks a device up in the text of pci.ids.
pub(crate) fn device_name(ids: &str, vendor: u16, device: u16) -> Option<String> {
    let (vendor, device) = (format!("{vendor:04x}  "), format!("{device:04x}  "));
    let mut inside = false;
    for line in ids.lines() {
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        match line.strip_prefix('\t') {
            None if inside => return None,
            None => inside = line.starts_with(&vendor),
            Some(rest) if inside => {
                if let Some(name) = rest.strip_prefix(&device) {
                    let name = name.trim();
                    // "GB206 [GeForce RTX 5060 Ti]": the bracket is what people know.
                    let short = name
                        .split_once('[')
                        .and_then(|(_, tail)| tail.rsplit_once(']'))
                        .map_or(name, |(inner, _)| inner);
                    return Some(short.trim().to_owned());
                }
            }
            Some(_) => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_addresses() {
        for (input, want) in [
            ("00000000:01:00.0", Some("0000:01:00.0")),
            ("0000:C1:1F.7", Some("0000:c1:1f.7")),
            (" 0000:01:00.0\n", Some("0000:01:00.0")),
            ("01:00.0", None),
            ("00010000:01:00.0", None),
            ("0000:01:20.0", None),
            ("0000:01:00.8", None),
            ("0000:01:00", None),
            ("0000:01:00.0:1", None),
            ("0000:+1:00.0", None),
            ("", None),
            ("ää:01:00.0", None),
        ] {
            assert_eq!(normalize_pci(input).as_deref(), want, "{input}");
        }
        assert!(is_sysfs_form("0000:C1:00.0"));
        assert!(!is_sysfs_form("00000000:01:00.0"));
    }

    #[test]
    fn knows_the_example_cards() {
        let chip = |id| chip_of(id).map(|c| (c.name, c.generation, c.mobile));
        assert_eq!(chip(0x2d04), Some(("GB206", Blackwell, false)));
        for id in [0x2486, 0x2489, 0x24c9] {
            assert_eq!(chip(id), Some(("GA104", Ampere, false)));
        }
        assert_eq!(chip(0x2414), Some(("GA103", Ampere, false)));
        assert_eq!(chip(0x249c), Some(("GA104", Ampere, true)));
        assert_eq!(chip(0x1b80), None);
    }

    /// The tables follow one version of pci.ids, so others are skipped.
    #[test]
    fn agrees_with_every_nvidia_entry_in_pci_ids() {
        let Ok(raw) = std::fs::read("/usr/share/misc/pci.ids") else {
            eprintln!("skipped: no pci.ids");
            return;
        };
        let ids = String::from_utf8_lossy(&raw);
        if !ids.lines().take(20).any(|l| l.contains("2026.02.12")) {
            eprintln!("skipped: another version of pci.ids");
            return;
        }
        let mut checked = 0;
        let nvidia = ids
            .lines()
            .skip_while(|l| !l.starts_with("10de  "))
            .skip(1)
            .take_while(|l| l.starts_with('\t') || l.starts_with('#'));
        for line in nvidia {
            let Some((id, name)) = line
                .strip_prefix('\t')
                .filter(|l| !l.starts_with('\t'))
                .and_then(|l| l.split_once("  "))
            else {
                continue;
            };
            let id = u16::from_str_radix(id, 16).unwrap();
            let word = name.split([' ', '[', '/', '(']).next().unwrap();
            let modern = ["TU", "GA", "AD", "GB", "GH"].iter().any(|p| {
                word.starts_with(p) && word[2..].starts_with(|c: char| c.is_ascii_digit())
            });
            // GB6-256/GB6-128 are board names of engineering samples, not chips.
            let not_a_gpu =
                name.contains("Audio") || name.contains("NVSwitch") || word.starts_with("GB6-");
            // 22c0-22df holds SoC PCIe endpoints of the GB10 and GB20B systems.
            if id < 0x1e00 || !modern || not_a_gpu || (0x22c0..0x22e0).contains(&id) {
                continue;
            }
            let chip = chip_of(id).unwrap_or_else(|| panic!("{id:04x} {name}"));
            assert!(
                word.starts_with(chip.name),
                "{id:04x} {name} != {}",
                chip.name
            );
            let suffix = &word[chip.name.len()..];
            let mobile = suffix.ends_with('M')
                || ["Mobile", "Laptop", "Max-Q"]
                    .iter()
                    .any(|w| name.contains(w))
                    && !name.contains("Workstation");
            assert_eq!(chip.mobile, mobile, "{id:04x} {name}");
            checked += 1;
        }
        assert!(checked > 300, "only {checked} entries checked");
    }
}
