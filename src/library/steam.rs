//! Steam libraries, compatibility tools and games added to Steam by hand.
use super::{
    Game, entries, folder_name, read_bytes, read_text, root,
    runner::{self, Runner, RunnerKind},
    vdf,
};
use crate::flatpak;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    os::unix::fs::MetadataExt,
    path::{Component, Path, PathBuf},
};

/// From `StateFlags` in the app manifest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SteamUpdate {
    /// Not a Steam game or no usable manifest.
    #[default]
    Unknown,
    Current,
    Pending,
    Running,
}
impl SteamUpdate {
    /// See https://github.com/lutris/lutris/blob/master/docs/steam.rst
    pub fn from_flags(flags: u64) -> Self {
        const INSTALLED: u64 = 4;
        // Update required, encrypted, files missing or corrupt, update paused.
        const PENDING: u64 = 2 | 8 | 32 | 128 | 512;
        // Update running or started, uninstalling, backup and everything from reconfiguring to stopping.
        const RUNNING: u64 = 256 | 1024 | 2048 | 4096 | 0xff_0000;
        if flags & RUNNING != 0 {
            Self::Running
        } else if flags & PENDING != 0 || flags & INSTALLED == 0 {
            Self::Pending
        } else {
            Self::Current
        }
    }
    pub fn blocks(self) -> bool {
        self >= Self::Pending
    }
    pub fn reason(self) -> Option<&'static str> {
        match self {
            Self::Pending => Some(
                "Steam hat für dieses Spiel ein Update vorgemerkt. Erst in Steam aktualisieren, dann Dateien wechseln.",
            ),
            Self::Running => {
                Some("Steam ändert gerade die Dateien dieses Spiels. Warten, bis Steam fertig ist.")
            }
            _ => None,
        }
    }
}

/// How Steam itself was installed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Package {
    #[default]
    Native,
    Flatpak,
    Snap,
}
impl Package {
    pub fn title(self) -> &'static str {
        match self {
            Self::Native => "Steam",
            Self::Flatpak => "Steam (Flatpak)",
            Self::Snap => "Steam (Snap)",
        }
    }
}
/// Where Steam may be, relative to the home folder.
pub const FOLDERS: [(&str, Package); 5] = [
    (".local/share/Steam", Package::Native),
    (".steam/steam", Package::Native),
    (
        ".var/app/com.valvesoftware.Steam/.local/share/Steam",
        Package::Flatpak,
    ),
    (".snap/steam/common/.local/share/Steam", Package::Snap),
    ("snap/steam/common/.local/share/Steam", Package::Snap),
];
/// A Steam installation and how it names a game.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Steam {
    pub dir: PathBuf,
    pub package: Package,
    pub app: u32,
    /// The game was added by hand.
    pub added: bool,
}

