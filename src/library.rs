use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Game {
    pub name: String,
    pub launcher: String,
    pub root: PathBuf,
    pub runner: String,
    pub steam: Option<u32>,
    pub build: Option<u64>,
    pub prefix: Option<PathBuf>,
    pub exe: Option<PathBuf>,
}
impl Game {
    pub fn folder(path: PathBuf) -> Self {
        Self {
            name: path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into(),
            root: path,
            launcher: "Manuell".into(),
            ..Default::default()
        }
    }
}
pub fn entries(root: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
}
fn files(root: &Path, depth: u8, visit: &mut impl FnMut(&Path)) {
    for p in entries(root) {
        if p.is_symlink() {
            continue;
        }
        if p.is_file() {
            visit(&p)
        } else if depth > 0 && p.is_dir() {
            files(&p, depth - 1, visit)
        }
    }
}
fn field<'a>(v: &'a Value, keys: &[&str]) -> &'a str {
    keys.iter().find_map(|k| v[*k].as_str()).unwrap_or_default()
}
fn records(out: &mut Vec<Game>, v: &Value, launcher: &str, home: &Path, bottle: Option<&Path>) {
    let game = if v["game"].is_object() { &v["game"] } else { v };
    let raw = field(
        game,
        &[
            "install_path",
            "installPath",
            "exe",
            "path",
            "executable",
            "Path",
        ],
    );
    if raw.is_empty() {
        if let Some(items) = v.as_object() {
            for child in items.values() {
                records(out, child, launcher, home, bottle)
            }
        }
        if let Some(items) = v.as_array() {
            for child in items {
                records(out, child, launcher, home, bottle)
            }
        }
        return;
    }
    let path = if let Some(rel) = raw.strip_prefix("~/") {
        home.join(rel)
    } else if let Some(b) = bottle
        && let Some(rel) = raw.strip_prefix("C:\\")
    {
        b.join("drive_c").join(rel.replace('\\', "/"))
    } else {
        PathBuf::from(raw)
    };
    if !path.is_absolute() || !path.exists() {
        return;
    }
    let exe = path.is_file().then_some(path.clone());
    let root = if exe.is_some() {
        path.parent().unwrap().to_owned()
    } else {
        path
    };
    let name = field(v, &["title", "name", "Name", "app_name"]);
    let pref = field(game, &["prefix", "winePrefix", "winePrefixPath"]);
    let mut entry = Game::folder(root);
    if !name.is_empty() {
        entry.name = name.into()
    }
    entry.launcher = launcher.into();
    entry.prefix = bottle
        .map(PathBuf::from)
        .or_else(|| (!pref.is_empty()).then(|| pref.into()));
    entry.runner = field(v, &["runner", "Runner", "wineVersion"]).into();
    entry.exe = exe;
    out.push(entry);
}

