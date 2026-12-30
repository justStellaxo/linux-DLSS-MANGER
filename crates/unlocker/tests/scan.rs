mod common;

use common::*;
use gpu_unlocker::text::{Lang, Text, format_bytes};
use gpu_unlocker::upstream::{BAR_URL, P2P_URL, Unlocker};
use gpu_unlocker::*;
use std::os::unix::fs::symlink;

const STABLE: Availability = Availability::Yes {
    maturity: Maturity::Stable,
};

fn unknown(reason: UnknownReason) -> State {
    State::Unknown { reason }
}

#[test]
fn example_machine() {
    for device in [0x2486, 0x2489, 0x24c9, 0x2414] {
        let report = Machine::example_with(device).scan();
        assert_eq!(report.schema, SCHEMA);
        assert_eq!(report.taken_at, 10_000);
        assert_eq!(report.host.kernel, KERNEL);
        assert_eq!(report.host.distribution.family, Family::Debian);
        assert_eq!(report.host.boot_method, BootMethod::GrubDropIn);
        assert_eq!(report.host.secure_boot, SecureBoot::Off);
        assert_eq!(report.host.iommu, Iommu::Off);
        assert_eq!(report.host.kernel_log, LogAccess::Readable);
        assert_eq!(report.cards.len(), 3);

        let ampere = report.card("00000000:03:00.0").unwrap();
        assert_eq!(
            ampere.chip.as_deref(),
            Some(if device == 0x2414 { "GA103" } else { "GA104" })
        );
        assert_eq!(ampere.generation, Generation::Ampere);
        assert_eq!(ampere.driver, DriverKind::NvidiaOpen);
        assert_eq!(ampere.driver_version.as_deref(), Some("610.43.02"));
        assert_eq!(ampere.module.as_deref(), Some("nvidia"));
        assert!(!ampere.boot_display && !ampere.mobile);
        let tensor = gpu(&report, AMPERE);
        assert_eq!(tensor.availability, STABLE);
        assert_eq!(tensor.state, State::NotPresent);
        assert_eq!(tensor.after_suspend, AfterSuspend::NoSuspendSeen);
        assert!(tensor.hurdles.is_empty(), "{:?}", tensor.hurdles);
        assert!(ampere.unlock(UnlockId::TuringUnlock).is_none());
        let bar = unlock(&report, AMPERE, UnlockId::ResizableBar);
        assert_eq!(bar.state, State::NotPresent);
        assert_eq!(bar.availability, STABLE);
        assert_eq!(ampere.bar1_max_bytes, Some(8 << 30));

        for pci in [BLACKWELL_1, BLACKWELL_2] {
            let card = report.card(pci).unwrap();
            assert_eq!(card.name.as_deref(), Some("NVIDIA GeForce RTX 5060 Ti"));
            assert_eq!(card.chip.as_deref(), Some("GB206"));
            assert_eq!(card.boot_display, pci == BLACKWELL_1);
            let tensor = gpu(&report, pci);
            assert_eq!(
                tensor.availability,
                Availability::No {
                    reason: NoReason::GenerationUnsupported
                }
            );
            assert_eq!(tensor.state, State::NotPresent);
            assert!(tensor.cautions.is_empty() && tensor.hurdles.is_empty());
            assert_eq!(
                unlock(&report, pci, UnlockId::ResizableBar).state,
                State::Reported
            );
        }

        assert_eq!(report.pairs.len(), 3);
        let same = report.pair(BLACKWELL_2, BLACKWELL_1).unwrap();
        assert_eq!(same.state, P2pState::NotOffered { code: "GNS".into() });
        let route = &same.routes[0];
        assert_eq!(route.id, P2pRouteId::PatchedOpenModules);
        assert!(route.availability.is_yes() && !route.requested);
        assert_eq!(
            route.hurdles,
            [Hurdle::DriverVersionMismatch {
                found: Some("610.43.02".into()),
                needed: "620.85.02".into()
            }]
        );
        let mixed = report.pair(BLACKWELL_1, AMPERE).unwrap();
        assert_eq!(mixed.state, P2pState::NotOffered { code: "CNS".into() });
        assert!(mixed.routes[0].hurdles.contains(&Hurdle::MixedGenerations));
        assert!(mixed.routes[0].hurdles.contains(&Hurdle::BarTooSmall {
            pci: AMPERE.into(),
            bar1_bytes: 256 * MIB,
            vram_bytes: 8192 * MIB
        }));
    }
}

#[test]
fn unlocked_example_leaves_blackwell_alone() {
    let mut m = Machine::example();
    m.load("gpu_unlock", "all");
    m.log(&["pci 0000:03:00.0: gpu_unlock: unlocked"]);
    let report = m.scan();
    let tensor = gpu(&report, AMPERE);
    assert_eq!(tensor.state, State::Reported);
    let line = tensor.evidence.last().unwrap();
    assert_eq!(line.source, Source::KernelLog);
    assert_eq!(line.time, Some(1001));
    assert_eq!(line.raw, "pci 0000:03:00.0: gpu_unlock: unlocked");
    assert_eq!(
        gpu(&report, BLACKWELL_1).state,
        State::InstalledNotRequested
    );
    assert!(report.host.invalid_targets.is_empty());
    let json = serde_json::to_string(&report).unwrap();
    assert!(!json.contains("secret"), "host name or root id leaked");
}