#[derive(Default)]
pub struct Installed {
    /// Build of each app whose manifest names the folder. Empty if there is no such manifest.
    pub builds: BTreeMap<u32, u64>,
    pub update: SteamUpdate,
    pub prefixes: Vec<PathBuf>,
}
impl Installed {
    fn read(&mut self, steamapps: &Path, folder: &str) {
        for file in entries(steamapps) {
            let name = folder_name(&file);
            let Some(id) = name
                .strip_prefix("appmanifest_")
                .and_then(|s| s.strip_suffix(".acf"))
                .and_then(|s| s.parse().ok())
            else {
                continue;
            };
            let Some(text) = read_text(&file, 4 << 20) else {
                continue;
            };
            let all = vdf::fields(&text);
            let get = |key: &str| {
                all.iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case(key))
                    .map(|(_, v)| v)
            };
            if !get("installdir").is_some_and(|d| d.to_lowercase() == folder.to_lowercase()) {
                continue;
            }
            let build = get("buildid").and_then(|v| v.parse().ok());
            self.builds.insert(id, build.unwrap_or_default());
            if let Some(flags) = get("StateFlags").and_then(|v| v.parse().ok()) {
                self.update = self.update.max(SteamUpdate::from_flags(flags))
            }
            let prefix = steamapps.join(format!("compatdata/{id}/pfx"));
            if prefix.is_dir() {
                self.prefixes.push(prefix)
            }
        }
    }
}
/// Libraries of one Steam installation, with the paths they have here.
fn libraries(steam: &Path, package: Package, home: &Path) -> Vec<PathBuf> {
    let mut libs: Vec<_> = steamlocate::SteamDir::from_dir(steam)
        .and_then(|s| s.library_paths())
        .unwrap_or_default()
        .into_iter()
        .map(|p| match package {
            // Steam writes down the paths that it sees itself.
            Package::Flatpak => flatpak::outside(home, &p),
            _ => p,
        })
        .filter(|p| p.join("steamapps").is_dir())
        .collect();
    if libs.is_empty() {
        libs.push(steam.into())
    }
    libs
}
/// The entries in `steamapps/common` of all libraries that lead to one of these folders, even
/// through links: the folder, the `steamapps` folder and the name of the entry.
fn linked(folders: &[&Path], home: &Path) -> Vec<(PathBuf, PathBuf, String)> {
    let id = |p: &Path| p.metadata().ok().map(|m| (m.dev(), m.ino()));
    let known: Vec<_> = folders.iter().filter_map(|p| Some((*p, id(p)?))).collect();
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for (rel, package) in FOLDERS {
        let Ok(steam) = home.join(rel).canonicalize() else {
            continue;
        };
        for lib in libraries(&steam, package, home) {
            let steamapps = lib.join("steamapps");
            if known.is_empty() || !steamapps.canonicalize().is_ok_and(|p| seen.insert(p)) {
                continue;
            }
            for entry in entries(&steamapps.join("common")) {
                let Some(found) = id(&entry) else { continue };
                if let Some((folder, _)) = known.iter().find(|(_, own)| *own == found) {
                    let name = folder_name(&entry);
                    out.push((folder.to_path_buf(), steamapps.clone(), name))
                }
            }
        }
    }
    out
}
fn direct(root: &Path) -> Option<(&Path, String)> {
    let common = root.parent()?;
    let steamapps = common.parent()?;
    (common.file_name()?.eq_ignore_ascii_case("common")
        && steamapps.file_name()?.eq_ignore_ascii_case("steamapps"))
    .then(|| (steamapps, folder_name(root)))
}
/// The game folder around `start` if a library only links to it.
pub fn linked_root(start: &Path, home: &Path) -> Option<PathBuf> {
    let own = start.ancestors().take_while(|p| !root::hard(p, home));
    let own: Vec<_> = own.collect();
    if own.iter().any(|p| direct(p).is_some()) {
        return None;
    }
    linked(&own, home).into_iter().next().map(|(root, ..)| root)
}
/// Reads the current manifests for a game folder. `None` if it is in no Steam library.
pub fn installed(root: &Path, home: &Path) -> Option<Installed> {
    let mut out = Installed::default();
    let own = direct(root);
    if let Some((steamapps, name)) = &own {
        out.read(steamapps, name);
    }
    if !out.builds.is_empty() {
        return Some(out);
    }
    let links = linked(&[root], home);
    for (_, steamapps, name) in &links {
        out.read(steamapps, name)
    }
    (own.is_some() || !links.is_empty()).then_some(out)
}

/// Runtimes and tools that Steam installs next to the games.
fn tool(id: u32, name: &str, dir: &Path) -> bool {
    const IDS: &[u32] = &[
        228980,  // Steamworks Common Redistributables
        250820,  // SteamVR
        1070560, // Steam Linux Runtime 1.0
        1161040, // Proton BattlEye Runtime
        1391110, // Steam Linux Runtime 2.0
        1493710, // Proton Experimental
        1628350, // Steam Linux Runtime 3.0
        1826330, // Proton EasyAntiCheat Runtime
        2180100, // Proton Hotfix
    ];
    let n = name.to_lowercase();
    IDS.contains(&id)
        || dir.join("toolmanifest.vdf").is_file()
        || n.starts_with("steam linux runtime")
        || n.starts_with("steamworks common")
        || n.starts_with("steamworks shared")
        || runner::steam_name(name).is_some()
        || ["proton battleye runtime", "proton easyanticheat runtime"].contains(&n.as_str())
}

