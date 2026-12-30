//! Read-only search of a game folder for DLSS files and signs of an anti-cheat.
use super::{
    Family, anticheat, component, family, root,
    steam::{self, SteamUpdate},
};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

const LIMIT: usize = 500_000;
/// Most findings listed per kind.
pub const SHOWN: usize = 50;

/// One file or folder together with a German sentence that explains why it matters.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub path: PathBuf,
    pub text: String,
}
/// Why a part of the folder was not searched.
#[derive(Clone, Copy)]
enum Gap {
    Missing,
    Unreadable,
    TooMany,
    LinkedFolder,
    LinkedFile,
    NoManifest,
}
impl Gap {
    /// What is wrong and what helps.
    fn text(self) -> (&'static str, &'static str) {
        match self {
            Self::Missing => (
                "Ordner fehlt",
                "Lösung: Das Laufwerk mit dem Spiel einhängen. Ist das Spiel umgezogen oder deinstalliert, unter „Spiele“ neu suchen.",
            ),
            Self::Unreadable => (
                "Nicht lesbar",
                "Lösung: Im Dateimanager die Zugriffsrechte prüfen. Dein Benutzer muss den Ordner öffnen und seine Dateien lesen dürfen. Danach „Neu prüfen“ wählen.",
            ),
            Self::TooMany => (
                "Zu viele Dateien, die Suche wurde abgebrochen bei",
                "Lösung: Unter „Spiele“ nur den Ordner dieses einen Spiels hinzufügen, nicht einen Ordner mit mehreren Spielen.",
            ),
            Self::LinkedFolder => (
                "Verknüpfter Ordner führt aus dem Spiel heraus und wurde nicht geprüft",
                "Lösung: Die Verknüpfung entfernen und den Ordner selbst in das Spiel legen. Danach „Neu prüfen“ wählen.",
            ),
            Self::LinkedFile => (
                "DLSS-Datei ist eine Verknüpfung oder Sonderdatei",
                "Lösung: An dieser Stelle muss die Datei selbst liegen. Meist genügt es, die Verknüpfung zu löschen und im Launcher die Spieldateien prüfen zu lassen.",
            ),
            Self::NoManifest => (
                "Der Ordner liegt in einer Steam-Bibliothek, aber Steam führt dafür kein Spiel. Ob es geschützt ist oder gerade aktualisiert wird, ist deshalb unklar",
                "Lösung: In Steam nachsehen, ob das Spiel installiert ist, und Steam einmal ganz neu starten. Danach „Neu prüfen“ wählen. Gehört das Spiel nicht zu Steam, seinen Ordner aus „steamapps/common“ herausnehmen.",
            ),
        }
    }
}
#[derive(Default, Debug)]
pub struct Inventory {
    /// Files the manager can swap.
    pub dlls: Vec<PathBuf>,
    /// NVIDIA files that are only shown: `nvngx_dlssnr.dll` and unknown or linked `sl.*.dll`.
    /// `catalog::describe` adds the texts.
    pub extras: Vec<Finding>,
    /// One entry per anti-cheat system. Not empty means that nothing may be changed.
    pub protected: Vec<String>,
    pub mods: Vec<String>,
    /// Something was not searched. The game must not be treated as unprotected.
    pub incomplete: bool,
    /// What triggered `protected`.
    pub blocked_by: Vec<Finding>,
    /// What triggered `incomplete`.
    pub incomplete_by: Vec<Finding>,
    /// Hints that do not block, for example VAC.
    pub notes: Vec<String>,
    pub update: SteamUpdate,
    /// Steam's numbers of the game and the installed builds.
    pub steam: BTreeMap<u32, u64>,
    /// Swaps from another folder that may belong here. Filled by `confirm::inventory`.
    pub moved: Vec<crate::swap::Moved>,
    /// Most likely installation folder. May lie above the searched folder.
    pub game_root: PathBuf,
    /// `game_root` is a guess. The surrounding folders were searched as well.
    pub root_uncertain: bool,
}
impl Inventory {
    /// Reasons against changing files, ready for display.
    pub fn reasons(&self) -> Vec<String> {
        self.blocked_by
            .iter()
            .chain(&self.incomplete_by)
            .map(|f| f.text.clone())
            .chain(self.update.reason().map(String::from))
            .collect()
    }
    /// What the user can do instead of changing files.
    pub fn advice(&self) -> Option<&'static str> {
        (!self.protected.is_empty()).then_some(anticheat::ADVICE)
    }
    fn block(&mut self, vendor: &str, path: &Path, text: String) {
        if !self.protected.iter().any(|v| v == vendor) {
            self.protected.push(vendor.into())
        }
        if self.blocked_by.len() < SHOWN {
            self.blocked_by.push(Finding {
                path: path.into(),
                text,
            })
        }
    }
    /// Names the place, and at the first one of its kind also the way out.
    fn gap(&mut self, path: &Path, gap: Gap) {
        self.incomplete = true;
        if self.incomplete_by.len() < SHOWN {
            let (what, fix) = gap.text();
            let mut text = format!("Unvollständige Prüfung. {what}: {}", path.display());
            if !self.incomplete_by.iter().any(|f| f.text.ends_with(fix)) {
                text += &format!("\n{fix}")
            }
            self.incomplete_by.push(Finding {
                path: path.into(),
                text,
            })
        }
    }
    fn marker(&mut self, path: &Path, name: &str, dir: bool, file: bool, place: &str) {
        let rule = dir
            .then(|| anticheat::folder(name))
            .flatten()
            .or_else(|| file.then(|| anticheat::file(name)).flatten());
        if let Some(rule) = rule {
            let what = if dir && !file { "Ordner" } else { "Datei" };
            self.block(
                &rule.vendor,
                path,
                format!("{} erkannt. {what}{place}: {}", rule.vendor, path.display()),
            )
        }
    }
    /// Checks the entries of one folder without its subfolders.
    fn shallow(&mut self, dir: &Path, place: &str) {
        for e in fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .take(20_000)
        {
            let Ok(t) = e.file_type() else { continue };
            let name = e.file_name().to_string_lossy().to_lowercase();
            self.marker(&e.path(), &name, !t.is_file(), !t.is_dir(), place)
        }
    }
}

