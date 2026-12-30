use crate::library::entries;
use crate::wording;
use gpu_unlocker::text::Lang;
use gpu_unlocker::{Report, Sources};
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
/// The Vulkan layers with their own check: program and folder below the data
/// directory, where their installers put them.
pub const LAYER_TOOLS: [(&str, &str); 2] = [("nvhdr", "nv-hdr-vk"), ("nvvfg", "nv-vfg-vk")];

/// `PATH` first, then the default folder, which is usually not in `PATH`.
fn layer_tool(name: &str, path: &std::ffi::OsStr, data: &[PathBuf]) -> Option<PathBuf> {
    let folder = LAYER_TOOLS.iter().find(|t| t.0 == name)?.1;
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
        session: std::env::var("XDG_SESSION_TYPE").unwrap_or_else(|_| {
            if std::env::var_os("WAYLAND_DISPLAY").is_some() {
                "Wayland".into()
            } else {
                "unbekannt".into()
            }
        }),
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
    for (tool, _) in LAYER_TOOLS {
        if find_layer_tool(tool).is_some() {
            s.tools.push(tool.into())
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
impl System {
    pub fn rtx(&self) -> Vec<u8> {
        let mut rtx = Vec::new();
        for row in self.smi.lines().chain(self.vulkan.lines()) {
            if let Some((_, tail)) = row.split_once("GeForce RTX ")
                && let Some(series) = tail.get(..2).and_then(|s| s.parse::<u8>().ok())
                && [20, 30, 40, 50].contains(&series)
            {
                rtx.push(series)
            }
        }
        rtx.sort();
        rtx.dedup();
        rtx
    }
    pub fn advice(&self) -> Vec<String> {
        let mut result = vec![];
        for generation in self.rtx() {
            let (gaming, tensor) = match generation {
                20 => (
                    "SR mit K testen. FG-Mods für Turing sind experimentell.",
                    "FP16 · kein natives BF16",
                ),
                30 => (
                    "SR mit K testen. VFG oder experimentelle Ampere-Mods prüfen.",
                    "FP16, BF16, TF32",
                ),
                40 => (
                    "DLSS FG 2× bei Spielunterstützung oder Smooth Motion. MFG per Mod ist experimentell.",
                    "FP16, BF16, TF32",
                ),
                _ => (
                    "DLSS MFG bis 6× bei passender Integration. Dynamisches MFG unter Proton prüfen.",
                    "FP16, BF16, TF32",
                ),
            };
            result.push(format!("RTX {generation} · {gaming}\n{tensor}"));
        }
        if self.vulkan.contains("DRIVER_ID_MESA_NVK") || self.vulkan.contains("driverName = NVK") {
            result.push(
                "Mesa NVK erkannt · DLSS experimentell. Passenden GPU-Code in der Laufzeit prüfen."
                    .into(),
            )
        }
        if result.is_empty() {
            result.push("Keine eindeutige RTX-Serie ermittelt. NVML und Vulkan prüfen.".into())
        }
        result
    }
    /// Every graphics device with its driver and the state of its unlocks.
    pub fn cards(&self) -> String {
        let mut lines = Vec::new();
        for card in self.report.iter().flat_map(|r| &r.cards) {
            lines.push(format!(
                "{} · {} · {}{}",
                card.pci,
                wording::card(card),
                wording::de(&card.driver),
                card.driver_version
                    .as_ref()
                    .map(|v| format!(" {v}"))
                    .unwrap_or_default()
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
            self.tools.join(", "),
            self.advice().join("\n")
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
    assert_eq!(s.rtx(), vec![30, 40]);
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
