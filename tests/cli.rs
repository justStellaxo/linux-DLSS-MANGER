//! The command line through the binary, with a copy of a machine instead of the
//! real one. Only debug builds can read such a copy.
#![cfg(debug_assertions)]

#[path = "../crates/unlocker/tests/common/mod.rs"]
mod machine;

use machine::*;
use sha2::{Digest, Sha256};
use std::process::{Command, Output};

fn run(m: &Machine, args: &[&str]) -> Output {
    for (name, text) in [
        ("kernel-log", &m.sources.kernel_log),
        ("smi-query", &m.sources.smi_query),
        ("smi-p2p-read", &m.sources.smi_p2p_read),
        ("smi-p2p-write", &m.sources.smi_p2p_write),
    ] {
        if let Some(text) = text {
            m.write(name, text);
        }
    }
    Command::new(env!("CARGO_BIN_EXE_dlss-manager"))
        .args(args)
        .env("DLSS_MANAGER_TEST_MACHINE", m.root())
        .env("XDG_DATA_HOME", m.path("data"))
        .env("HOME", m.path("home"))
        .output()
        .unwrap()
}

fn script(m: &Machine, args: &[&str]) -> String {
    let out = run(m, args);
    let text = String::from_utf8(out.stdout).unwrap();
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{args:?}: {error}");
    assert!(text.starts_with("#!/bin/sh\n"), "{text}");
    assert!(error.is_empty(), "{error}");
    text
}

#[test]
fn json_is_the_report_of_the_library() {
    let m = Machine::example();
    let out = run(&m, &["--json"]);
    assert!(out.status.success());
    let report: gpu_unlocker::Report = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report, m.scan());
    assert!(!m.path("data").exists(), "reading creates no folders");
}

#[test]
fn plan_prints_each_script() {
    let m = Machine::example();
    let trial = script(&m, &["--plan", "gpu_unlock", AMPERE, "--trial"]);
    assert!(trial.contains("Neu starten, im Startmenü"));
    assert!(!trial.contains("update-grub"));
    let sources = m.path("data/dlss-manager/quellen");
    assert!(trial.contains(sources.to_str().unwrap()), "{trial}");
    let setup = script(&m, &["--plan", "gpu-unlock", "00000000:03:00.0"]);
    assert!(setup.contains("sudo update-grub"));
    let verify = script(&m, &["--plan", "gpu_unlock", AMPERE, "--verify"]);
    assert!(verify.contains("journalctl") && !verify.contains("\nsudo "));
    let undo = script(&m, &["--plan", "gpu_unlock", AMPERE, "--undo"]);
    assert!(undo.contains("rm -f /etc/default/grub.d/zz-gpu-unlock.cfg"));
    let pair = format!("{BLACKWELL_1},{BLACKWELL_2}");
    let p2p = script(&m, &["--plan", "p2p", &pair]);
    assert!(p2p.contains("open-gpu-kernel-modules"));
    assert!(!m.path("data").exists(), "nothing was executed or created");
}

#[test]
fn swapped_names_files_and_sets_the_exit_code() {
    let m = Machine::new();
    let ask = |code| {
        let out = run(&m, &["--swapped"]);
        let error = String::from_utf8(out.stderr).unwrap();
        assert_eq!(out.status.code(), Some(code), "{error}");
        (String::from_utf8(out.stdout).unwrap(), error)
    };
    assert!(ask(0).0.contains("Keine getauschten"));
    assert!(!m.path("data").exists(), "asking creates no folders");
    let journal = "data/dlss-manager/backups/2026-01-01_00-00-00_0/journal.json";
    let write = |state: &str| {
        let row = serde_json::json!({"relative": "bin/nvngx_dlss.dll", "old": "a", "new": "b"});
        let text = serde_json::json!({"game": "/spiele/De\u{1b}mo", "state": state, "rows": [row]});
        m.write(journal, text.to_string())
    };
    write("Angewendet");
    assert_eq!(ask(3).0, "/spiele/De?mo\n  bin/nvngx_dlss.dll\n");
    write("Wechsel läuft");
    assert!(ask(3).0.contains("Wechsel unterbrochen"));
    for done in ["Vorbereitung", "Wiederhergestellt", "Abgeschlossen"] {
        write(done);
        ask(0);
    }
    m.write(journal, "{");
    let error = ask(1).1;
    assert!(error.contains("nicht lesbar"), "{error}");
    // The date in local time instead of the folder name.
    assert!(!error.contains("2026-01-01_"), "{error}");
}

