use crate::library::entries;
use crate::wording;
use gpu_unlocker::text::Lang;
use gpu_unlocker::{Card, DriverKind, Generation, Report, Sources};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

pub fn run(program: &str, args: &[&str]) -> String {
    Command::new("timeout")
        .arg("8")
        .arg(program)
        .args(args)
        .env("LC_ALL", "C")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_default()
}
pub fn installed(name: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|s| {
        std::env::split_paths(&s).any(|p| p.is_absolute() && p.join(name).is_file())
    })
}
fn read(p: impl AsRef<Path>) -> String {
    fs::read_to_string(p).unwrap_or_default().trim().into()
}
/// A Vulkan layer with its own check.
pub struct LayerTool {
    pub program: &'static str,
    /// Below the data directory, where its installer puts it. Also the name of the project.
    pub folder: &'static str,
    pub label: &'static str,
    pub purpose: &'static str,
}
pub const LAYER_TOOLS: [LayerTool; 2] = [
    LayerTool {
        program: "nvhdr",
        folder: "nv-hdr-vk",
        label: "TrueHDR",
        purpose: "HDR aus SDR-Spielen",
    },
    LayerTool {
        program: "nvvfg",
        folder: "nv-vfg-vk",
        label: "VFG",
        purpose: "Zwischenbilder ohne Unterstützung im Spiel",
    },
];

/// `PATH` first, then the default folder, which is usually not in `PATH`.
fn layer_tool(name: &str, path: &std::ffi::OsStr, data: &[PathBuf]) -> Option<PathBuf> {
    let folder = LAYER_TOOLS.iter().find(|t| t.program == name)?.folder;
    std::env::split_paths(path)
        .chain(data.iter().map(|d| d.join(folder)))
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(name))
        .find(|p| p.is_file())
}
pub fn find_layer_tool(name: &str) -> Option<PathBuf> {
    let data: Vec<_> = directories::BaseDirs::new()
        .map(|b| vec![b.data_dir().into(), b.home_dir().join(".local/share")])
        .unwrap_or_default();
    layer_tool(name, &std::env::var_os("PATH").unwrap_or_default(), &data)
}

/// The tools give the test in their child process 60 seconds.
const DOCTOR_SECONDS: u32 = 90;

/// Runs `doctor` and keeps its output whatever the exit code: 1 means that it
/// found problems, and the output says which.
pub fn doctor(name: &str, program: &Path, seconds: u32) -> String {
    let result = Command::new("timeout")
        .args(["-k", "5", &seconds.to_string()])
        .arg(program)
        .arg("doctor")
        .env("NO_COLOR", "1")
        .stdin(std::process::Stdio::null())
        .output();
    let output = match result {
        Ok(output) => output,
        Err(e) => return format!("{name} doctor startet nicht: {e}"),
    };
    let verdict = match output.status.code() {
        Some(0) => "keine Probleme gemeldet".into(),
        Some(1) => "Probleme gefunden".into(),
        Some(124 | 137) => format!("nach {seconds} Sekunden abgebrochen"),
        Some(code) => format!("mit Fehlercode {code} beendet"),
        None => "durch ein Signal beendet".into(),
    };
    let mut text = format!("{name} doctor · {verdict}");
    for part in [&output.stdout, &output.stderr] {
        let part = String::from_utf8_lossy(part);
        let part: String = part
            .chars()
            .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
            .collect();
        if !part.trim().is_empty() {
            text += &format!("\n\n{}", part.trim());
        }
    }
    text
}
pub fn run_doctor(name: &str) -> String {
    match find_layer_tool(name) {
        Some(program) => doctor(name, &program, DOCTOR_SECONDS),
        None => format!("{name} ist nicht installiert"),
    }
}

/// Debug builds can read a copy of a machine instead of this one, so that tests
/// can run the program itself. The outputs of the two commands lie next to it.
fn sources() -> Sources {
    #[cfg(debug_assertions)]
    if let Some(root) = std::env::var_os("DLSS_MANAGER_TEST_MACHINE") {
        let root = PathBuf::from(root);
        let text = |name: &str| fs::read_to_string(root.join(name)).ok();
        return Sources {
            kernel_log: text("kernel-log"),
            smi_query: text("smi-query"),
            smi_p2p_read: text("smi-p2p-read"),
            smi_p2p_write: text("smi-p2p-write"),
            taken_at: 10_000,
            ..Sources::below(&root)
        };
    }
    Sources::live()
}
pub fn scan() -> Report {
    gpu_unlocker::scan(&sources())
}

