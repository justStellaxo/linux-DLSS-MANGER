//! Profile launcher for `--run`. The decision table is documented in docs/handbuch.md.
use crate::{
    activation, book::Book, catalog, library, notify, profile, profile::Plan, storage, swap, system,
};
use anyhow::{Context, Result, anyhow, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsString,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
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

#[derive(Default)]
struct Start {
    game: PathBuf,
    profile: String,
    plan: Plan,
    notes: Vec<String>,
}
/// Decides what may run. An error means the game must not start.
fn prepare(data: &Path, key: &str, start: &mut Start, has: impl Fn(&str) -> bool) -> Result<()> {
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
        bail!(
            "Ein DLL-Wechsel wurde unterbrochen. Im DLSS Manager unter „Sicherungen“ wiederherstellen oder abschließen."
        )
    }
    let file = data.join("profiles").join(format!("{key}.json"));
    if !file.exists() {
        start.notes.push(
            "Kein gespeichertes Profil gefunden. Das Spiel startet ohne Profil. Bei Steam als Flatpak liegt der Datenordner an anderer Stelle.".into(),
        );
        return Ok(());
    }
    let book = Book::read(&file)
        .context("Profile nicht lesbar, festgelegte DLLs lassen sich nicht prüfen. Das Spiel im DLSS Manager öffnen")?;
    ensure!(
        profile::id(&book.root) == key,
        "Die Profildatei gehört zu einem anderen Spielordner. Im DLSS Manager den Profilstarter neu kopieren."
    );
    start.game = book.root.clone();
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
        return Ok(());
    };
    // Pinned files and installed proxies only make sense together with the checks below.
    let bound = p.pins().next().is_some() || p.proxy_mod();
    if book.root.canonicalize().ok().as_ref() != Some(&book.root) {
        ensure!(
            !bound,
            "Der Spielordner wurde verschoben. Das Spiel im DLSS Manager neu auswählen und dort ein Profil aktivieren."
        );
        start
            .notes
            .push("Der Spielordner wurde verschoben. Das Spiel startet ohne Profil.".into());
        return Ok(());
    }
    start.notes = activation::drop_missing(&mut p, has);
    let plan = match p.plan() {
        Ok(plan) => plan,
        Err(e) if p.mods() => return Err(e.context("Das aktive Profil ist ungültig")),
        Err(e) => {
            start.notes = vec![format!(
                "Das aktive Profil ist ungültig. Das Spiel startet ohne Profil. ({e})"
            )];
            return Ok(());
        }
    };
    let swapped = !swap::swapped(&history, &book.root).is_empty();
    let options = !plan.env.is_empty() || !plan.wrappers.is_empty();
    if options || bound || swapped {
        let inv = library::inventory(&book.root);
        if !inv.protected.is_empty() {
            ensure!(
                !p.mods() && !swapped,
                "Anti-Cheat gefunden ({}). Mit ausgetauschten DLLs oder Mods droht eine Kontosperre. Im DLSS Manager ein Profil ohne DLL-Auswahl und Mods aktivieren.",
                inv.protected.join(", ")
            );
            start.notes =
                vec!["Anti-Cheat gefunden. Das Spiel startet ohne Profiloptionen.".into()];
            return Ok(());
        }
        if inv.incomplete && (options || bound) {
            ensure!(
                !bound,
                "Der Spielordner ließ sich nicht vollständig prüfen, das Profil verlangt aber bestimmte Dateien. Zugriffsrechte und Verknüpfungen im Spielordner prüfen."
            );
            start.notes = vec![
                "Der Spielordner ließ sich nicht vollständig prüfen. Das Spiel startet ohne Profiloptionen.".into(),
            ];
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
    start.plan = plan;
    Ok(())
}
fn report(data: Option<&Path>, key: &str, start: &Start, outcome: Outcome) {
    let r = Report {
        time: chrono::Utc::now().timestamp(),
        game: start.game.clone(),
        profile: start.profile.clone(),
        outcome,
        notes: start.notes.clone(),
    };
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
/// Replaces this process with the game. Returns only if that was not possible.
pub fn run(data: Result<PathBuf>, key: &str, args: Vec<OsString>) {
    let mut start = Start::default();
    let result = (|| -> Result<()> {
        let data = data.as_ref().map_err(|e| anyhow!("{e:#}"))?;
        // Kept until `exec` closes the file.
        let _guard = swap::start_lock(data, Duration::from_secs(3))?;
        prepare(data, key, &mut start, system::installed)?;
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
