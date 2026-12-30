//! Reads unlock and sleep messages from the kernel log. Message texts are those
//! of gpu-unlock 2.0.0 and 3.0.0-beta and turing-unlock 2.0.0.

use crate::pci::normalize_pci;
use crate::report::SleepKind;
use crate::upstream::Unlocker;

#[derive(Debug, PartialEq)]
pub(crate) struct Event {
    pub time: Option<u64>,
    pub raw: String,
    pub kind: EventKind,
}

#[derive(Debug, PartialEq)]
pub(crate) enum EventKind {
    Card {
        unlocker: Unlocker,
        pci: String,
        outcome: Outcome,
    },
    NoSuchCard {
        unlocker: Unlocker,
        entry: String,
    },
    Sleep(SleepKind),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Outcome {
    Unlocked,
    Failed(Option<i32>),
    LeftAsIs,
}

pub(crate) struct Log {
    pub readable: bool,
    pub events: Vec<Event>,
}

/// `boot_id` drops JSON entries of other boots.
pub(crate) fn parse(text: &str, boot_id: Option<&str>) -> Log {
    let mut log = Log {
        readable: false,
        events: Vec::new(),
    };
    for line in text.lines() {
        let Some((time, message)) = split(line, boot_id) else {
            continue;
        };
        log.readable = true;
        if let Some(kind) = classify(&message) {
            log.events.push(Event {
                time,
                raw: crate::scan::clean(&message),
                kind,
            });
        }
    }
    log
}

/// Separates the message from time and host name.
fn split(line: &str, boot_id: Option<&str>) -> Option<(Option<u64>, String)> {
    let line = line.trim();
    // journalctl's own remarks, such as "-- No entries --", are not kernel lines.
    if line.is_empty() || line.starts_with("-- ") {
        return None;
    }
    if line.starts_with('{') {
        let entry: serde_json::Value = serde_json::from_str(line).ok()?;
        if let (Some(entry), Some(own)) = (entry["_BOOT_ID"].as_str(), boot_id)
            && !same_boot(entry, own)
        {
            return None;
        }
        let time = entry["__REALTIME_TIMESTAMP"]
            .as_str()
            .and_then(|t| t.parse::<u64>().ok())
            .map(|t| t / 1_000_000);
        let message = match &entry["MESSAGE"] {
            serde_json::Value::String(s) => s.clone(),
            // journald's form for messages that are not valid UTF-8.
            serde_json::Value::Array(bytes) => {
                let bytes: Vec<u8> = bytes
                    .iter()
                    .map(|b| b.as_u64().and_then(|b| u8::try_from(b).ok()))
                    .collect::<Option<_>>()?;
                String::from_utf8_lossy(&bytes).into_owned()
            }
            _ => return None,
        };
        return Some((time, message.trim().to_owned()));
    }
    let message = match line.split_once(" kernel: ") {
        Some((_, message)) => message,
        // dmesg: "[   12.345678] message"
        None => match line.strip_prefix('[').and_then(|l| l.split_once("] ")) {
            Some((stamp, message)) if stamp.trim().parse::<f64>().is_ok() => message,
            _ => line,
        },
    };
    Some((None, message.trim().to_owned()))
}

/// The journal writes boot ids without dashes, procfs with them.
pub(crate) fn same_boot(a: &str, b: &str) -> bool {
    let plain = |s: &str| s.trim().replace('-', "").to_ascii_lowercase();
    !plain(a).is_empty() && plain(a) == plain(b)
}

fn classify(message: &str) -> Option<EventKind> {
    if message.starts_with("PM: suspend entry (") {
        return Some(EventKind::Sleep(SleepKind::Suspend));
    }
    if message == "PM: hibernation: hibernation entry" || message == "PM: hibernation entry" {
        return Some(EventKind::Sleep(SleepKind::Hibernation));
    }
    let (before, unlocker, text) = Unlocker::ALL.into_iter().find_map(|u| {
        let (before, text) = message.split_once(&format!("{}: ", u.module()))?;
        Some((before, u, text))
    })?;
    if before.is_empty() {
        let entry = text
            .strip_prefix("no supported card at \"")?
            .strip_suffix('"')?;
        return Some(EventKind::NoSuchCard {
            unlocker,
            entry: crate::scan::clean(entry),
        });
    }
    // "<driver or pci> <address>: "; which word comes first depends on the moment.
    let address = before.strip_suffix(": ")?;
    let address =
        address.rsplit_once(' ').map_or(
            address,
            |(word, address)| {
                if word.contains(' ') { "" } else { address }
            },
        );
    Some(EventKind::Card {
        unlocker,
        pci: normalize_pci(address)?,
        outcome: outcome(text)?,
    })
}

/// Compares whole messages: "unlocked" also occurs in lines that mean the opposite.
fn outcome(text: &str) -> Option<Outcome> {
    match text {
        "unlocked"
        | "still unlocked after resume"
        | "unlocked again after resume"
        | "unlock ready for NVIDIA runtime resume" => return Some(Outcome::Unlocked),
        "card allocation failed" => return Some(Outcome::Failed(None)),
        "not bound to nvidia, left as is after resume" => return Some(Outcome::LeftAsIs),
        _ => {}
    }
    [
        "unlock failed (",
        "firmware load failed (",
        "unlock after resume failed (",
        "unlock before runtime resume failed (",
    ]
    .iter()
    .find_map(|p| text.strip_prefix(p)?.strip_suffix(')'))
    .map(|errno| Outcome::Failed(errno.parse().ok()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(message: &str) -> Option<(Unlocker, String, Outcome)> {
        match classify(message)? {
            EventKind::Card {
                unlocker,
                pci,
                outcome,
            } => Some((unlocker, pci, outcome)),
            _ => None,
        }
    }

    #[test]
    fn classifies_every_known_message() {
        for (text, want) in [
            ("unlocked", Some(Outcome::Unlocked)),
            ("still unlocked after resume", Some(Outcome::Unlocked)),
            ("unlocked again after resume", Some(Outcome::Unlocked)),
            (
                "unlock ready for NVIDIA runtime resume",
                Some(Outcome::Unlocked),
            ),
            ("unlock failed (-16)", Some(Outcome::Failed(Some(-16)))),
            ("firmware load failed (-2)", Some(Outcome::Failed(Some(-2)))),
            (
                "unlock after resume failed (-5)",
                Some(Outcome::Failed(Some(-5))),
            ),
            (
                "unlock before runtime resume failed (-19)",
                Some(Outcome::Failed(Some(-19))),
            ),
            (
                "unlock failed (99999999999999)",
                Some(Outcome::Failed(None)),
            ),
            ("card allocation failed", Some(Outcome::Failed(None))),
            (
                "not bound to nvidia, left as is after resume",
                Some(Outcome::LeftAsIs),
            ),
            ("stage=handoff ret=0 state=3", None),
            ("config space restored", None),
            ("resume_noirq begin", None),
            ("runtime resume begin", None),
            ("unlocked something else", None),
            ("not unlocked", None),
        ] {
            for prefix in ["pci ", "nvidia ", ""] {
                let line = format!("{prefix}0000:01:00.0: gpu_unlock: {text}");
                let got = card(&line);
                assert_eq!(got.as_ref().map(|g| g.2), want, "{line}");
            }
        }
        assert_eq!(
            card("pci 0000:C1:00.0: turing_unlock: unlocked"),
            Some((
                Unlocker::TuringUnlock,
                "0000:c1:00.0".into(),
                Outcome::Unlocked
            ))
        );
        assert_eq!(card("usb product 0000:01:00.0: gpu_unlock: unlocked"), None);
        assert_eq!(
            classify("gpu_unlock: no supported card at \"05:00.0\""),
            Some(EventKind::NoSuchCard {
                unlocker: Unlocker::GpuUnlock,
                entry: "05:00.0".into()
            })
        );
        assert_eq!(
            classify("PM: suspend entry (s2idle)"),
            Some(EventKind::Sleep(SleepKind::Suspend))
        );
        assert_eq!(
            classify("PM: hibernation: hibernation entry"),
            Some(EventKind::Sleep(SleepKind::Hibernation))
        );
        assert_eq!(classify("PM: suspend exit"), None);
    }

    #[test]
    fn strips_time_and_host_name() {
        let want = "pci 0000:01:00.0: gpu_unlock: unlocked";
        for line in [
            format!("Dec 30 10:00:00 secret-host kernel: {want}"),
            format!("[    1.234567] {want}"),
            want.to_owned(),
            format!(
                r#"{{"__REALTIME_TIMESTAMP":"5000000","_HOSTNAME":"secret-host","MESSAGE":"{want}"}}"#
            ),
        ] {
            let log = parse(&line, None);
            assert!(log.readable);
            assert_eq!(log.events[0].raw, want, "{line}");
        }
    }

    #[test]
    fn journal_edge_cases() {
        assert!(!parse("", None).readable);
        assert!(!parse("-- No entries --\n", None).readable);
        assert!(!parse("{broken\n", None).readable);
        let other = r#"{"_BOOT_ID":"aa","MESSAGE":"pci 0000:01:00.0: gpu_unlock: unlocked"}"#;
        assert!(parse(other, Some("bb")).events.is_empty());
        assert_eq!(parse(other, Some("a-a")).events.len(), 1);
        let bytes = r#"{"MESSAGE":[80,77,58,32,115,117,115,112,101,110,100,32,101,110,116,114,121,32,40,255,41]}"#;
        assert_eq!(parse(bytes, None).events.len(), 1);
    }
}
