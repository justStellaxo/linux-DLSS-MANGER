//! The command line through the binary, with a copy of a machine instead of the
//! real one. Only debug builds can read such a copy.
#![cfg(debug_assertions)]

#[path = "../crates/unlocker/tests/common/mod.rs"]
mod machine;

use machine::*;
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
fn bad_input_is_explained() {
    let m = Machine::example();
    let pair = format!("{BLACKWELL_1},{BLACKWELL_2}");
    for (args, code, part) in [
        (vec!["--nope"], 2, "Unbekannte Option „--nope“"),
        (vec!["--json", "x"], 2, "Unbekannte Angabe „x“"),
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
