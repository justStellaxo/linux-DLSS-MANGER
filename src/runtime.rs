//! Attribute mapped graphics libraries to an installation using the local process file list.
use crate::{catalog, flatpak, library};
use std::{
    collections::BTreeSet,
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

/// A mapped library as the kernel describes it in `/proc/<pid>/maps`.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Mapped {
    path: PathBuf,
    device: (u64, u64),
    inode: u64,
    deleted: bool,
}
fn device(text: &str) -> Option<(u64, u64)> {
    let (major, minor) = text.split_once(':')?;
    Some((
        u64::from_str_radix(major, 16).ok()?,
        u64::from_str_radix(minor, 16).ok()?,
    ))
}
/// Splits the device number like glibc does.
fn split_device(dev: u64) -> (u64, u64) {
    (
        dev >> 8 & 0xfff | dev >> 32 & !0xfff,
        dev & 0xff | dev >> 12 & 0xffff_ff00,
    )
}
/// Btrfs shows another device in `maps` than in the file metadata. The mount table has the same one as `maps`.
fn mount_device(mounts: &str, path: &Path) -> Option<(u64, u64)> {
    mounts
        .lines()
        .filter_map(|l| {
            let mut parts = l.split(' ');
            let dev = parts.nth(2)?;
            let point = PathBuf::from(parts.nth(1)?.replace("\\040", " "));
            path.starts_with(&point).then_some((point, dev))
        })
        // The last of several mounts on the same folder is the visible one.
        .max_by_key(|(point, _)| point.as_os_str().len())
        .and_then(|(_, dev)| {
            let (major, minor) = dev.split_once(':')?;
            Some((major.parse().ok()?, minor.parse().ok()?))
        })
}
/// Opens the file only if it is still the one that the game has loaded.
fn open_mapped(m: &Mapped, mounts: &str) -> Option<fs::File> {
    if m.deleted {
        return None;
    }
    let file = library::open_regular(&m.path).ok()?;
    let now = file.metadata().ok()?;
    let same = now.ino() == m.inode
        && (split_device(now.dev()) == m.device || mount_device(mounts, &m.path) == Some(m.device));
    same.then_some(file)
}
fn version(m: &Mapped, kind: usize, mounts: &str) -> String {
    match open_mapped(m, mounts) {
        Some(f) => catalog::limited(f)
            .ok()
            .and_then(|b| catalog::inspect(kind, &b).ok())
            .unwrap_or_else(|| "(Version nicht lesbar)".into()),
        None if m.deleted => "(Version unbekannt, die Datei wurde seit dem Spielstart ersetzt. Das Spiel nutzt bis zum Neustart die alte Datei)".into(),
        None => "(Version unbekannt, auf der Festplatte liegt dort inzwischen eine andere oder keine lesbare Datei)".into(),
    }
}

