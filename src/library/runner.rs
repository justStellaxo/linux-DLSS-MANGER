//! Which Wine or Proton build a launcher uses for a game.
use super::{read_text, vdf};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RunnerKind {
    #[default]
    Unknown,
    ValveProton,
    GeProton,
    CachyProton,
    /// Proton builds without their own rules, for example UMU-Proton or Proton-tkg.
    OtherProton,
    Wine,
    Native,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Runner {
    pub kind: RunnerKind,
    /// Name the launcher uses, for example `proton_experimental` or `GE-Proton11-20`.
    pub name: String,
    /// From the `version` file of the build, otherwise from its name. Empty if unknown.
    pub version: String,
    /// Folder of the build.
    pub path: Option<PathBuf>,
    /// Version that last changed the prefix, from `compatdata/<id>/version`.
    pub prefix_version: String,
}
impl Runner {
    pub fn native() -> Self {
        Self {
            kind: RunnerKind::Native,
            name: "Linux".into(),
            ..Default::default()
        }
    }
    pub fn label(&self) -> String {
        if self.name.is_empty() {
            self.version.clone()
        } else {
            self.name.clone()
        }
    }
}

pub fn classify(name: &str) -> RunnerKind {
    let n = name.trim().to_lowercase();
    let after = |prefix: &str| {
        n.strip_prefix(prefix)
            .is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()))
    };
    if n.is_empty() {
        RunnerKind::Unknown
    } else if n.starts_with("steamlinuxruntime") || n.starts_with("linux-native") || n == "linux" {
        RunnerKind::Native
    } else if n.contains("wine") || n.starts_with("lutris-") {
        RunnerKind::Wine
    } else if n.contains("cachyos") {
        RunnerKind::CachyProton
    } else if n.contains("ge-proton") || n.contains("proton-ge") || n.contains("proton_ge") {
        RunnerKind::GeProton
    } else if ["proton ", "proton_", "proton-"].iter().any(|p| after(p))
        || [
            "proton_experimental",
            "proton - experimental",
            "proton-experimental",
            "proton_hotfix",
            "proton hotfix",
            "proton-hotfix",
        ]
        .iter()
        .any(|p| n.starts_with(p))
    {
        RunnerKind::ValveProton
    } else if n.contains("proton") {
        RunnerKind::OtherProton
    } else if [
        "caffe",
        "soda",
        "vaniglia",
        "kron4ek",
        "crossover",
        "staging",
    ]
    .iter()
    .any(|p| n.starts_with(p))
    {
        RunnerKind::Wine
    } else {
        RunnerKind::Unknown
    }
}
fn from_name(name: &str) -> String {
    let start = name
        .find(|c: char| c.is_ascii_digit())
        .unwrap_or(name.len());
    name[start..]
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .into()
}
/// `path` is the folder of the build. `proton` is set when the launcher already says so.
pub fn describe(name: &str, path: Option<PathBuf>, proton: bool) -> Runner {
    let path = path.filter(|p| p.is_dir());
    let folder = path
        .as_deref()
        .and_then(Path::file_name)
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    // The file reads "1734567890 proton-9.0-4" or "1734567890 GE-Proton11-20".
    let built = path
        .as_deref()
        .and_then(|p| read_text(&p.join("version"), 4096))
        .and_then(|s| s.split_whitespace().last().map(String::from))
        .unwrap_or_default();
    let is_proton = proton || path.as_deref().is_some_and(|p| p.join("proton").is_file());
    // Repackaged builds often carry their own name in only one of the three places.
    let kinds = [built.as_str(), &folder, name]
        .map(classify)
        .into_iter()
        .filter(|k| {
            *k != RunnerKind::Unknown
                && !(is_proton && matches!(k, RunnerKind::Wine | RunnerKind::Native))
        });
    let special = |k: &RunnerKind| matches!(k, RunnerKind::GeProton | RunnerKind::CachyProton);
    let kind = kinds
        .clone()
        .find(special)
        .or_else(|| kinds.clone().next())
        .unwrap_or(if is_proton {
            RunnerKind::OtherProton
        } else {
            RunnerKind::Unknown
        });
    let version = [
        built,
        from_name(&folder),
        if kind == RunnerKind::Unknown {
            String::new()
        } else {
            from_name(name)
        },
    ]
    .into_iter()
    .find(|s| !s.is_empty())
    .unwrap_or_default();
    Runner {
        kind,
        name: name.into(),
        version,
        path,
        prefix_version: String::new(),
    }
}

