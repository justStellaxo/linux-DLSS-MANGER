//! Makes a saved profile effective: matching DLLs first, then the start options.
use crate::{
    book::Book,
    catalog::{self, Item, LABELS},
    confirm,
    library::{Finding, Inventory, Runner},
    profile::Profile,
    swap::{self, Change, History},
};
use anyhow::{Context, Result, ensure};
use std::path::{Path, PathBuf};

pub type Installed = Vec<(PathBuf, Result<Item, String>)>;

pub fn inspect(inv: &Inventory) -> Installed {
    inv.dlls
        .iter()
        .map(|p| {
            let item = catalog::read(p)
                .map(|(data, mut i)| {
                    i.signature = Some(catalog::signature(i.kind, &data));
                    i
                })
                .map_err(|e| e.to_string());
            (p.clone(), item)
        })
        .collect()
}
/// Turns off wrappers that are not installed and says so.
pub fn drop_missing(p: &mut Profile, has: impl Fn(&str) -> bool) -> Vec<String> {
    let mut notes = Vec::new();
    let mut off = |on: &mut bool, tool: &str, label: &str| {
        if *on && !has(tool) {
            *on = false;
            notes.push(format!(
                "{label} ist nicht installiert (Programm „{tool}“ fehlt). Das Spiel startet ohne {label}."
            ))
        }
    };
    off(&mut p.gamescope, "gamescope", "Gamescope");
    off(&mut p.gamemode, "gamemoderun", "GameMode");
    let hud = if p.gamescope { "mangoapp" } else { "mangohud" };
    off(&mut p.hud, hud, "MangoHud");
    notes
}
/// What activating a profile would do right now.
#[derive(Default)]
pub struct Outlook {
    pub changes: Vec<Change>,
    /// One line per changed file.
    pub steps: Vec<String>,
    pub blockers: Vec<String>,
    pub hints: Vec<String>,
    /// Needs a yes of its own before the files go back.
    pub question: Option<String>,
}
impl Outlook {
    fn ready(&self, agreed: Option<&str>) -> Result<()> {
        ensure!(self.blockers.is_empty(), "{}", self.blockers.join("\n"));
        if let Some(q) = self.question.as_deref().filter(|q| agreed != Some(q)) {
            anyhow::bail!("Es wurde nichts geändert. {q}")
        }
        Ok(())
    }
}
pub struct State<'a> {
    pub root: &'a Path,
    pub inventory: &'a Inventory,
    pub installed: &'a Installed,
    pub catalog: &'a [Item],
    pub history: &'a History,
    pub runner: &'a Runner,
}
pub fn outlook(p: &Profile, s: &State, has: impl Fn(&str) -> bool) -> Outlook {
    let mut o = Outlook::default();
    let short = |path: &Path| {
        path.strip_prefix(s.root)
            .unwrap_or(path)
            .display()
            .to_string()
    };
    // Missing programs come first, without Gamescope some options need other variables.
    let mut started = p.clone();
    let missing = drop_missing(&mut started, has);
    match started.plan_for(s.runner) {
        Ok(plan) => {
            let doubt = plan.doubt(s.runner);
            o.hints.extend(plan.notes);
            o.hints.extend(doubt)
        }
        Err(e) => o.blockers.push(e.to_string()),
    }
    if s.history
        .iter()
        .any(|(_, h)| h.concerns(s.root) && h.open())
    {
        o.blockers.push("Ein früherer DLL-Wechsel wurde unterbrochen. Zuerst unter „Sicherungen“ wiederherstellen oder abschließen.".into())
    }
    let moved = s.inventory.moved.iter().filter(|m| !m.held.is_empty());
    o.blockers.extend(moved.map(swap::Moved::block));
    let mut back = true;
    let known: Vec<_> = s.installed.iter().map(|(p, _)| p.as_path()).collect();
    let touched = swap::touched(s.history, s.root);
    let lost = swap::unreadable(s.history, s.root);
    let mut updated = Vec::new();
    for (path, item) in s.installed {
        let pin = p.dlls.get(path).filter(|sha| !sha.is_empty());
        let before = match item {
            Ok(i) => i,
            Err(e) => {
                if !lost.contains(path) && (pin.is_some() || touched.contains(path)) {
                    o.blockers.push(format!("{} · {e}", short(path)))
                }
                continue;
            }
        };
        let original = swap::original(s.history, path, &before.sha);
        let target = pin.unwrap_or(&original);
        if *target == before.sha {
            continue;
        }
        if *target == original && swap::updated(s.history, path, &s.inventory.steam) {
            updated.push(short(path))
        }
        if target.is_empty() {
            // Added earlier next to the library of the game.
            o.steps.push(format!(
                "{} · hinzugefügte Version {} wird entfernt · {}",
                LABELS[before.kind],
                before.version,
                short(path)
            ));
            o.changes.push(Change {
                path: path.clone(),
                before: before.clone(),
                after: Item {
                    kind: before.kind,
                    ..Default::default()
                },
            });
            continue;
        }
        let entry = s
            .catalog
            .iter()
            .find(|i| i.kind == before.kind && i.sha == *target);
        if *target != original
            && let Some(why) = entry.and_then(Item::refusal)
        {
            o.blockers.push(format!("{} · {why}", short(path)));
            continue;
        }
        let after = match entry {
            Some(i) => i.clone(),
            // Taken from the backup if the catalog no longer has it.
            None if *target == original => Item {
                kind: before.kind,
                version: String::new(),
                sha: original.clone(),
                source: "Sicherung".into(),
                ..Default::default()
            },
            None => {
                o.blockers.push(format!(
                    "{} · Die gewählte Version fehlt im Katalog. Zuerst laden oder importieren.",
                    short(path)
                ));
                continue;
            }
        };
        back &= *target == original;
        o.steps.push(format!(
            "{} · {} → {}{} · {}",
            LABELS[before.kind],
            before.version,
            if *target == original { "Original " } else { "" },
            after.version,
            short(path)
        ));
        o.changes.push(Change {
            path: path.clone(),
            before: before.clone(),
            after,
        });
    }
    o.blockers.extend(lost.iter().map(|p| {
        format!(
            "{} ist getauscht, lässt sich aber nicht lesen. Die Zugriffsrechte der Datei und ihrer Ordner prüfen.",
            short(p)
        )
    }));
    o.question = (!updated.is_empty()).then(|| {
        format!(
            "{} {}\nGehört die Datei zum Update, unter „Sicherungen“ beim passenden Wechsel „Datei im Spiel behalten …“ wählen.",
            swap::UPDATED,
            updated.join(", ")
        )
    });
    for (path, sha) in p.pins() {
        if known.contains(&path.as_path()) {
            continue;
        }
        if let Some(change) = swap::rules::addition(path, sha, &known, s.catalog) {
            if let Some(why) = change.after.refusal() {
                o.blockers.push(format!("{} · {why}", short(path)));
                continue;
            }
            back = false;
            o.steps.push(format!(
                "{} · Version {} kommt zur Bibliothek des Spiels hinzu · {}",
                LABELS[change.after.kind],
                change.after.version,
                short(path)
            ));
            o.changes.push(change)
        } else {
            o.blockers.push(format!(
                "{} fehlt im Spiel. Die Auswahl im Katalog anpassen.",
                short(path)
            ))
        }
    }
    let installed = s
        .installed
        .iter()
        .filter_map(|(p, i)| Some((p.as_path(), i.as_ref().ok()?)));
    let version = |kind: usize, sha: &str| {
        let items = installed.clone().map(|(_, i)| i).chain(s.catalog);
        let mut same = items.filter(|i| i.kind == kind && i.sha == sha);
        same.next().map(|i| i.version.clone())
    };
    let planned = swap::rules::planned(s.history, installed.clone(), &o.changes);
    if let Some(why) = swap::rules::problem(&planned, &s.inventory.extras, &version) {
        o.blockers.push(why)
    }
    let inv = s.inventory;
    let texts =
        |list: &[Finding]| confirm::short(&list.iter().map(|f| f.text.clone()).collect::<Vec<_>>());
    if let Some(reason) = inv.update.reason() {
        let list = if o.changes.is_empty() {
            &mut o.hints
        } else {
            &mut o.blockers
        };
        list.push(reason.into())
    }
    if !inv.protected.is_empty() {
        if p.mods() || !back {
            o.blockers.push(format!(
                "Anti-Cheat gefunden. Ausgetauschte DLLs und Mods sind hier gesperrt, sie können zu einer Kontosperre führen.\n{}",
                texts(&inv.blocked_by)
            ))
        } else {
            o.hints.push(format!(
                "Anti-Cheat gefunden. Das Spiel startet ohne Profiloptionen.\n{}",
                texts(&inv.blocked_by)
            ))
        }
    } else if inv.incomplete {
        if p.pins().next().is_some() || p.proxy_mod() || !back {
            o.blockers.push(format!(
                "Der Spielordner ließ sich nicht vollständig prüfen. DLL-Wechsel und Proxy-Mods sind deshalb gesperrt.\n{}",
                texts(&inv.incomplete_by)
            ))
        } else {
            o.hints.push(format!(
                "Der Spielordner ließ sich nicht vollständig prüfen. Das Spiel startet ohne Profiloptionen.\n{}",
                texts(&inv.incomplete_by)
            ))
        }
    }
    o.hints.extend(inv.notes.iter().cloned());
    o.hints.extend(missing);
    o
}
/// Changes the files and then the profile file, or neither of them.
fn switch(
    guard: &swap::Guard,
    data: &Path,
    root: &Path,
    changes: &[Change],
    record: impl FnOnce() -> Result<Book>,
) -> Result<()> {
    let backup = if changes.is_empty() {
        None
    } else {
        Some(swap::apply(guard, data, root, changes)?)
    };
    if let Err(e) = record() {
        if let Some(dir) = backup {
            swap::undo(guard, data, &dir)
                .with_context(|| format!("Profil nicht gespeichert ({e:#})"))?
        }
        return Err(e);
    }
    Ok(())
}
/// Moves the swaps and profiles of `from` to the folder that the game is in now.
pub fn transfer(data: &Path, root: &Path, from: &Path) -> Result<String> {
    let guard = swap::lock(data)?;
    let mut text = String::new();
    // Swaps of the program folder and of the whole game can build on each other.
    while let Some(m) = swap::moved(data, root)
        .into_iter()
        .find(|m| m.from == from || !text.is_empty() && m.related(from) && !m.held.is_empty())
    {
        swap::transferable(data, root, &m)?;
        // The journals come last. As long as one names the old folder, the question returns.
        let profiles = Book::move_along(data, root, &m.from, &m.to)?;
        swap::transfer(&guard, data, &m)
            .context("Nur ein Teil wurde übertragen. Bitte noch einmal versuchen")?;
        if text.is_empty() {
            text = format!(
                "Wechsel übertragen. „Original“ und „Wiederherstellen“ gelten jetzt für diesen Ordner. {profiles}"
            )
        }
    }
    ensure!(
        !text.is_empty(),
        "Hier ist nichts mehr zu übertragen. „Neu prüfen“ wählen."
    );
    Ok(text)
}
/// Renames a saved profile. If it is active, it stays active under the new name.
pub fn rename(data: &Path, root: &Path, old: &str, new: &str, known: &Profile) -> Result<Book> {
    let _guard = swap::lock(data)?;
    Book::rename(data, root, old, new, known)
}
/// Deletes a saved profile. The active one is switched off with it: the game gets its own files
/// back, and the launcher reports from then on that no profile is active.
/// `agreed` is the question of `Outlook` that the user has said yes to.
pub fn remove(
    data: &Path,
    root: &Path,
    name: &str,
    known: &Profile,
    agreed: Option<&str>,
) -> Result<String> {
    let guard = swap::lock(data)?;
    let book = Book::open(data, root)?;
    book.unchanged(name, known)?;
    if !book.is_active(name) {
        Book::remove(data, root, name, known)?;
        return Ok(format!("Profil „{name}“ gelöscht."));
    }
    let history = swap::snapshots(data);
    ensure!(
        root.is_dir() || !history.iter().any(|(_, s)| s.live() && s.concerns(root)),
        "Der Spielordner ist nicht erreichbar, getauschte Dateien lassen sich nicht zurückholen. Das Laufwerk einhängen. Wurde das Spiel verschoben, es unter „Spiele“ am neuen Ort öffnen. Ist es gelöscht, den Wechsel unter „Sicherungen“ abschließen."
    );
    let inventory = confirm::inventory(data, root);
    let installed = inspect(&inventory);
    let o = outlook(
        &Profile::default(),
        &State {
            root,
            inventory: &inventory,
            installed: &installed,
            catalog: &catalog::items(data),
            history: &history,
            runner: &Runner::default(),
        },
        |_| true,
    );
    o.ready(agreed)?;
    switch(&guard, data, root, &o.changes, || {
        Book::remove(data, root, name, known)
            .context("Profil nicht gelöscht, die DLLs sind unverändert")
    })?;
    let mut text = format!("Profil „{name}“ gelöscht. ");
    text += &match o.changes.len() {
        0 => "Das Spiel hatte schon seine eigenen DLLs.".into(),
        1 => "Das Original der DLL ist zurück.".to_owned(),
        n => format!("Die Originale von {n} DLLs sind zurück."),
    };
    text += "\nFür dieses Spiel ist jetzt kein Profil aktiv. Der Profilstarter startet es ohne Profil und meldet das. Ein anderes Profil aktivieren oder den Eintrag aus den Startoptionen löschen.";
    Ok(text)
}
/// Saves the profile, switches the DLLs and only then marks the profile as active. For `agreed`
/// see `remove`.
pub fn activate(
    data: &Path,
    root: &Path,
    name: &str,
    profile: &Profile,
    known: Option<&Profile>,
    runner: &Runner,
    agreed: Option<&str>,
) -> Result<String> {
    let guard = swap::lock(data)?;
    let inventory = confirm::inventory(data, root);
    let o = outlook(
        profile,
        &State {
            root,
            inventory: &inventory,
            installed: &inspect(&inventory),
            catalog: &catalog::items(data),
            history: &swap::snapshots(data),
            runner,
        },
        crate::system::installed,
    );
    o.ready(agreed)?;
    Book::save(data, root, name, profile, known)?;
    switch(&guard, data, root, &o.changes, || {
        Book::set_active(data, root, name, profile)
            .context("Profil nicht aktiviert, die DLLs sind unverändert")
    })?;
    let files = match o.changes.len() {
        0 => "Die DLLs passen bereits.".into(),
        1 => "1 DLL gewechselt und gesichert.".into(),
        n => format!("{n} DLLs gewechselt und gesichert."),
    };
    let mut text = format!("Profil „{name}“ ist aktiv. {files}");
    for hint in o.hints {
        text += &format!("\n{hint}")
    }
    Ok(text)
}
/// After files were restored by hand: does the active profile still get what it asks for?
pub fn mismatch(data: &Path, root: &Path) -> Option<String> {
    let book = Book::current(data, root).ok()?;
    let p = book.active?;
    p.pins()
        .any(|(path, sha)| catalog::read(path).map_or(true, |(_, i)| i.sha != *sha))
        .then(|| {
            format!(
                "Das aktive Profil „{}“ verlangt andere DLLs. Vor dem nächsten Start unter „Profile“ ein Profil aktivieren.",
                book.selected
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{library::NAMES, testpe::dll};
    use std::fs;

    struct Setup {
        _tmp: tempfile::TempDir,
        data: PathBuf,
        game: PathBuf,
        path: PathBuf,
        first: Item,
        second: Item,
    }
    fn setup() -> Setup {
        let tmp = tempfile::tempdir().unwrap();
        let (data, game) = (tmp.path().join("data"), tmp.path().join("game"));
        fs::create_dir_all(&data).unwrap();
        fs::create_dir_all(&game).unwrap();
        let path = game.join(NAMES[0]);
        fs::write(&path, dll(NAMES[0], [3, 7, 0, 0], b"")).unwrap();
        let put = |v| catalog::put(&data, 0, &dll(NAMES[0], [310, v, 0, 0], b""), "Test").unwrap();
        let (first, second) = (put(1), put(2));
        Setup {
            _tmp: tmp,
            data,
            game,
            path,
            first,
            second,
        }
    }
    impl Setup {
        fn pin(&self, item: &Item) -> Profile {
            let mut p = Profile::default();
            p.dlls.insert(self.path.clone(), item.sha.clone());
            p
        }
        fn version(&self) -> String {
            catalog::read(&self.path).unwrap().1.version
        }
        fn activate(&self, name: &str, p: &Profile) -> Result<String> {
            let book = Book::open(&self.data, &self.game).unwrap();
            activate(
                &self.data,
                &self.game,
                name,
                p,
                book.profiles.get(name),
                &Runner::default(),
                None,
            )
        }
        fn active(&self) -> String {
            Book::open(&self.data, &self.game).unwrap().selected
        }
    }
    #[test]
    fn switching_profiles_switches_files_and_returns_to_the_original() {
        let t = setup();
        t.activate("One", &t.pin(&t.first)).unwrap();
        assert_eq!(t.version(), "310.1.0.0");
        let text = t.activate("Two", &t.pin(&t.second)).unwrap();
        assert!(text.contains("1 DLL gewechselt"), "{text}");
        assert_eq!(t.version(), "310.2.0.0");
        t.activate("Plain", &Profile::default()).unwrap();
        assert_eq!(t.version(), "3.7.0.0");
        assert_eq!(t.active(), "Plain");
        let text = t.activate("Plain", &Profile::default()).unwrap();
        assert!(text.contains("passen bereits"), "{text}");
        t.activate("One", &t.pin(&t.first)).unwrap();
        assert_eq!(t.version(), "310.1.0.0");
        // A game update becomes the new original.
        fs::write(&t.path, dll(NAMES[0], [4, 0, 0, 0], b"")).unwrap();
        assert!(mismatch(&t.data, &t.game).is_some());
        t.activate("Plain", &Profile::default()).unwrap();
        assert_eq!(t.version(), "4.0.0.0");
        t.activate("Two", &t.pin(&t.second)).unwrap();
        t.activate("Plain", &Profile::default()).unwrap();
        assert_eq!(t.version(), "4.0.0.0");
        assert!(mismatch(&t.data, &t.game).is_none());
    }
    #[test]
    fn saving_changes_neither_files_nor_the_active_profile() {
        let t = setup();
        t.activate("One", &t.pin(&t.first)).unwrap();
        let known = t.pin(&t.first);
        let p = t.pin(&t.second);
        Book::save(&t.data, &t.game, "One", &p, Some(&known)).unwrap();
        assert_eq!(t.version(), "310.1.0.0");
        let b = Book::open(&t.data, &t.game).unwrap();
        assert_eq!((b.active.unwrap(), &b.profiles["One"]), (known, &p));
    }
    #[test]
    fn blocked_activation_changes_nothing() {
        let t = setup();
        t.activate("One", &t.pin(&t.first)).unwrap();
        let mut unknown = t.pin(&t.second);
        unknown
            .dlls
            .insert(t.game.join("x").join(NAMES[1]), "0".into());
        assert!(t.activate("Two", &unknown).is_err());
        unknown = t.pin(&t.second);
        unknown.dlls.insert(t.path.clone(), "0".repeat(64));
        let e = t.activate("Two", &unknown).unwrap_err().to_string();
        assert!(e.contains("Katalog"), "{e}");
        let used = fs::File::open(&t.path).unwrap();
        assert!(t.activate("Two", &t.pin(&t.second)).is_err());
        drop(used);
        fs::create_dir(t.game.join("EasyAntiCheat")).unwrap();
        let e = t
            .activate("Two", &t.pin(&t.second))
            .unwrap_err()
            .to_string();
        assert!(e.contains("Anti-Cheat"), "{e}");
        assert_eq!(
            (t.version(), t.active()),
            ("310.1.0.0".into(), "One".into())
        );
        // The way back to the game's own files stays open.
        t.activate("Plain", &Profile::default()).unwrap();
        assert_eq!(t.version(), "3.7.0.0");
    }
    #[test]
    fn native_libraries_follow_the_profile() {
        let t = setup();
        let name = |v| format!("libnvidia-ngx-dlss.so.{v}");
        let file = |v| crate::elf::library(&name(v), true, b"");
        fs::write(t.game.join(name("3.7.10")), file("3.7.10")).unwrap();
        let item = catalog::store(&t.data, 14, &file("310.9.16"), "Test").unwrap();
        let new = t.game.join(name("310.9.16"));
        let mut p = Profile::default();
        p.dlls.insert(new.clone(), item.sha.clone());
        let e = t.activate("Neu", &p).unwrap_err().to_string();
        assert!(e.contains("Trotzdem verwenden"), "{e}");
        catalog::accept(&t.data, &item.sha).unwrap();
        t.activate("Neu", &p).unwrap();
        assert_eq!(fs::read(&new).unwrap(), file("310.9.16"));
        assert!(mismatch(&t.data, &t.game).is_none());
        assert!(t.activate("Neu", &p).unwrap().contains("passen bereits"));
        t.activate("Plain", &Profile::default()).unwrap();
        assert!(!new.exists() && t.game.join(name("3.7.10")).exists());
        // Without the game's own library there is nothing to add to.
        fs::remove_file(t.game.join(name("3.7.10"))).unwrap();
        assert!(t.activate("Neu", &p).is_err());
        assert!(!new.exists());
    }
    #[test]
    fn streamline_needs_all_files_in_the_profile() {
        use crate::signature::testca::{Style, sign};
        let t = setup();
        let mut p = Profile::default();
        for name in ["sl.common.dll", "sl.interposer.dll"] {
            let file = |minor| sign(dll(name, [2, minor, 0, 0], b""), &Style::default());
            let path = t.game.join(name);
            fs::write(&path, file(7)).unwrap();
            let kind = crate::library::component(&path).unwrap();
            let item = catalog::store(&t.data, kind, &file(10), "Test").unwrap();
            p.dlls.insert(path, item.sha);
        }
        let mut half = p.clone();
        half.dlls.pop_first();
        let e = t.activate("Halb", &half).unwrap_err().to_string();
        assert!(e.contains("verschiedener Versionen"), "{e}");
        t.activate("Ganz", &p).unwrap();
        let version = || {
            catalog::read(&t.game.join("sl.common.dll"))
                .unwrap()
                .1
                .version
        };
        assert_eq!(version(), "2.10.0.0");
        t.activate("Plain", &Profile::default()).unwrap();
        assert_eq!(version(), "2.7.0.0");
    }
    #[test]
    fn deleting_the_active_profile_brings_the_originals_back() {
        let t = setup();
        let (one, two) = (t.pin(&t.first), t.pin(&t.second));
        t.activate("One", &one).unwrap();
        Book::save(&t.data, &t.game, "Two", &two, None).unwrap();
        // Another profile goes without touching the game.
        remove(&t.data, &t.game, "Two", &two, None).unwrap();
        assert_eq!(
            (t.version(), t.active()),
            ("310.1.0.0".into(), "One".into())
        );
        // Nothing is half done if the files cannot return.
        let used = fs::File::open(&t.path).unwrap();
        assert!(remove(&t.data, &t.game, "One", &one, None).is_err());
        assert_eq!(
            (t.version(), t.active()),
            ("310.1.0.0".into(), "One".into())
        );
        drop(used);
        assert!(remove(&t.data, &t.game, "One", &two, None).is_err());
        // Neither if the game is out of reach.
        let away = t.game.with_extension("weg");
        fs::rename(&t.game, &away).unwrap();
        let e = remove(&t.data, &t.game, "One", &one, None)
            .unwrap_err()
            .to_string();
        assert!(e.contains("nicht erreichbar"), "{e}");
        fs::rename(&away, &t.game).unwrap();
        rename(&t.data, &t.game, "One", "Neu", &one).unwrap();
        assert_eq!(
            (t.version(), t.active()),
            ("310.1.0.0".into(), "Neu".into())
        );
        let text = remove(&t.data, &t.game, "Neu", &one, None).unwrap();
        assert!(text.contains("Original der DLL ist zurück"), "{text}");
        assert!(text.contains("kein Profil aktiv"), "{text}");
        assert_eq!((t.version(), t.active()), ("3.7.0.0".into(), String::new()));
        assert!(swap::swapped(&swap::snapshots(&t.data), &t.game).is_empty());
        // A swap that is running in another window comes first.
        let guard = swap::lock(&t.data).unwrap();
        assert!(rename(&t.data, &t.game, "Standard", "X", &Profile::default()).is_err());
        drop(guard);
    }
    #[test]
    fn missing_programs_are_named() {
        let mut p = Profile {
            gamescope: true,
            hud: true,
            gamemode: true,
            ..Default::default()
        };
        let notes = drop_missing(&mut p, |tool| tool == "mangohud");
        assert_eq!(notes.len(), 2);
        assert!(p.hud && !p.gamescope && !p.gamemode);
        assert!(drop_missing(&mut p, |_| true).is_empty());
    }
}
