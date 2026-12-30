//! Profile launcher for `--run`. The decision table is documented in docs/handbuch.md.
use crate::{
    activation,
    book::Book,
    catalog, confirm, evidence, flatpak,
    library::{self, Runner, RunnerKind, SteamUpdate, from_command},
    notify,
    profile::{
        self, INDICATOR, Plan,
        support::{self, Feature, Support},
    },
    storage,
    swap::{self, Place},
    system,
};
use anyhow::{Context, Result, anyhow, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsString,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
    time::Duration,
};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Started,
    /// Started, but without the options named in `notes`.
    Reduced,
    Blocked,
}
/// Result of the last start, shown in the app.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Report {
    /// Seconds since 1970, UTC.
    pub time: i64,
    pub game: PathBuf,
    pub profile: String,
    pub outcome: Outcome,
    pub notes: Vec<String>,
    /// The game's prefix shows the DLSS indicator because a profile asked for it.
    #[serde(default)]
    pub indicator: bool,
}
impl Report {
    pub fn when(&self) -> String {
        chrono::DateTime::from_timestamp(self.time, 0)
            .map(|t| {
                t.with_timezone(&chrono::Local)
                    .format("%d.%m.%Y %H:%M")
                    .to_string()
            })
            .unwrap_or_default()
    }
    pub fn title(&self) -> &'static str {
        match self.outcome {
            Outcome::Started => "Spiel mit Profil gestartet",
            Outcome::Reduced => "Spiel ohne einen Teil des Profils gestartet",
            Outcome::Blocked => "Spielstart angehalten",
        }
    }
}
fn report_file(data: &Path, key: &str) -> PathBuf {
    let name = if valid(key) { key } else { "unbekannt" };
    data.join("starts").join(format!("{name}.json"))
}
pub fn last(data: &Path, root: &Path) -> Option<Report> {
    storage::load(&report_file(data, &profile::id(root))).ok()
}
/// The most recent start of any game.
pub fn latest(data: &Path) -> Option<Report> {
    library::entries(&data.join("starts"))
        .filter_map(|p| storage::load::<Report>(&p).ok())
        .max_by_key(|r| r.time)
}
fn valid(key: &str) -> bool {
    key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Preparing the logs of a run may take this long, then the game starts without them.
const PATIENCE: Duration = Duration::from_secs(1);
const INTERRUPTED: &str = "Ein DLL-Wechsel wurde unterbrochen. Im DLSS Manager unter „Sicherungen“ wiederherstellen oder abschließen.";
#[derive(Default)]
struct Start {
    game: PathBuf,
    profile: String,
    plan: Plan,
    notes: Vec<String>,
    indicator: bool,
    /// What the logs of this run are compared with later.
    run: evidence::Record,
}
const MOVED: &str = "Das Spiel im DLSS Manager unter „Spiele“ am neuen Ort öffnen, die Frage zum Verschieben beantworten oder dort ein Profil aktivieren.";
const INCOMPLETE: &str = "Der Spielordner ließ sich nicht vollständig prüfen, und im Spiel liegen getauschte DLLs. Ob ein Anti-Cheat vorhanden ist, bleibt damit unklar.";
/// Files in the game that are not its own.
struct Files<'a> {
    data: &'a Path,
    root: &'a Path,
    swapped: Vec<PathBuf>,
}
impl<'a> Files<'a> {
    fn of(data: &'a Path, history: &swap::History, root: &'a Path) -> Result<Self> {
        let mut swapped = swap::swapped(history, root);
        // A swap from another folder may have come along with the game.
        swapped.extend(swap::moved(data, root).into_iter().flat_map(|m| m.held));
        let short = |p: &PathBuf| p.strip_prefix(root).unwrap_or(p).display().to_string();
        if let Some(p) = swap::unreadable(history, root).first() {
            bail!(
                "Eine getauschte Datei lässt sich nicht lesen: {}. Die Zugriffsrechte der Datei und ihrer Ordner prüfen.",
                short(p)
            )
        }
        Ok(Self {
            data,
            root,
            swapped,
        })
    }
    fn inventory(&self) -> library::Inventory {
        confirm::inventory(self.data, self.root)
    }
}
/// A start without a profile. Swapped files need the same checks as with one, a game with its own
/// files needs none.
fn unprofiled(data: &Path, history: &swap::History, root: &Path, start: &mut Start) -> Result<()> {
    if root.canonicalize().ok().as_deref() != Some(root) {
        // The game runs from somewhere else, and its swapped files may be there as well.
        if swap::touched(history, root).is_empty() {
            return Ok(());
        }
        match swap::place(data, history, root) {
            Place::Held(at) => bail!(swap::elsewhere(&at)),
            Place::Clean(at) => start.notes.push(format!(
                "Das Spiel liegt jetzt in {} und hat dort eigene DLLs. Dort den Profilstarter neu kopieren.",
                at.display()
            )),
            Place::Unknown => bail!(
                "Der Spielordner {} fehlt oder wurde verschoben, und darin waren DLLs getauscht. {MOVED}",
                root.display()
            ),
        }
        return Ok(());
    }
    let files = Files::of(data, history, root)?;
    if files.swapped.is_empty() {
        return Ok(());
    }
    let inv = files.inventory();
    ensure!(
        inv.update != SteamUpdate::Running,
        "{}",
        inv.update.reason().unwrap_or_default()
    );
    ensure!(
        inv.protected.is_empty(),
        "Anti-Cheat gefunden, und im Spiel liegen getauschte DLLs. Damit droht eine Kontosperre. Im DLSS Manager ein Profil ohne DLL-Auswahl aktivieren, das holt die Originale zurück.\n{}",
        confirm::short(&inv.reasons())
    );
    ensure!(
        !inv.incomplete,
        "{INCOMPLETE}\n{}",
        confirm::short(&inv.reasons())
    );
    let names = files.swapped.iter();
    let names = names.map(|p| p.strip_prefix(root).unwrap_or(p).display().to_string());
    start.notes.push(format!(
        "Im Spiel liegen noch getauschte DLLs: {}. Für die Originale im DLSS Manager ein Profil ohne DLL-Auswahl aktivieren.",
        names.collect::<Vec<_>>().join(", ")
    ));
    Ok(())
}
/// Decides what may run. An error means the game must not start.
fn prepare(
    data: &Path,
    key: &str,
    start: &mut Start,
    has: impl Fn(&str) -> bool,
    runner: impl Fn(&Path) -> Runner,
) -> Result<()> {
    ensure!(
        valid(key),
        "Die Startoption ist unvollständig. Im DLSS Manager den Profilstarter neu kopieren."
    );
    let history = swap::snapshots(data);
    if let Some((_, s)) = history
        .iter()
        .find(|(_, s)| s.open() && profile::id(&s.game) == key)
    {
        start.game = s.game.clone();
        bail!(INTERRUPTED)
    }
    let unreadable = swap::damaged(data)
        .into_iter()
        .find(|d| !d.released && d.game.as_ref().is_some_and(|g| profile::id(g) == key));
    if let Some(d) = unreadable {
        start.game = d.game.clone().unwrap_or_default();
        bail!(d.block())
    }
    let file = data.join("profiles").join(format!("{key}.json"));
    if !file.exists() {
        start
            .notes
            .push("Kein gespeichertes Profil gefunden. Das Spiel startet ohne Profil.".into());
        // Without the profile only the backups still tell which game this is.
        let mut games = history.iter().map(|(_, s)| &s.game);
        let Some(root) = games.find(|g| profile::id(g) == key) else {
            return Ok(());
        };
        start.game = root.clone();
        return unprofiled(data, &history, root, start);
    }
    let book = Book::read(&file)
        .context("Profile nicht lesbar, festgelegte DLLs lassen sich nicht prüfen. Das Spiel im DLSS Manager öffnen")?;
    ensure!(
        profile::id(&book.root) == key,
        "Die Profildatei gehört zu einem anderen Spielordner. Im DLSS Manager den Profilstarter neu kopieren."
    );
    let book = book.follow(data)?;
    start.game = book.root.clone();
    start.indicator = last(data, &book.root).is_some_and(|r| r.indicator);
    ensure!(
        !history
            .iter()
            .any(|(_, s)| s.open() && s.concerns(&book.root)),
        INTERRUPTED
    );
    if let Some(d) = swap::damaged_for(data, &book.root) {
        bail!(d.block())
    }
    start.profile = book.selected.clone();
    let Some(mut p) = book.active else {
        if let Some(d) = book.active_damaged {
            ensure!(
                !d.needs_files(),
                "Das aktive Profil ist nicht lesbar und verlangt bestimmte Dateien. Im DLSS Manager ein Profil aktivieren. ({})",
                d.reason
            );
            start.notes.push(format!(
                "Das aktive Profil ist nicht lesbar. Das Spiel startet ohne Profil. ({})",
                d.reason
            ));
        } else {
            start
                .notes
                .push("Kein Profil aktiv. Das Spiel startet ohne Profil.".into());
        }
        return unprofiled(data, &history, &book.root, start);
    };
    // Pinned files and installed proxies only make sense together with the checks below.
    let bound = p.pins().next().is_some() || p.proxy_mod();
    if book.root.canonicalize().ok().as_ref() != Some(&book.root) {
        ensure!(!bound, "Der Spielordner wurde verschoben. {MOVED}");
        start
            .notes
            .push("Der Spielordner wurde verschoben. Das Spiel startet ohne Profil.".into());
        return unprofiled(data, &history, &book.root, start);
    }
    // An update that only waits changes no files yet, and pinned files are compared below.
    let update = library::update(&book.root);
    ensure!(
        update != SteamUpdate::Running,
        "{}",
        update.reason().unwrap_or_default()
    );
    let asked = [p.gamescope, p.gamemode, p.hud];
    start.notes = activation::drop_missing(&mut p, has);
    let missing: Vec<_> = ["Gamescope", "GameMode", "MangoHud"]
        .iter()
        .zip(asked.iter().zip([p.gamescope, p.gamemode, p.hud]))
        .filter(|(_, (before, now))| **before && !now)
        .map(|(name, _)| format!("{name}: nicht angefordert, weil es nicht installiert ist. Es hilft, {name} zu installieren."))
        .collect();
    // Steam may use another Proton by now than when the profile was activated.
    let runner = runner(&book.root);
    let mut plan = match p.plan_for(&runner) {
        Ok(plan) => plan,
        Err(e) if p.mods() => return Err(e.context("Das aktive Profil ist ungültig")),
        Err(e) => {
            start.notes = vec![format!(
                "Das aktive Profil ist ungültig. Das Spiel startet ohne Profil. ({e})"
            )];
            return unprofiled(data, &history, &book.root, start);
        }
    };
    let files = Files::of(data, &history, &book.root)?;
    let swapped = !files.swapped.is_empty();
    let options = !plan.env.is_empty() || !plan.wrappers.is_empty();
    if options || bound || swapped {
        let inv = files.inventory();
        if !inv.protected.is_empty() {
            ensure!(
                !p.mods() && !swapped,
                "Anti-Cheat gefunden. Mit ausgetauschten DLLs oder Mods droht eine Kontosperre. Im DLSS Manager ein Profil ohne DLL-Auswahl und Mods aktivieren.\n{}",
                confirm::short(&inv.reasons())
            );
            start.notes = vec![format!(
                "Anti-Cheat gefunden. Das Spiel startet ohne Profiloptionen.\n{}",
                confirm::short(&inv.reasons())
            )];
            return Ok(());
        }
        if inv.incomplete {
            ensure!(
                !bound,
                "Der Spielordner ließ sich nicht vollständig prüfen, das Profil verlangt aber bestimmte Dateien.\n{}",
                confirm::short(&inv.reasons())
            );
            ensure!(!swapped, "{INCOMPLETE}\n{}", confirm::short(&inv.reasons()));
            start.notes = vec![format!(
                "Der Spielordner ließ sich nicht vollständig prüfen. Das Spiel startet ohne Profiloptionen.\n{}",
                confirm::short(&inv.reasons())
            )];
            return Ok(());
        }
        for (path, sha) in p.pins() {
            ensure!(
                inv.dlls.contains(path) && catalog::read(path).is_ok_and(|(_, i)| i.sha == *sha),
                "DLL-Profil passt nicht zu den Dateien im Spiel: {}. Nach einem Spielupdate das Profil im DLSS Manager neu aktivieren.",
                path.strip_prefix(&book.root).unwrap_or(path).display()
            );
        }
    }
    start.notes.append(&mut plan.notes);
    // Before the reset below, which is not a wish of the profile.
    start.run = evidence::Record {
        root: book.root.clone(),
        profile: book.selected.clone(),
        level: p.logs,
        runner: runner.clone(),
        requested: plan.env.clone(),
        wrappers: plan.wrappers.clone(),
        skipped: missing.into_iter().chain(plan.skipped.clone()).collect(),
        ..Default::default()
    };
    let shown = plan.env.contains_key(INDICATOR);
    let can = support::check(Feature::Indicator, &runner);
    let reset = start.indicator
        && !shown
        && matches!(can, Support::Yes | Support::Unknown)
        && runner.kind != RunnerKind::Native
        && std::env::var_os(INDICATOR).is_none();
    if reset {
        // Valve's Proton leaves the switch in the prefix, turning it off takes one more start.
        let off = "DLSSIndicator=0,DLSSGIndicator=0";
        plan.env.insert(INDICATOR.into(), off.into());
    }
    start.indicator = shown || start.indicator && !reset;
    start.plan = plan;
    Ok(())
}
fn report(data: Option<&Path>, key: &str, start: &Start, outcome: Outcome) {
    let mut r = Report {
        time: chrono::Utc::now().timestamp(),
        game: start.game.clone(),
        profile: start.profile.clone(),
        outcome,
        notes: start.notes.clone(),
        indicator: start.indicator,
    };
    // After a takeover the app looks for the report under the new folder.
    let own = profile::id(&start.game);
    let key = if start.game.as_os_str().is_empty() {
        key
    } else {
        &own
    };
    if outcome == Outcome::Blocked {
        let before = data.and_then(|d| storage::load::<Report>(&report_file(d, key)).ok());
        r.indicator = before.is_some_and(|b| b.indicator)
    }
    for note in &r.notes {
        eprintln!("DLSS Manager · {note}")
    }
    if let Some(data) = data
        && let Err(e) = storage::save(&report_file(data, key), &r)
    {
        eprintln!("DLSS Manager · Startbericht nicht gespeichert · {e}")
    }
    if outcome != Outcome::Started {
        let name = start.game.file_name().unwrap_or_default().to_string_lossy();
        let text = r.notes.join("\n");
        let body = if name.is_empty() {
            text
        } else {
            format!("{name}\n{text}")
        };
        notify::send(r.title(), &body);
    }
}
/// Sends the logs of this run to a folder of its own. They only inform, so nothing that goes wrong
/// here keeps the game from starting. Returns the folder.
fn keep_logs(data: &Path, start: &mut Start, args: &[OsString]) -> Option<PathBuf> {
    let (tx, rx) = mpsc::channel();
    let (data, args) = (data.to_owned(), args.to_owned());
    let run = std::mem::take(&mut start.run);
    // On a thread of its own, a disk that does not answer would hold up the game otherwise.
    let begun = thread::Builder::new().spawn(move || {
        let _ = tx.send(evidence::begin(&data, run, &args, &|key| {
            std::env::var_os(key)
        }));
    });
    let result = match begun {
        Ok(_) => rx
            .recv_timeout(PATIENCE)
            .unwrap_or_else(|_| Err(anyhow!("Der Datenordner antwortet zu langsam"))),
        Err(e) => Err(e.into()),
    };
    match result {
        Ok(begun) => begun.map(|(dir, env)| {
            start.plan.env.extend(env);
            dir
        }),
        Err(e) => {
            eprintln!("DLSS Manager · Kein Protokoll zu diesem Lauf · {e:#}");
            None
        }
    }
}
/// Where the app keeps the profiles. Programs inside a Flatpak have a data folder of their own, and
/// an empty one there must not look as if the user had no profiles.
pub fn data() -> Result<PathBuf> {
    let Some(dir) = flatpak::shared(|key| std::env::var_os(key)) else {
        return storage::directory();
    };
    let dir = dir.join("dlss-manager");
    if dir.join("profiles").is_dir() {
        return Ok(dir);
    }
    // The steps in the app only exist for Steam.
    let id = std::env::var("FLATPAK_ID").unwrap_or_default();
    let help = if id == flatpak::ID {
        "Steam läuft als Flatpak und sieht die Profile nicht. Im DLSS Manager das Spiel unter „Profile“ öffnen und den Schritten für das Flatpak folgen.".into()
    } else {
        format!(
            "Der Launcher läuft als Flatpak ({id}) und sieht die Profile nicht. Als Flatpak unterstützt DLSS Manager bisher nur Steam. Den Profilstarter dort wieder austragen, dann startet das Spiel ohne Profil."
        )
    };
    bail!("{help} Gesucht wurde in {}", dir.display())
}
/// Replaces this process with the game. Returns only if that was not possible.
pub fn run(data: Result<PathBuf>, key: &str, args: Vec<OsString>) {
    let mut start = Start::default();
    let result = (|| -> Result<()> {
        let data = data.as_ref().map_err(|e| anyhow!("{e:#}"))?;
        // Kept until `exec` closes the file.
        let _guard = swap::start_lock(data, Duration::from_secs(3))?;
        let runner = |root: &Path| from_command(&args, root, &|key| std::env::var_os(key));
        prepare(data, key, &mut start, system::installed, runner)?;
        ensure!(!args.is_empty(), "Spielbefehl fehlt");
        let logs = keep_logs(data, &mut start, &args);
        let mut cmd = start.plan.command(args)?;
        report(
            Some(data),
            key,
            &start,
            if start.notes.is_empty() {
                Outcome::Started
            } else {
                Outcome::Reduced
            },
        );
        let e = cmd.exec();
        // There was no run.
        if let Some(dir) = logs {
            let _ = std::fs::remove_dir_all(dir);
        }
        let program = cmd.get_program().to_string_lossy();
        Err(match e.kind() {
            std::io::ErrorKind::NotFound => {
                anyhow!("Das Programm „{program}“ wurde nicht gefunden.")
            }
            _ => anyhow!("„{program}“ ließ sich nicht starten ({e})."),
        })
    })();
    if let Err(e) = result {
        start.notes = vec![format!("{e:#}")];
        report(data.ok().as_deref(), key, &start, Outcome::Blocked);
    }
}