/// Every message together with sleep before and after it.
#[test]
fn messages_and_sleep_order() {
    use AfterSuspend::*;
    let suspend = "PM: suspend entry (deep)";
    let exit = "PM: suspend exit";
    let hibernate = "PM: hibernation: hibernation entry";
    let lost = State::LostAfterResume;
    let stale = || unknown(UnknownReason::NotConfirmedAfterSuspend);
    let failed = |errno| State::Failed { errno };
    for (messages, state, after) in [
        (vec!["unlocked"], State::Reported, NoSuspendSeen),
        (vec!["unlocked", suspend, exit], stale(), NotConfirmed),
        // The module logs before "suspend exit".
        (
            vec!["unlocked", suspend, "unlocked again after resume", exit],
            State::Reported,
            Confirmed,
        ),
        (
            vec!["unlocked", suspend, "still unlocked after resume", exit],
            State::Reported,
            Confirmed,
        ),
        (
            vec![suspend, "unlock ready for NVIDIA runtime resume"],
            State::Reported,
            Confirmed,
        ),
        (
            vec![
                "unlocked",
                suspend,
                "unlocked again after resume",
                exit,
                suspend,
                exit,
            ],
            stale(),
            NotConfirmed,
        ),
        (vec!["unlocked", hibernate], lost.clone(), NotConfirmed),
        (
            vec!["unlocked", hibernate, suspend],
            lost.clone(),
            NotConfirmed,
        ),
        (
            vec![
                "unlocked",
                hibernate,
                suspend,
                "unlocked again after resume",
            ],
            State::Reported,
            Confirmed,
        ),
        (
            vec!["unlocked", suspend, "unlock after resume failed (-5)", exit],
            failed(Some(-5)),
            NotConfirmed,
        ),
        (
            vec![
                "unlocked",
                suspend,
                "unlock before runtime resume failed (-19)",
            ],
            failed(Some(-19)),
            NotConfirmed,
        ),
        (
            vec![
                "unlocked",
                suspend,
                "not bound to nvidia, left as is after resume",
                exit,
            ],
            lost,
            NotConfirmed,
        ),
        (
            vec!["unlock failed (-16)"],
            failed(Some(-16)),
            NoSuspendSeen,
        ),
        (
            vec!["firmware load failed (-2)"],
            failed(Some(-2)),
            NoSuspendSeen,
        ),
        (vec!["card allocation failed"], failed(None), NoSuspendSeen),
        (
            vec!["unlock failed (-16)", "unlocked"],
            State::Reported,
            NoSuspendSeen,
        ),
        // Progress never changes a state.
        (
            vec![
                "unlocked",
                "stage=handoff ret=0",
                "resume_noirq begin",
                "runtime resume begin",
                "config space ok",
            ],
            State::Reported,
            NoSuspendSeen,
        ),
        (vec!["stage=handoff ret=0"], State::Requested, NoSuspendSeen),
        (vec!["not unlocked"], State::Requested, NoSuspendSeen),
        (vec![], State::Requested, NoSuspendSeen),
    ] {
        let lines: Vec<_> = messages
            .iter()
            .map(|m| {
                if m.starts_with("PM:") {
                    m.to_string()
                } else {
                    format!("nvidia {AMPERE}: gpu_unlock: {m}")
                }
            })
            .collect();
        let mut m = Machine::example();
        m.load("gpu_unlock", AMPERE);
        m.log(&lines.iter().map(String::as_str).collect::<Vec<_>>());
        let report = m.scan();
        let tensor = gpu(&report, AMPERE);
        assert_eq!(tensor.state, state, "{messages:?}");
        assert_eq!(tensor.after_suspend, after, "{messages:?}");
        assert_eq!(
            gpu(&report, BLACKWELL_1).state,
            State::InstalledNotRequested
        );
    }
}

#[test]
fn two_cards_with_different_results() {
    let mut m = Machine::new();
    m.card("0000:01:00.0", 0x2204, "nvidia");
    m.card("0000:02:00.0", 0x2204, "nvidia");
    m.load("gpu_unlock", "all");
    m.log(&[
        "pci 0000:01:00.0: gpu_unlock: unlocked",
        "pci 0000:02:00.0: gpu_unlock: unlock failed (-19)",
    ]);
    let report = m.scan();
    let (one, two) = (gpu(&report, "0000:01:00.0"), gpu(&report, "0000:02:00.0"));
    assert_eq!(one.state, State::Reported);
    assert_eq!(two.state, State::Failed { errno: Some(-19) });
    let kinds: Vec<_> = one.cautions.iter().map(|c| c.kind).collect();
    assert!(kinds.contains(&CautionKind::HardRebootWithTwoCards));
    assert!(kinds.contains(&CautionKind::DownloadsNotChecked));
    assert!(one.cautions.iter().all(|c| c.url.starts_with("https://")));
}