fn other(home: &Path, out: &mut Vec<Game>) {
    for (launcher, paths) in [
        (
            "Faugus",
            vec![
                ".config/faugus-launcher",
                ".var/app/io.github.Faugus.faugus-launcher/config/faugus-launcher",
            ],
        ),
        (
            "Heroic",
            vec![
                ".config/heroic",
                ".config/legendary",
                ".var/app/com.heroicgameslauncher.hgl/config/heroic",
            ],
        ),
        (
            "Lutris",
            vec![
                ".config/lutris/games",
                ".local/share/lutris/games",
                ".var/app/net.lutris.Lutris/config/lutris/games",
                ".var/app/net.lutris.Lutris/data/lutris/games",
            ],
        ),
        (
            "Bottles",
            vec![
                ".local/share/bottles/bottles",
                ".var/app/com.usebottles.bottles/data/bottles/bottles",
            ],
        ),
    ] {
        for rel in paths {
            files(&home.join(rel), 3, &mut |file| {
                let name = file.file_name().unwrap_or_default().to_string_lossy();
                let yaml = name.ends_with(".yml") || name.ends_with(".yaml");
                if !(match launcher {
                    "Heroic" => {
                        (name.starts_with("installed") || name == "library.json")
                            && name.ends_with(".json")
                    }
                    "Faugus" => name == "games.json",
                    "Bottles" => {
                        yaml && (name == "bottle.yml"
                            || file.parent().is_some_and(|p| p.ends_with("programs")))
                    }
                    _ => yaml,
                }) {
                    return;
                }
                let Ok(data) = fs::read_to_string(file) else {
                    return;
                };
                let item: Option<Value> = if yaml {
                    serde_yaml_ng::from_str(&data).ok()
                } else {
                    serde_json::from_str(&data).ok()
                };
                if let Some(v) = item {
                    let bottle = if launcher != "Bottles" {
                        None
                    } else if name == "bottle.yml" {
                        file.parent()
                    } else {
                        file.parent().and_then(Path::parent)
                    };
                    records(out, &v, launcher, home, bottle);
                }
            });
        }
    }
    files(&home.join(".local/share/applications"), 2, &mut |file| {
        if file.extension().is_none_or(|ext| ext != "desktop") {
            return;
        }
        let Ok(text) = fs::read_to_string(file) else {
            return;
        };
        let val = |prefix: &str| {
            text.lines()
                .find_map(|l| l.strip_prefix(prefix))
                .unwrap_or_default()
        };
        if !val("Categories=").split(';').any(|v| v == "Game") {
            return;
        }
        let mut path = val("Path=");
        if path.is_empty() {
            let exe = val("Exec=");
            path = if let Some(q) = exe.strip_prefix('"') {
                q.split('"').next().unwrap_or_default()
            } else {
                exe.split_whitespace().next().unwrap_or_default()
            };
        }
        if path.starts_with("/usr/") || path.starts_with("/bin/") {
            return;
        }
        records(
            out,
            &serde_json::json!({"name":val("Name="),"path":path}),
            "Desktop",
            home,
            None,
        );
    });
}
fn steam(root: &Path, out: &mut Vec<Game>) {
    let Ok(s) = steamlocate::SteamDir::from_dir(root) else {
        return;
    };
    let mapping = s.compat_tool_mapping().unwrap_or_default();
    let mut libs: Vec<_> = s.libraries().into_iter().flatten().flatten().collect();
    if libs.is_empty()
        && let Ok(lib) = steamlocate::Library::from_dir(root)
    {
        libs.push(lib)
    }
    for lib in libs {
        for a in lib.apps().flatten() {
            let root = lib.resolve_app_dir(&a);
            if !root.is_dir()
                || !root.canonicalize().is_ok_and(|p| {
                    lib.path()
                        .join("steamapps/common")
                        .canonicalize()
                        .is_ok_and(|dir| p.starts_with(dir))
                })
            {
                continue;
            }
            let runner = mapping
                .get(&a.app_id)
                .or_else(|| mapping.get(&0))
                .and_then(|m| m.name.clone())
                .unwrap_or_default();
            let prefix = lib
                .path()
                .join(format!("steamapps/compatdata/{}/pfx", a.app_id));
            out.push(Game {
                root,
                name: a.name.unwrap_or(a.install_dir),
                launcher: "Steam".into(),
                runner,
                steam: Some(a.app_id),
                build: a.build_id,
                prefix: prefix.is_dir().then_some(prefix),
                exe: None,
            });
        }
    }
}
pub fn discover(manual: Vec<PathBuf>) -> Vec<Game> {
    let mut out = Vec::new();
    if let Some(base) = directories::BaseDirs::new() {
        let home = base.home_dir();
        for rel in [
            ".local/share/Steam",
            ".steam/steam",
            ".var/app/com.valvesoftware.Steam/.local/share/Steam",
            ".snap/steam/common/.local/share/Steam",
            "snap/steam/common/.local/share/Steam",
        ] {
            steam(&home.join(rel), &mut out)
        }
        other(home, &mut out);
    }
    out.extend(manual.into_iter().map(Game::folder));
    let mut seen = std::collections::BTreeSet::new();
    out.retain_mut(|g| {
        let Ok(root) = g.root.canonicalize() else {
            return false;
        };
        if !root.is_dir() || root.parent().is_none() {
            return false;
        }
        g.root = root;
        seen.insert(g.root.clone())
    });
    out.sort_by_key(|g| g.name.to_lowercase());
    out
}

