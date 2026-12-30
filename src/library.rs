use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Read,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};

mod anticheat;
mod launchers;
mod root;
mod runner;
mod scan;
mod steam;
pub mod vdf;
pub use root::home;
pub use runner::{Runner, RunnerKind, from_command};
pub use scan::{Finding, Inventory, SHOWN, inventory, inventory_confirmed};
pub use steam::{FOLDERS as STEAM, Package, Steam, SteamUpdate};

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Game {
    pub name: String,
    pub launcher: String,
    pub root: PathBuf,
    /// Name for display, for example `proton_experimental`.
    pub runner: String,
    pub runner_info: Runner,
    pub steam: Option<u32>,
    /// Id of a game that was added to Steam by hand.
    pub shortcut: Option<u32>,
    /// The Steam installations that list the game.
    pub steams: Vec<Steam>,
    pub build: Option<u64>,
    /// State when the library was read. `Inventory::update` is current.
    pub update: SteamUpdate,
    pub prefix: Option<PathBuf>,
    pub exe: Option<PathBuf>,
    /// The launcher only named a program and `root` is a guess.
    pub root_uncertain: bool,
}
impl Game {
    /// Only a Steam in a Flatpak starts this game, so programs of the system do not reach it.
    pub fn sandboxed(&self) -> bool {
        !self.steams.is_empty() && self.steams.iter().all(|s| s.package == Package::Flatpak)
    }
    /// A folder chosen by the user. Known subfolders such as `bin/x64` lead to the game folder.
    pub fn folder(path: PathBuf) -> Self {
        let found = root::locate(&path, &root::home());
        let same = path.canonicalize().is_ok_and(|p| p == found.root);
        let path = if found.certain && !same {
            found.root
        } else {
            path
        };
        Self {
            name: folder_name(&path),
            root: path,
            launcher: "Manuell".into(),
            root_uncertain: !found.certain,
            ..Default::default()
        }
    }
}
fn folder_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into()
}
pub fn entries(root: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
}
/// Opens regular files only. A pipe that takes the place of a file cannot block the app.
pub fn open_regular(path: &Path) -> std::io::Result<fs::File> {
    const O_NONBLOCK: i32 = 0o4000;
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(O_NONBLOCK)
        .open(path)?;
    if file.metadata()?.is_file() {
        Ok(file)
    } else {
        Err(std::io::Error::other("Keine reguläre Datei"))
    }
}
/// Update state from the Steam manifest, without a search of the folder.
pub fn update(root: &Path) -> SteamUpdate {
    steam::installed(&root::locate(root, &root::home()).root)
        .map(|i| i.update)
        .unwrap_or_default()
}
pub fn read_bytes(path: &Path, max: u64) -> Option<Vec<u8>> {
    let mut data = Vec::new();
    open_regular(path)
        .ok()?
        .take(max + 1)
        .read_to_end(&mut data)
        .ok()?;
    (data.len() as u64 <= max).then_some(data)
}
pub fn read_text(path: &Path, max: u64) -> Option<String> {
    String::from_utf8(read_bytes(path, max)?).ok()
}

pub fn discover(manual: Vec<PathBuf>) -> Vec<Game> {
    let mut out = Vec::new();
    if let Some(base) = directories::BaseDirs::new() {
        let home = base.home_dir().canonicalize();
        let home = home.as_deref().unwrap_or(base.home_dir());
        let mut seen = std::collections::BTreeSet::new();
        for (rel, package) in STEAM {
            if let Ok(dir) = home.join(rel).canonicalize()
                && seen.insert(dir.clone())
            {
                steam::games(&dir, package, home, &mut out)
            }
        }
        launchers::games(home, &mut out);
    }
    out.extend(manual.into_iter().map(Game::folder));
    // Shortcuts often repeat a game that its own launcher describes better.
    out.sort_by_key(|g| g.shortcut.is_some());
    let mut out = unique(out);
    out.sort_by_key(|g| g.name.to_lowercase());
    out
}

/// One entry per folder, the first one wins.
fn unique(all: Vec<Game>) -> Vec<Game> {
    let mut out: Vec<Game> = Vec::new();
    for mut g in all {
        let Ok(root) = g.root.canonicalize() else {
            continue;
        };
        if !root.is_dir() || root.parent().is_none() {
            continue;
        }
        g.root = root;
        match out.iter_mut().find(|o| o.root == g.root) {
            // Two Steam installations may share a library.
            Some(o) if !o.steams.is_empty() => {
                g.steams.retain(|s| !o.steams.contains(s));
                o.steams.append(&mut g.steams)
            }
            Some(_) => {}
            None => out.push(g),
        }
    }
    out
}