#[test]
fn unreadable_log_is_unknown() {
    for log in [None, Some(""), Some("-- No entries --\n")] {
        let mut m = Machine::example();
        m.sources.kernel_log = log.map(String::from);
        m.load("gpu_unlock", AMPERE);
        let report = m.scan();
        assert_eq!(
            report.host.kernel_log,
            if log.is_none() {
                LogAccess::NotAvailable
            } else {
                LogAccess::NoPermission
            }
        );
        let tensor = gpu(&report, AMPERE);
        assert_eq!(tensor.state, unknown(UnknownReason::LogUnreadable));
        assert!(tensor.hurdles.contains(&Hurdle::LogUnreadable));
        // The request itself is still visible.
        assert_eq!(tensor.evidence.len(), 2);
        assert_eq!(tensor.after_suspend, AfterSuspend::NoSuspendSeen);
        m.write("sys/power/suspend_stats/success", "2");
        assert_eq!(
            gpu(&m.scan(), AMPERE).after_suspend,
            AfterSuspend::NotConfirmed
        );
    }
}

#[test]
fn targets_all_explicit_and_wrong() {
    let state = |targets: &str| {
        let m = Machine::example();
        m.load("gpu_unlock", targets);
        let report = m.scan();
        (gpu(&report, AMPERE).clone(), report)
    };
    for targets in ["all", "0000:03:00.0", "0000:05:00.0,0000:03:00.0"] {
        assert_eq!(state(targets).0.state, State::Requested, "{targets}");
    }
    for (targets, entry) in [
        ("03:00.0", "03:00.0"),
        ("3:00.0", "3:00.0"),
        ("00000000:03:00.0", "00000000:03:00.0"),
    ] {
        let (tensor, report) = state(targets);
        assert_eq!(tensor.state, State::InstalledNotRequested, "{targets}");
        assert_eq!(
            tensor.hurdles,
            [Hurdle::InvalidTarget {
                entry: entry.into()
            }]
        );
        assert_eq!(report.host.invalid_targets.len(), 1);
    }
    // "all" counts only on its own.
    let (tensor, report) = state("all,0000:01:00.0");
    assert_eq!(tensor.state, State::InstalledNotRequested);
    let entries: Vec<_> = report
        .host
        .invalid_targets
        .iter()
        .map(|t| t.entry.as_str())
        .collect();
    assert_eq!(entries, ["all", "0000:01:00.0"]);
    let blackwell = gpu(&report, BLACKWELL_1);
    assert_eq!(blackwell.state, State::Requested);
    assert_eq!(
        blackwell.hurdles,
        [Hurdle::InvalidTarget {
            entry: BLACKWELL_1.into()
        }]
    );
    assert_eq!(state("(null)").0.state, State::InstalledNotRequested);

    let mut m = Machine::example();
    m.load("gpu_unlock", "");
    m.log(&["gpu_unlock: no supported card at \"03:00.0\""]);
    assert_eq!(m.scan().host.invalid_targets[0].entry, "03:00.0");
}

#[test]
fn requested_but_not_loaded_or_pending() {
    let m = Machine::example();
    m.write("proc/cmdline", format!("quiet gpu_unlock.targets={AMPERE}"));
    let report = m.scan();
    let tensor = gpu(&report, AMPERE);
    assert_eq!(tensor.state, State::Requested);
    assert_eq!(tensor.hurdles, [Hurdle::ModuleNotBuiltForKernel]);

    m.write(
        &format!("lib/modules/{KERNEL}/modules.dep"),
        "updates/dkms/gpu_unlock.ko.zst:\n",
    );
    let report = m.scan();
    assert_eq!(gpu(&report, AMPERE).hurdles, [Hurdle::ModuleNotLoaded]);

    m.write("proc/cmdline", "quiet");
    let path = "etc/default/grub.d/zz-gpu-unlock.cfg";
    m.write(
        path,
        format!("# gpu_unlock.targets=all\nX=\"gpu_unlock.targets={AMPERE}\"\n"),
    );
    let report = m.scan();
    let tensor = gpu(&report, AMPERE);
    assert_eq!(tensor.state, State::Requested);
    assert_eq!(tensor.hurdles, [Hurdle::RebootPending]);
    assert_eq!(
        tensor.evidence[0].source,
        Source::BootFile {
            path: format!("/{path}")
        }
    );

    m.remove(path);
    assert_eq!(gpu(&m.scan(), AMPERE).state, State::InstalledNotRequested);
}

