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
            let item = catalog::read(p).map(|(_, i)| i).map_err(|e| e.to_string());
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
    let mut back = true;
    for (path, item) in s.installed {
        let pin = p.dlls.get(path).filter(|sha| !sha.is_empty());
        let before = match item {
            Ok(i) => i,
            Err(e) => {
                if pin.is_some() {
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
        let known = s
            .catalog
            .iter()
            .find(|i| i.kind == before.kind && i.sha == *target);
        let after = match known {
            Some(i) => i.clone(),
            // Taken from the backup if the catalog no longer has it.
            None if *target == original => Item {
                kind: before.kind,
                version: String::new(),
                sha: original.clone(),
                source: "Sicherung".into(),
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
    for (path, _) in p.pins() {
        if !s.installed.iter().any(|(known, _)| known == path) {
            o.blockers.push(format!(
                "{} fehlt im Spiel. Die Auswahl im Katalog anpassen.",
                short(path)
            ))
        }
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
/// Saves the profile, switches the DLLs and only then marks the profile as active.
pub fn activate(
    data: &Path,
    root: &Path,
    name: &str,
    profile: &Profile,
    known: Option<&Profile>,
    runner: &Runner,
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
    ensure!(o.blockers.is_empty(), "{}", o.blockers.join("\n"));
    Book::save(data, root, name, profile, known)?;
    let backup = if o.changes.is_empty() {
        None
    } else {
        Some(swap::apply(&guard, data, root, &o.changes)?)
    };
    if let Err(e) = Book::set_active(data, root, name, profile) {
        if let Some(dir) = backup {
            swap::undo(&guard, data, &dir)
                .with_context(|| format!("Profil nicht gespeichert ({e:#})"))?
        }
        return Err(e.context("Profil nicht aktiviert, die DLLs sind unverändert"));
    }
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
                book.profiles.get(name).or(Some(p)),
                &Runner::default(),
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
