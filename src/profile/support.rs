//! Which start option reaches a game with which Proton or Wine build.
//!
//! The version limits were read from the tagged sources of each project in December 2026. The
//! address of an entry leads to the place where the option is implemented or documented.
use crate::library::{Runner, RunnerKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    /// Every build the project still offers.
    Any,
    /// Valve and GE: major version and number of the build. Experimental and CachyOS: the date.
    From(u32, u32),
    Never,
    /// Nothing in the public sources settles it.
    Unknown,
}
use Need::{Any, From, Never, Unknown};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feature {
    Overrides,
    DlssUpgrade,
    StreamlineUpgrade,
    NgxUpdater,
    ForceNvapi,
    Hags,
    Reflex,
    Ser,
    Wayland,
    NativeHdr,
    TrueHdr,
    HdrOff,
    NoHdrSwitch,
    ProtonLog,
    Indicator,
    FrameLimit,
    FrameLimit12,
    ProxyDll,
    Optiscaler,
    Nvcuda,
    DlssgOpen,
    Omm,
    // Spelling only. Older builds take the same setting by its number.
    RatioNames,
    FgNames,
    NrNames,
    StreamlineNames,
}
pub struct Rule {
    pub feature: Feature,
    /// Reads as the subject of a sentence.
    pub label: &'static str,
    #[allow(dead_code)] // Documentation, checked by a test.
    pub variables: &'static str,
    valve: Need,
    experimental: Need,
    ge: Need,
    cachy: Need,
    wine: Need,
    native: Need,
    #[allow(dead_code)]
    pub source: &'static str,
}
const NVAPI: &str = "https://github.com/jp7677/dxvk-nvapi/wiki/Passing-driver-settings";
const GE: &str = "https://github.com/GloriousEggroll/proton-ge-custom#readme";
const UPSCALERS: &str =
    "https://github.com/Open-Wine-Components/umu-protonfixes/blob/master/upscalers.py";
const PROTON: &str = "https://github.com/ValveSoftware/Proton/blob/proton_11.0/proton";