#[test]
fn unreadable_parameter_is_unknown() {
    let m = Machine::example();
    m.dir("sys/module/gpu_unlock/parameters");
    assert!(matches!(
        gpu(&m.scan(), AMPERE).state,
        State::Unknown {
            reason: UnknownReason::ParameterUnreadable { .. }
        }
    ));
}

#[test]
fn install_hurdles() {
    let m = Machine::example();
    m.secure_boot(true);
    m.write("proc/sys/kernel/osrelease", "7.4.1-custom");
    m.write("etc/os-release", "ID=void\n");
    let report = m.scan();
    assert_eq!(
        gpu(&report, AMPERE).hurdles,
        [
            Hurdle::SecureBootOn,
            Hurdle::KernelHeadersMissing,
            Hurdle::KernelTooNew {
                kernel: "7.4.1-custom".into()
            },
            Hurdle::DistributionWithoutPackage,
        ]
    );
    assert!(gpu(&report, BLACKWELL_1).hurdles.is_empty());
    m.write("etc/os-release", "ID=bazzite\nID_LIKE=\"fedora\"\n");
    m.write("run/ostree-booted", "");
    let report = m.scan();
    assert_eq!(report.host.boot_method, BootMethod::Manual);
    assert!(
        gpu(&report, AMPERE)
            .hurdles
            .contains(&Hurdle::ImageBasedSystem)
    );
}

#[test]
fn availability_by_table() {
    let m = Machine::new();
    let at = |bus: u8| format!("0000:{bus:02x}:00.0");
    for (bus, device) in [
        (1, 0x2584),
        (2, 0x2684),
        (3, 0x1e07),
        (4, 0x1f08),
        (5, 0x1b80),
        (6, 0x9999),
        (7, 0x249c),
    ] {
        m.card(&at(bus), device, "nvidia");
    }
    let report = m.scan();
    let get = |bus| &gpu(&report, &at(bus)).availability;
    let no = |reason| Availability::No { reason };
    let experimental = Availability::Yes {
        maturity: Maturity::Experimental,
    };
    assert_eq!(*get(1), no(NoReason::NotInTable));
    assert_eq!(*get(2), experimental);
    assert_eq!(*get(3), experimental);
    assert_eq!(*get(5), no(NoReason::NotInTable));
    assert_eq!(*get(6), no(NoReason::NotInTable));
    assert_eq!(*get(7), STABLE);
    let kinds = |bus, id| -> Vec<_> {
        let unlock = unlock(&report, &at(bus), id);
        unlock.cautions.iter().map(|c| c.kind).collect()
    };
    assert!(kinds(2, UnlockId::GpuUnlock).contains(&CautionKind::SilentWrongResults));
    assert!(kinds(7, UnlockId::GpuUnlock).contains(&CautionKind::LaptopPowersCardOff));
    let untested = CautionKind::CardNotTestedUpstream;
    assert!(!kinds(3, UnlockId::TuringUnlock).contains(&untested));
    assert!(kinds(4, UnlockId::TuringUnlock).contains(&untested));
}

#[test]
fn both_modules_on_one_card_conflict() {
    let mut m = Machine::new();
    m.card("0000:01:00.0", 0x1e07, "nvidia");
    m.load("gpu_unlock", "all");
    m.load("turing_unlock", "0000:01:00.0");
    m.log(&["pci 0000:01:00.0: turing_unlock: unlocked"]);
    let report = m.scan();
    let turing = unlock(&report, "0000:01:00.0", UnlockId::TuringUnlock);
    assert_eq!(turing.state, State::Reported);
    assert!(turing.hurdles.contains(&Hurdle::ConflictingUnlock {
        other: UnlockId::GpuUnlock
    }));
    let other = gpu(&report, "0000:01:00.0");
    assert_eq!(other.state, State::Requested);
    assert!(other.hurdles.contains(&Hurdle::ConflictingUnlock {
        other: UnlockId::TuringUnlock
    }));
}

#[test]
fn vfio_and_other_drivers() {
    let m = Machine::new();
    m.card("0000:01:00.0", 0x2489, "vfio-pci");
    m.card("0000:02:00.0", 0x2489, "nouveau");
    m.card("0000:03:00.0", 0x2489, "");
    m.device("0000:04:00.0", 0x1002, 0x744c, "amdgpu");
    m.write("sys/bus/pci/devices/0000:01:00.1/class", "0x040300");
    m.write("usr/share/misc/pci.ids", "1002  AMD\n\t744c  Navi 31 [Radeon RX 7900 XTX]\n\t\t1002 0e3b  Sub\n10de  NVIDIA\n\t2489  GA104 [GeForce RTX 3060 Ti Lite Hash Rate]\n");
    let report = m.scan();
    assert_eq!(report.cards.len(), 4);
    let card = report.card("0000:01:00.0").unwrap();
    assert_eq!(card.driver, DriverKind::Vfio);
    assert_eq!(
        card.name.as_deref(),
        Some("GeForce RTX 3060 Ti Lite Hash Rate")
    );
    assert_eq!(
        gpu(&report, "0000:01:00.0").hurdles,
        [Hurdle::NotBoundToNvidia]
    );
    assert_eq!(report.cards[1].driver, DriverKind::Nouveau);
    assert_eq!(report.cards[2].driver, DriverKind::None);
    let amd = &report.cards[3];
    assert_eq!(amd.driver, DriverKind::Amdgpu);
    assert_eq!(amd.name.as_deref(), Some("Radeon RX 7900 XTX"));
    assert!(amd.unlocks.is_empty());
    assert_eq!(report.pairs.len(), 3);
    assert_eq!(
        report.pairs[0].state,
        P2pState::Unknown {
            reason: UnknownReason::NvidiaSmiMissing
        }
    );
}

