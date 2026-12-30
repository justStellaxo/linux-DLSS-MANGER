//! Attribute mapped graphics libraries to an installation using the local process file list.
use crate::{catalog, library};
use std::{
    collections::BTreeSet,
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

fn mapped_files(maps: &str, game: &Path) -> Option<BTreeSet<PathBuf>> {
    let mut matched = false;
    let mut graphics = BTreeSet::new();
    for row in maps.lines() {
        let Some(start) = row.find('/') else { continue };
        let path = Path::new(row[start..].trim_end_matches(" (deleted)"));
        if path.starts_with(game) {
            matched = true
        }
        let Some(file) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let name = file.to_ascii_lowercase();
        if library::component(path).is_some()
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
            graphics.insert(path.to_owned());
        }
    }
    matched.then_some(graphics)
}
fn mapped_games(game: &Path) -> impl Iterator<Item = BTreeSet<PathBuf>> + '_ {
    let owner = fs::metadata("/proc/self").ok().map(|m| m.uid());
    library::entries(Path::new("/proc"))
        .filter(move |proc| {
            proc.file_name()
                .is_some_and(|s| s.as_encoded_bytes().iter().all(u8::is_ascii_digit))
                && proc.metadata().is_ok_and(|m| Some(m.uid()) == owner)
        })
        .filter_map(move |proc| {
            let text = fs::read_to_string(proc.join("maps")).ok()?;
            mapped_files(&text, game)
        })
}
pub fn active(game: &Path) -> bool {
    mapped_games(game).next().is_some()
}
pub fn summary(game: &Path) -> String {
    let mut lines = BTreeSet::new();
    for group in mapped_games(game) {
        for path in group {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let version = if let Some(kind) = library::component(&path) {
                fs::File::open(&path)
                    .ok()
                    .and_then(|f| catalog::limited(f).ok())
                    .and_then(|b| catalog::inspect(kind, &b).ok())
                    .unwrap_or_default()
            } else {
                String::new()
            };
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
    assert!(mapped_files(maps, Path::new("/games/space")).is_none());
    let found = mapped_files(maps, Path::new("/games/space game")).unwrap();
    assert_eq!(found.len(), 1);
    assert!(found.contains(Path::new("/driver/nvngx_dlss.dll")));
}
