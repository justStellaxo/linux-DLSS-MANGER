//! The `targets` value of the unlock modules.

use crate::pci::is_sysfs_form;
use crate::upstream::Unlocker;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Targets {
    None,
    All,
    List {
        valid: Vec<String>,
        invalid: Vec<String>,
    },
}

/// Same rules as the modules: `all` counts only on its own and in lower case,
/// everything else must be a full address.
pub(crate) fn parse(value: &str) -> Targets {
    let value = value.trim();
    match value {
        // The kernel prints an unset string parameter as "(null)".
        "" | "(null)" => return Targets::None,
        "all" => return Targets::All,
        _ => {}
    }
    let (mut valid, mut invalid) = (Vec::new(), Vec::new());
    for entry in value.split(',').filter(|e| !e.is_empty()) {
        if is_sysfs_form(entry) {
            let entry = entry.to_ascii_lowercase();
            if !valid.contains(&entry) {
                valid.push(entry);
            }
        } else {
            invalid.push(crate::scan::clean(entry));
        }
    }
    Targets::List { valid, invalid }
}

impl Targets {
    /// `all` covers only cards from the module's table, a list whatever it names.
    pub fn names(&self, unlocker: Unlocker, pci: &str, device: u16) -> bool {
        match self {
            Self::None => false,
            Self::All => unlocker.supports(device),
            Self::List { valid, .. } => valid.iter().any(|v| v == pci),
        }
    }
}

/// Values of `key=` in a kernel command line or in a line of a boot
/// configuration file, in order. The kernel treats `-` and `_` in keys alike.
pub(crate) fn values(text: &str, key: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let same = |a: u8, b: u8| a == b || (matches!(a, b'-' | b'_') && matches!(b, b'-' | b'_'));
    let mut at = 0;
    while at + key.len() < bytes.len() {
        let end = at + key.len();
        let starts = at == 0 || b" \t\"'=".contains(&bytes[at - 1]);
        if starts
            && bytes[end] == b'='
            && bytes[at..end]
                .iter()
                .zip(key.bytes())
                .all(|(a, b)| same(*a, b))
        {
            let mut from = end + 1;
            // targets="a,b" is allowed on the command line.
            if bytes.get(from) == Some(&b'"') {
                from += 1;
            }
            let length = bytes[from..]
                .iter()
                .take_while(|c| !c.is_ascii_whitespace() && !b"\"'\\".contains(c))
                .count();
            found.push(String::from_utf8_lossy(&bytes[from..from + length]).into_owned());
            at = from + length;
        } else {
            at += 1;
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_rules_of_the_modules() {
        assert_eq!(parse("(null)\n"), Targets::None);
        assert_eq!(parse("all\n"), Targets::All);
        assert_eq!(
            parse("0000:C1:00.0,05:00.0,all,00000000:01:00.0,0000:c1:00.0"),
            Targets::List {
                valid: vec!["0000:c1:00.0".into()],
                invalid: vec!["05:00.0".into(), "all".into(), "00000000:01:00.0".into()],
            }
        );
        assert!(parse("all").names(Unlocker::GpuUnlock, "0000:01:00.0", 0x2486));
        assert!(!parse("all").names(Unlocker::GpuUnlock, "0000:01:00.0", 0x2d04));
    }

    #[test]
    fn finds_values() {
        let key = "gpu_unlock.targets";
        assert_eq!(values("quiet gpu_unlock.targets=all splash", key), ["all"]);
        assert_eq!(
            values("gpu-unlock.targets=\"a,b\" gpu_unlock.targets=c", key),
            ["a,b", "c"]
        );
        assert_eq!(
            values("GRUB_CMDLINE_LINUX_DEFAULT='gpu_unlock.targets=x'", key),
            ["x"]
        );
        assert!(values("xgpu_unlock.targets=all gpu_unlock.targets", key).is_empty());
        assert_eq!(values("gpu_unlock.targets=", key), [""]);
        assert!(values("ä", key).is_empty());
    }
}
