//! `--json`, `--plan`, `--swapped` and `--starters`. All of them only print, nothing is changed.
use crate::{flatpak, removal, setup, system, wording::de};
use gpu_unlocker::text::Lang;
use gpu_unlocker::*;
use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::path::PathBuf;

const USAGE: &str = "\
dlss-manager [--diagnose | --json | --swapped | --starters | --smoke-test | --version | --help]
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
/// Answer of `--swapped`: only the backups lead back to the original files.
/// The uninstaller deletes no data unless the answer is 0.
const SWAPPED: i32 = 3;

/// Answer of `--starters`: a file of this program is damaged, so games may be missing from the list.
/// This too keeps the uninstaller from deleting data.
const INCOMPLETE: i32 = 4;

/// Handles the options of this file and returns the exit code, or `None` if the
/// command line is for someone else.
pub fn run(mut args: impl Iterator<Item = OsString>) -> Option<i32> {
    let flag = args.next()?;
    let result = match flag.to_str()? {
        "--json" => json(args).map(|text| (0, text)),
        "--plan" => plan(args).map(|text| (0, text)),
        "--swapped" => swapped(args),
        "--starters" => starters(args),
        _ => return None,
    };
    Some(match result {
        Ok((code, text)) => print(&text).max(code),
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

fn nothing_else(mut args: impl Iterator<Item = OsString>) -> Result<(), Failure> {
    match args.next() {
        None => Ok(()),
        Some(extra) => Err(bad(format!(
            "Unbekannte Angabe „{}“",
            extra.to_string_lossy()
        ))),
    }
}

fn json(args: impl Iterator<Item = OsString>) -> Result<String, Failure> {
    nothing_else(args)?;
    serde_json::to_string_pretty(&system::scan()).map_err(|e| (1, e.to_string()))
}

/// Like `storage::directory`, but does not create the folder.
fn data() -> Result<PathBuf, Failure> {
    Ok(directories::BaseDirs::new()
        .ok_or((1, "Kein Benutzerverzeichnis verfügbar".to_owned()))?
        .data_local_dir()
        .join("dlss-manager"))
}

/// File and game names come from elsewhere and must not control the terminal.
fn shown(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { '?' } else { c })
        .collect()
}

fn swapped(args: impl Iterator<Item = OsString>) -> Result<(i32, String), Failure> {
    nothing_else(args)?;
    let games = removal::swapped(&data()?).map_err(|e| (1, format!("{e:#}")))?;
    if games.is_empty() {
        return Ok((0, "Keine getauschten Spieldateien bekannt.".into()));
    }
    let mut lines = Vec::new();
    for found in games {
        lines.push(format!(
            "{}{}",
            shown(&found.game.to_string_lossy()),
            if found.interrupted {
                " · Wechsel unterbrochen"
            } else {
                ""
            }
        ));
        for file in found.files {
            lines.push(format!("  {}", shown(&file.to_string_lossy())))
        }
    }
    Ok((SWAPPED, lines.join("\n")))
}

fn starters(args: impl Iterator<Item = OsString>) -> Result<(i32, String), Failure> {
    nothing_else(args)?;
    let data = data()?;
    let found = removal::find_starters(&data).map_err(|e| (1, format!("{e:#}")))?;
    let damaged = found.unreadable.iter().any(|p| p.starts_with(&data));
    let mut lines = Vec::new();
    let mut list = |title: &str, names: Vec<String>| {
        if !names.is_empty() {
            lines.push(title.to_owned());
            lines.extend(names.iter().map(|name| format!("  {}", shown(name))));
        }
    };
    list(
        "Profilstarter in den Steam-Startoptionen:",
        found.steam.into_iter().collect(),
    );
    list(
        if found.steam_found {
            "Gespeicherte Profile, in Steam ist dort kein Profilstarter gefunden worden:"
        } else {
            "Gespeicherte Profile, Steams Startoptionen waren nicht zu finden:"
        },
        found.profiles.into_iter().collect(),
    );
    list(
        "Nicht lesbar, die Liste kann unvollständig sein:",
        found
            .unreadable
            .iter()
            .map(|p| p.display().to_string())
            .collect(),
    );
    let allowed = flatpak::Host::new().map(|h| flatpak::granted(&h));
    if let Some(paths) = allowed.filter(|p| !p.is_empty()) {
        lines.push("Freigaben für Steam als Flatpak, zurücknehmen mit:".into());
        let line = flatpak::revoke(paths.iter().map(|p| p.as_path()));
        lines.push(format!("  {}", shown(&line)));
    }
    if lines.is_empty() {
        lines.push("Kein Profilstarter und keine gespeicherten Profile gefunden.".into())
    }
    Ok((if damaged { INCOMPLETE } else { 0 }, lines.join("\n")))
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
    let dir = setup::source_dir(&data()?);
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
