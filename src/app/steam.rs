//! The profile launcher in Steam: what to enter, whether it is there, and the start itself.
use super::*;
use crate::{
    flatpak::{self, Access},
    library::{Package, Steam},
    profile,
    starter::{self, Entry},
};
use std::{path::Path, process::Command};

use super::profiles::program_file;

/// What was found out about the Steam installations of one game, in the order of `Game::steams`.
pub(super) type Sides = Vec<Side>;
pub(super) struct Side {
    entry: Entry,
    sandbox: Option<flatpak::State>,
}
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
            let host = flatpak::Host::new();
            let app = std::env::current_exe().ok().and_then(program_file);
            let sides = steams.iter().map(|s| Side {
                entry: starter::check(&data, &root, s),
                sandbox: match (s.package, &host, &app) {
                    (Package::Flatpak, Some(host), Some(app)) => {
                        Some(flatpak::state(host, app, &data))
                    }
                    _ => None,
                },
            });
            Event::Launcher(root.clone(), sides.collect())
        });
        ui.ctx().request_repaint_after(EVERY);
    }
}
/// Asks Steam to start the game with the launch options that are stored there.
fn applaunch(s: &Steam) -> Command {
    let line: &[&str] = match s.package {
        Package::Native => &["steam"],
        Package::Flatpak => &["flatpak", "run", flatpak::ID],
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
/// What Steam in the Flatpak is allowed to see, and the steps for the user if that is too little.
fn sandbox(ui: &mut Ui, s: &flatpak::State, app: &Path, data: &Path) {
    let yellow = |ui: &mut Ui, text: &str| {
        ui.colored_label(Color32::YELLOW, text);
    };
    let command = |ui: &mut Ui, text: String| {
        ui.monospace(&text);
        if ui.button("Befehl kopieren").clicked() {
            ui.ctx().copy_text(text)
        }
    };
    ui.label("Dieses Steam läuft als Flatpak in einem abgeschotteten Bereich. Der Profilstarter braucht dort zwei Freigaben: das Programm zum Lesen und seinen Datenordner zum Schreiben.");
    if s.refused {
        ui.colored_label(Color32::LIGHT_RED, "Für dieses Steam ist der ganze Benutzerordner oder das ganze System freigegeben. Damit verweigert Steam als Flatpak den Start. Diese Freigabe zurücknehmen, zum Beispiel mit dem Programm Flatseal.");
    }
    if let Some((needs, has)) = s.too_old {
        ui.colored_label(Color32::LIGHT_RED, format!("Der Profilstarter läuft in diesem Flatpak nicht. Er braucht glibc 2.{needs}, dort gibt es 2.{has}. Das Spiel würde nicht starten, deshalb den Profilstarter hier nicht eintragen."));
        return;
    }
    if s.reserved {
        yellow(
            ui,
            "Programm oder Datenordner liegen in einem Systemordner, den Flatpak nie freigibt. DLSS Manager mit install.sh im eigenen Benutzerordner installieren.",
        );
        return;
    }
    if s.shared() {
        ui.colored_label(GREEN, "Beide Freigaben sind eingetragen.");
        if s.restart {
            yellow(
                ui,
                "Steam läuft noch ohne sie. Steam ganz beenden und neu starten.",
            );
        }
        ui.collapsing("Freigaben zurücknehmen", |ui| {
            ui.label("Vorher den Profilstarter aus den Startoptionen aller Spiele löschen, sonst starten sie nicht mehr.");
            command(ui, flatpak::revoke([app, data]));
        });
        return;
    }
    match s.access {
        None => yellow(ui, "Welche Freigaben es schon gibt, ließ sich nicht lesen."),
        Some((program, data)) => {
            let ok = |ok| if ok { "vorhanden" } else { "fehlt" };
            yellow(
                ui,
                &format!(
                    "Programm: {} · Datenordner: {}",
                    ok(program >= Access::Read),
                    match data {
                        Access::Read => "nur zum Lesen",
                        data => ok(data == Access::Write),
                    }
                ),
            )
        }
    }
    ui.label("1. Steam ganz beenden.");
    ui.label(
        "2. Diesen Befehl in einem Terminal ausführen. Die App ändert die Rechte nicht selbst.",
    );
    command(ui, flatpak::allow(app, data));
    ui.label("3. Steam starten und die Zeile ganz oben in die Startoptionen eintragen.");
    ui.weak("Ob alles passt, zeigt nach dem Spielstart „Letzter Start über den Profilstarter“.");
}
/// `current` says that the profile in the editor is the active one.
pub(super) fn launcher_card(
    ui: &mut Ui,
    g: &Game,
    launcher: &Launcher,
    (app, data): (Option<&Path>, &Path),
    (current, active): (bool, bool),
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
    if !active {
        ui.label("Noch ist kein Profil aktiv. Zuerst oben „Aktivieren“ wählen.");
    } else if !current {
        ui.label("Was du unten bearbeitest, ist noch nicht aktiviert. Beim Start gilt das aktive Profil.");
    }
    let sides = launcher.sides(g);
    let mut result = Ok(());
    for (i, steam) in g.steams.iter().enumerate() {
        let side = sides.map(|s| &s[i]);
        let entry = side.map(|s| &s.entry);
        if g.steams.len() > 1 || steam.package != Package::Native {
            ui.separator();
            ui.strong(steam.package.title());
        }
        if let Some(state) = side.and_then(|s| s.sandbox.as_ref()) {
            sandbox(ui, state, app, data)
        }
        if steam.package == Package::Snap {
            ui.label("Steam läuft hier als Snap. Ob der Profilstarter dort funktioniert, ist nicht geprüft.");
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
        // Unknown permissions are no reason to doubt the start.
        let hidden = side
            .and_then(|s| s.sandbox.as_ref())
            .is_some_and(|s| s.too_old.is_some() || s.access.is_some() && !s.shared());
        let fits = !hidden && matches!(entry, None | Some(Entry::Set | Entry::Unknown(_)));
        let label = if fits {
            "In Steam starten"
        } else {
            "Trotzdem in Steam starten"
        };
        ui.push_id(i, |ui| {
            let hint = "Steam verwendet die dort gespeicherten Startoptionen";
            if ui.button(label).on_hover_text(hint).clicked() {
                result = applaunch(steam).spawn().map(drop).map_err(|e| {
                    anyhow::anyhow!("{} ließ sich nicht starten ({e})", steam.package.title())
                })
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
#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::window::texts;

    fn shown(side: Side) -> String {
        let game = Game {
            root: "/spiel".into(),
            steams: vec![Steam {
                package: Package::Flatpak,
                app: 42,
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut launcher = Launcher::default();
        launcher.arrived(game.root.clone(), vec![side]);
        let mut out = egui::Context::default().run_ui(Default::default(), |ui| {
            let places = (Some(Path::new("/a/dlss-manager")), Path::new("/d"));
            launcher_card(ui, &game, &launcher, places, (true, true)).unwrap()
        });
        out.textures_delta.clear();
        let mut list = Vec::new();
        out.shapes.iter().for_each(|s| texts(&s.shape, &mut list));
        list.into_iter().map(|(t, _)| t + "\n").collect()
    }
    #[test]
    fn flatpak_steps_appear_until_the_permissions_are_there() {
        let state = flatpak::State {
            access: Some((Access::None, Access::Read)),
            reserved: false,
            refused: false,
            too_old: None,
            restart: false,
        };
        let side = |entry, sandbox| Side {
            entry,
            sandbox: Some(sandbox),
        };
        let command = "flatpak override --user --filesystem='/a/dlss-manager:ro'";
        let text = shown(side(Entry::Missing(String::new()), state.clone()));
        assert!(text.contains(command), "{text}");
        assert!(text.contains("Programm: fehlt · Datenordner: nur zum Lesen"));
        assert!(text.contains("Trotzdem in Steam starten"));
        let unknown = flatpak::State {
            access: None,
            ..state.clone()
        };
        let text = shown(side(Entry::Set, unknown));
        assert!(text.contains("ließ sich nicht lesen") && text.contains(command));
        let old = flatpak::State {
            too_old: Some((43, 41)),
            ..state.clone()
        };
        let text = shown(side(Entry::Set, old));
        assert!(text.contains("glibc 2.43") && !text.contains(command));
        assert!(text.contains("Trotzdem in Steam starten"));
        let ready = flatpak::State {
            access: Some((Access::Read, Access::Write)),
            restart: true,
            ..state
        };
        let text = shown(side(Entry::Set, ready));
        assert!(text.contains("Beide Freigaben sind eingetragen") && !text.contains(command));
        assert!(text.contains("Steam läuft noch ohne sie") && !text.contains("Trotzdem"));
    }
    #[test]
    fn asks_the_steam_that_has_the_game() {
        let line = |package| {
            let cmd = applaunch(&Steam {
                package,
                app: 42,
                ..Default::default()
            });
            let words = std::iter::once(cmd.get_program()).chain(cmd.get_args());
            words
                .map(|w| w.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert_eq!(line(Package::Native), "steam -applaunch 42");
        assert_eq!(
            line(Package::Flatpak),
            "flatpak run com.valvesoftware.Steam -applaunch 42"
        );
    }
}