#[test]
fn machine_without_nvidia_or_anything() {
    let m = Machine::new();
    m.device("0000:00:02.0", 0x8086, 0x56a0, "xe");
    let report = m.scan();
    assert_eq!(report.cards[0].driver, DriverKind::Xe);
    assert!(report.cards[0].unlocks.is_empty() && report.pairs.is_empty());
    let empty = tempfile::tempdir().unwrap();
    let report = scan(&Sources::below(empty.path()));
    assert!(report.cards.is_empty());
    assert_eq!(report.host.secure_boot, SecureBoot::Unknown);
    assert_eq!(report.host.iommu, Iommu::Unknown);
    assert_eq!(report.host.distribution.family, Family::Other);
}

fn nvdriver(rate: &str, tensor: &str) -> Machine {
    let m = Machine::new();
    m.write(
        "proc/driver/nvidia/version",
        "NVRM version: NVIDIA UNIX Open Kernel Module for x86_64  610.43.02  (nvdriver clean-room Rust)",
    );
    for pci in ["0000:01:00.0", "0000:02:00.0"] {
        m.card(pci, 0x2489, "nvidia_rs");
        m.write(
            &format!("proc/driver/nvidia/gpus/{pci}/information"),
            format!("Model: \t\t NVIDIA GeForce RTX 3060 Ti\nTensor FP32-Acc Rate: \t {rate}\n"),
        );
    }
    m.write("sys/module/nvidia_rs/version", "0.5.0");
    for (name, value) in [
        ("unlock_ada_tensor", tensor),
        ("unlock_nvenc_sessions", "1"),
        ("unlock_ada_tpc", "0"),
        ("dyn_bar1_p2p", "1"),
        ("force_p2p", "0x11"),
    ] {
        m.write(&format!("sys/module/nvidia_rs/parameters/{name}"), value);
    }
    m
}

#[test]
fn recognizes_nvdriver() {
    let report = nvdriver("full", "1").scan();
    let card = &report.cards[0];
    assert_eq!(card.driver, DriverKind::Nvdriver);
    assert_eq!(card.driver_version.as_deref(), Some("610.43.02"));
    let state = |id| unlock(&report, "0000:01:00.0", id).state.clone();
    assert_eq!(state(UnlockId::NvdriverTensor), State::Reported);
    assert_eq!(state(UnlockId::NvdriverNvenc), State::Requested);
    assert_eq!(state(UnlockId::NvdriverTpc), State::InstalledNotRequested);
    assert_eq!(state(UnlockId::NvdriverP2p), State::Requested);
    assert!(matches!(
        state(UnlockId::NvdriverResizableBar),
        State::Unknown { .. }
    ));
    assert_eq!(state(UnlockId::GpuUnlock), State::NotPresent);
    assert_eq!(
        gpu(&report, "0000:01:00.0").hurdles,
        [Hurdle::NotBoundToNvidia]
    );
    let pair = &report.pairs[0];
    assert!(matches!(pair.state, P2pState::Unknown { .. }));
    assert!(!pair.routes[0].availability.is_yes());
    assert!(pair.routes[1].availability.is_yes() && pair.routes[1].requested);

    let report = nvdriver("half", "1").scan();
    let tensor = unlock(&report, "0000:01:00.0", UnlockId::NvdriverTensor);
    assert_eq!(tensor.state, State::Requested);
    assert_eq!(tensor.hurdles, [Hurdle::TensorRegistersLocked]);

    let m = nvdriver("full", "0");
    m.write("sys/power/suspend_stats/success", "1");
    assert_eq!(
        unlock(&m.scan(), "0000:01:00.0", UnlockId::NvdriverTensor).state,
        unknown(UnknownReason::NotConfirmedAfterSuspend)
    );
}