/// Folders with a `compatibilitytool.vdf`, as Steam itself searches them.
pub fn custom_tools(steam: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    for base in [
        steam.join("compatibilitytools.d"),
        "/usr/share/steam/compatibilitytools.d".into(),
        "/usr/local/share/steam/compatibilitytools.d".into(),
    ] {
        for dir in super::entries(&base) {
            let Some(text) = read_text(&dir.join("compatibilitytool.vdf"), 1 << 20) else {
                continue;
            };
            for name in vdf::objects(&text, 2) {
                out.push((name, dir.clone()))
            }
            if let Some(name) = dir.file_name() {
                out.push((name.to_string_lossy().into(), dir.clone()))
            }
        }
    }
    out
}
/// Steam calls its own builds `proton_9` or `proton_63`, the folders `Proton 9.0 (Beta)` or `Proton 6.3`.
pub fn steam_name(folder: &str) -> Option<String> {
    let rest = folder.to_lowercase();
    let rest = rest.strip_prefix("proton")?.trim_start_matches([' ', '-']);
    if rest.starts_with("experimental") {
        return Some("proton_experimental".into());
    }
    if rest.starts_with("hotfix") {
        return Some("proton_hotfix".into());
    }
    let number = rest.split_whitespace().next()?;
    let (major, minor) = number.split_once('.')?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    (digits(major) && digits(minor)).then(|| {
        if minor == "0" {
            format!("proton_{major}")
        } else {
            format!("proton_{major}{minor}")
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn names_from_all_launchers() {
        use RunnerKind::*;
        for (name, kind) in [
            ("proton_experimental", ValveProton),
            ("Proton - Experimental", ValveProton),
            ("proton_9", ValveProton),
            ("Proton 9.0 (Beta)", ValveProton),
            ("proton-9.0-4", ValveProton),
            ("GE-Proton11-20", GeProton),
            ("GE-Proton Latest (default)", GeProton),
            ("Proton-GE-Proton8-3", GeProton),
            ("proton-cachyos-11.0-20261204-slr", CachyProton),
            ("cachyos-11.0-20261204-slr", CachyProton),
            ("UMU-Proton-9.0-3.2", OtherProton),
            ("proton_tkg", OtherProton),
            ("lutris-GE-Proton8-26-x86_64", Wine),
            ("wine-ge-8-26-x86_64", Wine),
            ("soda-9.0-1", Wine),
            ("sys-wine-10.0", Wine),
            ("steamlinuxruntime_sniper", Native),
            ("Linux-Native", Native),
            ("", Unknown),
            ("irgendwas", Unknown),
        ] {
            assert_eq!(classify(name), kind, "{name}")
        }
        assert_eq!(steam_name("Proton 6.3").unwrap(), "proton_63");
        assert_eq!(steam_name("Proton 10.0").unwrap(), "proton_10");
        assert_eq!(steam_name("Proton 9.0 (Beta)").unwrap(), "proton_9");
        assert!(steam_name("Protonen 3").is_none());
        assert!(steam_name("Proton").is_none());
    }
    #[test]
    fn version_file_wins_over_the_folder_name() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("mein-proton");
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("version"), "1765000000 GE-Proton11-20\n").unwrap();
        let r = describe("mein-proton", Some(dir.clone()), true);
        assert_eq!(r.kind, RunnerKind::GeProton);
        assert_eq!(r.version, "GE-Proton11-20");
        fs::write(dir.join("version"), [0xff; 9000]).unwrap();
        let r = describe("proton-cachyos", Some(dir), true);
        assert_eq!((r.kind, r.version.as_str()), (RunnerKind::CachyProton, ""));
    }
}
