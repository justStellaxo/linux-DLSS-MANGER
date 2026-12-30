//! The profile file of one installation: saved profiles plus the activated state.
use crate::{
    library,
    profile::{Profile, id},
    storage,
};
use anyhow::{Context, Result, anyhow, bail, ensure};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const SCHEMA: u64 = 2;

/// An entry this version cannot use. The original JSON is written back unchanged.
#[derive(Clone, Debug)]
pub struct Damaged {
    raw: Value,
    pub reason: String,
}
impl Damaged {
    /// Whether the entry may ask for particular files or an installed proxy.
    pub fn needs_files(&self) -> bool {
        let proxy = match &self.raw["fg"] {
            Value::Null => false,
            Value::Number(n) => !n.as_u64().is_some_and(|n| n < 6),
            v => ["optiscaler", "dlss_unlocked"].iter().any(|k| v == k),
        };
        let pins = match &self.raw["dlls"] {
            Value::Null => false,
            Value::Object(m) => !m.is_empty(),
            _ => true,
        };
        !self.raw.is_object() || proxy || pins
    }
}
#[derive(Default, Clone)]
pub struct Book {
    pub root: PathBuf,
    /// Name of the activated profile, empty before the first activation.
    pub selected: String,
    /// The profile as it was activated. Later saves leave it alone.
    pub active: Option<Profile>,
    pub active_damaged: Option<Damaged>,
    pub profiles: BTreeMap<String, Profile>,
    pub damaged: BTreeMap<String, Damaged>,
    /// Set after the profiles were taken over for this folder. The entries here stay as they were.
    pub moved: Option<PathBuf>,
}
pub fn file(data: &Path, root: &Path) -> PathBuf {
    data.join("profiles").join(format!("{}.json", id(root)))
}
/// Folders with a profile file that still counts.
pub fn roots(data: &Path) -> Vec<PathBuf> {
    library::entries(&data.join("profiles"))
        .filter_map(|p| {
            let b = Book::read(&p).ok()?;
            (p == file(data, &b.root) && b.moved.is_none()).then_some(b.root)
        })
        .collect()
}
pub fn global_file(data: &Path) -> PathBuf {
    data.join("global.json")
}
/// The default for new games, if there is one.
pub fn global(data: &Path) -> Result<Option<Profile>> {
    let raw: Option<Value> = storage::load_or_default(&global_file(data))
        .context("Vorgabe für neue Spiele nicht lesbar")?;
    raw.map(|v| {
        parse(v).map_err(|d| anyhow!("Vorgabe für neue Spiele nicht nutzbar: {}", d.reason))
    })
    .transpose()
}
/// Never replaces a default that cannot be read.
pub fn save_global(data: &Path, p: &Profile) -> Result<()> {
    let mut p = p.clone();
    p.dlls.clear();
    p.plan()?;
    global(data)?;
    storage::save(&global_file(data), &p)
}
fn parse(raw: Value) -> Result<Profile, Damaged> {
    if !raw.is_object() {
        let reason = "Der Eintrag enthält keine Einstellungen".into();
        return Err(Damaged { raw, reason });
    }
    serde_json::from_value::<Profile>(raw.clone())
        .map_err(|e| e.to_string())
        .and_then(|p| p.validate().map(|_| p).map_err(|e| e.to_string()))
        .map_err(|reason| Damaged { raw, reason })
}
/// Longest name that still fits into a row of the window.
const NAME: usize = 60;
fn check_name(name: &str) -> Result<()> {
    ensure!(!name.trim().is_empty(), "Profilname fehlt");
    ensure!(
        name.chars().count() <= NAME && !name.chars().any(char::is_control),
        "Der Profilname darf höchstens {NAME} Zeichen und keine Steuerzeichen haben"
    );
    Ok(())
}
/// Why `new` must not be stored under this name yet. `known` is the version this window loaded.
pub fn conflict(
    name: &str,
    current: Option<&Profile>,
    known: Option<&Profile>,
    new: &Profile,
) -> Option<String> {
    let text = match (current, known) {
        (None, None) => return None,
        (Some(c), _) if Some(c) == known || c == new => return None,
        (Some(_), None) => {
            format!("Es gibt schon ein Profil „{name}“. Zum Überschreiben noch einmal bestätigen.")
        }
        (Some(_), Some(_)) => format!(
            "„{name}“ wurde in einem anderen Fenster geändert. Zum Überschreiben noch einmal bestätigen."
        ),
        (None, Some(_)) => format!(
            "„{name}“ wurde in einem anderen Fenster gelöscht oder umbenannt. Zum erneuten Anlegen noch einmal bestätigen."
        ),
    };
    Some(text)
}
fn schema(v: &Value) -> Result<u64> {
    match v.get("schema") {
        None => Ok(1),
        Some(n) => n.as_u64().context("Formatangabe der Profildatei ungültig"),
    }
}
impl Book {
    pub fn read(path: &Path) -> Result<Self> {
        let mut v: Value = storage::load(path).context("Profildatei nicht lesbar")?;
        let version = schema(&v)?;
        ensure!(
            (1..=SCHEMA).contains(&version),
            "Die Profildatei stammt aus einer neueren Version des DLSS Managers"
        );
        let mut b = Self {
            root: serde_json::from_value(v["root"].take())
                .context("Spielordner fehlt in der Profildatei")?,
            selected: v["selected"].as_str().unwrap_or_default().into(),
            moved: v["moved"].as_str().map(PathBuf::from),
            ..Default::default()
        };
        let Value::Object(list) = v["profiles"].take() else {
            bail!("Profilliste fehlt in der Profildatei")
        };
        for (name, raw) in list {
            match parse(raw) {
                Ok(p) => {
                    b.profiles.insert(name, p);
                }
                Err(d) => {
                    b.damaged.insert(name, d);
                }
            }
        }
        if version == 1 {
            // alpha.1 started whatever was saved under the selected name.
            b.active = b.profiles.get(&b.selected).cloned();
            b.active_damaged = b.damaged.get(&b.selected).cloned();
        } else if !v["active"].is_null() {
            match parse(v["active"].take()) {
                Ok(p) => b.active = Some(p),
                Err(d) => b.active_damaged = Some(d),
            }
        }
        Ok(b)
    }
    pub fn open(data: &Path, root: &Path) -> Result<Self> {
        let path = file(data, root);
        if path.try_exists()? {
            let b = Self::read(&path)?;
            ensure!(
                b.root == root,
                "Die Profildatei gehört zu einem anderen Spielordner"
            );
            return Ok(b);
        }
        let mut b = Self {
            root: root.into(),
            ..Default::default()
        };
        // The window explains an unusable default, a new game does not have to wait for it.
        let mut profile = global(data).unwrap_or_default().unwrap_or_default();
        profile.dlls.clear();
        b.profiles.insert("Standard".into(), profile);
        Ok(b)
    }
    fn store(&self, path: &Path) -> Result<()> {
        if path.exists() && schema(&storage::load(path)?)? < SCHEMA {
            storage::keep_copy(path, &path.with_extension("alpha1.json"))?;
        }
        let mut profiles = serde_json::Map::new();
        for (name, d) in &self.damaged {
            profiles.insert(name.clone(), d.raw.clone());
        }
        for (name, p) in &self.profiles {
            profiles.insert(name.clone(), serde_json::to_value(p)?);
        }
        let active = match (&self.active, &self.active_damaged) {
            (Some(p), _) => serde_json::to_value(p)?,
            (None, Some(d)) => d.raw.clone(),
            _ => Value::Null,
        };
        storage::save(
            path,
            &json!({"schema": SCHEMA, "root": self.root, "selected": self.selected,
                "active": active, "profiles": profiles, "moved": self.moved}),
        )
    }
    /// Applies one edit to the current file content, so other windows keep their changes.
    fn update(
        data: &Path,
        root: &Path,
        edit: impl FnOnce(&mut Self) -> Result<()>,
    ) -> Result<Self> {
        let path = file(data, root);
        fs::create_dir_all(path.parent().unwrap())?;
        let lock = fs::File::create(data.join("profiles.lock"))?;
        let start = Instant::now();
        while let Err(e) = lock.try_lock() {
            ensure!(
                start.elapsed() < Duration::from_secs(3),
                "Profile werden gerade in einem anderen Fenster gespeichert ({e})"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
        let _lock = storage::Lock(lock);
        let mut b = Self::open(data, root)?;
        let before: Vec<_> = b.damaged.keys().cloned().collect();
        edit(&mut b)?;
        if before.iter().any(|name| !b.damaged.contains_key(name)) {
            storage::keep_copy(&path, &aside(&path))?;
        }
        b.store(&path)?;
        Ok(b)
    }
    /// `known` is the version this window loaded. A different one on disk is not overwritten.
    pub fn save(
        data: &Path,
        root: &Path,
        name: &str,
        profile: &Profile,
        known: Option<&Profile>,
    ) -> Result<Self> {
        check_name(name)?;
        profile.plan()?;
        Self::update(data, root, |b| {
            if let Some(why) = conflict(name, b.profiles.get(name), known, profile) {
                bail!(why)
            }
            b.damaged.remove(name);
            b.profiles.insert(name.into(), profile.clone());
            Ok(())
        })
    }
    /// Whether the launcher uses what was activated under this name.
    pub fn is_active(&self, name: &str) -> bool {
        self.selected == name && (self.active.is_some() || self.active_damaged.is_some())
    }
    /// Refuses to touch a profile that is no longer the one shown in this window.
    pub fn unchanged(&self, name: &str, known: &Profile) -> Result<()> {
        ensure!(
            self.profiles.get(name) == Some(known),
            "„{name}“ wurde in einem anderen Fenster geändert, umbenannt oder gelöscht. Bitte noch einmal ansehen."
        );
        Ok(())
    }
    /// The activated settings stay as they are, only their name follows.
    /// The caller holds `swap::lock`, so no other window is activating the profile meanwhile.
    pub fn rename(data: &Path, root: &Path, old: &str, new: &str, known: &Profile) -> Result<Self> {
        let new = new.trim();
        check_name(new)?;
        Self::update(data, root, |b| {
            b.unchanged(old, known)?;
            ensure!(
                new == old || !b.profiles.contains_key(new) && !b.damaged.contains_key(new),
                "Es gibt schon ein Profil „{new}“. Bitte einen anderen Namen wählen."
            );
            if let Some(p) = b.profiles.remove(old) {
                b.profiles.insert(new.into(), p);
            }
            if b.selected == old {
                b.selected = new.into()
            }
            Ok(())
        })
    }
    /// Without a profile of this name nothing is active under it any more. The caller holds
    /// `swap::lock` and has brought back the original files, see `activation::remove`.
    pub fn remove(data: &Path, root: &Path, name: &str, known: &Profile) -> Result<Self> {
        Self::update(data, root, |b| {
            b.unchanged(name, known)?;
            b.profiles.remove(name);
            if b.selected == name {
                b.selected.clear();
                b.active = None;
                b.active_damaged = None;
            }
            Ok(())
        })
    }
    pub fn set_active(data: &Path, root: &Path, name: &str, profile: &Profile) -> Result<Self> {
        Self::update(data, root, |b| {
            b.selected = name.into();
            b.active = Some(profile.clone());
            b.active_damaged = None;
            b.moved = None;
            Ok(())
        })
    }
    /// The profiles in effect after a takeover, for starters that still name the old folder.
    pub fn follow(mut self, data: &Path) -> Result<Self> {
        // A game may be moved more than once.
        for _ in 0..20 {
            let Some(root) = &self.moved else {
                return Ok(self);
            };
            let b = Self::read(&file(data, root)).context("Übernommene Profile nicht gefunden")?;
            ensure!(
                b.root == *root,
                "Verweis auf den neuen Spielordner ungültig"
            );
            self = b
        }
        bail!("Verweis auf den neuen Spielordner ungültig")
    }
    pub fn current(data: &Path, root: &Path) -> Result<Self> {
        Self::open(data, root)?.follow(data)
    }
    /// Folders inside `root` with own profiles, for example from versions that took the
    /// program folder for the game.
    pub fn former(data: &Path, root: &Path) -> Vec<PathBuf> {
        let all = roots(data).into_iter();
        all.filter(|r| r != root && r.starts_with(root)).collect()
    }
    /// Copies profiles, active state and measurements of `old` to `root`. Nothing is deleted.
    /// Pinned files and backups use full paths and stay valid.
    pub fn take_over(data: &Path, root: &Path, old: &Path) -> Result<String> {
        ensure!(
            old != root && old.starts_with(root),
            "Der alte Ordner gehört nicht zu diesem Spiel"
        );
        let part = old.strip_prefix(root)?.display().to_string();
        Self::copy(data, root, Self::open(data, old)?, &part)
    }
    /// The same for a game folder that is at another place now, `from` became `to`. Files in the
    /// profiles get their new path.
    pub fn move_along(data: &Path, root: &Path, from: &Path, to: &Path) -> Result<String> {
        if !file(data, from).try_exists()? {
            return Ok("Profile waren für den alten Ordner nicht gespeichert.".into());
        }
        // They may have been taken over for the folder above before.
        let source = Self::open(data, from).and_then(|b| b.follow(data));
        let mut source = match source {
            Ok(b) if b.root == root => return Ok("Die Profile waren schon übertragen.".into()),
            Ok(b) => b,
            Err(e) => {
                return Ok(format!(
                    "Die alten Profile sind nicht lesbar und wurden nicht übernommen ({e:#})."
                ));
            }
        };
        let (mut from, mut to) = (from, to);
        while from != source.root
            && from.file_name() == to.file_name()
            && let (Some(a), Some(b)) = (from.parent(), to.parent())
        {
            (from, to) = (a, b)
        }
        for p in source.profiles.values_mut().chain(&mut source.active) {
            let place = |path: PathBuf| match path.strip_prefix(from) {
                Ok(rel) => to.join(rel),
                Err(_) => path,
            };
            let dlls = std::mem::take(&mut p.dlls).into_iter();
            p.dlls = dlls.map(|(path, sha)| (place(path), sha)).collect()
        }
        Self::copy(data, root, source, "verschoben")
    }
    fn copy(data: &Path, root: &Path, source: Self, part: &str) -> Result<String> {
        let old = &source.root;
        let runs = |root: &Path| data.join("runs").join(format!("{}.json", id(root)));
        let mut text = "Profile übernommen. Die alten Dateien bleiben erhalten.".to_owned();
        if runs(old).is_file() {
            if runs(root).exists() {
                text += "\nDie Messungen des alten Ordners wurden nicht übernommen, weil für dieses Spiel schon eigene vorhanden sind."
            }
            storage::keep_copy(&runs(old), &runs(root))?;
        }
        let fresh = !file(data, root).try_exists()?;
        Self::update(data, root, |b| {
            // Only the default for new games, the user has not chosen it here.
            if fresh {
                b.profiles
                    .retain(|name, _| !source.profiles.contains_key(name))
            }
            // The game was here before and has come back.
            if b.moved.take().is_some() {
                b.active = None;
                b.active_damaged = None
            }
            let free = |b: &Self, name: &str| {
                let mut name = name.to_owned();
                while b.profiles.contains_key(&name) || b.damaged.contains_key(&name) {
                    name += &format!(" ({part})")
                }
                name
            };
            let mut selected = source.selected.clone();
            for (name, p) in &source.profiles {
                let renamed = format!("{name} ({part})");
                if let Some(same) = [name, &renamed]
                    .into_iter()
                    .find(|n| b.profiles.get(*n) == Some(p))
                {
                    if *name == source.selected {
                        selected = same.clone()
                    }
                    continue;
                }
                let target = free(b, name);
                if *name == source.selected {
                    selected = target.clone()
                }
                b.profiles.insert(target, p.clone());
            }
            for (name, d) in &source.damaged {
                // Already there after an interrupted takeover.
                if b.damaged.values().any(|known| known.raw == d.raw) {
                    continue;
                }
                b.damaged.insert(free(b, name), d.clone());
            }
            if b.active.is_none() && b.active_damaged.is_none() {
                b.active = source.active.clone();
                b.active_damaged = source.active_damaged.clone();
                b.selected = selected
            }
            Ok(())
        })?;
        // Last step: only now may a starter with the old folder use the new file.
        Self::update(data, old, |b| {
            b.moved = Some(root.into());
            Ok(())
        })?;
        Ok(text)
    }
    pub fn remove_damaged(data: &Path, root: &Path, name: &str) -> Result<Self> {
        Self::update(data, root, |b| {
            b.damaged.remove(name);
            Ok(())
        })
    }
}
fn aside(path: &Path) -> PathBuf {
    let time = chrono::Utc::now().format("%Y-%m-%d_%H-%M-%S_%f");
    path.with_extension(format!("{time}.bad"))
}
/// Moves an unusable profile file out of the way without deleting it.
pub fn set_aside(data: &Path, root: &Path) -> Result<PathBuf> {
    storage::set_aside(&file(data, root))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn setup(content: Value) -> (tempfile::TempDir, PathBuf, PathBuf) {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("game");
        let path = file(t.path(), &root);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut content = content;
        content["root"] = json!(root);
        fs::write(&path, content.to_string()).unwrap();
        (t, root, path)
    }
    #[test]
    fn migrates_alpha1_once_and_keeps_the_original() {
        let (t, root, path) = setup(json!({"selected":"A","profiles":{"A":{"sr":2,"fg":4}}}));
        let original = fs::read(&path).unwrap();
        let b = Book::open(t.path(), &root).unwrap();
        assert_eq!(b.active.as_ref().unwrap().sr, 2);
        assert_eq!(fs::read(&path).unwrap(), original);
        let p = b.profiles["A"].clone();
        Book::save(t.path(), &root, "B", &p, None).unwrap();
        let backup = path.with_extension("alpha1.json");
        assert_eq!(fs::read(&backup).unwrap(), original);
        let v: Value = storage::load(&path).unwrap();
        assert_eq!(v["schema"], 2);
        assert_eq!(v["profiles"]["A"]["fg"], "nv_vfg_vk");
        assert_eq!(v["active"]["sr"], "K");
        Book::save(t.path(), &root, "C", &p, None).unwrap();
        assert_eq!(fs::read(&backup).unwrap(), original);
        assert_eq!(Book::open(t.path(), &root).unwrap().profiles.len(), 3);
    }
    #[test]
    fn damaged_entry_disables_only_itself() {
        let bad = json!({"schema":2,"sr":"Q9","dlls":{"/x":"1"}});
        let (t, root, path) = setup(json!({"schema":2,"selected":"Good",
            "active":{"schema":2,"fps":60},
            "profiles":{"Good":{"schema":2,"fps":60},"Bad":bad}}));
        let b = Book::open(t.path(), &root).unwrap();
        assert_eq!(b.profiles.len(), 1);
        assert!(b.damaged["Bad"].needs_files());
        assert_eq!(b.active.unwrap().fps, 60);
        Book::save(t.path(), &root, "New", &Profile::default(), None).unwrap();
        let v: Value = storage::load(&path).unwrap();
        assert_eq!(v["profiles"]["Bad"], bad);
        let before = fs::read(&path).unwrap();
        Book::remove_damaged(t.path(), &root, "Bad").unwrap();
        assert!(Book::open(t.path(), &root).unwrap().damaged.is_empty());
        let kept = fs::read_dir(path.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| p.extension().is_some_and(|e| e == "bad"))
            .unwrap();
        assert_eq!(fs::read(kept).unwrap(), before);
    }
    #[test]
    fn unreadable_file_is_kept() {
        let (t, root, path) = setup(json!({}));
        fs::write(&path, b"{ broken").unwrap();
        assert!(Book::open(t.path(), &root).is_err());
        assert!(Book::save(t.path(), &root, "A", &Profile::default(), None).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"{ broken");
        let kept = set_aside(t.path(), &root).unwrap();
        assert_eq!(fs::read(kept).unwrap(), b"{ broken");
        Book::save(t.path(), &root, "A", &Profile::default(), None).unwrap();
        let newer = json!({"schema":9,"root":root,"profiles":{}}).to_string();
        fs::write(&path, &newer).unwrap();
        assert!(Book::save(t.path(), &root, "A", &Profile::default(), None).is_err());
        assert_eq!(fs::read(&path).unwrap(), newer.as_bytes());
    }
    #[test]
    fn windows_do_not_drop_each_others_profiles() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("game");
        let fps = |fps| Profile {
            fps,
            ..Default::default()
        };
        let (first, second) = (
            Book::open(t.path(), &root).unwrap(),
            Book::open(t.path(), &root).unwrap(),
        );
        Book::save(t.path(), &root, "One", &fps(30), first.profiles.get("One")).unwrap();
        let b = Book::save(t.path(), &root, "Two", &fps(60), second.profiles.get("Two")).unwrap();
        assert!(b.profiles.contains_key("One") && b.profiles.contains_key("Two"));
        // The second window never saw "One" and must not replace it blindly.
        assert!(Book::save(t.path(), &root, "One", &fps(90), second.profiles.get("One")).is_err());
        assert_eq!(
            Book::open(t.path(), &root).unwrap().profiles["One"],
            fps(30)
        );
        assert!(b.selected.is_empty() && b.active.is_none());
        // Deleted in one window, still open in the other one.
        Book::remove(t.path(), &root, "One", &fps(30)).unwrap();
        let save = |known: Option<&Profile>| Book::save(t.path(), &root, "One", &fps(30), known);
        let e = save(Some(&fps(30))).err().unwrap().to_string();
        assert!(e.contains("gelöscht"), "{e}");
        save(None).unwrap();
        for changed in [
            Book::remove(t.path(), &root, "One", &fps(31)),
            Book::rename(t.path(), &root, "One", "Three", &fps(31)),
        ] {
            assert!(changed.is_err());
        }
    }
    #[test]
    fn renaming_takes_the_active_state_along() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("game");
        let (p, edited) = (
            Profile::default(),
            Profile {
                fps: 60,
                ..Default::default()
            },
        );
        Book::save(t.path(), &root, "A", &p, None).unwrap();
        Book::set_active(t.path(), &root, "A", &p).unwrap();
        Book::save(t.path(), &root, "A", &edited, Some(&p)).unwrap();
        for bad in ["", " ", "Standard", "x\ny", &"x".repeat(NAME + 1)] {
            assert!(Book::rename(t.path(), &root, "A", bad, &edited).is_err());
        }
        Book::rename(t.path(), &root, "A", " B ", &edited).unwrap();
        let b = Book::open(t.path(), &root).unwrap();
        assert!(b.is_active("B") && !b.profiles.contains_key("A"));
        // Saved changes were not activated and renaming does not do that either.
        assert_eq!((b.active.as_ref(), &b.profiles["B"]), (Some(&p), &edited));
        Book::rename(t.path(), &root, "Standard", "C", &p).unwrap();
        assert!(Book::open(t.path(), &root).unwrap().is_active("B"));
        Book::remove(t.path(), &root, "C", &p).unwrap();
        let b = Book::remove(t.path(), &root, "B", &edited).unwrap();
        assert!(b.profiles.is_empty() && b.active.is_none() && b.selected.is_empty());
    }
    #[test]
    fn takeover_keeps_everything() {
        let bad = json!({"schema":2,"sr":"Q9"});
        let t = tempfile::tempdir().unwrap();
        let game = t.path().join("Demo");
        let old = game.join("bin/x64");
        let path = file(t.path(), &old);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let content = json!({"root":old,"selected":"A",
            "profiles":{"A":{"fps":30},"B":{"fps":60},"Bad":bad}});
        fs::write(&path, content.to_string()).unwrap();
        let runs = |root: &Path| t.path().join("runs").join(format!("{}.json", id(root)));
        storage::save(&runs(&old), &json!(["run"])).unwrap();
        let own = Profile {
            fps: 90,
            ..Default::default()
        };
        Book::save(t.path(), &game, "A", &own, None).unwrap();

        Book::take_over(t.path(), &game, &old).unwrap();
        let b = Book::open(t.path(), &game).unwrap();
        assert_eq!(b.profiles["A"], own);
        assert_eq!(b.profiles["A (bin/x64)"].fps, 30);
        assert_eq!(b.profiles["B"].fps, 60);
        assert_eq!(b.damaged["Bad"].raw, bad);
        assert_eq!(b.selected, "A (bin/x64)");
        assert_eq!(b.active.unwrap().fps, 30);
        assert_eq!(
            fs::read(runs(&game)).unwrap(),
            fs::read(runs(&old)).unwrap()
        );
        // The old file keeps its content and the alpha 1 original.
        let before = Book::open(t.path(), &old).unwrap();
        assert_eq!((before.profiles.len(), before.selected.as_str()), (2, "A"));
        assert_eq!(before.moved, Some(game.clone()));
        let backup = fs::read_to_string(path.with_extension("alpha1.json")).unwrap();
        assert_eq!(backup, content.to_string());
        // Repeating it, for example after an interruption, adds nothing.
        Book::take_over(t.path(), &game, &old).unwrap();
        assert_eq!(Book::open(t.path(), &game).unwrap().damaged.len(), 1);
        assert!(Book::take_over(t.path(), &old, &game).is_err());
    }
    #[test]
    fn broken_global_default_does_not_block_new_games() {
        let t = tempfile::tempdir().unwrap();
        fs::write(t.path().join("global.json"), r#"{"schema":2,"fg":"?"}"#).unwrap();
        let b = Book::open(t.path(), &t.path().join("g")).unwrap();
        assert_eq!(b.profiles["Standard"], Profile::default());
        assert!(format!("{:#}", global(t.path()).unwrap_err()).contains("„fg“"));
    }
    #[test]
    fn unusable_entries_are_explained_in_german() {
        let bad = |v: Value| {
            let (t, root, _) = setup(json!({"schema":2,"profiles":{"X":v}}));
            Book::open(t.path(), &root).unwrap().damaged["X"]
                .reason
                .clone()
        };
        for (entry, part) in [
            (json!("text"), "keine Einstellungen"),
            (json!(null), "keine Einstellungen"),
            (
                json!({"schema":2,"fps":"60"}),
                "Ungültiger Wert \"60\" für „fps“",
            ),
            (json!({"schema":2,"hud":1}), "Ungültiger Wert 1 für „hud“"),
            (json!({"schema":2,"fps":-5}), "Ungültiger Wert -5 für „fps“"),
            (
                json!({"schema":2,"dlls":[1]}),
                "Ungültiger Wert [1] für „dlls“",
            ),
            (json!({"schema":2,"fg":7}), "Unbekannter Wert 7 für „fg“"),
            (
                json!({"schema":2,"logs":"x"}),
                "Unbekannter Wert \"x\" für „logs“",
            ),
            (json!({"schema":2,"neu":1}), "Unbekannte Einstellung „neu“"),
            (json!({"schema":2,"fps":5000}), "außerhalb des Bereichs"),
            (json!({"schema":9}), "neueren Version"),
        ] {
            let text = bad(entry);
            assert!(text.contains(part), "{text}");
            assert!(
                !text.contains("invalid") && !text.contains("expected"),
                "{text}"
            );
        }
    }
}