#[test]
fn p2p_states() {
    let state = |read: [[&str; 3]; 3], write: [[&str; 3]; 3]| {
        let mut m = Machine::example();
        m.matrix(write);
        let write = m.sources.smi_p2p_write.take();
        m.matrix(read);
        m.sources.smi_p2p_write = write;
        m.scan()
            .pair(BLACKWELL_1, BLACKWELL_2)
            .unwrap()
            .state
            .clone()
    };
    let cell = |a, b| [["X", a, "CNS"], [b, "X", "CNS"], ["CNS", "CNS", "X"]];
    let ok = cell("OK", "OK");
    assert_eq!(state(ok, ok), P2pState::OfferedUnverified);
    let no = |code: &str| P2pState::NotOffered { code: code.into() };
    assert_eq!(state(ok, cell("OK", "TNS")), no("TNS"));
    assert_eq!(state(cell("GNS", "OK"), ok), no("GNS"));
    assert!(matches!(
        state(cell("U", "OK"), ok),
        P2pState::Unknown { .. }
    ));

    let mut m = Machine::example();
    m.matrix(ok);
    m.sources.smi_p2p_write = None;
    let reason = UnknownReason::MatrixIncomplete;
    assert_eq!(m.scan().pairs[0].state, P2pState::Unknown { reason });
}

#[test]
fn p2p_requests_and_iommu() {
    let m = Machine::example();
    m.write(
        "proc/driver/nvidia/params",
        "EnableMSI: 1\nRegistryDwords: \"ForceP2P=0x11;RMForceP2PType=1\"\n",
    );
    for (pci, kind) in [(BLACKWELL_1, "identity"), (BLACKWELL_2, "DMA-FQ")] {
        let group = format!("sys/kernel/iommu_groups/{}", &pci[5..7]);
        m.write(&format!("{group}/type"), kind);
        symlink(
            m.path(&group),
            m.path(&format!("sys/bus/pci/devices/{pci}/iommu_group")),
        )
        .unwrap();
    }
    let report = m.scan();
    assert_eq!(report.host.iommu, Iommu::Translated);
    let pair = &report.pairs[0];
    assert!(pair.routes[0].requested);
    assert!(pair.routes[0].hurdles.contains(&Hurdle::IommuTranslates));
    assert_eq!(pair.state, P2pState::NotOffered { code: "GNS".into() });
    assert!(
        pair.evidence
            .iter()
            .any(|e| e.raw.contains("RMForceP2PType=1"))
    );
}

#[test]
fn sleeping_card_is_not_woken() {
    let m = Machine::example();
    m.write(
        &format!("sys/bus/pci/devices/{AMPERE}/power/runtime_status"),
        "suspended\n",
    );
    assert_eq!(m.scan().card(AMPERE).unwrap().bar1_max_bytes, None);
}

fn stamp(time: u64) -> Stamp {
    Stamp {
        boot_id: BOOT.into(),
        time,
        suspend_count: Some(0),
    }
}

fn tensor(ratio: f64, stamp: Stamp) -> TensorMeasurement {
    TensorMeasurement {
        pci: "00000000:03:00.0".into(),
        ratio,
        stamp,
    }
}

#[test]
fn tensor_measurements() {
    let mut m = Machine::example();
    m.load("gpu_unlock", "all");
    m.log(&["pci 0000:03:00.0: gpu_unlock: unlocked"]);
    for (ratio, rate) in [
        (0.5, Rate::Throttled),
        (0.7, Rate::Unclear),
        (0.85, Rate::Unclear),
        (0.98, Rate::Full),
    ] {
        let mut report = m.scan();
        assert_eq!(
            apply_tensor_measurement(&mut report, &tensor(ratio, stamp(2000))),
            Ok(rate)
        );
        assert_eq!(gpu(&report, AMPERE).state, State::Measured { ratio, rate });
        // A second one replaces the first.
        apply_tensor_measurement(&mut report, &tensor(ratio, stamp(3000))).unwrap();
        let own = gpu(&report, AMPERE)
            .evidence
            .iter()
            .filter(|e| e.source == Source::Measurement);
        assert_eq!(own.count(), 1);
    }
    let mut report = m.scan();
    let before = report.clone();
    let mut other = stamp(2000);
    other.boot_id = "11111111-ae98-4227-8596-b36dfc8444cd".into();
    for (measurement, want) in [
        (tensor(1.0, other), Rejection::OtherBoot),
        (tensor(f64::NAN, stamp(2000)), Rejection::InvalidValue),
        (tensor(-1.0, stamp(2000)), Rejection::InvalidValue),
    ] {
        assert_eq!(
            apply_tensor_measurement(&mut report, &measurement),
            Err(want)
        );
    }
    assert_eq!(report, before);

    // Not requested: the rate is noted, the unlock gets no credit.
    let mut report = Machine::example().scan();
    apply_tensor_measurement(&mut report, &tensor(1.0, stamp(2000))).unwrap();
    assert_eq!(gpu(&report, AMPERE).state, State::NotPresent);
    assert_eq!(
        report.card(AMPERE).unwrap().tensor_rate.unwrap().rate,
        Rate::Full
    );

    // A slow result does not hide a failure.
    m.log(&["pci 0000:03:00.0: gpu_unlock: unlock failed (-19)"]);
    let mut report = m.scan();
    apply_tensor_measurement(&mut report, &tensor(0.5, stamp(2000))).unwrap();
    assert_eq!(
        gpu(&report, AMPERE).state,
        State::Failed { errno: Some(-19) }
    );
}

