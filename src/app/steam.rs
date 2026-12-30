//! The profile launcher in Steam: what to enter, whether it is there, and the start itself.
use super::*;
use crate::{
    library::{Package, Steam},
    profile,
    starter::{self, Entry},
};
use std::{path::Path, process::Command};

/// What was found out about the Steam installations of one game, in the order of `Game::steams`.
pub(super) type Sides = Vec<Entry>;
#[derive(Default)]
pub(super) struct Launcher {
    pub found: Option<(PathBuf, Sides)>,
    read: Option<Instant>,
    reading: bool,
}
impl Launcher {
    pub fn outdated(&mut self) {
        *self = Self {
            reading: self.reading,
            ..Default::default()
        }
    }
    pub fn arrived(&mut self, root: PathBuf, sides: Sides) {
        self.reading = false;
        self.found = Some((root, sides))
    }
    fn sides(&self, g: &Game) -> Option<&Sides> {
        self.found
            .as_ref()
            .filter(|(root, list)| *root == g.root && list.len() == g.steams.len())
            .map(|(_, list)| list)
    }
}
impl Manager {
    /// Steam's files change while the app is open, so they are read again every few seconds.
    pub(super) fn read_launcher(&mut self, ui: &Ui) {
        const EVERY: Duration = Duration::from_secs(5);
        let Some(g) = self.game.as_ref().filter(|g| !g.steams.is_empty()) else {
            return;
        };
        if self.launcher.reading || self.launcher.read.is_some_and(|t| t.elapsed() < EVERY) {
            return;
        }
        let (data, root, steams) = (self.root.clone(), g.root.clone(), g.steams.clone());
        self.launcher.reading = true;
        self.launcher.read = Some(Instant::now());
        self.work(ui, move || {
            let sides = steams.iter().map(|s| starter::check(&data, &root, s));
            Event::Launcher(root.clone(), sides.collect())
        });
        ui.ctx().request_repaint_after(EVERY);
    }
}
fn name(s: &Steam) -> &'static str {
    match s.package {
        Package::Native => "Steam",
        Package::Flatpak => "Steam (Flatpak)",
        Package::Snap => "Steam (Snap)",
    }
}
/// Asks Steam to start the game with the launch options that are stored there.
fn applaunch(s: &Steam) -> Command {
    let line: &[&str] = match s.package {
        Package::Native => &["steam"],
        Package::Flatpak => &["flatpak", "run", "com.valvesoftware.Steam"],
        Package::Snap => &["snap", "run", "steam"],
    };
    let mut cmd = Command::new(line[0]);
    cmd.args(&line[1..])
        .args(["-applaunch", &s.app.to_string()]);
    cmd
}
fn describe(ui: &mut Ui, e: &Entry) {
    let yellow = |ui: &mut Ui, text: String| {
        ui.colored_label(Color32::YELLOW, text);
    };
    match e {
        Entry::Set => {
            ui.colored_label(GREEN, "Der Profilstarter steht in den Startoptionen.");
            return;
        }
        Entry::Missing(now) => {
            yellow(ui, "Der Profilstarter steht nicht in den Startoptionen. Steam startet das Spiel ohne dein Profil. Die Zeile oben kopieren und in Steam eintragen.".into());
            if !now.is_empty() {
                ui.label("Dort steht zurzeit etwas anderes. Beim Eintragen ersetzen oder den Profilstarter direkt vor %command% setzen:");
                ui.monospace(now);
            }
        }
        Entry::Other => yellow(ui, "In den Startoptionen steht der Profilstarter für einen anderen Spielordner. Die Zeile oben neu eintragen.".into()),
        Entry::Gone(path) => yellow(ui, format!("Der eingetragene Profilstarter zeigt auf ein Programm, das es nicht mehr gibt: {}. So startet das Spiel nicht. Die Zeile oben neu eintragen.", path.display())),
        Entry::NoCommand => yellow(ui, "Hinter dem Profilstarter fehlt %command%. So startet das Spiel nicht. Die Zeile oben neu eintragen.".into()),
        Entry::Unknown(why) => {
            yellow(ui, format!("Ob der Profilstarter eingetragen ist, lässt sich nicht feststellen. {why}"));
            ui.label("Bitte in Steam unter Eigenschaften → Startoptionen nachsehen.");
        }
    }
    ui.weak("Gerade erst eingetragen? Steam schreibt neue Startoptionen möglicherweise erst beim Beenden auf die Festplatte.");
}
/// `current` says that the profile in the editor is the active one.
pub(super) fn launcher_card(
    ui: &mut Ui,
    g: &Game,
    launcher: &Launcher,
    app: Option<&Path>,
    current: bool,
) -> anyhow::Result<()> {
    ui.strong("Profilstarter in Steam");
    let Some(app) = app else {
        ui.colored_label(Color32::YELLOW, MOVED);
        return Ok(());
    };
    let cmd = format!("{} %command%", line(app, &g.root));
    ui.label("Diese Zeile einmal in Steam eintragen, unter Eigenschaften → Allgemein → Startoptionen. Danach gilt immer das Profil, das hier aktiv ist.");
    ui.monospace(&cmd);
    if ui.button("Profilstarter kopieren").clicked() {
        ui.ctx().copy_text(cmd)
    }
    if !current {
        ui.label("Was du unten bearbeitest, ist noch nicht aktiviert. Beim Start gilt das aktive Profil.");
    }
    let sides = launcher.sides(g);
    let mut result = Ok(());
    for (i, steam) in g.steams.iter().enumerate() {
        let entry = sides.map(|s| &s[i]);
        if g.steams.len() > 1 || steam.package != Package::Native {
            ui.separator();
            ui.strong(name(steam));
        }
        match entry {
            Some(e) => describe(ui, e),
            None => {
                ui.weak("Startoptionen werden gelesen …");
            }
        }
        // Steam starts games that were added by hand under another number, which is not stored.
        if steam.added {
            continue;
        }
        let fits = matches!(entry, None | Some(Entry::Set | Entry::Unknown(_)));
        let label = if fits {
            "In Steam starten"
        } else {
            "Trotzdem in Steam starten"
        };
        ui.push_id(i, |ui| {
            let hint = "Steam verwendet die dort gespeicherten Startoptionen";
            if ui.button(label).on_hover_text(hint).clicked() {
                result = applaunch(steam)
                    .spawn()
                    .map(drop)
                    .map_err(|e| anyhow::anyhow!("{} ließ sich nicht starten ({e})", name(steam)))
            }
        });
    }
    result
}
pub(super) const MOVED: &str = "Die Programmdatei liegt nicht mehr an ihrem Platz, deshalb bitte DLSS Manager schließen und neu öffnen.";
/// What starts a program with the active profile of a game.
pub(super) fn line(app: &Path, root: &Path) -> String {
    let quoted = app.to_string_lossy().replace('\'', "'\"'\"'");
    format!("'{quoted}' --run {}", profile::id(root))
}
