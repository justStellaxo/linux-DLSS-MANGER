//! Finds the folder a game was probably installed to, starting from any folder inside it.
use super::steam;
use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

/// Folders that hold programs inside a game and are never the game itself.
const TECHNICAL: &[&str] = &[
    "bin",
    "bin32",
    "bin64",
    "bin_x64",
    "binaries",
    "engine",
    "exe",
    "executable",
    "executables",
    "linux",
    "linux64",
    "linux_x64",
    "linuxnoeditor",
    "release",
    "retail",
    "shipping",
    "system",
    "win",
    "win32",
    "win64",
    "win_x64",
    "win-x64",
    "windows",
    "windowsclient",
    "windowsnoeditor",
    "x64",
    "x86",
    "x86_64",
    "x86-64",
];
/// Usual names of folders that hold several games.
const COLLECTIONS: &[&str] = &[
    "bottles",
    "desktop",
    "documents",
    "dokumente",
    "downloads",
    "ea games",
    "epic games",
    "epicgames",
    "games",
    "gog games",
    "heroic",
    "lutris",
    "my games",
    "origin games",
    "riot games",
    "rockstar games",
    "schreibtisch",
    "spiele",
    "steamlibrary",
    "xboxgames",
];

#[derive(Clone, Debug, PartialEq)]
pub struct Located {
    /// Most likely installation folder.
    pub root: PathBuf,
    /// Folder that has to be searched for protection. Larger than `root` while that is a guess.
    pub region: PathBuf,
    /// Drive root or folder with several games directly above, checked without its subfolders.
    pub above: Option<PathBuf>,
    pub certain: bool,
}

fn lower(p: &Path) -> String {
    p.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase()
}
fn technical(p: &Path) -> bool {
    TECHNICAL.contains(&lower(p).as_str())
}
fn drive(p: &Path) -> bool {
    p.parent().is_some_and(
        |parent| matches!((p.metadata(), parent.metadata()), (Ok(a), Ok(b)) if a.dev() != b.dev()),
    )
}
/// Never searched and never passed.
pub(super) fn hard(p: &Path, home: &Path) -> bool {
    let Some(parent) = p.parent() else {
        return true;
    };
    let name = lower(p);
    if p == home || home.starts_with(p) || p == std::env::temp_dir() {
        return true;
    }
    if let Ok(rel) = p.strip_prefix(home) {
        let parts: Vec<_> = rel.iter().map(|s| s.to_string_lossy()).collect();
        let parts: Vec<_> = parts.iter().map(|s| s.as_ref()).collect();
        if matches!(
            parts[..],
            [".local" | ".config" | ".cache" | ".var" | "snap" | ".snap"]
                | [".local", "share"]
                | [".var", "app"]
                | [".var", "app", _]
                | [
                    ".var",
                    "app",
                    _,
                    "data" | "config" | "cache" | ".local" | ".config" | ".cache"
                ]
                | [".var", "app", _, ".local", "share"]
        ) {
            return true;
        }
    }
    if parent == Path::new("/home")
        || [
            "/home",
            "/media",
            "/mnt",
            "/opt",
            "/run",
            "/run/media",
            "/srv",
            "/tmp",
            "/usr",
            "/usr/games",
            "/usr/local",
            "/usr/local/games",
            "/usr/share",
            "/usr/share/games",
            "/var",
            "/var/tmp",
        ]
        .iter()
        .any(|s| p == Path::new(s))
    {
        return true;
    }
    if name == "drive_c" || name == "steamapps" || name == "common" && lower(parent) == "steamapps"
    {
        return true;
    }
    p.ancestors().skip(1).any(|a| lower(a) == "drive_c")
        && (matches!(
            name.as_str(),
            "program files"
                | "program files (x86)"
                | "programdata"
                | "users"
                | "appdata"
                | "local"
                | "locallow"
                | "roaming"
        ) || lower(parent) == "users")
}
fn collection(p: &Path) -> bool {
    COLLECTIONS.contains(&lower(p).as_str()) || drive(p)
}
/// Folders that contain more than one game or do not belong to a game at all.
fn boundary(p: &Path, home: &Path) -> bool {
    hard(p, home) || collection(p)
}
/// Epic and GOG write these files into the installation folder itself.
fn store_files(p: &Path) -> bool {
    p.join(".egstore").is_dir()
        || fs::read_dir(p).is_ok_and(|dir| {
            dir.take(20_000).flatten().any(|e| {
                let name = e.file_name().to_string_lossy().to_ascii_lowercase();
                name.starts_with("goggame-") && name.ends_with(".info")
            })
        })
}

#[cfg(test)]
thread_local! {
    /// Stands in for the home folder in tests of this thread.
    pub static HOME: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}
