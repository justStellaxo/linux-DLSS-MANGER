mod common;

use common::*;
use gpu_unlocker::text::{Lang, Text};
use gpu_unlocker::upstream::Proof;
use gpu_unlocker::*;
use std::path::Path;
use std::process::Command;

const OWN: &str = "/etc/default/grub.d/zz-gpu-unlock.cfg";

fn request(action: Action, pci: &str) -> PlanRequest {
    PlanRequest {
        action,
        target: PlanTarget::Unlock {
            pci: pci.into(),
            id: UnlockId::GpuUnlock,
        },
        source_dir: "/home/me/src".into(),
    }
}

const ENABLE: Action = Action::Enable { trial: false };
const DISABLE: Action = Action::Disable {
    remove_packages: false,
};

fn enable(m: &Machine, pci: &str) -> Plan {
    plan(&m.scan(), &request(ENABLE, pci)).unwrap()
}

fn lines(steps: &[Step]) -> Vec<String> {
    steps
        .iter()
        .map(|s| {
            s.command
                .as_ref()
                .map_or("by hand".into(), |c| c.argv.join(" "))
        })
        .collect()
}

fn written(steps: &[Step]) -> &str {
    steps
        .iter()
        .find(|s| matches!(s.kind, StepKind::WriteBootFile { .. }))
        .and_then(|s| s.command.as_ref()?.stdin.as_deref())
        .unwrap()
}