#[test]
fn measurements_and_suspend() {
    let mut m = Machine::example();
    m.load("gpu_unlock", "all");
    m.log(&[
        "pci 0000:03:00.0: gpu_unlock: unlocked",
        "PM: suspend entry (deep)",
    ]);
    m.write("sys/power/suspend_stats/success", "1");
    let after = |time| Stamp {
        suspend_count: Some(1),
        ..stamp(time)
    };
    let apply = |m: &Machine, stamp| {
        let mut report = m.scan();
        apply_tensor_measurement(&mut report, &tensor(1.0, stamp)).map(|_| report)
    };
    assert_eq!(
        apply(&m, after(1002)).unwrap_err(),
        Rejection::BeforeLastSuspend
    );
    assert_eq!(
        apply(&m, stamp(2000)).unwrap_err(),
        Rejection::BeforeLastSuspend
    );
    let report = apply(&m, after(2000)).unwrap();
    assert_eq!(gpu(&report, AMPERE).after_suspend, AfterSuspend::Confirmed);

    // Without a readable log only the counter can tell.
    m.sources.kernel_log = None;
    assert!(apply(&m, after(2000)).is_ok());
    assert_eq!(
        apply(&m, stamp(2000)).unwrap_err(),
        Rejection::BeforeLastSuspend
    );
    let blind = Stamp {
        suspend_count: None,
        ..stamp(2000)
    };
    assert_eq!(
        apply(&m, blind.clone()).unwrap_err(),
        Rejection::SuspendUnknown
    );
    m.remove("sys/power/suspend_stats/success");
    assert_eq!(apply(&m, blind).unwrap_err(), Rejection::SuspendUnknown);
}

#[test]
fn p2p_measurements() {
    let check = |a: &str, b: &str, result| P2pMeasurement {
        a: a.into(),
        b: b.into(),
        result,
        stamp: stamp(2000),
    };
    let good = P2pResult::Match { gb_per_s: 14.3 };
    let mut m = Machine::example();
    m.matrix([["X", "OK", "CNS"], ["OK", "X", "CNS"], ["CNS", "CNS", "X"]]);
    let mut report = m.scan();
    let measurement = check(BLACKWELL_2, BLACKWELL_1, good);
    apply_p2p_measurement(&mut report, &measurement).unwrap();
    assert_eq!(report.pairs[0].state, P2pState::Verified { gb_per_s: 14.3 });
    let measurement = check(BLACKWELL_1, BLACKWELL_2, P2pResult::Mismatch);
    apply_p2p_measurement(&mut report, &measurement).unwrap();
    assert_eq!(report.pairs[0].state, P2pState::DataMismatch);
    assert_eq!(
        apply_p2p_measurement(&mut report, &check(BLACKWELL_1, AMPERE, good)),
        Err(Rejection::PairNotOffered)
    );
    assert_eq!(
        apply_p2p_measurement(&mut report, &check(BLACKWELL_1, "0000:09:00.0", good)),
        Err(Rejection::UnknownPair)
    );
}

#[test]
fn hostile_input_does_not_panic() {
    let mut m = Machine::example();
    let junk = [
        String::new(),
        "\0\u{1b}[\u{1b}".into(),
        "ä,ö,ü,ß,,,,".into(),
        "0xffffffffffffffff 0x0 0x0\n0x0 0xffffffffffffffff 0\n".into(),
        "ffffffffffffffff".into(),
        "{\"MESSAGE\":{}}\n{\"MESSAGE\":[1,2,999]}\n[] ] kernel: \n[x] y".into(),
        "pci : gpu_unlock: \ngpu_unlock: no supported card at \"\n: gpu_unlock: unlocked".into(),
        "[".repeat(200_000),
        "GPU0 GPU1 GPU99999999999\n".repeat(20_000),
        format!("gpu_unlock.targets={}", "0000:01:00.0,".repeat(50_000)),
    ];
    for text in &junk {
        for path in [
            "proc/cmdline",
            "proc/driver/nvidia/version",
            "proc/driver/nvidia/params",
            "proc/sys/kernel/osrelease",
            "sys/bus/pci/devices/0000:01:00.0/resource",
            "sys/bus/pci/devices/0000:01:00.0/resource1_resize",
            "sys/bus/pci/devices/0000:02:00.0/device",
            "sys/module/gpu_unlock/parameters/targets",
            "sys/power/suspend_stats/success",
            "etc/os-release",
            "etc/default/grub",
            "usr/share/misc/pci.ids",
        ] {
            m.write(path, text);
        }
        m.sources.kernel_log = Some(text.clone());
        m.sources.smi_query = Some(text.clone());
        m.sources.smi_p2p_read = Some(text.clone());
        m.sources.smi_p2p_write = Some(text.clone());
        let report = m.scan();
        for pci in [BLACKWELL_1, BLACKWELL_2, AMPERE] {
            for id in [UnlockId::GpuUnlock, UnlockId::ResizableBar] {
                let _ = plan(
                    &report,
                    &PlanRequest {
                        action: Action::Enable { trial: false },
                        target: PlanTarget::Unlock {
                            pci: pci.into(),
                            id,
                        },
                        source_dir: text.clone(),
                    },
                );
            }
        }
        serde_json::to_string(&report).unwrap();
    }
}

