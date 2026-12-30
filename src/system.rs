use crate::library::entries;
use std::{fs, path::Path, process::Command};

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
fn link(path: &Path) -> String {
    fs::read_link(path)
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into()))
        .unwrap_or_default()
}
#[derive(Default, Debug)]
pub struct System {
    pub gpu: Vec<(String, String)>,
    pub modules: Vec<String>,
    pub tools: Vec<String>,
    pub vulkan: String,
    pub session: String,
    pub layers: Vec<String>,
    pub smi: String,
}
fn last_event(log: &str, id: &str) -> &'static str {
    let Some(last) = log
        .lines()
        .rev()
        .find(|line| line.contains(id) && line.contains("gpu_unlock:"))
    else {
        return "unbekannt";
    };
    if last.contains("failed") {
        "Fehler"
    } else if last.contains("gpu_unlock: unlocked") || last.contains("still unlocked") {
        "Erfolg gemeldet"
    } else {
        "unbekannt"
    }
}
fn devices(sys: &Path, nvrm: &str, log: &str) -> Vec<(String, String)> {
    let mut list = Vec::new();
    for dir in entries(&sys.join("bus/pci/devices")) {
        if !read(dir.join("class")).starts_with("0x03") {
            continue;
        }
        let id = dir.file_name().unwrap().to_string_lossy().to_string();
        let driver = link(&dir.join("driver"));
        let module = link(&dir.join("driver/module"));
        let label = match module.as_str() {
            "nvidia_rs" => "nvdriver · Rust",
            "nvidia" if nvrm.contains("Open Kernel Module") => "NVIDIA Open",
            "nvidia" if nvrm.contains("NVRM version:") => "NVIDIA proprietär",
            "nouveau" => "Nouveau",
            "" => "Modul unbekannt",
            _ => &module,
        };
        let vendor = read(dir.join("vendor"));
        let mut detail = format!(
            "{label} · PCI {id} · {vendor} / {} · {driver}",
            read(dir.join("device"))
        );
        if vendor == "0x10de" {
            detail += &format!(
                "\nTensor-Unlock (letzte Kernelmeldung) · {}",
                last_event(log, &id)
            )
        }
        list.push((id, detail))
    }
    list.sort();
    list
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
    let sys = Path::new("/sys");
    for m in [
        "nvidia",
        "nvidia_rs",
        "nvidia_rs_drm",
        "nvidia_rs_modeset",
        "nvidia_rs_modeset_bridge",
        "nvidia_drm",
        "nouveau",
        "nova_core",
        "nova_drm",
        "gpu_unlock",
        "turing_unlock",
    ] {
        let dir = sys.join("module").join(m);
        if !dir.is_dir() {
            continue;
        }
        s.modules
            .push(format!("{} {} · geladen", m, read(dir.join("version"))));
        for key in [
            "unlock_ada_tensor",
            "unlock_tensor_fp32_acc",
            "unlock_nvenc_sessions",
            "unlock_ada_tpc",
            "enable_resizable_bar",
            "dyn_bar1_p2p",
            "targets",
            "resume",
        ] {
            let p = dir.join("parameters").join(key);
            if p.exists() {
                s.modules.push(format!("{key} = {}", read(p)))
            }
        }
    }
    let log = if sys.join("module/gpu_unlock").exists() {
        run(
            "journalctl",
            &["-k", "-b", "--no-pager", "-g", "gpu_unlock", "-n", "120"],
        )
    } else {
        String::new()
    };
    s.gpu = devices(sys, &read("/proc/driver/nvidia/version"), &log);
    for cmd in [
        "vulkaninfo",
        "nvidia-smi",
        "steam",
        "gamemoderun",
        "mangohud",
        "mangoapp",
        "gamescope",
        "nvhdr",
        "nvvfg",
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
    s.smi = run(
        "nvidia-smi",
        &[
            "--query-gpu=pci.bus_id,name,driver_version,memory.total",
            "--format=csv,noheader",
        ],
    );
    let summary = run("vulkaninfo", &["--summary"]);
    let details = run("vulkaninfo", &["--show-formats"]);
    s.vulkan = summary
        .lines()
        .filter(|l| {
            [
                "deviceName",
                "driverName",
                "driverInfo",
                "driverID",
                "GPU",
                "deviceUUID",
            ]
            .iter()
            .any(|key| l.contains(key))
        })
        .collect::<Vec<_>>()
        .join("\n");
    for key in [
        "VK_NV_low_latency",
        "VK_NV_low_latency2",
        "VK_KHR_opacity_micromap",
        "VK_NV_ray_tracing_invocation_reorder",
        "VK_EXT_present_timing",
        "VK_EXT_hdr_metadata",
        "VK_EXT_swapchain_colorspace",
    ] {
        if details.split_whitespace().any(|w| w == key) {
            s.vulkan.push_str(&format!("\n{key}"))
        }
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
#[test]
fn bound_module_beats_installed_driver() {
    let t = tempfile::tempdir().unwrap();
    let dir = t.path().join("bus/pci/devices/0000:01:00.0");
    fs::create_dir_all(dir.join("driver")).unwrap();
    fs::write(dir.join("vendor"), "0x10de").unwrap();
    fs::write(dir.join("class"), "0x030000").unwrap();
    std::os::unix::fs::symlink("/sys/module/nvidia_rs", dir.join("driver/module")).unwrap();
    assert!(
        devices(t.path(), "NVRM version: Open Kernel Module", "")[0]
            .1
            .contains("nvdriver")
    );
    assert_eq!(
        last_event(
            "a gpu_unlock: unlocked\nb gpu_unlock: unlocked\na gpu_unlock: unlock after resume failed",
            "a "
        ),
        "Fehler"
    );
}