/// Compatibility tools by the name that Steam stores for a game.
struct Tools(Vec<(String, PathBuf)>);
impl Tools {
    fn new(steam: &Path, libraries: &[PathBuf]) -> Self {
        let mut all = runner::custom_tools(steam);
        for lib in libraries {
            for dir in entries(&lib.join("steamapps/common")) {
                if let Some(name) = runner::steam_name(&folder_name(&dir))
                    && dir.join("proton").is_file()
                {
                    all.push((name, dir))
                }
            }
        }
        Self(all)
    }
    fn describe(&self, name: &str) -> Runner {
        let path = self
            .0
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, p)| p.clone());
        runner::describe(name, path, false)
    }
}
/// The build that last used a prefix. Proton writes its own paths into `config_info`.
fn last_used(compat: &Path, see: &dyn Fn(&Path) -> PathBuf) -> Option<Runner> {
    let text = read_text(&compat.join("config_info"), 1 << 16)?;
    let path = text
        .lines()
        .filter(|l| l.starts_with('/'))
        .flat_map(|l| Path::new(l).ancestors())
        .map(see)
        .find(|p| p.join("proton").is_file())?;
    Some(runner::describe(&folder_name(&path), Some(path), true))
}
/// Without a Windows program at the top a `.x86_64` or `.sh` file marks a native game.
fn native(root: &Path) -> bool {
    let has = |ext: &[&str]| {
        entries(root).take(5000).any(|p| {
            p.extension()
                .is_some_and(|e| ext.iter().any(|x| e.eq_ignore_ascii_case(x)))
        })
    };
    has(&["x86_64", "x86", "sh"]) && !has(&["exe"])
}
fn runner_for(
    app: u32,
    root: &Path,
    compat: &Path,
    mapping: &HashMap<u32, steamlocate::CompatTool>,
    tools: &Tools,
    see: &dyn Fn(&Path) -> PathBuf,
) -> Runner {
    let mapped = |id| {
        mapping
            .get(&id)
            .and_then(|m| m.name.as_deref())
            .filter(|n| !n.is_empty())
    };
    let mut found = if let Some(name) = mapped(app) {
        tools.describe(name)
    } else if native(root) {
        Runner::native()
    } else if let Some(used) = last_used(compat, see) {
        used
    } else {
        mapped(0).map(|n| tools.describe(n)).unwrap_or_default()
    };
    if found.kind != RunnerKind::Native {
        found.prefix_version = read_text(&compat.join("version"), 4096)
            .map(|s| s.trim().into())
            .unwrap_or_default()
    }
    found
}