/// The parameters that concern unlocks; the NVIDIA module has many more.
const PARAMETERS: [&str; 10] = [
    "unlock_ada_tensor",
    "unlock_tensor_fp32_acc",
    "unlock_nvenc_sessions",
    "unlock_ada_tpc",
    "enable_resizable_bar",
    "dyn_bar1_p2p",
    "force_p2p",
    "targets",
    "resume",
    "RegistryDwords",
];
#[derive(Default, Debug)]
pub struct System {
    pub report: Option<Box<Report>>,
    pub tools: Vec<String>,
    pub vulkan: String,
    pub session: String,
    pub layers: Vec<String>,
    pub smi: String,
}
pub fn detect() -> System {
    let mut s = System {
        session: match std::env::var("XDG_SESSION_TYPE").as_deref() {
            Ok("wayland") => "Wayland".into(),
            Ok("x11") => "X11".into(),
            Ok(other) if !other.is_empty() => other.into(),
            _ if std::env::var_os("WAYLAND_DISPLAY").is_some() => "Wayland".into(),
            _ => "unbekannt".into(),
        },
        ..Default::default()
    };
    s.report = Some(Box::new(scan()));
    for cmd in [
        "vulkaninfo",
        "nvidia-smi",
        "steam",
        "gamemoderun",
        "mangohud",
        "mangoapp",
        "gamescope",
        "lsfg-vk-ui",
        "umu-run",
        "faugus-run",
        "lutris",
        "bottles-cli",
    ] {
        if installed(cmd) {
            s.tools.push(cmd.into())
        }
    }
    for tool in LAYER_TOOLS {
        if find_layer_tool(tool.program).is_some() {
            s.tools.push(tool.program.into())
        }
    }
    s.smi = run(
        "nvidia-smi",
        &[
            "--query-gpu=pci.bus_id,name,driver_version,memory.total",
            "--format=csv,noheader",
        ],
    );
    s.vulkan = graphics_summary(&run("vulkaninfo", &[]));
    if s.vulkan.is_empty() {
        s.vulkan = graphics_summary(&run("vulkaninfo", &["--summary"]));
    }
    let mut roots = vec![
        "/usr/share".into(),
        "/usr/local/share".into(),
        "/etc".into(),
    ];
    if let Some(b) = directories::BaseDirs::new() {
        roots.extend([b.data_dir().to_owned(), b.config_dir().to_owned()])
    }
    for path in roots {
        for kind in ["implicit_layer.d", "explicit_layer.d"] {
            for p in entries(&path.join("vulkan").join(kind)) {
                if p.extension().is_some_and(|v| v == "json") {
                    let name = serde_json::from_str::<serde_json::Value>(&read(&p))
                        .ok()
                        .and_then(|v| v["layer"]["name"].as_str().map(String::from));
                    s.layers.push(
                        name.unwrap_or_else(|| p.file_name().unwrap().to_string_lossy().into()),
                    );
                }
            }
        }
    }
    s.layers.sort();
    s.layers.dedup();
    s
}
fn graphics_summary(details: &str) -> String {
    let mut result = Vec::new();
    for line in details.lines().map(str::trim) {
        let Some(key) = line.split_whitespace().next() else {
            continue;
        };
        if key.starts_with("GPU")
            && key.ends_with(':')
            && key[3..key.len() - 1].bytes().all(|c| c.is_ascii_digit())
        {
            result.push(key.to_string());
        }
        if matches!(
            key,
            "deviceName"
                | "driverName"
                | "driverInfo"
                | "driverID"
                | "pciDomain"
                | "pciBus"
                | "pciDevice"
                | "pciFunction"
                | "apiVersion"
        ) && line.contains('=')
        {
            result.push(line.split_whitespace().collect::<Vec<_>>().join(" "));
        }
        if matches!(
            key,
            "VK_NV_low_latency"
                | "VK_NV_low_latency2"
                | "VK_KHR_opacity_micromap"
                | "VK_NV_ray_tracing_invocation_reorder"
                | "VK_EXT_present_timing"
                | "VK_EXT_hdr_metadata"
                | "VK_EXT_swapchain_colorspace"
                | "VK_NVX_binary_import"
        ) {
            result.push(key.to_owned());
        }
    }
    result.join("\n")
}
/// Advice for one kind of card, or a general note without a title.
pub struct Hint {
    pub title: String,
    pub text: String,
}
pub fn driver(card: &Card) -> String {
    match &card.driver_version {
        Some(version) => format!("{} {version}", wording::de(&card.driver)),
        None => wording::de(&card.driver),
    }
}
/// Series number of the first GeForce RTX card named in the text.
fn series(text: &str) -> Option<u8> {
    let (_, tail) = text.split_once("GeForce RTX ")?;
    let series = tail.get(..2)?.parse().ok()?;
    [20, 30, 40, 50].contains(&series).then_some(series)
}
fn series_advice(series: u8) -> &'static str {
    match series {
        20 => {
            "Super Resolution mit Modell K testen. Mods für Frame Generation auf Turing sind experimentell.\nDatentypen für KI: FP16, kein natives BF16"
        }
        30 => {
            "Super Resolution mit Modell K testen. VFG oder experimentelle Ampere-Mods prüfen.\nDatentypen für KI: FP16, BF16, TF32"
        }
        40 => {
            "DLSS Frame Generation 2× bei Spielunterstützung oder Smooth Motion. Multi Frame Generation per Mod ist experimentell.\nDatentypen für KI: FP16, BF16, TF32"
        }
        _ => {
            "DLSS Multi Frame Generation bis 6× bei Spielunterstützung. Den dynamischen Modus unter Proton prüfen.\nDatentypen für KI: FP16, BF16, TF32"
        }
    }
}
fn card_series(card: &Card) -> Option<u8> {
    let chip = card.chip.as_deref().unwrap_or_default();
    match card.generation {
        // GTX 16 and its relatives.
        Generation::Turing if chip.starts_with("TU11") => None,
        Generation::Turing => Some(20),
        Generation::Ampere => Some(30),
        Generation::Ada => Some(40),
        Generation::Blackwell => Some(50),
        Generation::Other => card.name.as_deref().and_then(series),
    }
}
fn card_advice(card: &Card) -> Hint {
    let text = match card_series(card) {
        Some(series) => series_advice(series),
        None if card.generation == Generation::Turing => {
            "Dieser Chip hat keine Tensor-Kerne. DLSS läuft auf der Karte nicht."
        }
        None => "Nicht als RTX-Karte erkannt. DLSS braucht eine RTX-Karte.",
    };
    let mut title = wording::card(card);
    if card.generation != Generation::Other {
        title += &format!(" · {}", wording::de(&card.generation))
    }
    Hint {
        title,
        text: text.into(),
    }
}
impl System {
    fn list(&self) -> impl Iterator<Item = &Card> {
        self.report.iter().flat_map(|r| &r.cards)
    }
    pub fn has_nvidia(&self) -> bool {
        self.list().any(|c| c.vendor == 0x10de)
    }
    /// Cards with the same name and driver appear once, with their number.
    pub fn groups(&self) -> Vec<(usize, &Card)> {
        let mut groups: Vec<(usize, &Card)> = Vec::new();
        for card in self.list() {
            let same =
                |c: &Card| wording::card(c) == wording::card(card) && driver(c) == driver(card);
            match groups.iter_mut().find(|(_, c)| same(c)) {
                Some(group) => group.0 += 1,
                None => groups.push((1, card)),
            }
        }
        groups
    }
    /// Series of the cards. The PCI data name the chip even without `nvidia-smi` and Vulkan,
    /// whose outputs only help out where no NVIDIA card is listed.
    pub fn rtx(&self) -> Vec<u8> {
        let mut found: Vec<_> = if self.has_nvidia() {
            let cards = self.list().filter(|c| c.vendor == 0x10de);
            cards.filter_map(card_series).collect()
        } else {
            let lines = self.smi.lines().chain(self.vulkan.lines());
            lines.filter_map(series).collect()
        };
        found.sort();
        found.dedup();
        found
    }
    /// One entry for each different NVIDIA card.
    pub fn advice(&self) -> Vec<Hint> {
        let mut result: Vec<Hint> = Vec::new();
        for card in self.list().filter(|c| c.vendor == 0x10de) {
            let hint = card_advice(card);
            if !result.iter().any(|h| h.title == hint.title) {
                result.push(hint)
            }
        }
        if result.is_empty() {
            result.extend(self.rtx().into_iter().map(|n| Hint {
                title: format!("RTX {n}"),
                text: series_advice(n).into(),
            }))
        }
        let note = |text: &str| Hint {
            title: String::new(),
            text: text.into(),
        };
        if result.is_empty() {
            result.push(note(if self.list().next().is_none() {
                "Keine Grafikkarte erkannt. Lokale Dateien und Profile sind trotzdem verfügbar."
            } else {
                "Keine NVIDIA-Karte gefunden. DLSS braucht eine RTX-Karte. Lokale Dateien und Profile sind trotzdem verfügbar."
            }))
        }
        if self.list().any(|c| {
            c.vendor == 0x10de && matches!(c.driver, DriverKind::Nouveau | DriverKind::Nova)
        }) || self.vulkan.contains("DRIVER_ID_MESA_NVK")
            || self.vulkan.contains("driverName = NVK")
        {
            result.push(note(
                "Mesa NVK erkannt · DLSS experimentell. Passenden GPU-Code in der Laufzeit prüfen.",
            ))
        }
        result
    }
    pub fn environment(&self) -> String {
        format!("Sitzung: {}\nWerkzeuge: {}", self.session, self.tools())
    }
    fn tools(&self) -> String {
        if self.tools.is_empty() {
            "keines der bekannten Programme gefunden, zum Beispiel Steam, MangoHud, Gamescope oder vulkaninfo".into()
        } else {
            self.tools.join(", ")
        }
    }
    /// Every graphics device with its driver and the state of its unlocks.
    pub fn cards(&self) -> String {
        let mut lines = Vec::new();
        for card in self.list() {
            lines.push(format!(
                "{} · {} · {}",
                card.pci,
                wording::card(card),
                driver(card)
            ));
            for unlock in &card.unlocks {
                let text = match &unlock.availability {
                    no @ gpu_unlocker::Availability::No { .. } => wording::de(no),
                    _ => unlock.state_text(Lang::De),
                };
                lines.push(format!("  {} · {text}", wording::de(&unlock.id)));
            }
        }
        lines.join("\n")
    }
    pub fn modules(&self) -> String {
        let mut lines = Vec::new();
        for module in self.report.iter().flat_map(|r| &r.host.modules) {
            let state = if module.loaded {
                "geladen"
            } else {
                "gebaut, nicht geladen"
            };
            let version = module.version.as_deref().unwrap_or("Version unbekannt");
            lines.push(format!("{} · {version} · {state}", module.name));
            for (key, value) in &module.parameters {
                if PARAMETERS.contains(&key.as_str()) {
                    lines.push(format!("  {key} = {value}"));
                }
            }
        }
        lines.join("\n")
    }
    pub fn report(&self) -> String {
        format!(
            "Grafik\n{}\n{}\n\nTreiber und Parameter\n{}\n\nVulkan\n{}\n\nLayer\n{}\n\nWerkzeuge\n{}\n\nHinweise\n{}",
            self.cards(),
            self.smi,
            self.modules(),
            self.vulkan,
            self.layers.join("\n"),
            self.tools(),
            self.advice()
                .iter()
                .map(|h| format!("{}\n{}", h.title, h.text).trim().to_owned())
                .collect::<Vec<_>>()
                .join("\n")
        )
    }
}
#[test]
fn separates_vulkan_devices() {
    let s = System {
        vulkan: graphics_summary(
            "GPU0:\n deviceName = NVIDIA GeForce RTX 3080 Ti\n pciBus = 2\n driverName = NVK\n VK_EXT_present_timing : extension revision 1\nGPU1:\n deviceName = NVIDIA GeForce RTX 4090\n pciBus = 3\n deviceUUID = private",
        ),
        ..Default::default()
    };
    let titles: Vec<_> = s.advice().into_iter().map(|h| h.title).collect();
    assert_eq!(titles, ["RTX 30", "RTX 40", ""]);
    assert!(s.report().contains("Mesa NVK erkannt"));
    assert!(!s.report().contains("private"));
    assert!(s.vulkan.contains("pciBus = 3"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::setup::machine::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn bound_module_beats_installed_driver() {
        let m = Machine::new();
        m.write("proc/driver/nvidia/version", OPEN);
        m.card(BLACKWELL_1, 0x2489, "nvidia_rs");
        let s = System {
            report: Some(Box::new(m.scan())),
            ..Default::default()
        };
        assert!(s.cards().contains("nvdriver (Community-Treiber)"));
        assert!(!s.cards().contains("offene Kernelmodule"));
    }

    #[test]
    fn advice_follows_the_chip_of_each_card() {
        let system = |m: &Machine| System {
            report: Some(Box::new(m.scan())),
            ..Default::default()
        };
        let mut m = Machine::example();
        let s = system(&m);
        let groups: Vec<_> = s
            .groups()
            .iter()
            .map(|(n, c)| (*n, c.name.clone()))
            .collect();
        assert_eq!(
            groups,
            [
                (2, Some("NVIDIA GeForce RTX 5060 Ti".into())),
                (1, Some("NVIDIA GeForce RTX 3060 Ti".into()))
            ]
        );
        let text = s.report();
        assert!(
            text.contains("RTX 5060 Ti · Blackwell\nDLSS Multi"),
            "{text}"
        );
        assert!(
            text.contains("RTX 3060 Ti · Ampere\nSuper Resolution"),
            "{text}"
        );
        assert_eq!((s.advice().len(), s.rtx()), (2, vec![30, 50]));
        // The PCI data are enough.
        m.sources.smi_query = None;
        let titles: Vec<_> = system(&m).advice().into_iter().map(|h| h.title).collect();
        assert_eq!(
            titles,
            ["NVIDIA GB206 · Blackwell", "NVIDIA GA104 · Ampere"]
        );

        let only = |vendor, device, driver| {
            let m = Machine::new();
            m.device(AMPERE, vendor, device, driver);
            let s = system(&m);
            assert_eq!(s.has_nvidia(), vendor == 0x10de);
            s.advice()
                .iter()
                .map(|h| h.text.clone())
                .collect::<String>()
        };
        assert!(only(0x1002, 0x744c, "amdgpu").starts_with("Keine NVIDIA-Karte"));
        assert!(only(0x10de, 0x2184, "nvidia").contains("keine Tensor-Kerne"));
        assert!(only(0x10de, 0x1b80, "nvidia").starts_with("Nicht als RTX-Karte"));
        assert!(only(0x10de, 0x2489, "nouveau").contains("Mesa NVK"));
        assert!(
            system(&Machine::new()).advice()[0]
                .text
                .starts_with("Keine Grafikkarte")
        );
    }

    #[test]
    fn missing_tools_are_named_as_missing() {
        let mut s = System {
            session: "Wayland".into(),
            ..Default::default()
        };
        assert!(s.environment().contains("Werkzeuge: keines"));
        s.tools = vec!["steam".into(), "mangohud".into()];
        assert_eq!(
            s.environment(),
            "Sitzung: Wayland\nWerkzeuge: steam, mangohud"
        );
    }

    #[test]
    fn diagnosis_never_calls_a_message_active() {
        let mut m = Machine::example();
        m.load("gpu_unlock", AMPERE);
        m.log(&["pci 0000:03:00.0: gpu_unlock: unlocked"]);
        let s = System {
            report: Some(Box::new(m.scan())),
            ..Default::default()
        };
        let text = s.report();
        assert!(text.contains("Wirkung nicht gemessen"));
        assert!(text.contains("  targets = 0000:03:00.0"));
        assert!(!text.to_lowercase().contains("aktiv"), "{text}");
    }

    fn script(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn doctor_output_survives_an_error_and_a_timeout() {
        let t = tempfile::tempdir().unwrap();
        let tool = t.path().join("nvvfg");
        script(
            &tool,
            "#!/bin/sh\necho \"PROBLEM $1\"\necho Hinweis >&2\nexit 1\n",
        );
        let text = doctor("nvvfg", &tool, 10);
        assert!(text.starts_with("nvvfg doctor · Probleme gefunden"));
        assert!(text.contains("PROBLEM doctor") && text.contains("Hinweis"));
        script(&tool, "#!/bin/sh\necho Anfang\nexec sleep 30\n");
        let text = doctor("nvvfg", &tool, 1);
        assert!(text.contains("nach 1 Sekunden abgebrochen"), "{text}");
        assert!(text.contains("Anfang"));
    }

    #[test]
    fn layer_tools_are_found_outside_of_path() {
        let t = tempfile::tempdir().unwrap();
        let bin = t.path().join("bin");
        let data = [t.path().join("share")];
        let find = || layer_tool("nvhdr", bin.as_os_str(), &data);
        assert_eq!(find(), None);
        let default = data[0].join("nv-hdr-vk/nvhdr");
        script(&default, "");
        assert_eq!(find(), Some(default));
        script(&bin.join("nvhdr"), "");
        assert_eq!(find(), Some(bin.join("nvhdr")));
    }
}