#[derive(Default, Debug)]
pub struct Inventory {
    pub dlls: Vec<PathBuf>,
    pub protected: Vec<String>,
    pub mods: Vec<String>,
    pub incomplete: bool,
}
pub const NAMES: [&str; 3] = ["nvngx_dlss.dll", "nvngx_dlssd.dll", "nvngx_dlssg.dll"];
pub fn component(path: &Path) -> Option<usize> {
    NAMES
        .iter()
        .position(|n| path.file_name().is_some_and(|s| s.eq_ignore_ascii_case(n)))
}
pub fn inventory(root: &Path) -> Inventory {
    let mut inv = Inventory::default();
    let mut stack = vec![root.to_owned()];
    let mut remaining = 300_000;
    while let Some(dir) = stack.pop() {
        let Ok(iter) = fs::read_dir(dir) else {
            inv.incomplete = true;
            continue;
        };
        for entry in iter {
            if remaining == 0 {
                inv.incomplete = true;
                return inv;
            }
            remaining -= 1;
            let Ok(e) = entry else {
                inv.incomplete = true;
                continue;
            };
            let path = e.path();
            let name = e.file_name().to_string_lossy().to_ascii_lowercase();
            if [
                "easyanticheat",
                "battleye",
                "beservice",
                "beclient",
                "eac_launcher",
                "vgk.sys",
                "eaanticheat",
                "anticheatexpert",
                "equ8",
                "vanguard",
            ]
            .iter()
            .any(|m| name.starts_with(m))
                || name.ends_with("_be.exe")
            {
                inv.protected.push(name.clone())
            }
            let Ok(t) = e.file_type() else {
                inv.incomplete = true;
                continue;
            };
            if t.is_dir() {
                stack.push(path);
                continue;
            }
            if component(&path).is_some() {
                if t.is_file() {
                    inv.dlls.push(path)
                } else {
                    inv.incomplete = true
                }
            } else if name.starts_with("sl.")
                || name.starts_with("libnvidia-ngx-")
                || [
                    "optiscaler",
                    "dlssg_sm86",
                    "dlssg_to_fsr3",
                    "dlssg-open",
                    "dlss-enabler",
                    "mfgunlock",
                    "nvngx_dlssnr",
                    "dxgi.dll",
                    "version.dll",
                    "winmm.dll",
                ]
                .iter()
                .any(|s| name.contains(s))
            {
                inv.mods.push(name)
            }
        }
    }
    inv.dlls.sort();
    inv.mods.sort();
    inv.mods.dedup();
    inv
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn launcher_records() {
        let h = tempfile::tempdir().unwrap();
        let root = h.path();
        for (dir, file, data) in [
            (
                ".config/faugus-launcher",
                "games.json",
                r#"[{"path":"~/title","title":"F"}]"#,
            ),
            (
                ".config/heroic/gog_store",
                "installed.json",
                r#"{"games":[{"install_path":"~/title","title":"H"}]}"#,
            ),
            (
                ".config/lutris/games",
                "l.yml",
                "game:\n  exe: ~/title/play.exe",
            ),
            (
                ".local/share/bottles/bottles/test/programs",
                "program.yaml",
                "path: ~/title/play.exe",
            ),
            (
                ".local/share/applications",
                "demo.desktop",
                "Categories=Game;\nName=Demo\nPath=~/title",
            ),
        ] {
            fs::create_dir_all(root.join(dir)).unwrap();
            fs::write(root.join(dir).join(file), data).unwrap();
        }
        fs::create_dir(root.join("title")).unwrap();
        fs::write(root.join("title/play.exe"), "").unwrap();
        let mut found = Vec::new();
        other(root, &mut found);
        assert_eq!(found.len(), 5);
    }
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
}
#[test]
fn steam_manifest() {
    let t = tempfile::tempdir().unwrap();
    let dir = t.path().join("steamapps");
    fs::create_dir_all(dir.join("common/demo")).unwrap();
    fs::write(
        dir.join("appmanifest_42.acf"),
        r#""AppState" { "appid" "42" "name" "Game" "installdir" "demo" "buildid" "77" }"#,
    )
    .unwrap();
    let mut list = Vec::new();
    steam(t.path(), &mut list);
    assert_eq!(list[0].build, Some(77));
}