pub fn home() -> PathBuf {
    #[cfg(test)]
    if let Some(home) = HOME.with_borrow(Clone::clone) {
        return home;
    }
    let home = directories::BaseDirs::new()
        .map(|b| b.home_dir().to_owned())
        .unwrap_or_else(|| "/".into());
    home.canonicalize().unwrap_or(home)
}
pub fn locate(start: &Path, home: &Path) -> Located {
    let guess = |p: &Path| Located {
        root: p.into(),
        region: p.into(),
        above: None,
        certain: false,
    };
    let Ok(start) = start.canonicalize() else {
        return guess(start);
    };
    if let Some(root) = steam::linked_root(&start, home) {
        return Located {
            region: root.clone(),
            root,
            above: None,
            certain: true,
        };
    }
    if boundary(&start, home) {
        return guess(&start);
    }
    let mut chain = vec![start.as_path()];
    let mut above = None;
    while let Some(parent) = chain[chain.len() - 1].parent() {
        if hard(parent, home) {
            break;
        }
        // "Spiel/Games/bin" is part of a game, "Games/Spiel" is not.
        if collection(parent) && !technical(chain[chain.len() - 1]) {
            above = Some(parent.to_owned());
            break;
        }
        chain.push(parent)
    }
    let top = chain.len() - 1;
    let climb = |mut i: usize| {
        while i < top && technical(chain[i]) {
            i += 1
        }
        i
    };
    let mut at = climb(0);
    if at > 0 && at < top && chain[at + 1].join("Engine").is_dir() {
        at = climb(at + 1)
    }
    let store = (at..=top).find(|i| store_files(chain[*i]));
    at = store.unwrap_or(at);
    let certain = store.is_some() || at == top && !technical(chain[at]);
    Located {
        root: chain[at].into(),
        region: chain[if certain { at } else { top }].into(),
        above,
        certain,
    }
}
/// Installation folder for a program that a launcher starts, and whether it is only a guess.
/// `None` if the program does not exist or lies directly in a library or home folder.
pub fn from_exe(exe: &Path, home: &Path) -> Option<(PathBuf, bool)> {
    let dir = if exe.metadata().ok()?.is_dir() {
        exe
    } else {
        exe.parent()?
    };
    let dir = dir.canonicalize().ok()?;
    // A drive root is allowed, because a game can have a drive or subvolume of its own.
    if hard(&dir, home) || COLLECTIONS.contains(&lower(&dir).as_str()) {
        return None;
    }
    let found = locate(&dir, home);
    Some((found.root, !found.certain))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn check(dirs: &[&str], start: &str, root: &str, region: &str, certain: bool) {
        let t = tempfile::tempdir().unwrap();
        let home = t.path().canonicalize().unwrap();
        for d in dirs.iter().chain([&start]) {
            fs::create_dir_all(home.join(d)).unwrap()
        }
        let l = locate(&home.join(start), &home);
        assert_eq!(l.root, home.join(root), "{start}");
        assert_eq!(l.region, home.join(region), "{start}");
        assert_eq!(l.certain, certain, "{start}");
    }
    #[test]
    fn usual_layouts() {
        let steam = "Steam/steamapps/common/Titel";
        check(&[], steam, steam, steam, true);
        check(&[], &format!("{steam}/bin/x64"), steam, steam, true);
        check(
            &["Games/Titel/Engine"],
            "Games/Titel/Projekt/Binaries/Win64",
            "Games/Titel",
            "Games/Titel",
            true,
        );
        check(&[], "Titel/bin/x64", "Titel", "Titel", true);
        check(
            &["Games/Titel/.egstore"],
            "Games/Titel/a/b",
            "Games/Titel",
            "Games/Titel",
            true,
        );
        for dir in ["Program Files (x86)", "Program Files", "GOG Games"] {
            let game = format!("p/drive_c/{dir}/Titel");
            check(&[], &format!("{game}/Bin64"), &game, &game, true);
        }
        check(
            &[],
            "p/drive_c/users/ich/Titel",
            "p/drive_c/users/ich/Titel",
            "p/drive_c/users/ich/Titel",
            true,
        );
    }
    #[test]
    fn unknown_layout_stays_uncertain_and_is_searched_widely() {
        check(
            &[],
            "Games/Titel/Game",
            "Games/Titel/Game",
            "Games/Titel",
            false,
        );
        check(
            &[],
            "sonst/wo/Titel/bin/x64",
            "sonst/wo/Titel",
            "sonst",
            false,
        );
        check(
            &["Games/Titel/Game/Engine"],
            "Games/Titel/Game/Projekt/Binaries/Win64",
            "Games/Titel/Game",
            "Games/Titel",
            false,
        );
        check(&[], "Titel/Games/bin", "Titel/Games", "Titel", false);
        check(&[], "bin/x64", "bin", "bin", false);
    }
    #[test]
    fn collections_are_never_a_certain_root() {
        for dir in [
            "",
            "Games",
            ".local/share",
            "p/drive_c",
            "p/drive_c/Program Files",
            "Steam/steamapps/common",
        ] {
            check(&[], dir, dir, dir, false)
        }
        let l = locate(Path::new("/gibt/es/nicht"), Path::new("/home/x"));
        assert!(!l.certain);
        assert!(!locate(Path::new("/"), Path::new("/home/x")).certain);
    }
}