/// Files the manager knows. The position is stored in catalogs, so never reorder, only append.
pub const NAMES: [&str; 17] = [
    "nvngx_dlss.dll",
    "nvngx_dlssd.dll",
    "nvngx_dlssg.dll",
    "sl.interposer.dll",
    "sl.common.dll",
    "sl.dlss.dll",
    "sl.dlss_d.dll",
    "sl.dlss_g.dll",
    "sl.reflex.dll",
    "sl.pcl.dll",
    "sl.nis.dll",
    "sl.deepdvc.dll",
    "sl.directsr.dll",
    "sl.nvperf.dll",
    "libnvidia-ngx-dlss.so",
    "libnvidia-ngx-dlssd.so",
    "libnvidia-ngx-dlssg.so",
];
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// Windows DLLs that are swapped one by one.
    Dlss,
    /// NVIDIA Streamline. All files of a folder have the same version.
    Streamline,
    /// Libraries of native Linux games. The version is part of the file name.
    Native,
}
pub fn family(kind: usize) -> Family {
    match kind {
        0..3 => Family::Dlss,
        3..14 => Family::Streamline,
        _ => Family::Native,
    }
}
pub fn component(path: &Path) -> Option<usize> {
    let name = path.file_name()?;
    NAMES.iter().enumerate().position(|(kind, known)| {
        if family(kind) != Family::Native {
            return name.eq_ignore_ascii_case(known);
        }
        // "libnvidia-ngx-dlss.so.310.9.16", with the case that Linux games expect.
        let rest = name.to_str().and_then(|n| n.strip_prefix(known));
        rest.is_some_and(|r| {
            r.is_empty()
                || r.strip_prefix('.').is_some_and(|v| {
                    v.split('.')
                        .all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
                })
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nested_scan_and_symlinks() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path();
        fs::create_dir(root.join("EasyAntiCheat")).unwrap();
        fs::write(root.join("EasyAntiCheat/NVNGX_DLSSG.DLL"), "test").unwrap();
        std::os::unix::fs::symlink("missing", root.join(NAMES[0])).unwrap();
        let i = inventory(root);
        assert!(i.incomplete);
        assert_eq!(i.protected.len(), 1);
        assert_eq!(component(&i.dlls[0]), Some(2));
    }
    #[test]
    fn known_names() {
        let kind = |n: &str| component(Path::new("/g").join(n).as_path());
        for (i, name) in NAMES.iter().enumerate() {
            assert_eq!(kind(name), Some(i));
        }
        assert_eq!(kind("SL.Common.dll"), Some(4));
        assert_eq!(kind("libnvidia-ngx-dlss.so.310.9.16"), Some(14));
        assert_eq!(kind("libnvidia-ngx-dlssg.so.2"), Some(16));
        for other in [
            "libnvidia-ngx-dlss.so.",
            "libnvidia-ngx-dlss.so.1..2",
            "libnvidia-ngx-dlss.so.1.bak",
            "LIBNVIDIA-NGX-DLSS.SO",
            "sl.imgui.dll",
            "nvngx_dlssnr.dll",
            "nvngx_dlss.dll.1",
        ] {
            assert_eq!(kind(other), None, "{other}");
        }
    }
    #[test]
    fn chosen_subfolder_leads_to_the_game() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().canonicalize().unwrap().join("Games/Titel/bin/x64");
        fs::create_dir_all(&dir).unwrap();
        let g = Game::folder(dir);
        assert_eq!((g.name.as_str(), g.root_uncertain), ("Titel", false));
        assert_eq!(Game::folder("/gibt/es/nicht".into()).name, "nicht");
    }
    #[test]
    fn old_and_new_game_records_load() {
        let old = r#"{"name":"A","launcher":"Steam","root":"/a","runner":"x","steam":1,"build":2,"prefix":null,"exe":null}"#;
        let g: Game = serde_json::from_str(old).unwrap();
        assert_eq!(g.runner_info.kind, RunnerKind::Unknown);
        let again: Game = serde_json::from_str(&serde_json::to_string(&g).unwrap()).unwrap();
        assert_eq!(again.steam, Some(1));
    }
    #[test]
    fn pipes_do_not_block() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("pipe");
        std::process::Command::new("mkfifo")
            .arg(&p)
            .status()
            .unwrap();
        assert!(open_regular(&p).is_err());
        assert!(read_text(&t.path().join("fehlt"), 10).is_none());
        fs::write(t.path().join("a"), "12345").unwrap();
        assert!(read_text(&t.path().join("a"), 4).is_none());
        assert_eq!(read_text(&t.path().join("a"), 5).unwrap(), "12345");
    }
}