#[rustfmt::skip]
const RULES: &[Rule] = &[
    Rule { feature: Feature::Overrides, label: "DLSS-Vorgaben für Modus, Modell und Frame Generation",
        variables: "DXVK_NVAPI_DRS_SETTINGS",
        valve: From(10, 1), experimental: From(20250218, 0), ge: From(9, 26), cachy: From(20250227, 0),
        wine: Unknown, native: Never, source: NVAPI },
    Rule { feature: Feature::DlssUpgrade, label: "GE / CachyOS Upgrade",
        variables: "PROTON_DLSS_UPGRADE",
        valve: Never, experimental: Never, ge: From(10, 26), cachy: From(20250714, 0),
        wine: Never, native: Never, source: UPSCALERS },
    Rule { feature: Feature::StreamlineUpgrade, label: "Streamline-Upgrade",
        variables: "PROTON_STREAMLINE_UPGRADE",
        valve: Never, experimental: Never, ge: From(11, 13), cachy: Never,
        wine: Never, native: Never, source: UPSCALERS },
    Rule { feature: Feature::NgxUpdater, label: "NVIDIA NGX Updater",
        variables: "PROTON_ENABLE_NGX_UPDATER",
        valve: Any, experimental: Any, ge: Any, cachy: Any,
        wine: Any, native: Never,
        source: "https://download.nvidia.com/XFree86/Linux-x86_64/620.85.02/README/ngx.html" },
    Rule { feature: Feature::ForceNvapi, label: "NVAPI erzwingen",
        variables: "PROTON_FORCE_NVAPI PROTON_ENABLE_NVAPI",
        valve: Any, experimental: Any, ge: Any, cachy: Any,
        wine: Never, native: Never, source: PROTON },
    Rule { feature: Feature::Hags, label: "Wine HAGS",
        variables: "WINEHAGS",
        valve: Unknown, experimental: Unknown, ge: Unknown, cachy: Unknown,
        wine: Unknown, native: Never, source: PROTON },
    Rule { feature: Feature::Reflex, label: "Reflex-Layer für Vulkan-Spiele",
        variables: "DXVK_NVAPI_VKREFLEX",
        valve: Never, experimental: Never, ge: From(11, 2), cachy: From(20260319, 0),
        wine: Unknown, native: Never,
        source: "https://github.com/jp7677/dxvk-nvapi/tree/master/layer" },
    Rule { feature: Feature::Ser, label: "Shader Execution Reordering",
        variables: "DXVK_NVAPI_D3D12_NV_SHADER_EXTN",
        valve: From(11, 2), experimental: From(20260506, 0), ge: From(11, 1), cachy: From(20260429, 0),
        wine: Unknown, native: Never, source: "https://github.com/jp7677/dxvk-nvapi#readme" },
    Rule { feature: Feature::Wayland, label: "Wine Wayland",
        variables: "PROTON_ENABLE_WAYLAND",
        valve: Never, experimental: Never, ge: From(10, 1), cachy: From(20250509, 0),
        wine: Never, native: Never, source: GE },
    Rule { feature: Feature::NativeHdr, label: "Natives HDR ohne Gamescope",
        variables: "PROTON_ENABLE_WAYLAND PROTON_ENABLE_HDR DXVK_HDR",
        valve: Never, experimental: Never, ge: From(10, 1), cachy: From(20250515, 0),
        wine: Unknown, native: Never, source: GE },
    Rule { feature: Feature::TrueHdr, label: "TrueHDR ohne Gamescope",
        variables: "PROTON_ENABLE_WAYLAND NV_HDR_VK NV_HDR_VK_PEAK_NITS NV_HDR_VK_SATURATION NV_HDR_VK_CONTRAST NV_HDR_VK_MIDDLE_GREY VK_INSTANCE_LAYERS",
        valve: Never, experimental: Never, ge: From(10, 1), cachy: From(20250509, 0),
        wine: Unknown, native: Unknown, source: "https://github.com/adds39939/nv-hdr-vk" },
    Rule { feature: Feature::HdrOff, label: "HDR deaktivieren",
        variables: "DXVK_HDR",
        valve: Any, experimental: Any, ge: Any, cachy: Any,
        wine: Unknown, native: Never,
        source: "https://github.com/doitsujin/dxvk/blob/master/src/dxgi/dxgi_options.cpp" },
    Rule { feature: Feature::NoHdrSwitch, label: "HDR-Erkennung abschalten",
        variables: "DXVK_NO_HDR",
        valve: Never, experimental: Never, ge: From(11, 9), cachy: From(20260601, 0),
        wine: Never, native: Never, source: GE },
    Rule { feature: Feature::ProtonLog, label: "Proton-Log",
        variables: "PROTON_LOG",
        valve: Any, experimental: Any, ge: Any, cachy: Any,
        wine: Never, native: Never, source: PROTON },
    Rule { feature: Feature::Indicator, label: "DLSS-Anzeige",
        variables: "DXVK_NVAPI_SET_NGX_DEBUG_OPTIONS __NGX_SHOW_INDICATOR",
        valve: From(10, 1), experimental: From(20250304, 0), ge: From(9, 26), cachy: From(20250227, 0),
        wine: Unknown, native: Any, source: "https://github.com/jp7677/dxvk-nvapi#readme" },
    Rule { feature: Feature::FrameLimit, label: "FPS-Limit ohne Gamescope",
        variables: "DXVK_CONFIG",
        valve: From(8, 5), experimental: Any, ge: From(9, 1), cachy: Any,
        wine: Unknown, native: Never,
        source: "https://github.com/doitsujin/dxvk/releases/tag/v3.0" },
    Rule { feature: Feature::FrameLimit12, label: "FPS-Limit für DirectX 12 ohne Gamescope",
        variables: "VKD3D_FRAME_RATE",
        valve: From(9, 4), experimental: From(20240628, 0), ge: From(9, 8), cachy: From(20241206, 0),
        wine: Unknown, native: Never,
        source: "https://github.com/HansKristian-Work/vkd3d-proton#readme" },
    Rule { feature: Feature::ProxyDll, label: "Proxy-DLL eines Mods",
        variables: "WINEDLLOVERRIDES",
        valve: Any, experimental: Any, ge: Any, cachy: Any,
        wine: Any, native: Never, source: "https://github.com/optiscaler/OptiScaler" },
    Rule { feature: Feature::Optiscaler, label: "OptiScaler über Proton",
        variables: "PROTON_USE_OPTISCALER PROTON_OPTISCALER_NAME",
        valve: Never, experimental: Never, ge: From(11, 12), cachy: From(20261014, 0),
        wine: Never, native: Never, source: UPSCALERS },
    Rule { feature: Feature::Nvcuda, label: "Mehrfach-FG von DLSS Unlocked",
        variables: "PROTON_NVIDIA_NVCUDA",
        valve: Never, experimental: Never, ge: From(11, 2), cachy: From(20250807, 0),
        wine: Never, native: Never, source: GE },
    Rule { feature: Feature::DlssgOpen, label: "dlssg-open",
        variables: "DXVK_NVAPI_GPU_ARCH NVCUDA_LITE_CC DXVK_NVAPI_CUBIN_RETARGET_SM",
        valve: From(10, 1), experimental: Any, ge: From(10, 1), cachy: From(20250509, 0),
        wine: Unknown, native: Never, source: "https://github.com/dniminenn/dlssg-open" },
    // No variable: VKD3D-Proton turns it on by itself. NvApiDriverSettings.h has no entry for it.
    Rule { feature: Feature::Omm, label: "Opacity Micromaps",
        variables: "",
        valve: Never, experimental: From(20260522, 0), ge: From(11, 1), cachy: From(20260519, 0),
        wine: Unknown, native: Unknown,
        source: "https://github.com/HansKristian-Work/vkd3d-proton/releases" },
    Rule { feature: Feature::RatioNames, label: "Eigene Skalierung", variables: "DXVK_NVAPI_DRS_SETTINGS",
        valve: From(10, 2), experimental: From(20250603, 0), ge: From(10, 4), cachy: From(20250601, 0),
        wine: Unknown, native: Never, source: NVAPI },
    Rule { feature: Feature::FgNames, label: "FG-Modus", variables: "DXVK_NVAPI_DRS_SETTINGS",
        valve: From(11, 2), experimental: From(20260407, 0), ge: From(11, 1), cachy: From(20260330, 0),
        wine: Unknown, native: Never, source: NVAPI },
    Rule { feature: Feature::NrNames, label: "Neural Rendering", variables: "DXVK_NVAPI_DRS_SETTINGS",
        valve: From(11, 3), experimental: From(20260701, 0), ge: From(11, 2), cachy: From(20260702, 0),
        wine: Unknown, native: Never, source: NVAPI },
    Rule { feature: Feature::StreamlineNames, label: "Streamline-Vorgaben", variables: "DXVK_NVAPI_DRS_SETTINGS",
        valve: From(11, 3), experimental: From(20260910, 0), ge: From(11, 7), cachy: From(20261005, 0),
        wine: Unknown, native: Never, source: NVAPI },
];
pub fn rule(feature: Feature) -> &'static Rule {
    RULES.iter().find(|r| r.feature == feature).unwrap()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Build {
    /// Major version and number of the build, if the name has one.
    Numbered(u32, Option<u32>),
    Dated(u32),
    Unknown,
}
/// The last CachyOS build of the 10.0 line has no date in its name. It has what came before May 2026.
const SUNSET: u32 = 20260505;