/// `sh -n` only parses.
fn check_syntax(plan: &Plan) {
    for phase in [Phase::Apply, Phase::Verify, Phase::Undo] {
        for lang in [Lang::De, Lang::En] {
            let script = render_script(plan, phase, lang);
            let out = Command::new("sh")
                .args(["-n", "-c", &script])
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{}\n{script}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
    }
}

#[test]
fn debian() {
    let m = Machine::example();
    let plan = enable(&m, AMPERE);
    let dir = "/home/me/src/gpu-unlock-7eb51bc";
    assert_eq!(
        lines(&plan.steps),
        [
            "apt-get install -y git make python3 xz-utils linux-headers-6.17.0-20-generic".into(),
            format!("git init {dir}"),
            "git fetch https://github.com/Zagitta/gpu-unlock 7eb51bccae0a0b7e599e084d971170e9a1e82d0c".into(),
            "git checkout -f -B pinned 7eb51bccae0a0b7e599e084d971170e9a1e82d0c".into(),
            format!("make inputs INPUTS={dir}-inputs"),
            "sha256sum -c -".into(),
            format!("make install-deb INPUTS={dir}-inputs"),
            "modinfo -F version gpu_unlock".into(),
            "mkdir -p /etc/default/grub.d".into(),
            format!("tee {OWN}"),
            "update-grub".into(),
            "systemctl reboot".into(),
        ]
    );
    let build = &plan.steps[6];
    assert_eq!(build.privilege, Privilege::AsksItself);
    assert_eq!(build.command.as_ref().unwrap().cwd.as_deref(), Some(dir));
    assert!(plan.steps.last().unwrap().reboot);
    assert_eq!(plan.steps.iter().filter(|s| s.reboot).count(), 1);
    assert!(written(&plan.steps).ends_with(
        "GRUB_CMDLINE_LINUX_DEFAULT=\"$GRUB_CMDLINE_LINUX_DEFAULT gpu_unlock.targets=0000:03:00.0\"\n"
    ));
    assert_eq!(plan.targets, [AMPERE]);
    assert_eq!(plan.proof, Proof::BuiltOnTestMachine);
    assert_eq!(plan.upstream.as_ref().unwrap().version, "2.0.0");
    assert!(
        plan.cautions
            .iter()
            .any(|c| c.kind == CautionKind::DownloadsNotChecked)
    );
    assert_eq!(
        lines(&plan.undo),
        [
            "by hand",
            "rm -f /etc/default/grub.d/zz-gpu-unlock.cfg",
            "update-grub",
            "dpkg --remove gpu-unlock-dkms gpu-unlock-firmware",
            "systemctl reboot",
            "by hand",
        ]
    );
    check_syntax(&plan);
    let script = render_script(&plan, Phase::Apply, Lang::De);
    // The build is proven, everything after it is not.
    assert!(script.contains("nur der Bau geprüft"));
    assert!(script.contains("noch nie ausprobiert"));
    assert!(render_script(&plan, Phase::Apply, Lang::En).contains("never tried"));
    assert!(script.contains("in /boot je Kernel gut 100 MB"));
    assert!(script.contains(&format!("den Ordner {dir}-inputs löschen")));
    // The restart is announced, not run.
    assert!(script.lines().all(|l| !l.starts_with("sudo systemctl")));
}

/// What the plan writes, the scan must read back.
#[test]
fn drop_in_round_trip_through_a_shell() {
    let m = Machine::example();
    let first = enable(&m, AMPERE);
    let text = written(&first.steps).to_owned();
    m.write(&OWN[1..], &text);
    m.write(
        &format!("lib/modules/{KERNEL}/updates/dkms/gpu_unlock.ko"),
        "",
    );
    let report = m.scan();
    assert_eq!(gpu(&report, AMPERE).state, State::Requested);
    assert_eq!(
        plan(&report, &request(ENABLE, AMPERE)),
        Err(PlanError::NothingToDo)
    );

    let shell = format!(
        "GRUB_CMDLINE_LINUX_DEFAULT='quiet splash'\n{text}printf %s \"$GRUB_CMDLINE_LINUX_DEFAULT\""
    );
    let out = Command::new("sh").args(["-euc", &shell]).output().unwrap();
    assert_eq!(out.stdout, b"quiet splash gpu_unlock.targets=0000:03:00.0");

    let off = plan(&report, &request(DISABLE, AMPERE)).unwrap();
    assert_eq!(
        lines(&off.steps),
        [&format!("rm -f {OWN}"), "update-grub", "systemctl reboot"]
    );
    assert!(written(&off.undo).contains(AMPERE));
    check_syntax(&off);
}

#[test]
fn merges_configured_cards() {
    let two = "0000:04:00.0";
    let m = Machine::example();
    m.card(two, 0x2204, "nvidia");
    let own = &OWN[1..];

    m.write(own, "X=\"gpu_unlock.targets=0000:04:00.0,05:00.0\"");
    let plan_two = enable(&m, AMPERE);
    assert_eq!(plan_two.targets, [AMPERE, two]);
    assert_eq!(plan_two.dropped_targets, ["05:00.0"]);
    assert!(written(&plan_two.steps).contains("targets=0000:03:00.0,0000:04:00.0\""));
    assert!(
        plan_two
            .cautions
            .iter()
            .any(|c| c.kind == CautionKind::HardRebootWithTwoCards)
    );

    // "all" cannot be mixed with addresses, so it is spelled out.
    m.write(own, "X=\"gpu_unlock.targets=all\"");
    let off = plan(&m.scan(), &request(DISABLE, AMPERE)).unwrap();
    assert_eq!(off.targets, [two]);
    assert!(written(&off.steps).contains("targets=0000:04:00.0\""));
    assert!(written(&off.undo).contains("targets=all\""));

    // Set in the main file by hand: that line is the user's to remove.
    m.remove(own);
    m.write(
        "etc/default/grub",
        "GRUB_CMDLINE_LINUX_DEFAULT=\"quiet gpu_unlock.targets=0000:03:00.0\"",
    );
    let off = plan(&m.scan(), &request(DISABLE, AMPERE)).unwrap();
    assert_eq!(
        off.steps[0].kind,
        StepKind::RemoveKernelOptionByHand {
            option: "gpu_unlock.targets".into(),
            path: Some("/etc/default/grub".into())
        }
    );
    assert_eq!(
        lines(&off.steps),
        ["by hand", "update-grub", "systemctl reboot"]
    );
}

#[test]
fn fedora() {
    let m = Machine::example();
    m.write("etc/os-release", "ID=fedora\n");
    m.write("usr/sbin/grubby", "");
    let on = enable(&m, AMPERE);
    let steps = lines(&on.steps);
    assert_eq!(
        steps[0],
        format!("dnf install -y git make python3 xz kernel-devel-{KERNEL}")
    );
    assert!(steps.contains(&"make install-rpm".into()));
    assert!(
        !steps.iter().any(|s| s.contains("INPUTS")),
        "the RPM spec checks sums"
    );
    assert!(
        !on.cautions
            .iter()
            .any(|c| c.kind == CautionKind::DownloadsNotChecked)
    );
    assert_eq!(on.proof, Proof::ReadFromUpstreamSources);
    let set = "grubby --update-kernel=ALL --args=gpu_unlock.targets=0000:03:00.0";
    assert!(steps.contains(&set.into()));
    let remove = "grubby --update-kernel=ALL --remove-args=gpu_unlock.targets";
    assert!(lines(&on.undo).contains(&remove.into()));
    check_syntax(&on);

    m.load("gpu_unlock", AMPERE);
    let action = Action::Disable {
        remove_packages: true,
    };
    let off = plan(&m.scan(), &request(action, AMPERE)).unwrap();
    assert_eq!(
        lines(&off.steps),
        [
            remove,
            "sh -c rpm -q gpu-unlock-dkms >/dev/null 2>&1 || exit 0; exec dnf remove -y gpu-unlock-dkms gpu-unlock-firmware",
            "systemctl reboot"
        ]
    );
    assert_eq!(lines(&off.undo)[0], set);
}

#[test]
fn arch_and_other() {
    let m = Machine::example();
    m.write("etc/os-release", "ID=cachyos\nID_LIKE=arch\n");
    let on = enable(&m, AMPERE);
    assert!(lines(&on.steps).contains(&"make install-arch".into()));
    assert_eq!(on.proof, Proof::ReadFromUpstreamSources);
    let option = "gpu_unlock.targets=0000:03:00.0".to_owned();
    let by_hand = StepKind::SetKernelOptionByHand { option };
    assert!(on.steps.iter().any(|s| s.kind == by_hand && s.manual));

    m.write("etc/os-release", "ID=void\n");
    let on = enable(&m, AMPERE);
    let steps = lines(&on.steps);
    assert!(!steps.iter().any(|s| s.starts_with("make")));
    assert!(
        on.steps
            .iter()
            .any(|s| matches!(s.kind, StepKind::BuildByHand { .. }))
    );
    assert!(on.steps.iter().any(|s| s.kind == by_hand));
    assert!(on.hurdles.contains(&Hurdle::DistributionWithoutPackage));
    check_syntax(&on);
}

#[test]
fn trial_leaves_boot_configuration_alone() {
    let m = Machine::example();
    let trial = plan(&m.scan(), &request(Action::Enable { trial: true }, AMPERE)).unwrap();
    assert!(!lines(&trial.steps).iter().any(|l| l.contains("grub")));
    let last = trial.steps.last().unwrap();
    assert!(last.manual && last.reboot);
    assert!(!lines(&trial.undo).iter().any(|l| l.contains("grub")));
    check_syntax(&trial);
}

#[test]
fn turing_and_conflict() {
    let pci = "0000:01:00.0";
    let m = Machine::new();
    m.card(pci, 0x1e07, "nvidia");
    let mut wanted = request(ENABLE, pci);
    wanted.target = PlanTarget::Unlock {
        pci: pci.into(),
        id: UnlockId::TuringUnlock,
    };
    let on = plan(&m.scan(), &wanted).unwrap();
    let steps = lines(&on.steps);
    assert!(
        steps
            .contains(&"git checkout -f -B pinned 417f333263ff169e8f449c931b70db9dfd7b8ef4".into())
    );
    assert!(steps.contains(&"make install-deb".into()));
    // Its build fails for lack of a pinned file, so the plan stops and says so.
    assert_eq!(on.proof, Proof::ReadFromUpstreamSources);
    assert!(on.steps[0].manual);
    let note = on.steps[0].text(Lang::De);
    assert!(note.contains("scheitert zurzeit") && note.contains("gpu-unlock"));
    assert!(written(&on.steps).contains("turing_unlock.targets=0000:01:00.0"));
    m.load("gpu_unlock", "all");
    let other = UnlockId::GpuUnlock;
    assert_eq!(plan(&m.scan(), &wanted), Err(PlanError::Conflict { other }));
}

#[test]
fn refusals() {
    let m = Machine::example();
    let report = m.scan();
    let get = |r: PlanRequest| plan(&report, &r).unwrap_err();
    assert_eq!(get(request(ENABLE, "0000:09:00.0")), PlanError::UnknownCard);
    assert_eq!(
        get(request(ENABLE, BLACKWELL_1)),
        PlanError::NotAvailable {
            reason: NoReason::GenerationUnsupported
        }
    );
    assert_eq!(get(request(DISABLE, AMPERE)), PlanError::NothingToDo);
    for dir in [
        "", "/", "relative", "/a b", "/a/../b", "/a$(id)", "/a'b", "/a\nb",
    ] {
        let mut r = request(ENABLE, AMPERE);
        r.source_dir = dir.into();
        assert_eq!(get(r), PlanError::BadSourceDir, "{dir:?}");
    }
}

#[test]
fn p2p_and_bar_are_guided() {
    let m = Machine::example();
    let report = m.scan();
    let pair = |action, a: &str, b: &str| PlanRequest {
        action,
        target: PlanTarget::P2p {
            a: a.into(),
            b: b.into(),
        },
        source_dir: String::new(),
    };
    let same = plan(&report, &pair(ENABLE, BLACKWELL_1, BLACKWELL_2)).unwrap();
    let kinds = |p: &Plan| p.steps.iter().map(|s| s.kind.clone()).collect::<Vec<_>>();
    assert_eq!(kinds(&same).len(), 3);
    assert!(matches!(
        kinds(&same)[0],
        StepKind::InstallDriverVersion { .. }
    ));
    assert!(same.steps.iter().all(|s| s.manual || s.reboot));
    assert_eq!(same.verify.last().unwrap().kind, StepKind::CheckP2pData);
    let mixed = plan(&report, &pair(ENABLE, BLACKWELL_1, AMPERE)).unwrap();
    assert!(kinds(&mixed).contains(&StepKind::EnableBarInFirmware));
    assert!(
        kinds(&mixed)
            .iter()
            .any(|k| matches!(k, StepKind::PatchLibcuda { .. }))
    );
    assert!(
        mixed
            .undo
            .iter()
            .any(|s| s.kind == StepKind::RestoreLibcuda)
    );
    let off = plan(&report, &pair(DISABLE, BLACKWELL_1, AMPERE)).unwrap();
    assert_eq!(kinds(&off)[0], StepKind::RestoreStockModules);

    let mut bar = request(ENABLE, AMPERE);
    bar.target = PlanTarget::Unlock {
        pci: AMPERE.into(),
        id: UnlockId::ResizableBar,
    };
    let on = plan(&report, &bar).unwrap();
    assert_eq!(kinds(&on), [StepKind::EnableBarInFirmware]);
    bar.target = PlanTarget::Unlock {
        pci: BLACKWELL_1.into(),
        id: UnlockId::ResizableBar,
    };
    assert_eq!(plan(&report, &bar), Err(PlanError::NothingToDo));
    for p in [&same, &mixed, &off, &on] {
        check_syntax(p);
    }
}

/// Only a plan that builds the proven module may claim the build.
#[test]
fn proof_belongs_to_the_built_plan() {
    let m = Machine::example();
    let trial = plan(&m.scan(), &request(Action::Enable { trial: true }, AMPERE)).unwrap();
    assert_eq!(trial.proof, Proof::BuiltOnTestMachine);
    m.load("gpu_unlock", AMPERE);
    let off = plan(&m.scan(), &request(DISABLE, AMPERE)).unwrap();
    assert_eq!(off.proof, Proof::ReadFromUpstreamSources);
}

/// CUDA refuses such a pair although the driver says OK.
#[test]
fn different_chips_of_one_generation_get_a_note() {
    let notes = |m: &Machine, a: &str, b: &str| {
        let report = m.scan();
        let target = PlanTarget::P2p {
            a: a.into(),
            b: b.into(),
        };
        let on = PlanRequest {
            action: ENABLE,
            target: target.clone(),
            source_dir: String::new(),
        };
        let plan = plan(&report, &on).unwrap();
        assert_eq!(plan.proof, Proof::ReadFromUpstreamSources);
        assert_eq!(plan.verify, verify_steps(&report, &target).unwrap());
        assert_eq!(plan.verify.last().unwrap().kind, StepKind::CheckP2pData);
        check_syntax(&plan);
        let note = |s: &&Step| s.text(Lang::De).contains("verschiedene Chips");
        plan.verify.iter().filter(note).count()
    };
    let m = Machine::example();
    assert_eq!(notes(&m, BLACKWELL_1, BLACKWELL_2), 0);
    assert_eq!(notes(&m, BLACKWELL_1, AMPERE), 0, "libcuda patch instead");
    // GB203 next to the GB206 cards.
    let other = "0000:04:00.0";
    m.card(other, 0x2c05, "nvidia");
    assert_eq!(notes(&m, BLACKWELL_1, other), 1);
}

#[test]
fn quoting_survives_a_real_shell() {
    for word in [
        "",
        " ",
        "plain",
        "a b",
        "'",
        "''",
        "a'b\"c",
        "$(id)",
        "`id`",
        "$HOME",
        "\\",
        "a\nb",
        "-n",
        "*",
        "~",
        "a=b",
        "#x",
        "!!",
        "ä€\u{1b}[31m",
        "; exit 3;",
        "\\'",
        "'; exit 3; '",
    ] {
        let script = format!("printf '%s' {}", quote(word));
        let out = Command::new("sh").args(["-euc", &script]).output().unwrap();
        assert!(out.status.success(), "{word:?}");
        assert_eq!(out.stdout, word.as_bytes(), "{word:?}");
    }
    assert_eq!(quote("a\0b"), "ab");
}

/// A plan may come from a file, so nothing in it may break out of its place.
#[test]
fn hostile_plan_stays_quoted() {
    let m = Machine::example();
    let evil = "x'\n$(touch pwned)\n`touch pwned`\r; touch pwned #";
    let mut p = enable(&m, AMPERE);
    p.links = vec![evil.into()];
    p.dropped_targets = vec![evil.into()];
    p.upstream.as_mut().unwrap().url = evil.into();
    p.hurdles = vec![Hurdle::InvalidTarget { entry: evil.into() }];
    p.steps = vec![
        Step {
            kind: StepKind::BuildByHand { url: evil.into() },
            command: None,
            privilege: Privilege::User,
            manual: true,
            reboot: false,
        },
        Step {
            kind: StepKind::SetKernelOption {
                option: evil.into(),
            },
            command: Some(CommandLine {
                argv: vec!["printf".into(), "%s".into(), evil.into()],
                stdin: Some(evil.into()),
                cwd: Some(".".into()),
            }),
            privilege: Privilege::User,
            manual: false,
            reboot: false,
        },
    ];
    // Runs only printf and read; the check for root is not the subject here.
    let script = render_script(&p, Phase::Apply, Lang::En).replace("exit 1", ":");
    let out = Command::new("sh")
        .args(["-c", &format!("echo | {{ {script}\n}}")])
        .current_dir(m.root())
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(stdout.ends_with(evil), "{stdout}");
    assert!(!m.path("pwned").exists());
}

#[test]
fn plan_survives_serde() {
    let p = enable(&Machine::example(), AMPERE);
    let json = serde_json::to_string(&p).unwrap();
    assert!(json.contains("\"proof\":\"built_on_test_machine\""));
    assert_eq!(serde_json::from_str::<Plan>(&json).unwrap(), p);
}

#[test]
fn finished_install_is_not_repeated() {
    let m = Machine::example();
    m.load("gpu_unlock", "(null)");
    m.write("proc/cmdline", "quiet");
    let on = enable(&m, AMPERE);
    assert_eq!(on.steps.len(), 4);
    assert!(!lines(&on.undo).iter().any(|l| l.contains("remove")));
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@localhost"])
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .unwrap();
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{args:?}: {error}");
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

/// Runs the rendered fetch steps repeatedly against a throwaway repository.
#[test]
fn fetching_can_be_repeated() {
    let m = Machine::example();
    m.dir("upstream");
    let upstream = m.path("upstream");
    git(&upstream, &["init", "-q", "-b", "main"]);
    let commit = |text: &str| {
        m.write("upstream/file", text);
        git(&upstream, &["add", "file"]);
        git(&upstream, &["commit", "-q", "-m", text]);
        git(&upstream, &["rev-parse", "HEAD"])
    };
    commit("first");
    let pinned = commit("pinned");
    commit("newer");

    let mut wanted = request(ENABLE, AMPERE);
    wanted.source_dir = m.path("src").display().to_string();
    let mut p = plan(&m.scan(), &wanted).unwrap();
    p.steps.retain(|s| {
        matches!(
            s.kind,
            StepKind::CreateSourceDir | StepKind::FetchSource | StepKind::CheckoutPinnedCommit
        )
    });
    assert_eq!(p.steps.len(), 3);
    let original = p.upstream.clone().unwrap();
    let script = render_script(&p, Phase::Apply, Lang::De)
        .replace(&original.url, &format!("file://{}", upstream.display()))
        .replace(&original.commit, &pinned)
        // The check for root would stop the test in a container.
        .replace("exit 1", ":");
    let run = || {
        let out = Command::new("sh")
            .args(["-c", &script])
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output()
            .unwrap();
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{error}\n{script}");
    };
    let checkout = m.path("src/gpu-unlock-7eb51bc");
    let check = || {
        assert_eq!(git(&checkout, &["rev-parse", "HEAD"]), pinned);
        assert_eq!(git(&checkout, &["status", "--porcelain"]), "");
        assert_eq!(git(&checkout, &["rev-list", "--count", "HEAD"]), "2");
    };
    run();
    check();
    run();
    check();
    // An aborted checkout: no index and files that differ.
    std::fs::remove_file(checkout.join(".git/index")).unwrap();
    std::fs::write(checkout.join("file"), "half").unwrap();
    run();
    check();

    // makepkg clones a mirror of the checkout and builds from origin/HEAD.
    let url = format!("file://{}", checkout.display());
    git(m.root(), &["clone", "-q", "--mirror", &url, "mirror"]);
    git(m.root(), &["clone", "-q", "mirror", "work"]);
    assert_eq!(git(&m.path("work"), &["rev-parse", "origin/HEAD"]), pinned);
}

/// Fedora and Arch, with stand-ins for the package tools.
#[test]
fn removing_packages_can_be_repeated() {
    use std::os::unix::fs::PermissionsExt;
    for (id, query, remove) in [("fedora", "rpm", "dnf"), ("arch", "pacman", "pacman")] {
        let m = Machine::example();
        m.write("etc/os-release", format!("ID={id}\n"));
        let undo = enable(&m, AMPERE).undo;
        let step = undo.iter().find(|s| s.kind == StepKind::RemovePackages);
        let argv = &step.unwrap().command.as_ref().unwrap().argv;
        let tool = format!(
            "#!/bin/sh\ncd '{}'\ncase \"$1\" in\n-q|-Qq) test -e installed ;;\n*) echo \"$@\" >> log; rm installed ;;\nesac\n",
            m.root().display()
        );
        for name in [query, remove] {
            let file = format!("bin/{name}");
            m.write(&file, &tool);
            let mode = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(m.path(&file), mode).unwrap();
        }
        m.write("installed", "");
        let path = format!("{}:/usr/bin:/bin", m.path("bin").display());
        for _ in 0..2 {
            let mut command = Command::new(&argv[0]);
            command.args(&argv[1..]).env("PATH", &path);
            assert!(command.status().unwrap().success());
        }
        let log = std::fs::read_to_string(m.path("log")).unwrap();
        assert_eq!(log.lines().count(), 1, "{log}");
        assert!(log.ends_with("gpu-unlock-dkms gpu-unlock-firmware\n"));
    }
}

/// The boot after a trial: installed, but nothing asks for it.
#[test]
fn packages_can_go_after_a_finished_trial() {
    let remove = Action::Disable {
        remove_packages: true,
    };
    let m = Machine::example();
    let get = |m: &Machine, action, pci| plan(&m.scan(), &request(action, pci));
    assert_eq!(get(&m, remove, AMPERE), Err(PlanError::NothingToDo));
    // DKMS sources without a module for this kernel are enough.
    m.dir("usr/src/gpu-unlock-2.0.0");
    let off = get(&m, remove, AMPERE).unwrap();
    assert_eq!(
        lines(&off.steps),
        [
            "dpkg --remove gpu-unlock-dkms gpu-unlock-firmware",
            "systemctl reboot"
        ]
    );
    assert!(off.undo.is_empty() && off.targets.is_empty());
    check_syntax(&off);
    assert_eq!(get(&m, DISABLE, AMPERE), Err(PlanError::NothingToDo));

    // An entry without effect goes as well.
    m.write(&OWN[1..], "X=\"gpu_unlock.targets=05:00.0\"");
    let off = get(&m, remove, AMPERE).unwrap();
    assert_eq!(lines(&off.steps)[0], format!("rm -f {OWN}"));

    // Another card still needs the packages.
    m.card("0000:04:00.0", 0x2204, "nvidia");
    m.write(&OWN[1..], "X=\"gpu_unlock.targets=0000:04:00.0\"");
    assert_eq!(get(&m, remove, AMPERE), Err(PlanError::NothingToDo));

    m.remove(&OWN[1..]);
    m.write("etc/os-release", "ID=void\n");
    assert_eq!(get(&m, remove, AMPERE), Err(PlanError::NothingToDo));
}

#[test]
fn checks_do_not_depend_on_the_state() {
    let m = Machine::example();
    let target = request(ENABLE, AMPERE).target;
    let before = enable(&m, AMPERE).verify;
    assert_eq!(verify_steps(&m.scan(), &target).unwrap(), before);
    m.load("gpu_unlock", AMPERE);
    m.write(&OWN[1..], "X=\"gpu_unlock.targets=0000:03:00.0\"");
    let report = m.scan();
    assert_eq!(
        plan(&report, &request(ENABLE, AMPERE)),
        Err(PlanError::NothingToDo)
    );
    assert_eq!(verify_steps(&report, &target).unwrap(), before);
    let script = render_steps(&before, Phase::Verify, Lang::De);
    assert!(script.starts_with("#!/bin/sh\n# Nach dem Neustart prüfen\n"));
    assert!(script.contains("noch nie ausprobiert") && script.contains("set -eu"));

    let pair = PlanTarget::P2p {
        a: BLACKWELL_1.into(),
        b: BLACKWELL_2.into(),
    };
    let steps = verify_steps(&report, &pair).unwrap();
    let texts: Vec<_> = steps.iter().map(|s| s.text(Lang::De)).collect();
    assert!(texts.iter().any(|t| t.contains("Lesezugriffe")));
    assert!(texts.iter().any(|t| t.contains("Schreibzugriffe")));
    let bar = PlanTarget::Unlock {
        pci: BLACKWELL_1.into(),
        id: UnlockId::ResizableBar,
    };
    assert_eq!(verify_steps(&report, &bar).unwrap().len(), 2);
    assert_eq!(
        verify_steps(&report, &request(ENABLE, BLACKWELL_1).target),
        Err(PlanError::NotAvailable {
            reason: NoReason::GenerationUnsupported
        })
    );
}

#[test]
fn single_command_is_the_line_of_the_script() {
    let plan = enable(&Machine::example(), AMPERE);
    let script = render_script(&plan, Phase::Apply, Lang::De);
    let mut commands = 0;
    for step in plan.steps.iter().filter(|s| !s.reboot) {
        let line = render_command(step).unwrap();
        assert!(script.contains(&format!("\n{line}\n")), "{line}");
        commands += 1;
    }
    assert!(commands > 5);
    let reboot = plan.steps.last().unwrap();
    assert_eq!(render_command(reboot).unwrap(), "sudo systemctl reboot");
    assert_eq!(render_command(plan.verify.last().unwrap()), None);
}
