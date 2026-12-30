//! Who still needs a file of the catalog.
use super::{NAMES, items, stored};
use crate::{book::Book, library::entries, swap, wording};
use anyhow::{Context, Result, bail};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Use {
    pub game: PathBuf,
    pub what: String,
}
#[derive(Default)]
pub struct Uses {
    by: BTreeMap<String, BTreeSet<Use>>,
    /// Something is not readable, so any file may still be needed.
    pub doubt: Option<String>,
}
impl Uses {
    pub fn of(&self, sha: &str) -> impl Iterator<Item = &Use> {
        self.by.get(sha).into_iter().flatten()
    }
    fn add(&mut self, sha: &str, game: &Path, what: String) {
        if !sha.is_empty() {
            let game = game.to_owned();
            let uses = self.by.entry(sha.into()).or_default();
            uses.insert(Use { game, what });
        }
    }
}
fn checksum(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit())
}
/// Versions that saved or active profiles of any game ask for.
pub fn pins(data: &Path) -> Uses {
    let mut uses = Uses::default();
    let dir = data.join("profiles");
    if let Err(e) = fs::read_dir(&dir)
        && e.kind() != std::io::ErrorKind::NotFound
    {
        uses.doubt = Some(format!("Der Ordner {} ist nicht lesbar", dir.display()))
    }
    for path in entries(&dir) {
        // Copies such as `….alpha1.json` are not in use.
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if !name.strip_suffix(".json").is_some_and(checksum) {
            continue;
        }
        let Ok(book) = Book::read(&path) else {
            uses.doubt = Some(format!(
                "Die Profildatei {} ist nicht lesbar",
                path.display()
            ));
            continue;
        };
        // The profiles were taken over for another folder and count there.
        if book.moved.is_some() {
            continue;
        }
        let active = book.active.iter().map(|p| (&book.selected, p));
        for (name, p) in book.profiles.iter().chain(active) {
            for (_, sha) in p.pins() {
                uses.add(sha, &book.root, format!("Profil „{name}“"))
            }
        }
        if !book.damaged.is_empty() || book.active_damaged.is_some() {
            // Entries of this file that cannot be used may still be repaired.
            let text = fs::read_to_string(&path).unwrap_or_default();
            for sha in text.split('"').filter(|t| checksum(t)) {
                if !uses.of(sha).any(|u| u.game == book.root) {
                    uses.add(sha, &book.root, "ein beschädigtes Profil".into())
                }
            }
        }
    }
    uses
}
/// Profiles, swapped files, backups and interrupted swaps.
pub fn uses(data: &Path) -> Uses {
    let mut uses = pins(data);
    let history = swap::snapshots(data);
    let search = swap::Search::new(data, &history);
    for (_, s) in &history {
        if !s.live() && search.of(s).is_some() {
            for old in s.before() {
                uses.add(old, &s.game, "Rückweg eines verschobenen Spiels".into())
            }
        }
        for (old, new) in s.needed() {
            let (before, after) = match s.open() {
                true => ("unterbrochener Wechsel", "unterbrochener Wechsel"),
                false => ("Rückweg eines Wechsels", "im Spiel eingesetzt"),
            };
            uses.add(old, &s.game, before.into());
            uses.add(new, &s.game, after.into());
        }
    }
    if let Some(d) = swap::damaged(data).iter().find(|d| !d.released) {
        uses.doubt = Some(format!(
            "Das Protokoll der Sicherung „{}“ ist nicht lesbar",
            d.title
        ))
    }
    uses
}
/// Size of each file in the catalog.
pub fn sizes(data: &Path) -> BTreeMap<String, u64> {
    let size = |path: PathBuf| path.metadata().map_or(0, |m| m.len());
    let all = items(data).into_iter();
    all.map(|i| (i.sha.clone(), size(i.path(data)))).collect()
}
/// Removes these files from the catalog, unless something needs them by now.
pub fn remove(data: &Path, shas: &[String]) -> Result<String> {
    let _guard = swap::lock(data)?;
    let uses = uses(data);
    if let Some(why) = uses.doubt {
        bail!("{why}. Solange das offen ist, bleibt der Katalog unverändert.")
    }
    let (mut count, mut bytes, mut kept) = (0, 0, Vec::new());
    for item in shas.iter().filter_map(|sha| stored(data, sha)) {
        if let Some(u) = uses.of(&item.sha).next() {
            let game = u.game.file_name().unwrap_or_default().to_string_lossy();
            kept.push(format!(
                "{} {} bleibt. Gebraucht von {game} · {}",
                NAMES[item.kind], item.version, u.what
            ));
            continue;
        }
        let path = item.path(data);
        bytes += path.metadata()?.len();
        // The large file first. Without it an interrupted removal leaves only a few bytes.
        fs::remove_file(&path)
            .and_then(|_| fs::remove_dir_all(path.parent().unwrap()))
            .with_context(|| format!("{} ließ sich nicht löschen", path.display()))?;
        count += 1
    }
    let mut text = match count {
        0 => "Keine Datei aus dem Katalog entfernt.".into(),
        1 => format!(
            "1 Datei aus dem Katalog entfernt, {} frei.",
            wording::bytes(bytes)
        ),
        n => format!(
            "{n} Dateien aus dem Katalog entfernt, {} frei.",
            wording::bytes(bytes)
        ),
    };
    for line in kept {
        text += &format!("\n{line}")
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        catalog::{Item, put, read},
        profile::Profile,
        storage,
        swap::Change,
        testpe::dll,
    };
    struct Setup {
        _tmp: tempfile::TempDir,
        data: PathBuf,
        game: PathBuf,
    }
    fn setup() -> Setup {
        let tmp = tempfile::tempdir().unwrap();
        let (data, game) = (tmp.path().join("data"), tmp.path().join("Demo"));
        fs::create_dir_all(&data).unwrap();
        fs::create_dir_all(&game).unwrap();
        Setup {
            _tmp: tmp,
            data,
            game,
        }
    }
    impl Setup {
        fn put(&self, version: u16) -> Item {
            put(&self.data, 0, &file(version), "Test").unwrap()
        }
        fn uses(&self, item: &Item) -> Vec<String> {
            let uses = uses(&self.data);
            assert!(uses.doubt.is_none(), "{:?}", uses.doubt);
            uses.of(&item.sha).map(|u| u.what.clone()).collect()
        }
        fn remove(&self, items: &[&Item]) -> Result<String> {
            let shas: Vec<_> = items.iter().map(|i| i.sha.clone()).collect();
            remove(&self.data, &shas)
        }
        fn has(&self, item: &Item) -> bool {
            stored(&self.data, &item.sha).is_some()
        }
        fn pin(&self, root: &Path, name: &str, item: &Item) {
            let mut p = Profile::default();
            p.dlls.insert(root.join(NAMES[0]), item.sha.clone());
            Book::save(&self.data, root, name, &p, None).unwrap();
        }
    }
    fn file(version: u16) -> Vec<u8> {
        dll(NAMES[0], [310, version, 0, 0], b"")
    }
    #[test]
    fn profiles_of_all_games_count() {
        let t = setup();
        let [saved, active, damaged, free] = [1, 2, 3, 4].map(|v| t.put(v));
        t.pin(&t.game, "Abends", &saved);
        // This game is not on the disk at the moment.
        let away = Path::new("/nicht/da");
        t.pin(away, "Alt", &active);
        let p = Book::open(&t.data, away).unwrap().profiles["Alt"].clone();
        Book::set_active(&t.data, away, "Alt", &p).unwrap();
        Book::save(&t.data, away, "Alt", &Profile::default(), Some(&p)).unwrap();
        // An entry from a newer version that this one cannot use.
        let path = crate::book::file(&t.data, &t.game);
        let mut v: serde_json::Value = storage::load(&path).unwrap();
        v["profiles"]["Neu"] =
            serde_json::json!({"schema":2,"sr":"Q9","dlls":{"/x/nvngx_dlss.dll":damaged.sha}});
        storage::save(&path, &v).unwrap();
        assert_eq!(t.uses(&saved), ["Profil „Abends“"]);
        assert_eq!(t.uses(&active), ["Profil „Alt“"]);
        assert_eq!(t.uses(&damaged), ["ein beschädigtes Profil"]);
        assert!(t.uses(&free).is_empty());
        let text = t.remove(&[&saved, &active, &damaged, &free]).unwrap();
        assert!(text.starts_with("1 Datei") && text.contains("Demo · Profil „Abends“"));
        assert!(t.has(&saved) && t.has(&active) && t.has(&damaged) && !t.has(&free));
        assert!(!free.path(&t.data).parent().unwrap().exists());
    }
    #[test]
    fn swapped_files_and_their_way_back_count() {
        let t = setup();
        let path = t.game.join(NAMES[0]);
        fs::write(&path, file(1)).unwrap();
        let (old, new) = (t.put(1), t.put(2));
        let change = Change {
            path: path.clone(),
            before: read(&path).unwrap().1,
            after: new.clone(),
        };
        let guard = swap::lock(&t.data).unwrap();
        let dir = swap::apply(&guard, &t.data, &t.game, &[change]).unwrap();
        // The lock of a swap stops the removal as well.
        assert!(t.remove(&[&old]).is_err());
        drop(guard);
        assert_eq!(t.uses(&new), ["im Spiel eingesetzt"]);
        assert_eq!(t.uses(&old), ["Rückweg eines Wechsels"]);
        let journal = dir.join("journal.json");
        let whole = fs::read_to_string(&journal).unwrap();
        fs::write(&journal, whole.replace("Angewendet", "Wechsel läuft")).unwrap();
        for item in [&old, &new] {
            assert_eq!(t.uses(item), ["unterbrochener Wechsel"]);
        }
        fs::write(&journal, &whole[..40]).unwrap();
        let e = t.remove(&[&old, &new]).unwrap_err().to_string();
        assert!(e.contains(&swap::damaged(&t.data)[0].title), "{e}");
        fs::write(&journal, &whole).unwrap();
        assert!(t.remove(&[&old, &new]).unwrap().starts_with("Keine"));
        assert!(t.has(&old) && t.has(&new));
        swap::restore(&t.data, &dir).unwrap();
        assert!(t.remove(&[&old, &new]).unwrap().starts_with("2 Dateien"));
        assert!(items(&t.data).is_empty());
    }
    #[test]
    fn an_unreadable_profile_file_keeps_the_whole_catalog() {
        let t = setup();
        let item = t.put(1);
        let path = crate::book::file(&t.data, &t.game);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"{ \"root\"").unwrap();
        let e = t.remove(&[&item]).unwrap_err().to_string();
        assert!(e.contains(path.to_str().unwrap()), "{e}");
        assert!(t.has(&item));
        // Copies that were set aside are not in use.
        crate::book::set_aside(&t.data, &t.game).unwrap();
        assert!(t.remove(&[&item]).unwrap().starts_with("1 Datei"));
    }
    #[test]
    fn interrupted_removal_leaves_no_large_rest() {
        let t = setup();
        let item = t.put(1);
        fs::remove_file(item.path(&t.data)).unwrap();
        assert!(items(&t.data).is_empty());
        assert!(t.put(1).accepted);
        assert!(t.remove(&[&item, &item]).unwrap().starts_with("1 Datei"));
        assert!(
            remove(&t.data, &["../x".into()])
                .unwrap()
                .starts_with("Keine")
        );
    }
}