/// `aliases` are names for the game folder inside of a sandbox. Outside, another file may have them.
fn mapped_files(maps: &str, game: &Path, aliases: &[PathBuf]) -> Option<BTreeSet<Mapped>> {
    let mut matched = false;
    let mut graphics = BTreeSet::new();
    for row in maps.lines() {
        let Some(start) = row.find('/') else { continue };
        let raw = &row[start..];
        let deleted = raw.ends_with(" (deleted)");
        let mut path = PathBuf::from(raw.strip_suffix(" (deleted)").unwrap_or(raw));
        // "7f00-7f01 r-xp 00000000 fd:01 1234 /path"
        let mut info = row[..start].split_whitespace().skip(3);
        let device = info.next().and_then(device).unwrap_or_default();
        let inode = info.next().and_then(|s| s.parse().ok()).unwrap_or(0);
        if let Some(rel) = aliases.iter().find_map(|a| path.strip_prefix(a).ok())
            && !path.metadata().is_ok_and(|m| m.ino() == inode)
        {
            path = game.join(rel)
        }
        if path.starts_with(game) {
            matched = true
        }
        let Some(file) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let name = file.to_ascii_lowercase();
        if library::component(&path).is_some()
            || name.starts_with("libnvidia-ngx-")
            || name.starts_with("sl.")
            || [
                "nvapi64.dll",
                "optiscaler.dll",
                "libvulkan_nouveau.so",
                "libnvidia-present",
                "liblsfg",
                "libnvhdr",
                "libnvvfg",
                "libmangohud",
                "libdxvk_nvapi_vkreflex",
            ]
            .iter()
            .any(|s| name.starts_with(s))
        {
            graphics.insert(Mapped {
                path,
                device,
                inode,
                deleted,
            });
        }
    }
    matched.then_some(graphics)
}
fn mapped_games(game: &Path) -> impl Iterator<Item = BTreeSet<Mapped>> + '_ {
    let owner = fs::metadata("/proc/self").ok().map(|m| m.uid());
    let aliases = flatpak::aliases(&library::home(), game);
    library::entries(Path::new("/proc"))
        .filter(move |proc| {
            proc.file_name()
                .is_some_and(|s| s.as_encoded_bytes().iter().all(u8::is_ascii_digit))
                && proc.metadata().is_ok_and(|m| Some(m.uid()) == owner)
        })
        .filter_map(move |proc| {
            let text = fs::read_to_string(proc.join("maps")).ok()?;
            mapped_files(&text, game, &aliases)
        })
}
pub fn active(game: &Path) -> bool {
    mapped_games(game).next().is_some()
}
pub fn summary(game: &Path) -> String {
    let mut lines = BTreeSet::new();
    let mounts = fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
    for group in mapped_games(game) {
        for m in group {
            let path = &m.path;
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let version = library::component(path)
                .map(|kind| version(&m, kind, &mounts))
                .unwrap_or_default();
            let source = if path.starts_with(game) {
                "Spielordner"
            } else {
                "Extern"
            };
            lines.insert(format!("{name} {version} · {source}"));
        }
    }
    if lines.is_empty() {
        return "Keine zugeordneten Bibliotheken sichtbar. Spielzustand und Leserechte prüfen."
            .into();
    }
    format!(
        "{} · geladene Bibliotheken, Wirkung im Spiel separat prüfen\n{}",
        chrono::Local::now().format("%H:%M:%S"),
        lines.into_iter().collect::<Vec<_>>().join("\n")
    )
}
#[test]
fn matches_only_own_game_path() {
    let maps = "0 0 0 0 0 /games/space game/bin/game.exe\n0 0 0 0 0 /driver/nvngx_dlss.dll\n0 0 0 0 0 /driver/nvngx_dlss.dll";
    assert!(mapped_files(maps, Path::new("/games/space"), &[]).is_none());
    let found = mapped_files(maps, Path::new("/games/space game"), &[]).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(
        found.first().unwrap().path,
        Path::new("/driver/nvngx_dlss.dll")
    );
}
#[test]
fn finds_a_game_by_its_name_inside_the_sandbox() {
    let t = tempfile::tempdir().unwrap();
    let base = t.path().canonicalize().unwrap();
    let (game, inside) = (base.join("private/Spiel"), base.join("home/Spiel"));
    let aliases = [inside.clone()];
    fs::create_dir_all(&inside).unwrap();
    let dll = inside.join("nvngx_dlss.dll");
    let maps = |inode| format!("0 0 0 0:1 {inode} {}", dll.display());
    let found = mapped_files(&maps(7), &game, &aliases).unwrap();
    assert_eq!(found.first().unwrap().path, game.join("nvngx_dlss.dll"));
    assert!(mapped_files(&maps(7), &game, &[]).is_none());
    // The same name outside belongs to a Steam without a sandbox.
    fs::write(&dll, "").unwrap();
    let own = maps(dll.metadata().unwrap().ino());
    assert!(mapped_files(&own, &game, &aliases).is_none());
    assert!(mapped_files(&maps(u64::MAX), &game, &aliases).is_some());
}
#[test]
fn replaced_files_are_not_opened() {
    let t = tempfile::tempdir().unwrap();
    let game = t.path().canonicalize().unwrap();
    let dll = game.join("nvngx_dlss.dll");
    fs::write(&dll, "alt").unwrap();
    let m = dll.metadata().unwrap();
    let (major, minor) = split_device(m.dev());
    let row = |end: &str| {
        let text = format!(
            "7f00-7f01 r-xp 00000000 {major:x}:{minor:x} {}   {}{end}\n",
            m.ino(),
            dll.display()
        );
        mapped_files(&text, &game, &[])
            .unwrap()
            .pop_first()
            .unwrap()
    };
    assert!(open_mapped(&row(""), "").is_some());
    assert!(version(&row(""), 0, "").contains("nicht lesbar"));
    let gone = row(" (deleted)");
    assert_eq!(gone.path, dll);
    assert!(gone.deleted && open_mapped(&gone, "").is_none());
    let mut other = row("");
    other.device = (99, 7);
    assert!(open_mapped(&other, "").is_none());
    let mounts = format!(
        "1 0 8:1 / / rw - ext4 a b\n2 1 99:7 /@ {} rw - btrfs a b\n",
        game.display()
    );
    assert!(open_mapped(&other, &mounts).is_some());
    let new = game.join("neu");
    fs::write(&new, "neu").unwrap();
    fs::rename(&new, &dll).unwrap();
    assert!(open_mapped(&row(""), "").is_none());
    assert!(version(&row(""), 0, "").contains("andere"));
    assert!(version(&gone, 0, "").contains("ersetzt"));
}
#[test]
fn own_process_maps_match_the_file_on_disk() {
    let exe = std::env::current_exe().unwrap().canonicalize().unwrap();
    let maps = fs::read_to_string("/proc/self/maps").unwrap();
    let row = maps
        .lines()
        .find(|l| l.ends_with(exe.to_str().unwrap()))
        .unwrap();
    let mut info = row.split_whitespace().skip(3);
    let m = Mapped {
        path: exe,
        device: device(info.next().unwrap()).unwrap(),
        inode: info.next().unwrap().parse().unwrap(),
        deleted: false,
    };
    let mounts = fs::read_to_string("/proc/self/mountinfo").unwrap();
    assert!(open_mapped(&m, &mounts).is_some());
}
#[test]
fn damaged_maps_are_harmless() {
    for text in [
        "/",
        "x /g/nvngx_dlss.dll",
        "1 2 3 zz:1 x /g/sl.dll",
        "0 0 0 1:2 99999999999999999999 /g/sl.a",
    ] {
        mapped_files(text, Path::new("/g"), &["/h".into()]);
    }
    assert!(mount_device("kurz\n1 2 3\n", Path::new("/g")).is_none());
}