fn numbers(text: &str) -> Vec<u32> {
    text.split(|c: char| !c.is_ascii_digit())
        .filter_map(|n| n.parse().ok())
        .collect()
}
fn date(numbers: &[u32]) -> Option<u32> {
    let real = |n: &u32| (20200101..=20991231).contains(n);
    numbers.iter().copied().find(real)
}
/// Valve: `proton-9.0-4`, `experimental-11.0-20261221`, or only `11` and `63` from Steam's names.
fn build(r: &Runner) -> Build {
    let n = numbers(&r.version);
    let dated = || date(&n).map_or(Build::Unknown, Build::Dated);
    match r.kind {
        RunnerKind::CachyProton if r.version.contains("sunset") => Build::Dated(SUNSET),
        RunnerKind::CachyProton => dated(),
        RunnerKind::ValveProton if r.version.contains("experimental") => dated(),
        RunnerKind::ValveProton if r.version.contains("hotfix") => Build::Unknown,
        RunnerKind::ValveProton => match n[..] {
            // Steam writes 6.3 as `proton_63` and 5.13 as `proton_513`.
            [n] if n >= 30 => Build::Numbered(n.to_string().as_bytes()[0] as u32 - 48, None),
            [major] | [major, _] => Build::Numbered(major, None),
            [major, _, number, ..] => Build::Numbered(major, Some(number)),
            [] => Build::Unknown,
        },
        RunnerKind::GeProton => match n[..] {
            [major, number, ..] => Build::Numbered(major, Some(number)),
            [major] => Build::Numbered(major, None),
            [] => Build::Unknown,
        },
        _ => Build::Unknown,
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Support {
    Yes,
    /// A newer build of the same project has it.
    TooOld,
    No,
    Unknown,
}
fn experimental(r: &Runner) -> bool {
    r.kind == RunnerKind::ValveProton
        && (r.version.contains("experimental") || r.name.to_lowercase().contains("experimental"))
}
pub fn check(feature: Feature, r: &Runner) -> Support {
    let rule = rule(feature);
    let need = match r.kind {
        RunnerKind::ValveProton if experimental(r) => rule.experimental,
        RunnerKind::ValveProton => rule.valve,
        RunnerKind::GeProton => rule.ge,
        RunnerKind::CachyProton => rule.cachy,
        RunnerKind::Wine => rule.wine,
        RunnerKind::Native => rule.native,
        RunnerKind::OtherProton | RunnerKind::Unknown => Unknown,
    };
    let known = |ok| if ok { Support::Yes } else { Support::TooOld };
    match (need, build(r)) {
        (Any, _) => Support::Yes,
        (Never, _) => Support::No,
        (From(day, _), Build::Dated(d)) if day > 9999 => {
            let sunset = d == SUNSET && feature == Feature::Omm;
            known(d >= day || sunset)
        }
        (From(major, number), Build::Numbered(m, n)) if major <= 9999 => match n {
            Some(n) => known((m, n) >= (major, number)),
            None if m == major && number > 1 => Support::Unknown,
            None => known(m >= major),
        },
        _ => Support::Unknown,
    }
}
/// DXVK-NVAPI lost the names of the newer SR presets for a while. The numbers always worked.
pub fn preset_by_number(r: &Runner) -> bool {
    let gap = |from: Need, to: Need| match (from, to, build(r)) {
        (From(a, b), From(c, d), Build::Numbered(m, n)) => {
            let n = n.unwrap_or(u32::MAX);
            (m, n) >= (a, b) && (m, n) < (c, d)
        }
        (From(a, _), From(b, _), Build::Dated(d)) => (a..b).contains(&d),
        _ => false,
    };
    match r.kind {
        RunnerKind::ValveProton if experimental(r) => gap(From(20250603, 0), From(20250813, 0)),
        RunnerKind::ValveProton => gap(From(10, 2), From(11, 1)),
        RunnerKind::GeProton => gap(From(10, 4), From(10, 11)),
        RunnerKind::CachyProton => gap(From(20250601, 0), From(20250807, 0)),
        _ => false,
    }
}
/// CachyOS dropped `PROTON_ENABLE_HDR` in May 2026, from then on DXVK's own switch is needed.
pub fn reads_proton_hdr(r: &Runner) -> bool {
    match (r.kind, build(r)) {
        (RunnerKind::CachyProton, Build::Dated(d)) => d < 20260506,
        (RunnerKind::Wine, _) => false,
        _ => true,
    }
}
/// Proton 9 made NVAPI the default and renamed the switch.
pub fn nvapi_switches(r: &Runner) -> &'static [&'static str] {
    match (r.kind, build(r)) {
        (_, Build::Numbered(9.., _)) | (_, Build::Dated(_)) => &["PROTON_FORCE_NVAPI"],
        _ => &["PROTON_ENABLE_NVAPI", "PROTON_FORCE_NVAPI"],
    }
}

/// Name for sentences, for example `Proton 9.0-4`.
pub fn title(r: &Runner) -> String {
    let v = &r.version;
    let digits = || v.trim_start_matches(|c: char| !c.is_ascii_digit());
    match r.kind {
        RunnerKind::Native => "die Linux-Version des Spiels".into(),
        RunnerKind::ValveProton if experimental(r) => match build(r) {
            Build::Dated(d) => format!("Proton Experimental vom {}", day(d)),
            _ => "Proton Experimental".into(),
        },
        RunnerKind::ValveProton => match (build(r), &numbers(v)[..]) {
            // Steam's short name, the digits run together there.
            (Build::Numbered(m, _), [_]) => format!("Proton {m}"),
            (Build::Unknown, _) => r.label(),
            _ => format!("Proton {}", digits()),
        },
        RunnerKind::GeProton if !v.is_empty() => format!("GE-Proton{}", digits()),
        RunnerKind::CachyProton if !v.is_empty() => format!("CachyOS-Proton {}", digits()),
        RunnerKind::Unknown if r.name.is_empty() => "Unbekannter Runner".into(),
        _ => r.label(),
    }
}
fn day(d: u32) -> String {
    format!("{:02}.{:02}.{}", d % 100, d / 100 % 100, d / 10000)
}
/// The builds that do have it, for example `GE-Proton ab 10-1 oder CachyOS-Proton ab 20250509`.
fn offers(rule: &Rule) -> Vec<String> {
    let mut list = Vec::new();
    match rule.valve {
        Any => list.push("Proton von Valve".into()),
        From(m, n) => list.push(format!("Proton ab {m}.0-{n}")),
        _ => {
            if let From(d, _) = rule.experimental {
                list.push(format!("Proton Experimental ab {}", day(d)))
            }
        }
    }
    for (name, need) in [("GE-Proton", rule.ge), ("CachyOS-Proton", rule.cachy)] {
        match need {
            Any => list.push(name.into()),
            From(d, _) if d > 9999 => list.push(format!("{name} ab {d}")),
            From(m, n) => list.push(format!("{name} ab {m}-{n}")),
            _ => {}
        }
    }
    list
}
/// One entry per option that stays without effect.
pub fn conflict(feature: Feature, r: &Runner) -> String {
    let title = title(r);
    let reason = match check(feature, r) {
        _ if r.kind == RunnerKind::Native => "das Spiel läuft als Linux-Version".into(),
        Support::TooOld => format!("{title} ist dafür zu alt"),
        _ => format!("{title} bietet das nicht"),
    };
    let label = rule(feature).label;
    format!("{label} · ohne Wirkung, {reason}. {}", help(feature, r))
}
/// The same about a start that already took place.
pub fn skipped(feature: Feature, r: &Runner) -> String {
    let title = title(r);
    let reason = match check(feature, r) {
        _ if r.kind == RunnerKind::Native => "das Spiel als Linux-Version läuft".into(),
        Support::TooOld => format!("{title} dafür zu alt ist"),
        _ => format!("{title} das nicht bietet"),
    };
    let label = rule(feature).label;
    format!(
        "{label}: nicht angefordert, weil {reason}. {}",
        help(feature, r)
    )
}
fn help(feature: Feature, r: &Runner) -> String {
    if r.kind == RunnerKind::Native {
        return match feature {
            Feature::FrameLimit | Feature::NativeHdr => "Stattdessen Gamescope einschalten.",
            _ => "Nötig ist die Windows-Version des Spiels mit Proton.",
        }
        .into();
    }
    let mut help = offers(rule(feature));
    if matches!(
        feature,
        Feature::NativeHdr | Feature::TrueHdr | Feature::FrameLimit | Feature::FrameLimit12
    ) {
        help.push("Gamescope".into())
    }
    let help = match help.split_last() {
        Some((last, [])) => last.clone(),
        Some((last, first)) => format!("{} oder {last}", first.join(", ")),
        None => "ein anderer Runner".into(),
    };
    format!("Es hilft {help}.")
}

#[cfg(test)]
pub mod tests {
    use super::*;
    pub fn runner(kind: RunnerKind, version: &str) -> Runner {
        Runner {
            kind,
            name: version.into(),
            version: version.into(),
            ..Default::default()
        }
    }
    use RunnerKind::*;
    #[test]
    fn versions_from_files_and_names() {
        for (kind, text, want) in [
            (ValveProton, "proton-9.0-4", Build::Numbered(9, Some(4))),
            (ValveProton, "proton-8.0-5c", Build::Numbered(8, Some(5))),
            (
                ValveProton,
                "proton-11.0-1-beta1",
                Build::Numbered(11, Some(1)),
            ),
            (ValveProton, "11", Build::Numbered(11, None)),
            (ValveProton, "9.0", Build::Numbered(9, None)),
            (ValveProton, "63", Build::Numbered(6, None)),
            (ValveProton, "513", Build::Numbered(5, None)),
            (
                ValveProton,
                "experimental-11.0-20261221b",
                Build::Dated(20261221),
            ),
            (
                ValveProton,
                "experimental-bleeding-edge-11.0-99996-20261220-p01a60c-w7374ef",
                Build::Dated(20261220),
            ),
            (ValveProton, "hotfix-20260901", Build::Unknown),
            (ValveProton, "", Build::Unknown),
            (GeProton, "GE-Proton11-20", Build::Numbered(11, Some(20))),
            (GeProton, "11-20", Build::Numbered(11, Some(20))),
            (GeProton, "", Build::Unknown),
            (
                CachyProton,
                "cachyos-11.0-20261204-slr",
                Build::Dated(20261204),
            ),
            (
                CachyProton,
                "11.0-20261204-slr-x86_64_v3",
                Build::Dated(20261204),
            ),
            (CachyProton, "cachyos-10.0-sunset-slr", Build::Dated(SUNSET)),
            (OtherProton, "UMU-Proton-9.0-3.2", Build::Unknown),
        ] {
            assert_eq!(build(&runner(kind, text)), want, "{text}")
        }
    }
    #[test]
    fn limits_per_runner() {
        use Feature::*;
        use Support::*;
        for (kind, version, feature, want) in [
            (ValveProton, "proton-9.0-4", Overrides, TooOld),
            (ValveProton, "proton-10.0-1", Overrides, Yes),
            (ValveProton, "10", Overrides, Yes),
            (ValveProton, "11", Ser, Support::Unknown),
            (ValveProton, "proton-11.0-1", Ser, TooOld),
            (ValveProton, "proton-11.0-2", Ser, Yes),
            (ValveProton, "proton-11.0-3", Wayland, No),
            (ValveProton, "experimental-9.0-20250106", Overrides, TooOld),
            (ValveProton, "experimental-9.0-20250218", Overrides, Yes),
            (ValveProton, "", Overrides, Support::Unknown),
            (GeProton, "GE-Proton9-25", Overrides, TooOld),
            (GeProton, "GE-Proton9-26", Overrides, Yes),
            (GeProton, "GE-Proton10-25", DlssUpgrade, TooOld),
            (GeProton, "GE-Proton10-26", DlssUpgrade, Yes),
            (GeProton, "GE-Proton11-11", Optiscaler, TooOld),
            (GeProton, "GE-Proton11-12", Optiscaler, Yes),
            (GeProton, "GE-Proton11-12", StreamlineUpgrade, TooOld),
            (GeProton, "GE-Proton11-13", StreamlineUpgrade, Yes),
            (CachyProton, "cachyos-11.0-20261005-slr", Optiscaler, TooOld),
            (CachyProton, "cachyos-11.0-20261014-slr", Optiscaler, Yes),
            (
                CachyProton,
                "cachyos-11.0-20261204-slr",
                StreamlineUpgrade,
                No,
            ),
            (CachyProton, "cachyos-10.0-sunset-slr", Ser, Yes),
            (CachyProton, "cachyos-10.0-sunset-slr", Omm, Yes),
            (CachyProton, "cachyos-11.0-20260506-slr", Omm, TooOld),
            (Wine, "wine-10.0", Overrides, Support::Unknown),
            (Wine, "wine-10.0", ProtonLog, No),
            (Native, "", Overrides, No),
            (Native, "", Indicator, Yes),
            (OtherProton, "UMU-Proton-9.0-3.2", Wayland, Support::Unknown),
            (RunnerKind::Unknown, "", NgxUpdater, Support::Unknown),
        ] {
            assert_eq!(
                check(feature, &runner(kind, version)),
                want,
                "{version} {feature:?}"
            )
        }
    }
    #[test]
    fn preset_names_are_missing_in_some_builds() {
        for (kind, version, want) in [
            (ValveProton, "proton-10.0-1", false),
            (ValveProton, "proton-10.0-4", true),
            (ValveProton, "10", true),
            (ValveProton, "proton-11.0-1", false),
            (ValveProton, "experimental-10.0-20250701", true),
            (GeProton, "GE-Proton10-3", false),
            (GeProton, "GE-Proton10-10", true),
            (GeProton, "GE-Proton10-11", false),
            (CachyProton, "cachyos-10.0-20250714-slr", true),
            (CachyProton, "cachyos-10.0-20250807-slr", false),
            (RunnerKind::Unknown, "", false),
        ] {
            assert_eq!(preset_by_number(&runner(kind, version)), want, "{version}")
        }
    }
    #[test]
    fn every_rule_is_unique_and_has_a_source() {
        for (i, r) in RULES.iter().enumerate() {
            assert!(r.source.starts_with("https://"), "{}", r.label);
            assert!(RULES[..i].iter().all(|o| o.feature != r.feature));
            // Dates and version numbers must not end up in each other's column.
            for (need, dated) in [
                (r.valve, false),
                (r.ge, false),
                (r.experimental, true),
                (r.cachy, true),
            ] {
                if let From(n, _) = need {
                    assert_eq!(n > 9999, dated, "{}", r.label)
                }
            }
        }
    }
    #[test]
    fn sentences_name_the_way_out() {
        let old = runner(ValveProton, "proton-9.0-4");
        assert_eq!(
            conflict(Feature::Overrides, &old),
            "DLSS-Vorgaben für Modus, Modell und Frame Generation · ohne Wirkung, Proton 9.0-4 ist dafür zu alt. Es hilft Proton ab 10.0-1, GE-Proton ab 9-26 oder CachyOS-Proton ab 20250227."
        );
        assert_eq!(
            skipped(Feature::Reflex, &old),
            "Reflex-Layer für Vulkan-Spiele: nicht angefordert, weil Proton 9.0-4 das nicht bietet. Es hilft GE-Proton ab 11-2 oder CachyOS-Proton ab 20260319."
        );
        assert!(skipped(Feature::Overrides, &old).contains("weil Proton 9.0-4 dafür zu alt ist."));
        assert!(skipped(Feature::Overrides, &Runner::native()).contains("als Linux-Version läuft"));
        let text = conflict(
            Feature::NativeHdr,
            &runner(ValveProton, "experimental-11.0-20261221"),
        );
        assert!(
            text.contains("Proton Experimental vom 21.12.2026 bietet das nicht"),
            "{text}"
        );
        assert!(text.ends_with("oder Gamescope."), "{text}");
        assert!(conflict(Feature::FrameLimit, &Runner::native()).contains("Gamescope"));
        assert_eq!(title(&runner(ValveProton, "63")), "Proton 6");
        assert_eq!(title(&runner(GeProton, "11-20")), "GE-Proton11-20");
    }
}