#[test]
fn starters_name_the_games_from_steam_and_the_profiles() {
    let m = Machine::new();
    let ask = || {
        let out = run(&m, &["--starters"]);
        assert!(out.status.success());
        String::from_utf8(out.stdout).unwrap()
    };
    assert!(ask().starts_with("Kein Profilstarter"));
    assert!(!m.path("data").exists(), "asking creates no folders");
    let id = |root: &str| format!("{:x}", Sha256::digest(root));
    for root in ["/spiele/Eins", "/spiele/Zwei"] {
        let book = serde_json::json!({"root": root, "selected": "", "profiles": {"Demo": {}}});
        let file = format!("data/dlss-manager/profiles/{}.json", id(root));
        m.write(&file, book.to_string());
    }
    let options = format!("'/x/dlss-manager' --run {} %command%", id("/spiele/Eins"));
    m.write(
        "home/.local/share/Steam/userdata/1/config/localconfig.vdf",
        format!(r#""U" {{ "apps" {{ "42" {{ "LaunchOptions" "{options}" }} }} }}"#),
    );
    let text = ask();
    let (steam, profiles) = text.split_once("Gespeicherte Profile").unwrap();
    assert!(steam.contains("\n  Eins\n"), "{text}");
    assert!(profiles.contains("  Zwei · /spiele/Zwei"), "{text}");
    // What was allowed for a Steam in a Flatpak would stay behind.
    assert!(!text.contains("flatpak"));
    m.write(
        "data/flatpak/overrides/com.valvesoftware.Steam",
        "[Context]\nfilesystems=/x/dlss-manager:ro;/mnt/spiele;!/y/dlss-manager;\n",
    );
    let line =
        "\n  flatpak override --user --nofilesystem='/x/dlss-manager' com.valvesoftware.Steam\n";
    assert!(ask().contains(line), "{}", ask());
    // The uninstaller keeps the data while the list may lack games.
    let list = "data/dlss-manager/folders.json";
    m.write(list, "[\"/spiele");
    let out = run(&m, &["--starters"]);
    let text = String::from_utf8(out.stdout).unwrap();
    assert_eq!(out.status.code(), Some(4), "{text}");
    assert!(text.contains("unvollständig") && text.contains("folders.json"));
    assert!(text.contains("\n  Eins\n"), "{text}");
    m.write(list, "[]");
    assert!(!ask().contains("unvollständig"));
}

#[test]
fn bad_input_is_explained() {
    let m = Machine::example();
    let pair = format!("{BLACKWELL_1},{BLACKWELL_2}");
    for (args, code, part) in [
        (vec!["--nope"], 2, "Unbekannte Option „--nope“"),
        (vec!["--json", "x"], 2, "Unbekannte Angabe „x“"),
        (vec!["--swapped", "x"], 2, "Unbekannte Angabe „x“"),
        (vec!["--starters", "x"], 2, "Unbekannte Angabe „x“"),
        (vec!["--plan"], 2, "braucht einen Unlock"),
        (vec!["--plan", "turbo", AMPERE], 2, "Unbekannter Unlock"),
        (vec!["--plan", "gpu_unlock", "03:00.0"], 2, "PCI-Adresse"),
        (vec!["--plan", "gpu_unlock", &pair], 2, "genau eine Karte"),
        (vec!["--plan", "p2p", AMPERE], 2, "zwei verschiedene"),
        (
            vec!["--plan", "gpu_unlock", AMPERE, "--now"],
            2,
            "Unbekannte Angabe „--now“",
        ),
        (
            vec!["--plan", "gpu_unlock", AMPERE, "--undo", "--verify"],
            2,
            "schließen sich aus",
        ),
        (
            vec!["--plan", "gpu_unlock", BLACKWELL_1],
            1,
            "Nicht verfügbar",
        ),
        (
            vec!["--plan", "gpu_unlock", "0000:09:00.0"],
            1,
            "steht nicht im Bericht",
        ),
    ] {
        let out = run(&m, &args);
        let error = String::from_utf8(out.stderr).unwrap();
        assert_eq!(out.status.code(), Some(code), "{args:?}: {error}");
        assert!(error.contains(part), "{args:?}: {error}");
        assert!(out.stdout.is_empty());
    }
    let help = run(&m, &["--help"]);
    assert!(help.status.success());
    assert!(String::from_utf8(help.stdout).unwrap().contains("--plan"));
}
