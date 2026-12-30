//! `--json` and `--plan`. Both only print, nothing is executed.
use crate::{setup, system, wording::de};
use gpu_unlocker::text::Lang;
use gpu_unlocker::*;
use std::ffi::{OsStr, OsString};
use std::io::Write;

const USAGE: &str = "\
dlss-manager [--diagnose | --json | --smoke-test | --version | --help]
dlss-manager --run ID PROGRAMM …
dlss-manager --plan UNLOCK PCI[,PCI] [--trial] [--undo | --verify]";

const UNLOCKS: [&str; 9] = [
    "gpu_unlock",
    "turing_unlock",
    "resizable_bar",
    "nvdriver_tensor",
    "nvdriver_nvenc",
    "nvdriver_tpc",
    "nvdriver_p2p",
    "nvdriver_resizable_bar",
    "p2p",
];

/// Wrong input. The program could not make sense of the command line.
const BAD_INPUT: i32 = 2;

/// Handles the options of this file and returns the exit code, or `None` if the
/// command line is for someone else.
pub fn run(mut args: impl Iterator<Item = OsString>) -> Option<i32> {
    let flag = args.next()?;
    let result = match flag.to_str()? {
        "--json" => json(args),
        "--plan" => plan(args),
        _ => return None,
    };
    Some(match result {
        Ok(text) => print(&text),
        Err((code, message)) => {
            eprintln!("DLSS Manager · {message}");
            code
        }
    })
}

/// Answers `--help` and everything that no part of the program knows.
pub fn unknown(flag: &OsStr) -> i32 {
    if flag == "--help" || flag == "-h" {
        return print(USAGE);
    }
    eprintln!(
        "DLSS Manager · Unbekannte Option „{}“\n{USAGE}",
        flag.to_string_lossy()
    );
    BAD_INPUT
}

/// Unlike `println!` this survives a closed pipe, as in `… | head`.
fn print(text: &str) -> i32 {
    let mut out = std::io::stdout().lock();
    let done = writeln!(out, "{}", text.trim_end()).and_then(|()| out.flush());
    i32::from(done.is_err())
}

type Failure = (i32, String);

fn bad(message: impl Into<String>) -> Failure {
    (BAD_INPUT, format!("{}\n{USAGE}", message.into()))
}

fn json(mut args: impl Iterator<Item = OsString>) -> Result<String, Failure> {
    if let Some(extra) = args.next() {
        return Err(bad(format!(
            "Unbekannte Angabe „{}“",
            extra.to_string_lossy()
        )));
    }
    serde_json::to_string_pretty(&system::scan()).map_err(|e| (1, e.to_string()))
}

fn target(id: &str, cards: &str) -> Result<PlanTarget, Failure> {
    let id = id.replace('-', "_");
    if !UNLOCKS.contains(&id.as_str()) {
        return Err(bad(format!(
            "Unbekannter Unlock „{id}“. Möglich sind: {}",
            UNLOCKS.join(", ")
        )));
    }
    let pci = cards
        .split(',')
        .map(|card| {
            normalize_pci(card).ok_or_else(|| {
                bad(format!(
                    "„{card}“ ist keine vollständige PCI-Adresse, zum Beispiel 0000:01:00.0"
                ))
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    match (id.as_str(), pci.as_slice()) {
        ("p2p", [a, b]) if a != b => Ok(PlanTarget::P2p {
            a: a.clone(),
            b: b.clone(),
        }),
        ("p2p", _) => Err(bad(
            "p2p braucht zwei verschiedene Karten, getrennt durch ein Komma",
        )),
        (_, [pci]) => Ok(PlanTarget::Unlock {
            pci: pci.clone(),
            id: serde_json::from_value(id.into()).map_err(|e| bad(e.to_string()))?,
        }),
        _ => Err(bad(format!("{id} gilt für genau eine Karte"))),
    }
}

fn plan(args: impl Iterator<Item = OsString>) -> Result<String, Failure> {
    let (mut words, mut trial, mut undo, mut verify) = (Vec::new(), false, false, false);
    for arg in args {
        match arg.to_str() {
            Some("--trial") => trial = true,
            Some("--undo") => undo = true,
            Some("--verify") => verify = true,
            Some(word) if !word.starts_with('-') => words.push(word.to_owned()),
            _ => {
                return Err(bad(format!(
                    "Unbekannte Angabe „{}“",
                    arg.to_string_lossy()
                )));
            }
        }
    }
    let [id, cards] = words.as_slice() else {
        return Err(bad("--plan braucht einen Unlock und eine PCI-Adresse"));
    };
    if undo && verify {
        return Err(bad("--undo und --verify schließen sich aus"));
    }
    let target = target(id, cards)?;
    let root = directories::BaseDirs::new()
        .ok_or((1, "Kein Benutzerverzeichnis verfügbar".to_owned()))?
        .data_local_dir()
        .join("dlss-manager");
    let dir = setup::source_dir(&root);
    let report = system::scan();
    let script = if verify {
        setup::verify_script(&report, &target)
    } else if undo {
        setup::undo_script(&report, &target, trial, &dir)
    } else {
        setup::enable(&report, &target, trial, &dir)
            .map(|plan| render_script(&plan, Phase::Apply, Lang::De))
    };
    script.map_err(|error| (1, de(&error)))
}