pub fn games(steam: &Path, package: Package, home: &Path, out: &mut Vec<Game>) {
    let Ok(s) = steamlocate::SteamDir::from_dir(steam) else {
        return;
    };
    let owner = |app, added| {
        vec![Steam {
            dir: steam.to_owned(),
            package,
            app,
            added,
        }]
    };
    let mapping = s.compat_tool_mapping().unwrap_or_default();
    // Steam writes down the paths that it sees itself.
    let see = |path: &Path| match package {
        Package::Flatpak => flatpak::outside(home, path),
        _ => path.to_owned(),
    };
    let folders = libraries(steam, package, home);
    let libs: Vec<_> = folders
        .iter()
        .filter_map(|p| steamlocate::Library::from_dir(p).ok())
        .collect();
    let tools = Tools::new(steam, &folders);
    for lib in libs {
        for id in lib.app_ids() {
            let manifest = lib.path().join(format!("steamapps/appmanifest_{id}.acf"));
            if !manifest.is_file() {
                continue;
            }
            let Some(Ok(a)) = lib.app(*id) else { continue };
            let root = lib.resolve_app_dir(&a);
            let plain = matches!(
                Path::new(&a.install_dir).components().collect::<Vec<_>>()[..],
                [Component::Normal(_)]
            );
            // The entry itself may be a link to another place, but not to a folder of many things.
            let own = root.canonicalize().is_ok_and(|p| {
                let common = lib.path().join("steamapps/common").canonicalize();
                common.is_ok_and(|dir| p != dir && (plain || p.starts_with(&dir)))
                    && !root::hard(&p, home)
            });
            if !root.is_dir() || !own {
                continue;
            }
            let name = a.name.unwrap_or(a.install_dir);
            if tool(a.app_id, &name, &root) {
                continue;
            }
            let compat = lib
                .path()
                .join(format!("steamapps/compatdata/{}", a.app_id));
            let info = runner_for(a.app_id, &root, &compat, &mapping, &tools, &see);
            let prefix = compat.join("pfx");
            out.push(Game {
                root,
                name,
                launcher: package.title().into(),
                runner: info.label(),
                runner_info: info,
                steam: Some(a.app_id),
                steams: owner(a.app_id, false),
                build: a.build_id,
                prefix: prefix.is_dir().then_some(prefix),
                update: a
                    .state_flags
                    .map(|f| SteamUpdate::from_flags(f.0))
                    .unwrap_or_default(),
                ..Default::default()
            });
        }
    }
    for user in entries(&steam.join("userdata")) {
        let Some(data) = read_bytes(&user.join("config/shortcuts.vdf"), 16 << 20) else {
            continue;
        };
        for s in vdf::shortcuts(&data) {
            // Launchers such as Heroic add themselves here. Their games are read from their own files.
            let exe = PathBuf::from(s.exe.trim().trim_matches('"'));
            if !exe.is_absolute() || ["/usr", "/bin", "/app"].iter().any(|p| exe.starts_with(p)) {
                continue;
            }
            let exe = see(&exe);
            let Some((root, uncertain)) = root::from_exe(&exe, home) else {
                continue;
            };
            let compat = steam.join(format!("steamapps/compatdata/{}", s.id));
            let info = runner_for(s.id, &root, &compat, &mapping, &tools, &see);
            let prefix = compat.join("pfx");
            let name = if s.name.trim().is_empty() {
                folder_name(&root)
            } else {
                s.name
            };
            out.push(Game {
                root,
                name,
                launcher: format!("{} (hinzugefügt)", package.title()),
                runner: info.label(),
                runner_info: info,
                shortcut: Some(s.id),
                steams: owner(s.id, true),
                prefix: prefix.is_dir().then_some(prefix),
                exe: Some(exe),
                root_uncertain: uncertain,
                ..Default::default()
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    fn write(p: PathBuf, text: impl AsRef<[u8]>) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap()
    }
    fn manifest(steam: &Path, id: u32, name: &str, extra: &str) -> PathBuf {
        write(
            steam.join(format!("steamapps/appmanifest_{id}.acf")),
            format!(
                r#""AppState" {{ "appid" "{id}" "name" "{name}" "installdir" "{name}" {extra} }}"#
            ),
        );
        let dir = steam.join("steamapps/common").join(name);
        fs::create_dir_all(&dir).unwrap();
        dir
    }
    fn list(steam: &Path) -> Vec<Game> {
        let mut out = Vec::new();
        games(steam, Package::Native, steam.parent().unwrap(), &mut out);
        out.sort_by_key(|g| g.name.clone());
        out
    }
    #[test]
    fn manifest_build_and_state() {
        let t = tempfile::tempdir().unwrap();
        let s = t.path().join("Steam");
        manifest(&s, 42, "Demo", r#""buildid" "77" "StateFlags" "6""#);
        manifest(&s, 43, "Fertig", r#""StateFlags" "4""#);
        write(
            s.join("steamapps/appmanifest_44.acf"),
            "\"AppState\" { \"appid\" \"4",
        );
        write(s.join("steamapps/appmanifest_45.acf"), [0xff, 0, 1]);
        let all = list(&s);
        assert_eq!(all.len(), 2);
        assert_eq!(
            (all[0].build, all[0].update),
            (Some(77), SteamUpdate::Pending)
        );
        assert_eq!(all[1].update, SteamUpdate::Current);
    }
    #[test]
    fn state_flags() {
        use SteamUpdate::*;
        for (flags, state) in [
            (4, Current),
            (4 | 64, Current),
            (0, Pending),
            (6, Pending),
            (4 | 128, Pending),
            (4 | 512, Pending),
            (1026, Running),
            (4 | 256, Running),
            (4 | (1 << 20), Running),
            (4 | (1 << 23), Running),
        ] {
            assert_eq!(SteamUpdate::from_flags(flags), state, "{flags}")
        }
        assert!(!Unknown.blocks() && !Current.blocks() && Pending.blocks() && Running.blocks());
    }
    #[test]
    fn tools_are_no_games() {
        let t = tempfile::tempdir().unwrap();
        let s = t.path().join("Steam");
        for (id, name) in [
            (228980, "Steamworks Shared"),
            (1628350, "Steam Linux Runtime 3.0 (sniper)"),
            (9_000_001, "Steam Linux Runtime 5.0"),
            (9_000_002, "Proton 12.0"),
            (1493710, "Proton - Experimental"),
            (1161040, "Proton BattlEye Runtime"),
            (9_000_003, "Umbenannt"),
            (9_000_004, "Proton Pulse"),
        ] {
            manifest(&s, id, name, "");
        }
        write(s.join("steamapps/common/Umbenannt/toolmanifest.vdf"), "");
        let names: Vec<_> = list(&s).into_iter().map(|g| g.name).collect();
        assert_eq!(names, ["Proton Pulse"]);
    }
    #[test]
    fn runner_from_mapping_prefix_and_files() {
        let t = tempfile::tempdir().unwrap();
        let s = t.path().join("Steam");
        for (i, name) in ["A", "B", "C", "D", "E"].iter().enumerate() {
            manifest(&s, 10 + i as u32, name, "");
        }
        write(
            s.join("config/config.vdf"),
            r#""InstallConfigStore" { "Software" { "Valve" { "Steam" { "CompatToolMapping" {
              "0" { "name" "proton_experimental" "config" "" "priority" "75" }
              "10" { "name" "GE-Proton11-20" "config" "" "priority" "250" }
              "11" { "name" "proton_9" "config" "" "priority" "250" } } } } } }"#,
        );
        let ge = s.join("compatibilitytools.d/GE");
        write(
            ge.join("compatibilitytool.vdf"),
            r#""compatibilitytools" { "compat_tools" { "GE-Proton11-20" { "install_path" "." } } }"#,
        );
        write(ge.join("version"), "1765000000 GE-Proton11-20");
        let valve = s.join("steamapps/common/Proton 9.0 (Beta)");
        write(valve.join("proton"), "");
        write(valve.join("version"), "1734000000 proton-9.0-4");
        let compat = s.join("steamapps/compatdata/12");
        write(compat.join("version"), "11.0-100\n");
        write(
            compat.join("config_info"),
            format!("11.0-100\n{}/files/share/fonts/\n", valve.display()),
        );
        fs::create_dir(compat.join("pfx")).unwrap();
        write(s.join("steamapps/common/D/start.x86_64"), "");
        let all = list(&s);
        let kinds: Vec<_> = all.iter().map(|g| g.runner_info.kind).collect();
        use RunnerKind::*;
        assert_eq!(
            kinds,
            [GeProton, ValveProton, ValveProton, Native, ValveProton]
        );
        assert_eq!(all[0].runner_info.version, "GE-Proton11-20");
        assert_eq!(all[0].runner_info.path.as_deref(), Some(ge.as_path()));
        assert_eq!(all[1].runner_info.version, "proton-9.0-4");
        assert_eq!(all[2].runner_info.path.as_deref(), Some(valve.as_path()));
        assert_eq!(all[2].runner_info.prefix_version, "11.0-100");
        assert_eq!(all[2].prefix.as_deref(), Some(compat.join("pfx").as_path()));
        assert_eq!(all[4].runner, "proton_experimental");
    }
    #[test]
    fn non_steam_games() {
        let t = tempfile::tempdir().unwrap();
        let home = t.path().canonicalize().unwrap();
        let s = home.join("Steam");
        fs::create_dir_all(s.join("steamapps")).unwrap();
        let exe = home.join("Games/Mein Spiel/bin/x64/spiel.exe");
        write(exe.clone(), "");
        let quoted = format!("\"{}\"", exe.display());
        write(
            s.join("userdata/1/config/shortcuts.vdf"),
            vdf::sample(&[
                (3_000_000_000, "Mein Titel", &quoted, ""),
                (1, "Heroic", "/usr/bin/heroic", ""),
                (2, "Flatpak", "flatpak", ""),
                (3, "Weg", "/gibt/es/nicht.exe", ""),
            ]),
        );
        write(s.join("userdata/2/config/shortcuts.vdf"), "kaputt");
        let all = list(&s);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].name, "Mein Titel");
        assert_eq!(all[0].root, home.join("Games/Mein Spiel"));
        assert_eq!((all[0].shortcut, all[0].steam), (Some(3_000_000_000), None));
        assert!(!all[0].root_uncertain);
    }
    #[test]
    fn flatpak_steam_names_paths_of_its_sandbox() {
        let t = tempfile::tempdir().unwrap();
        let home = t.path().canonicalize().unwrap();
        let inside = home.join(".local/share/Steam");
        let s = flatpak::private(&home).join(".local/share/Steam");
        let disk = home.join("disk");
        // Another Steam without a sandbox has the same path outside.
        manifest(&inside, 9, "Fremd", "");
        manifest(&s, 1, "Eins", "");
        manifest(&disk, 2, "Zwei", "");
        write(
            s.join("steamapps/libraryfolders.vdf"),
            format!(
                r#""libraryfolders" {{ "0" {{ "path" "{}" }} "1" {{ "path" "{}" }} }}"#,
                inside.display(),
                disk.display()
            ),
        );
        let proton = "steamapps/common/Proton 9.0 (Beta)";
        write(s.join(proton).join("proton"), "");
        write(
            s.join("steamapps/compatdata/1/config_info"),
            format!("x\n{}/files/share/fonts/\n", inside.join(proton).display()),
        );
        let exe = flatpak::private(&home).join("Games/Drei/drei.exe");
        write(exe.clone(), "");
        let named = format!("\"{}\"", home.join("Games/Drei/drei.exe").display());
        write(
            s.join("userdata/1/config/shortcuts.vdf"),
            vdf::sample(&[(7, "Drei", &named, "")]),
        );
        let mut all = Vec::new();
        games(&s, Package::Flatpak, &home, &mut all);
        let names: Vec<_> = all.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names, ["Eins", "Zwei", "Drei"]);
        assert_eq!(all[0].root, s.join("steamapps/common/Eins"));
        assert_eq!(all[0].runner_info.path, Some(s.join(proton)));
        assert_eq!(all[2].exe, Some(exe));
        assert!(all.iter().all(|g| g.sandboxed()));
        assert_eq!(all[0].launcher, "Steam (Flatpak)");

        // A library that both use belongs to both.
        write(
            inside.join("steamapps/libraryfolders.vdf"),
            format!(
                r#""libraryfolders" {{ "1" {{ "path" "{}" }} }}"#,
                disk.display()
            ),
        );
        games(&inside, Package::Native, &home, &mut all);
        let all = crate::library::unique(all);
        assert_eq!(all.len(), 3);
        let two = all.iter().find(|g| g.name == "Zwei").unwrap();
        assert_eq!(two.steams.len(), 2);
        assert!(!two.sandboxed());
    }
}