/// Wine links drives and user folders to places outside the game. No game files are behind them.
fn wine_link(path: &Path) -> bool {
    let mut parts = path.iter().rev().skip(1).map(|s| s.to_string_lossy());
    if path
        .parent()
        .is_some_and(|p| p.ends_with("dosdevices") && p.with_file_name("drive_c").is_dir())
    {
        return true;
    }
    let mut last = parts.next();
    for part in parts {
        if part == "drive_c" {
            return last.is_some_and(|s| s == "users");
        }
        last = Some(part)
    }
    false
}

struct Walk<'a> {
    inv: &'a mut Inventory,
    game: &'a Path,
    region: &'a Path,
    limit: usize,
}
impl Walk<'_> {
    fn inside(&self, target: &Path) -> bool {
        target.starts_with(self.game) || target.starts_with(self.region)
    }
    /// `skip` is a folder that was already searched.
    fn run(&mut self, base: &Path, skip: Option<&Path>) {
        let own = skip.is_none();
        let place = if own {
            ""
        } else {
            " außerhalb des gewählten Ordners"
        };
        let mut remaining = self.limit;
        let mut stack = vec![base.to_owned()];
        while let Some(dir) = stack.pop() {
            let iter = match fs::read_dir(&dir) {
                Ok(iter) => iter,
                Err(e) => {
                    let missing = e.kind() == std::io::ErrorKind::NotFound;
                    let gap = if missing {
                        Gap::Missing
                    } else {
                        Gap::Unreadable
                    };
                    self.inv.gap(&dir, gap);
                    continue;
                }
            };
            for entry in iter {
                if remaining == 0 {
                    self.inv.gap(&dir, Gap::TooMany);
                    return;
                }
                remaining -= 1;
                let Ok(e) = entry else {
                    self.inv.gap(&dir, Gap::Unreadable);
                    continue;
                };
                let path = e.path();
                let Ok(t) = e.file_type() else {
                    self.inv.gap(&path, Gap::Unreadable);
                    continue;
                };
                let name = e.file_name().to_string_lossy().to_lowercase();
                self.inv
                    .marker(&path, &name, !t.is_file(), !t.is_dir(), place);
                if t.is_dir() {
                    if skip != Some(path.as_path()) {
                        stack.push(path)
                    }
                    continue;
                }
                let linked_dir = t.is_symlink() && path.is_dir();
                if linked_dir {
                    // Folders inside the searched area are visited under their real path, once.
                    let known = path.canonicalize().is_ok_and(|p| self.inside(&p));
                    if !known && !wine_link(&path) {
                        self.inv.gap(&path, Gap::LinkedFolder)
                    }
                }
                if own && !linked_dir {
                    self.dlss(path, name, t.is_file())
                }
            }
        }
    }
    fn dlss(&mut self, path: PathBuf, name: String, regular: bool) {
        let known = component(&path);
        if known.is_some() && regular {
            self.inv.dlls.push(path)
        } else if known.is_some_and(|k| family(k) == Family::Dlss) {
            self.inv.gap(&path, Gap::LinkedFile)
        } else if name == "nvngx_dlssnr.dll" || name.starts_with("sl.") && name.ends_with(".dll") {
            self.inv.mods.push(name);
            self.inv.extras.push(Finding {
                path,
                text: String::new(),
            })
        } else if name.starts_with("libnvidia-ngx-")
            || name.starts_with("sl.")
            || ["dxgi.dll", "version.dll", "winmm.dll"].contains(&name.as_str())
            || [
                "optiscaler",
                "dlssg_sm86",
                "dlssg_to_fsr3",
                "dlssg-open",
                "dlss-enabler",
                "mfgunlock",
                "nvngx_dlssnr",
            ]
            .iter()
            .any(|s| name.contains(s))
        {
            self.inv.mods.push(name)
        }
    }
}