#[test]
fn report_survives_serde() {
    let mut m = Machine::example();
    m.load("gpu_unlock", "all,05:00.0");
    m.log(&[
        "pci 0000:03:00.0: gpu_unlock: unlock failed (-16)",
        "PM: suspend entry (deep)",
    ]);
    for mut report in [m.scan(), nvdriver("full", "1").scan()] {
        let _ = apply_tensor_measurement(&mut report, &tensor(1.0, stamp(9000)));
        let json = serde_json::to_string(&report).unwrap();
        assert_eq!(serde_json::from_str::<Report>(&json).unwrap(), report);
    }
}

#[test]
fn texts_exist_in_both_languages() {
    let report = Machine::example().scan();
    for lang in [Lang::De, Lang::En] {
        for card in &report.cards {
            for unlock in &card.unlocks {
                assert!(!unlock.state.text(lang).is_empty());
                assert!(!unlock.availability.text(lang).is_empty());
                for hurdle in &unlock.hurdles {
                    assert!(!hurdle.text(lang).contains('{'));
                }
            }
        }
    }
    let state = State::Failed { errno: Some(-16) };
    assert_eq!(
        state.text(Lang::De),
        "fehlgeschlagen (Fehler -16, ein Treiber war schon gebunden)"
    );
    assert_eq!(
        state.text(Lang::En),
        "failed (error -16, a driver was already bound)"
    );
    assert_eq!(Unlocker::from_id(UnlockId::ResizableBar), None);
}

/// Only checks that nothing panics or hangs on the machine running the tests.
#[test]
fn live_scan_works() {
    let report = scan(&Sources::live());
    assert!(report.taken_at > 1_700_000_000);
    assert!(!report.host.kernel.is_empty());
}

/// Files as on Ubuntu 26.04, where both tools are installed.
#[test]
fn dracut_is_recognized_next_to_initramfs_tools() {
    let m = Machine::new();
    let pci = "0000:01:00.0";
    m.card(pci, 0x1e07, "nvidia");
    m.write("usr/sbin/mkinitramfs", "");
    m.write("usr/bin/dracut", "");
    for (text, dracut) in [
        ("# adapted for dracut\n", true),
        ("mkinitramfs -o\n", false),
    ] {
        m.write("usr/sbin/update-initramfs", text);
        let report = m.scan();
        let turing = unlock(&report, pci, UnlockId::TuringUnlock);
        assert_eq!(turing.hurdles.contains(&Hurdle::DracutNotCovered), dracut);
        assert!(
            !gpu(&report, pci)
                .hurdles
                .contains(&Hurdle::DracutNotCovered)
        );
    }
}

#[test]
fn wording_for_people() {
    assert_eq!(format_bytes(256 * MIB, Lang::De), "256 MiB");
    assert_eq!(format_bytes(8192 * MIB, Lang::De), "8,0 GiB");
    assert_eq!(format_bytes(8192 * MIB, Lang::En), "8.0 GiB");
    let report = Machine::example().scan();
    let small = unlock(&report, AMPERE, UnlockId::ResizableBar);
    let hurdle = &small.hurdles[0];
    assert!(
        hurdle
            .text(Lang::De)
            .contains("mit 256 MiB kleiner als der Grafikspeicher mit 8,0 GiB")
    );
    assert_eq!(hurdle.url_for(small.id), Some(BAR_URL));
    assert_eq!(hurdle.url(), Some(P2P_URL));
    assert!(
        small
            .state_text(Lang::De)
            .starts_with("nicht eingeschaltet")
    );
    let large = unlock(&report, BLACKWELL_1, UnlockId::ResizableBar);
    assert!(large.state_text(Lang::En).starts_with("switched on"));

    // A message of the kernel is not a proof of an effect.
    let states = [State::Requested, State::Reported];
    for state in states {
        assert!(!state.text(Lang::De).contains("aktiv"));
        assert!(!state.text(Lang::En).contains("active"));
    }
    let rate = State::Measured {
        ratio: 0.98,
        rate: Rate::Full,
    };
    assert!(rate.text(Lang::De).contains("0,98"));
    let speed = P2pState::Verified { gb_per_s: 12.34 };
    assert_eq!(speed.text(Lang::De), "Daten geprüft, 12,3 GB/s");
    for lang in [Lang::De, Lang::En] {
        let host = &report.host;
        for text in [
            report.cards[0].driver.text(lang),
            host.secure_boot.text(lang),
            host.iommu.text(lang),
            host.kernel_log.text(lang),
        ] {
            assert!(!text.is_empty());
        }
    }
}