#[cfg(test)]
mod safety;
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{catalog::Item, confirm, profile::Profile, swap::Change, testpe::dll};
    use std::fs;

    struct Setup {
        _tmp: tempfile::TempDir,
        data: PathBuf,
        root: PathBuf,
        path: PathBuf,
        new: Item,
    }
    const NAME: &str = library::NAMES[0];
    fn setup(root: &str) -> Setup {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let (data, root) = (base.join("data"), base.join(root));
        fs::create_dir_all(&data).unwrap();
        fs::create_dir_all(&root).unwrap();
        let path = root.join(NAME);
        fs::write(&path, dll(NAME, [3, 7, 0, 0], b"")).unwrap();
        let new = catalog::put(&data, 0, &dll(NAME, [310, 1, 0, 0], b""), "Test").unwrap();
        let t = Setup {
            _tmp: tmp,
            data,
            root,
            path,
            new,
        };
        t.activate(&t.root);
        t
    }
    impl Setup {
        /// Active profile with the installed DLL pinned.
        fn activate(&self, root: &Path) {
            let mut p = Profile::default();
            let sha = catalog::read(&self.path).unwrap().1.sha;
            p.dlls.insert(self.path.clone(), sha);
            Book::set_active(&self.data, root, "Demo", &p).unwrap();
        }
        fn swap(&self) -> Result<PathBuf> {
            let change = Change {
                path: self.path.clone(),
                before: catalog::read(&self.path)?.1,
                after: self.new.clone(),
            };
            let guard = swap::lock(&self.data)?;
            swap::apply(&guard, &self.data, &self.root, &[change])
        }
        fn start(&self, root: &Path) -> Result<Start> {
            let mut start = Start::default();
            let runner = |_: &Path| Runner::default();
            prepare(&self.data, &profile::id(root), &mut start, |_| true, runner)?;
            Ok(start)
        }
        #[track_caller]
        fn both_refuse(&self, reason: &str) {
            for e in [
                self.swap().unwrap_err(),
                self.start(&self.root).err().expect("Start erlaubt"),
            ] {
                let e = format!("{e:#}");
                assert!(e.contains(reason), "{e}");
            }
        }
    }
    #[test]
    fn swap_and_start_refuse_while_steam_updates() {
        let t = setup("steamapps/common/Demo");
        let flags = |n: u32| {
            let text =
                format!(r#""AppState" {{ "appid" "42" "installdir" "Demo" "StateFlags" "{n}" }}"#);
            fs::write(t.root.join("../../appmanifest_42.acf"), text).unwrap()
        };
        flags(4 | 1024);
        t.both_refuse("Steam ändert gerade die Dateien");
        flags(4 | 2);
        assert!(t.swap().is_err());
        assert!(t.start(&t.root).unwrap().notes.is_empty());
        flags(4);
        t.start(&t.root).unwrap();
        t.swap().unwrap();
    }
    #[test]
    fn swap_and_start_use_the_same_confirmation() {
        let t = setup("Ablage/Spiel");
        fs::create_dir_all(t.root.join("Daten")).unwrap();
        fs::create_dir_all(t.root.join("../Anderes/EasyAntiCheat")).unwrap();
        t.both_refuse("Easy Anti-Cheat");
        let seen = library::inventory(&t.root);
        assert!(seen.root_uncertain);
        confirm::accept(&t.data, &t.root, &seen).unwrap();
        t.start(&t.root).unwrap();
        fs::create_dir(t.root.join("Daten/BattlEye")).unwrap();
        t.both_refuse("BattlEye");
        fs::remove_dir(t.root.join("Daten/BattlEye")).unwrap();
        fs::create_dir(t.root.join("Neu")).unwrap();
        t.both_refuse("Easy Anti-Cheat");
        confirm::accept(&t.data, &t.root, &library::inventory(&t.root)).unwrap();
        t.swap().unwrap();
    }
    #[test]
    fn unreadable_journal_stops_its_game_until_it_was_seen() {
        let t = setup("Spiele/Demo");
        let dir = t.swap().unwrap();
        t.activate(&t.root);
        t.start(&t.root).unwrap();
        let journal = dir.join("journal.json");
        let text = fs::read_to_string(&journal).unwrap();
        fs::write(&journal, &text[..text.len() - 20]).unwrap();
        let e = t.start(&t.root).err().expect("Start erlaubt").to_string();
        assert!(e.contains("nicht lesbar"), "{e}");
        swap::release(&t.data, &dir).unwrap();
        t.start(&t.root).unwrap();
        fs::write(&journal, "").unwrap();
        t.start(&t.root).unwrap();
    }
    #[test]
    fn starter_of_the_old_folder_follows_a_takeover() {
        let t = setup("Spiele/Demo/bin/x64");
        let game = t.root.join("../..").canonicalize().unwrap();
        assert_eq!(Book::former(&t.data, &game), std::slice::from_ref(&t.root));
        Book::take_over(&t.data, &game, &t.root).unwrap();
        assert!(Book::former(&t.data, &game).is_empty());
        let start = t.start(&t.root).unwrap();
        assert_eq!((start.game, start.profile), (game.clone(), "Demo".into()));
        // The new folder decides from now on.
        let p = Profile {
            fps: 77,
            ..Default::default()
        };
        Book::set_active(&t.data, &game, "Neu", &p).unwrap();
        assert_eq!(t.start(&t.root).unwrap().profile, "Neu");
        // A swap that was interrupted under the old folder still stops the game.
        let dir = t.swap().unwrap();
        let journal = dir.join("journal.json");
        let text = fs::read_to_string(&journal).unwrap();
        fs::write(&journal, text.replace("Angewendet", "Wechsel läuft")).unwrap();
        for root in [&t.root, &game] {
            assert!(t.start(root).is_err());
        }
    }

    /// A game that writes what the real components would write, with the current time.
    const GAME: &str = r#"#!/bin/sh
export PATH=/usr/bin:/bin
fill() { sed -e "s/@LOCAL@/$(date '+%F %T')/" -e "s/@UTC@/$(date -u '+%F %T')/" "$1"; }
fill "$FIXTURES/nvapi64.log" > "$DXVK_NVAPI_LOG_PATH/nvapi64.log"
mkdir -p "$XDG_STATE_HOME/nv-vfg-vk"
fill "$FIXTURES/vfg-layer.log" > "$XDG_STATE_HOME/nv-vfg-vk/layer.log"
"#;
    /// `run` replaces the process, so this test starts itself once more and becomes the game there.
    #[test]
    fn a_started_game_leaves_a_run_that_can_be_evaluated() {
        const DATA: &str = "DLSS_MANAGER_TEST_DATA";
        const ID: &str = "DLSS_MANAGER_TEST_ID";
        if let Some(data) = std::env::var_os(DATA) {
            let data = PathBuf::from(data);
            let game = data.join("../GE-Proton11-20/proton").into();
            let args = vec![game, "waitforexitandrun".into(), "Game (x64).exe".into()];
            run(Ok(data), &std::env::var(ID).unwrap(), args);
            panic!("Das Spiel ist nicht gestartet");
        }
        let t = setup("Spiel");
        let base = t.data.parent().unwrap();
        let proton = base.join("GE-Proton11-20");
        fs::create_dir(&proton).unwrap();
        fs::write(proton.join("version"), "1765000000 GE-Proton11-20\n").unwrap();
        // Written by another process, see `tool` in tests/launch.rs.
        let script = "printf %s \"$2\" > \"$1\" && chmod 755 \"$1\"";
        let written = std::process::Command::new("/bin/sh")
            .args(["-c", script, "sh"])
            .arg(proton.join("proton"))
            .arg(GAME)
            .status();
        assert!(written.unwrap().success());
        let start = |p: &Profile| {
            Book::set_active(&t.data, &t.root, "Demo", p).unwrap();
            let out = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "launch::tests::a_started_game_leaves_a_run_that_can_be_evaluated",
                ])
                .env(DATA, &t.data)
                .env(ID, profile::id(&t.root))
                .env(
                    "FIXTURES",
                    concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/evidence"),
                )
                .env("HOME", base)
                .env("XDG_STATE_HOME", base.join("state"))
                .env("SteamAppId", "570")
                .env_remove("DXVK_NVAPI_LOG_PATH")
                .env_remove("DXVK_NVAPI_LOG_LEVEL")
                .output()
                .unwrap();
            assert!(out.status.success(), "{out:?}");
            evidence::report(&t.data, &t.root, 0).unwrap().unwrap()
        };
        let p = Profile {
            sr: 2,
            mode: 2,
            fg: 4,
            indicator: true,
            ..Default::default()
        };
        let r = start(&p);
        assert_eq!(r.record.runner.kind, RunnerKind::GeProton);
        assert_eq!(r.record.profile, "Demo");
        let state = |r: &evidence::Report, what: &str| {
            let check = r.checks.iter().find(|c| c.what == what);
            check
                .unwrap_or_else(|| panic!("{what}: {:?}", r.checks))
                .state
        };
        use evidence::State::*;
        for (what, want) in [
            ("Super Resolution, Vorgaben", Confirmed),
            ("Super Resolution, Modell", Confirmed),
            // The fixture answers with Balanced instead of Quality.
            ("Super Resolution, Modus", Contradicted),
            ("DLSS-Anzeige im Spiel", Confirmed),
            ("Frame-Generation-Anzeige im Spiel", NoEvidence),
            ("Video FG", Confirmed),
            ("Video FG, Faktor", Confirmed),
        ] {
            assert_eq!(state(&r, what), want, "{what}");
        }
        assert_eq!(r.checks.len(), 7);
        // Turning the display off again is the launcher's own addition and not a wish.
        let r = start(&Profile {
            sr: 2,
            ..Default::default()
        });
        assert_eq!(r.total, 2);
        assert!(!last(&t.data, &t.root).unwrap().indicator);
        assert!(!r.record.requested.contains_key(INDICATOR));
        assert!(r.checks.iter().all(|c| !c.what.contains("Anzeige")));
    }
}