/// Searches the folder and everything that probably belongs to the same installation.
pub fn inventory(root: &Path) -> Inventory {
    scan(root, &root::home(), false, LIMIT)
}
/// Like `inventory`, after the user confirmed that `root` is the complete game folder.
/// Only then a guessed surrounding folder is left out.
pub fn inventory_confirmed(root: &Path) -> Inventory {
    scan(root, &root::home(), true, LIMIT)
}
pub(super) fn scan(game: &Path, home: &Path, confirmed: bool, limit: usize) -> Inventory {
    let mut inv = Inventory::default();
    let place = root::locate(game, home);
    let game = game.canonicalize().unwrap_or_else(|_| game.into());
    let game = game.as_path();
    let region = if confirmed && !place.certain {
        game
    } else {
        &place.region
    };
    let mut walk = Walk {
        inv: &mut inv,
        game,
        region,
        limit,
    };
    walk.run(game, None);
    if region != game && game.starts_with(region) {
        walk.run(region, Some(game))
    }
    if let Some(above) = &place.above {
        inv.shallow(above, " direkt über dem Spielordner")
    }
    if let Some(info) = steam::installed(&place.root, home) {
        inv.update = info.update;
        if info.builds.is_empty() {
            inv.gap(&place.root, Gap::NoManifest)
        }
        for id in info.builds.keys() {
            for (vendor, note) in anticheat::app(*id) {
                match note {
                    Some(rule) => inv.notes.push(format!("{}: {}", rule.vendor, rule.text)),
                    None => inv.block(vendor, &place.root, format!(
                        "{vendor} laut der Spieleliste von AreWeAntiCheatYet (Steam {id}). Auch ohne passende Dateien im Ordner gilt das Spiel als geschützt."
                    )),
                }
            }
        }
        for prefix in info.prefixes {
            for dir in [
                "Program Files",
                "Program Files (x86)",
                "Program Files (x86)/Common Files",
                "ProgramData",
                "windows/system32/drivers",
            ] {
                inv.shallow(&prefix.join("drive_c").join(dir), " im Proton-Prefix")
            }
        }
        inv.steam = info.builds
    }
    inv.root_uncertain = !place.certain && !confirmed;
    inv.game_root = place.root;
    inv.dlls.sort();
    inv.extras.sort_by(|a, b| a.path.cmp(&b.path));
    inv.mods.sort();
    inv.mods.dedup();
    inv.notes.dedup();
    inv
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::NAMES;
    use std::os::unix::fs::symlink;
    struct Home(tempfile::TempDir);
    impl Home {
        fn new() -> Self {
            Self(tempfile::tempdir().unwrap())
        }
        fn path(&self) -> PathBuf {
            self.0.path().canonicalize().unwrap()
        }
        fn dir(&self, rel: &str) -> PathBuf {
            let p = self.path().join(rel);
            fs::create_dir_all(&p).unwrap();
            p
        }
        fn file(&self, rel: &str) -> PathBuf {
            let p = self.path().join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, "").unwrap();
            p
        }
        fn scan(&self, rel: &str) -> Inventory {
            scan(&self.path().join(rel), &self.path(), false, LIMIT)
        }
    }

    #[test]
    fn every_marker_blocks_and_near_misses_do_not() {
        for rule in anticheat::all() {
            let (files, folders) = rule.samples();
            for name in files {
                let h = Home::new();
                h.file(&format!("Games/T/sub/{}", name.to_uppercase()));
                assert_eq!(
                    h.scan("Games/T").protected,
                    [rule.vendor.as_str()],
                    "{name}"
                );
                let h = Home::new();
                h.file(&format!("Games/T/x{name}x"));
                h.dir(&format!("Games/T/{name}.d"));
                assert!(h.scan("Games/T").protected.is_empty(), "{name}");
            }
            for name in folders {
                let h = Home::new();
                h.dir(&format!("Games/T/sub/{}", name.to_uppercase()));
                assert_eq!(
                    h.scan("Games/T").protected,
                    [rule.vendor.as_str()],
                    "{name}"
                );
                let h = Home::new();
                h.file(&format!("Games/T/{name}_Music.pak"));
                h.dir(&format!("Games/T/x{name}"));
                let inv = h.scan("Games/T");
                // Unmistakable product names also match with a suffix.
                assert!(
                    inv.protected.is_empty()
                        || anticheat::file(&format!("{name}_music.pak")).is_some(),
                    "{name}"
                );
            }
        }
        let h = Home::new();
        h.file("Games/T/Vanguard_Music.pak");
        let inv = h.scan("Games/T");
        assert!(inv.protected.is_empty() && !inv.incomplete);
    }
    #[test]
    fn markers_above_the_program_folder() {
        for start in ["T/bin/x64", "T/P/Binaries/Win64", "T/Game", "T/a/b/c"] {
            let h = Home::new();
            h.dir(&format!("Games/{start}"));
            h.dir("Games/T/EasyAntiCheat");
            h.dir("Games/Anderes/BattlEye");
            let inv = h.scan(&format!("Games/{start}"));
            assert_eq!(inv.protected, ["Easy Anti-Cheat"], "{start}");
            assert!(inv.blocked_by[0].path.ends_with("T/EasyAntiCheat"));
            assert!(inv.reasons()[0].contains("außerhalb"));
            assert!(inv.advice().unwrap().contains("Grafikmenü"));
        }
    }
    #[test]
    fn neighbours_in_a_library_do_not_count() {
        let h = Home::new();
        h.dir("Games/T/bin");
        h.dir("Games/Anderes/BattlEye");
        h.dir("BattlEye");
        let inv = h.scan("Games/T");
        assert!(inv.protected.is_empty() && !inv.incomplete && !inv.root_uncertain);
        h.dir("Games/EasyAntiCheat");
        assert_eq!(h.scan("Games/T").protected.len(), 1);
    }
    #[test]
    fn guessed_root_is_visible_and_can_be_confirmed() {
        let h = Home::new();
        let game = h.dir("sammlung/T");
        h.dir("sammlung/U/BattlEye");
        let inv = h.scan("sammlung/T");
        assert!(inv.root_uncertain);
        assert_eq!(inv.protected, ["BattlEye"]);
        let inv = scan(&game, &h.path(), true, LIMIT);
        assert!(inv.protected.is_empty() && !inv.incomplete);
        h.dir("sammlung/T/BattlEye");
        assert_eq!(scan(&game, &h.path(), true, LIMIT).protected.len(), 1);
    }
    #[test]
    fn links_loops_and_special_files() {
        let h = Home::new();
        let game = h.dir("Games/T");
        h.dir("Games/T/daten/tief");
        symlink(&game, game.join("daten/tief/schleife")).unwrap();
        symlink("..", game.join("daten/hoch")).unwrap();
        symlink("fehlt", game.join("kaputt")).unwrap();
        let _socket = std::os::unix::net::UnixListener::bind(game.join("s")).unwrap();
        std::process::Command::new("mkfifo")
            .arg(game.join("rohr"))
            .status()
            .unwrap();
        let inv = h.scan("Games/T");
        assert!(!inv.incomplete, "{:?}", inv.incomplete_by);
        symlink("daten", game.join("EasyAntiCheat")).unwrap();
        assert_eq!(h.scan("Games/T").protected.len(), 1);
        fs::remove_file(game.join("EasyAntiCheat")).unwrap();
        h.dir("extern/BattlEye");
        symlink(h.path().join("extern"), game.join("mods")).unwrap();
        let inv = h.scan("Games/T");
        assert!(inv.incomplete);
        assert!(inv.incomplete_by[0].path.ends_with("T/mods"));
        symlink(h.path().join("extern"), game.join("mods2")).unwrap();
        // Every place is named, the way out only once.
        let reasons = h.scan("Games/T").reasons();
        assert!(reasons.iter().all(|r| r.starts_with("Unvollständige")));
        let fixes = reasons.iter().filter(|r| r.contains("Lösung")).count();
        assert_eq!((reasons.len(), fixes), (2, 1));
        fs::remove_file(game.join("mods")).unwrap();
        fs::remove_file(game.join("mods2")).unwrap();
        symlink("fehlt", game.join(NAMES[0])).unwrap();
        let inv = h.scan("Games/T");
        assert!(inv.reasons()[0].contains(NAMES[0]) && inv.advice().is_none());
        assert!(inv.incomplete && inv.incomplete_by[0].path.ends_with(NAMES[0]));
    }
    #[test]
    fn streamline_and_native_libraries() {
        let h = Home::new();
        let game = h.dir("Games/T");
        for name in [
            "sl.common.dll",
            "sl.nrd.dll",
            "NVNGX_DLSSNR.dll",
            "dxgi.dll",
        ] {
            h.file(&format!("Games/T/{name}"));
        }
        h.file("Games/T/libnvidia-ngx-dlss.so.310.1.0");
        symlink(
            "libnvidia-ngx-dlss.so.310.1.0",
            game.join("libnvidia-ngx-dlss.so"),
        )
        .unwrap();
        symlink("sl.common.dll", game.join("sl.reflex.dll")).unwrap();
        let inv = h.scan("Games/T");
        assert!(!inv.incomplete, "{:?}", inv.incomplete_by);
        let known = ["libnvidia-ngx-dlss.so.310.1.0", "sl.common.dll"];
        assert_eq!(inv.dlls, known.map(|n| game.join(n)));
        let extras: Vec<_> = inv.extras.iter().map(|f| f.path.clone()).collect();
        let shown = ["NVNGX_DLSSNR.dll", "sl.nrd.dll", "sl.reflex.dll"];
        assert_eq!(extras, shown.map(|n| game.join(n)));
        assert_eq!(inv.mods.len(), 5, "{:?}", inv.mods);
    }
    #[test]
    fn wine_prefix_inside_the_game_is_no_gap() {
        let h = Home::new();
        let game = h.dir("Games/T");
        h.dir("Games/T/pfx/drive_c/users/ich");
        h.dir("Games/T/pfx/dosdevices");
        h.dir("Dokumente");
        symlink("/", game.join("pfx/dosdevices/z:")).unwrap();
        symlink(
            h.path().join("Dokumente"),
            game.join("pfx/drive_c/users/ich/Documents"),
        )
        .unwrap();
        assert!(!h.scan("Games/T").incomplete);
        symlink("/", game.join("pfx/drive_c/spiel")).unwrap();
        assert!(h.scan("Games/T").incomplete);
    }
    #[test]
    fn unreadable_folder_and_limit_are_named() {
        use std::os::unix::fs::PermissionsExt;
        let h = Home::new();
        let dir = h.dir("Games/T/geheim");
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o000)).unwrap();
        let inv = h.scan("Games/T");
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        // Root reads everything.
        if inv.incomplete {
            assert_eq!(inv.incomplete_by[0].path, dir)
        }
        for i in 0..20 {
            h.file(&format!("Games/T/{i}"));
        }
        let inv = scan(&h.path().join("Games/T"), &h.path(), false, 10);
        assert!(inv.incomplete && inv.reasons()[0].contains("Zu viele Dateien"));
        let gone = h.scan("Games/gibt-es-nicht");
        assert!(gone.incomplete && gone.reasons()[0].contains("Laufwerk"));
    }
    #[test]
    fn steam_list_update_state_and_prefix() {
        let h = Home::new();
        let write = |id: u32, flags: u32, dir: &str| {
            h.dir(&format!("S/steamapps/common/{dir}/bin"));
            fs::write(
                h.path().join(format!("S/steamapps/appmanifest_{id}.acf")),
                format!(
                    r#""AppState" {{ "appid" "{id}" "installdir" "{dir}" "StateFlags" "{flags}" }}"#
                ),
            )
            .unwrap()
        };
        write(553850, 4, "Geschützt");
        write(570, 6, "Hinweis");
        write(42, 1026, "Frei");
        let inv = h.scan("S/steamapps/common/Geschützt/bin");
        assert_eq!(inv.protected, ["nProtect GameGuard"]);
        assert_eq!(inv.update, SteamUpdate::Current);
        let inv = h.scan("S/steamapps/common/Hinweis");
        assert!(inv.protected.is_empty() && inv.notes[0].contains("VAC"));
        assert_eq!(inv.update, SteamUpdate::Pending);
        let inv = h.scan("S/steamapps/common/Frei");
        assert_eq!(inv.update, SteamUpdate::Running);
        assert!(inv.update.blocks() && inv.reasons().len() == 1);
        h.dir("S/steamapps/compatdata/42/pfx/drive_c/Program Files/Denuvo Anti-Cheat");
        let inv = h.scan("S/steamapps/common/Frei");
        assert_eq!(inv.protected, ["Denuvo Anti-Cheat"]);
    }
    #[test]
    #[ignore = "Creates 300,000 files to measure the scan"]
    fn large_game() {
        let h = Home::new();
        for d in 0..300 {
            let dir = h.dir(&format!("Games/T/{}/{d}", d % 20));
            for f in 0..1000 {
                fs::File::create(dir.join(format!("asset_{f}.pak"))).unwrap();
            }
        }
        let start = std::time::Instant::now();
        let inv = h.scan("Games/T");
        println!("300000 Dateien in {:?}", start.elapsed());
        assert!(!inv.incomplete && inv.protected.is_empty());
    }
}
