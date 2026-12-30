mod evidence;
mod folder;
mod measure;
mod overview;
mod profiles;
mod steam;
pub mod theme;
mod unlocks;
mod unsaved;
mod unusable;
mod versions;
use eframe::egui::{self, Color32, RichText, Ui};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use crate::{
    launch::{self, Outcome, Report},
    library::{self, Game, Inventory},
    storage,
    system::{self, System},
};
use std::sync::mpsc::{self, Receiver, Sender};
enum Event {
    Library(Vec<Game>),
    System(System),
    Scan(PathBuf, Inventory, crate::activation::Installed),
    Measured(PathBuf, Result<Vec<crate::bench::Run>, String>),
    Runtime(PathBuf, String),
    Evidence(
        PathBuf,
        Result<Option<Box<crate::evidence::Report>>, String>,
    ),
    Operation(Result<String, String>),
    Stock(versions::Stock),
    Doctor(String),
    Launcher(PathBuf, steam::Sides),
    Terminal(Result<String, String>, Option<Box<crate::setup::Pending>>),
}
const PAGES: [&str; 8] = [
    "Übersicht",
    "Spiele",
    "DLL-Katalog",
    "Profile",
    "Messungen",
    "System",
    "Sicherungen",
    "Unlocks",
];
/// Order in the sidebar.
const ORDER: [usize; 8] = [0, 1, 2, 3, 4, 5, 7, 6];
const GREEN: Color32 = Color32::from_rgb(180, 232, 95);
pub struct Manager {
    measure: measure::Measure,
    editor: profiles::Editor,
    launcher: steam::Launcher,
    overview: overview::Overview,
    versions: versions::Versions,
    unlocks: unlocks::Unlocks,
    /// Output of the last `doctor` call.
    doctor: Option<String>,
    root: PathBuf,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    games: Vec<Game>,
    game: Option<Game>,
    manual: folder::Folders,
    query: String,
    inventory: Option<Inventory>,
    system: Option<System>,
    message: String,
    runtime: String,
    started: bool,
    loading: bool,
    page: usize,
    smoke: bool,
    closing: bool,
    /// What waits for an answer about unsaved input.
    leaving: Option<unsaved::Leave>,
    /// Last start of the selected game and of any game, with the time of reading.
    starts: (Option<Report>, Option<Report>),
    starts_read: Option<Instant>,
    last_run: evidence::LastRun,
    /// Folders inside the selected game with profiles that could be taken over.
    former: Vec<PathBuf>,
}
impl Manager {
    pub fn new(root: PathBuf) -> Self {
        let (tx, rx) = mpsc::channel();
        let manual = folder::Folders::new(&root);
        let (unlocks, message) = unlocks::Unlocks::new(&root);
        let message = manual.problem().map_or(message, String::from);
        Self {
            measure: Default::default(),
            editor: Default::default(),
            launcher: Default::default(),
            overview: Default::default(),
            versions: versions::Versions::new(&root),
            unlocks,
            doctor: None,
            root,
            tx,
            rx,
            manual,
            games: vec![],
            game: None,
            inventory: None,
            system: None,
            query: String::new(),
            message,
            runtime: String::new(),
            started: false,
            loading: false,
            page: 0,
            closing: false,
            leaving: None,
            starts: (None, None),
            starts_read: None,
            last_run: Default::default(),
            former: vec![],
            smoke: std::env::args_os()
                .nth(1)
                .is_some_and(|s| s == "--smoke-test"),
        }
    }
    fn draw(&mut self, ui: &mut Ui) {
        if !self.started && !cfg!(test) && !self.smoke {
            self.refresh(ui);
            self.started = true
        }
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::System(s) => self.system = Some(s),
                Event::Library(list) => {
                    self.loading = false;
                    self.games = list;
                }
                Event::Scan(path, inv, inspected) => {
                    if self.game.as_ref().is_some_and(|g| g.root == path) {
                        self.versions.inspected(&self.root, inspected);
                        self.inventory = Some(inv);
                        self.read_former()
                    }
                }
                Event::Measured(path, res) => self.measured(path, res),
                Event::Runtime(dir, info) => {
                    if self.game.as_ref().is_some_and(|g| g.root == dir) {
                        self.runtime = info
                    }
                }
                Event::Evidence(dir, result) => {
                    if self.game.as_ref().is_some_and(|g| g.root == dir) {
                        self.last_run = evidence::LastRun::Ready(result)
                    }
                }
                Event::Operation(result) => {
                    self.overview.outdated();
                    self.versions.done(&self.root);
                    if self.editor.reload(&self.root) {
                        self.versions.set_picks(self.editor.draft.dlls.clone());
                    }
                    if let Some(game) = self.game.clone() {
                        self.select(ui, game)
                    }
                    // Keep the window open so that a failure is seen.
                    self.closing &= result.is_ok();
                    self.message = result.unwrap_or_else(|e| e);
                }
                Event::Stock(stock) => self.versions.stocked(stock),
                Event::Doctor(text) => self.doctor = Some(text),
                Event::Launcher(root, sides) => self.launcher.arrived(root, sides),
                Event::Terminal(result, pending) => self.launched(result, pending),
            }
        }
        self.read_starts();
        egui::Panel::left("sidebar")
            .exact_size(208.)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(22, 26, 30))
                    .inner_margin(16),
            )
            .show(ui, |ui| theme::sidebar(ui, &mut self.page));
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(14, 17, 20))
                    .inner_margin(24),
            )
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(10., 10.);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(PAGES[self.page]).strong().size(29.));
                    // The other pages are not about the selected game.
                    let shown = (1..5).contains(&self.page);
                    if let Some(game) = self.game.as_ref().filter(|_| shown) {
                        ui.weak("/");
                        ui.colored_label(GREEN, &game.name);
                        ui.weak(&game.launcher);
                    }
                });
                if !self.message.is_empty()
                    || self.loading
                    || self.game.is_some() && self.inventory.is_none()
                {
                    ui.horizontal_wrapped(|ui| {
                        if self.loading || self.game.is_some() && self.inventory.is_none() {
                            ui.spinner();
                        }
                        if !self.message.is_empty() {
                            egui::ScrollArea::vertical()
                                .id_salt("notices")
                                .max_height(90.)
                                .show(ui, |ui| {
                                    // Room for the button to close it. Without `vertical`
                                    // further lines would be cut off.
                                    let width = ui.available_width() - 50.;
                                    ui.vertical(|ui| {
                                        ui.set_max_width(width);
                                        ui.label(&self.message)
                                    });
                                });
                            if ui.small_button("×").clicked() {
                                self.message.clear()
                            }
                        }
                    });
                }
                self.unsaved_hint(ui);
                ui.separator();
                egui::ScrollArea::vertical()
                    .id_salt((self.page, self.unlocks.scroll_id()))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        match self.page {
                            0 => self.overview(ui),
                            1 => self.library_page(ui),
                            3 => self.profile_page(ui),
                            2 => self.catalog_page(ui),
                            6 => self.backups_page(ui),
                            5 => self.system_page(ui),
                            4 => self.measure_page(ui),
                            7 => self.unlocks_page(ui),
                            _ => unreachable!(),
                        }
                    });
            });
        self.leave_question(ui);
    }
}
impl eframe::App for Manager {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.draw(ui);
        self.guard_close(ui.ctx());
        if self.smoke {
            if self.page + 1 == PAGES.len() {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                self.page += 1;
                ui.ctx().request_repaint();
            }
        }
    }
}
impl Manager {
    /// Closing during a swap would leave an open operation behind, and unsaved input would be lost.
    fn guard_close(&mut self, ctx: &egui::Context) {
        let asked = ctx.input(|i| i.viewport().close_requested());
        let stay = || ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        if self.versions.writing {
            if asked {
                stay();
                self.closing = true;
                self.message =
                    "Dateien werden noch gewechselt. Das Fenster schließt danach.".into();
            }
        } else if (asked || self.closing) && self.unsaved() {
            if asked {
                stay()
            }
            self.closing = false;
            self.leaving = Some(unsaved::Leave::Close);
            ctx.request_repaint();
        } else if self.closing {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close)
        }
    }
    fn read_starts(&mut self) {
        if self
            .starts_read
            .is_some_and(|t| t.elapsed() < Duration::from_secs(2))
        {
            return;
        }
        self.starts_read = Some(Instant::now());
        self.starts = (
            self.game
                .as_ref()
                .and_then(|g| launch::last(&self.root, &g.root)),
            launch::latest(&self.root),
        );
        self.sync_profiles();
    }
}
fn start_report(ui: &mut Ui, r: &Report) {
    let color = match r.outcome {
        Outcome::Started => GREEN,
        Outcome::Reduced => Color32::YELLOW,
        Outcome::Blocked => Color32::LIGHT_RED,
    };
    let name = r.game.file_name().unwrap_or_default().to_string_lossy();
    ui.colored_label(color, format!("{} · {}", r.when(), r.title()));
    if !name.is_empty() {
        ui.weak(if r.profile.is_empty() {
            name.into_owned()
        } else {
            format!("{name} · Profil „{}“", r.profile)
        });
    }
    for note in &r.notes {
        ui.label(note);
    }
}
#[test]
fn window_waits_for_a_running_swap() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = Manager::new(dir.path().into());
    let ctx = egui::Context::default();
    let commands = |app: &mut Manager| {
        let mut input = egui::RawInput::default();
        let view = input.viewports.entry(egui::ViewportId::ROOT).or_default();
        view.events.push(egui::ViewportEvent::Close);
        let mut out = ctx.run_ui(input, |ui| app.guard_close(ui.ctx()));
        out.textures_delta.clear();
        out.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .clone()
    };
    let (cancel, close) = (
        egui::ViewportCommand::CancelClose,
        egui::ViewportCommand::Close,
    );
    assert!(!commands(&mut app).contains(&cancel));
    app.versions.writing = true;
    assert!(commands(&mut app).contains(&cancel));
    assert!(!commands(&mut app).contains(&close));
    app.versions.done(dir.path());
    let last = commands(&mut app);
    assert!(last.contains(&close) && !last.contains(&cancel));
}
#[test]
fn renders_every_page() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = Manager::new(dir.path().into());
    let ctx = egui::Context::default();
    for page in 0..PAGES.len() {
        app.page = page;
        let mut result = ctx.run_ui(Default::default(), |ui| app.draw(ui));
        result.textures_delta.clear();
        assert!(!result.shapes.is_empty());
    }
}

fn card(ui: &mut Ui, body: impl FnOnce(&mut Ui)) {
    egui::Frame::new()
        .fill(Color32::from_rgb(28, 33, 38))
        .corner_radius(10)
        .inner_margin(16)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            // Columns stretch their text to both edges.
            ui.vertical(body);
        });
}
impl Manager {
    fn work(&self, ui: &Ui, job: impl FnOnce() -> Event + Send + 'static) {
        let ctx = ui.ctx().clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(job());
            ctx.request_repaint();
        });
    }
    fn refresh(&mut self, ui: &Ui) {
        let paths = self.manual.list.clone();
        self.loading = true;
        self.work(ui, move || Event::Library(library::discover(paths)));
        self.work(ui, || Event::System(system::detect()));
    }
    fn select(&mut self, ui: &Ui, game: Game) {
        let other = self.game.as_ref().is_none_or(|g| g.root != game.root);
        if other && self.unsaved() {
            self.leaving = Some(unsaved::Leave::Game(game));
            return;
        }
        self.inventory = None;
        self.starts_read = None;
        self.launcher.outdated();
        self.runtime.clear();
        let dir = game.root.clone();
        let data = self.root.clone();
        self.message.clear();
        if other {
            self.versions.reset();
            if let Err(e) = self.measure.load(&self.runs_path(&game)) {
                self.message = format!("{e:#}")
            }
            if let Err(e) = self.editor.load(&self.root, &game) {
                self.message = format!("{e:#}")
            }
            self.versions.set_picks(self.editor.draft.dlls.clone());
        }
        self.game = Some(game);
        self.read_run(ui, dir.clone(), 0);
        self.work(ui, move || {
            let mut inv = crate::confirm::inventory(&data, &dir);
            crate::catalog::describe(&mut inv);
            let inspected = crate::activation::inspect(&inv);
            Event::Scan(dir, inv, inspected)
        });
    }
    /// Reads what the logs of a run show, 0 is the newest run.
    fn read_run(&mut self, ui: &Ui, dir: PathBuf, index: usize) {
        self.last_run = evidence::LastRun::Reading;
        let data = self.root.clone();
        self.work(ui, move || {
            let r = crate::evidence::report(&data, &dir, index);
            Event::Evidence(
                dir,
                r.map(|r| r.map(Box::new)).map_err(|e| format!("{e:#}")),
            )
        });
    }
    fn add(&mut self, ui: &Ui) {
        if let Some(path) = rfd::FileDialog::new()
            .pick_folder()
            .and_then(|p| p.canonicalize().ok())
            && path.parent().is_some()
        {
            let added = self.manual.edit(|list| {
                if !list.contains(&path) {
                    list.push(path.clone())
                }
            });
            if let Err(e) = added {
                self.message = e;
                return;
            }
            self.select(ui, Game::folder(path));
            self.page = 1;
            self.refresh(ui);
        }
    }
    /// Where the search looks and what to do if it finds nothing.
    fn no_games(&self, ui: &mut Ui) {
        if self.loading {
            ui.label("Die Suche nach installierten Spielen läuft …");
            return;
        }
        ui.label("Keine Spiele gefunden. Gesucht wurde in Steam, Heroic, Lutris, Bottles, Faugus und den Einträgen im Startmenü.");
        ui.label("Fehlt dein Spiel, seinen Ordner über „+  Spielordner“ hinzufügen. Dateien im Spiel ändern sich dadurch nicht.");
    }
    fn library_page(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            theme::text_field(
                ui,
                egui::TextEdit::singleline(&mut self.query).hint_text("Name oder Launcher"),
            );
            if ui.button("+  Spielordner").clicked() {
                self.add(ui)
            }
            if ui
                .add_enabled(!self.loading, egui::Button::new("Neu suchen"))
                .clicked()
            {
                self.refresh(ui)
            }
        });
        if let Some(text) = self.manual.show(ui) {
            self.message = text
        }
        let q = self.query.trim().to_lowercase();
        let found: Vec<_> = self
            .games
            .iter()
            .filter(|g| {
                format!("{} {}", g.name, g.launcher)
                    .to_lowercase()
                    .contains(&q)
            })
            .collect();
        let mut picked = None;
        let list = egui::ScrollArea::vertical()
            .id_salt("library")
            .max_height(225.)
            .show(ui, |ui| {
                for g in &found {
                    let selected = self.game.as_ref().is_some_and(|a| a.root == g.root);
                    if ui
                        .selectable_label(selected, format!("{}    ·    {}", g.name, g.launcher))
                        .on_hover_text(g.root.display().to_string())
                        .clicked()
                    {
                        picked = Some((*g).clone());
                    }
                }
            });
        if self.games.is_empty() {
            self.no_games(ui)
        } else if found.is_empty() {
            ui.label("Kein Spiel passt zur Eingabe im Suchfeld.");
        } else {
            let mut count = match (found.len(), self.games.len()) {
                (1, 1) => "1 Spiel".into(),
                (n, all) if n == all => format!("{all} Spiele"),
                (n, all) => format!("{n} von {all} Spielen"),
            };
            if list.content_size.y > list.inner_rect.height() + 1. {
                count += "   ·   In der Liste scrollen, um alle zu sehen"
            }
            ui.weak(count);
            if self.game.is_none() {
                ui.label("Ein Spiel in der Liste anklicken, um seine DLLs, sein Profil und den letzten Lauf zu sehen.");
            }
        }
        if let Some(g) = picked {
            self.select(ui, g)
        }
        if let Some(g) = self.game.clone() {
            card(ui, |ui| {
                ui.heading(&g.name);
                ui.monospace(g.root.display().to_string());
                if let Some(id) = g.steam {
                    ui.label(format!(
                        "Steam {id}   ·   Build {}   ·   {}",
                        g.build.unwrap_or_default(),
                        g.runner
                    ));
                }
                if let Some(dir) = &g.prefix {
                    ui.weak(format!("Prefix · {}", dir.display()));
                }
                if let Some(i) = &self.inventory {
                    folder::findings(ui, i);
                    if i.dlls.is_empty() {
                        ui.label("Keine DLSS-DLLs gefunden.");
                    }
                    for p in &i.dlls {
                        ui.monospace(p.strip_prefix(&g.root).unwrap_or(p).display().to_string());
                    }
                    if !i.mods.is_empty() {
                        ui.label(format!("Weitere Komponenten · {}", i.mods.join(", ")));
                    }
                }
                self.folder_questions(ui, &g);
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .button("Geladene Bibliotheken prüfen")
                        .on_hover_text("Während eines laufenden Offline-Spiels prüfen")
                        .clicked()
                    {
                        let dir = g.root.clone();
                        self.runtime = "Prüfung läuft …".into();
                        self.work(ui, move || {
                            Event::Runtime(dir.clone(), crate::runtime::summary(&dir))
                        });
                    }
                    if ui.button("Versionen wählen").clicked() {
                        self.page = 2
                    }
                    if ui.button("Profil bearbeiten").clicked() {
                        self.page = 3
                    }
                    if ui.button("Neu prüfen").clicked() {
                        self.select(ui, g.clone())
                    }
                    if self.manual.list.contains(&g.root)
                        && ui.button("Ordner aus Liste lösen").clicked()
                    {
                        if let Err(e) = self.manual.edit(|list| list.retain(|p| p != &g.root)) {
                            self.message = e
                        }
                        self.game = None;
                        self.inventory = None;
                        self.refresh(ui)
                    }
                });
                if !self.runtime.is_empty() {
                    ui.monospace(&self.runtime);
                }
            });
            let start = self.starts.0.as_ref();
            let start = start.filter(|r| r.outcome != Outcome::Blocked);
            if let Some(n) = evidence::last_run(ui, &self.last_run, start.map(|r| r.time)) {
                self.read_run(ui, g.root, n)
            }
        }
    }
    fn system_page(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui.button("Erneut prüfen").clicked() {
                self.refresh(ui);
            }
            for layer in &system::LAYER_TOOLS {
                let tool = layer.program;
                if ui
                    .add_enabled(
                        system::find_layer_tool(tool).is_some(),
                        egui::Button::new(format!("{} testen", layer.label)),
                    )
                    .on_hover_text(format!("Startet „{tool} doctor“. Das rechnet ein Testbild auf der Karte und kann über eine Minute dauern."))
                    .clicked()
                {
                    self.doctor = Some(format!("{tool} doctor läuft …"));
                    self.work(ui, move || Event::Doctor(system::run_doctor(tool)));
                }
            }
        });
        for layer in &system::LAYER_TOOLS {
            if system::find_layer_tool(layer.program).is_none() {
                ui.weak(format!(
                    "„{} testen“ ist grau, weil das Programm {} aus dem Projekt {} nicht installiert ist. Nur nötig für {}.",
                    layer.label, layer.program, layer.folder, layer.purpose
                ));
            }
        }
        if let Some(text) = &self.doctor {
            let mut close = false;
            card(ui, |ui| {
                ui.monospace(text);
                close = ui.small_button("Schließen").clicked();
            });
            if close {
                self.doctor = None;
            }
        }
        let Some(s) = &self.system else {
            ui.spinner();
            return;
        };
        ui.horizontal_wrapped(|ui| {
            if ui.button("Diagnose kopieren").clicked() {
                ui.ctx().copy_text(s.report());
            }
            ui.weak("Enthält lokale Hardware- und Treiberdaten");
        });
        card(ui, |ui| {
            ui.strong("Empfehlungen je Karte");
            for hint in s.advice() {
                if !hint.title.is_empty() {
                    ui.colored_label(GREEN, hint.title);
                }
                ui.label(hint.text);
            }
        });
        for (title, details) in [
            ("PCI-Geräte", s.cards()),
            ("NVIDIA Management Library", s.smi.clone()),
            ("Kernelmodule und Parameter", s.modules()),
            ("Vulkan · alle sichtbaren Geräte", s.vulkan.clone()),
            ("Layer-Manifeste", s.layers.join("  ·  ")),
            ("Sitzung und Werkzeuge", s.environment()),
        ] {
            card(ui, |ui| {
                ui.strong(title);
                if details.is_empty() {
                    ui.weak("Kein Nachweis verfügbar");
                } else {
                    ui.monospace(details);
                }
            });
        }
        ui.weak(
            "Ein installiertes Werkzeug oder ein Parameter belegt keine aktive Funktion im Spiel.",
        );
    }
}
#[test]
fn populated_views_and_profile_storage() {
    let t = tempfile::tempdir().unwrap();
    let mut m = Manager::new(t.path().into());
    let game = Game::folder(t.path().join("game"));
    m.editor.load(t.path(), &game).unwrap();
    m.game = Some(game.clone());
    m.inventory = Some(Inventory::default());
    m.system = Some(System::default());
    m.games = vec![game];
    let ctx = egui::Context::default();
    for page in 0..PAGES.len() {
        m.page = page;
        let mut output = ctx.run_ui(Default::default(), |ui| m.draw(ui));
        output.textures_delta.clear();
        assert!(!output.shapes.is_empty());
    }
}
#[cfg(test)]
mod window {
    use super::*;
    use crate::{book::Book, catalog, profile::Profile, testpe::dll};
    use std::fs;

    pub fn texts(shape: &egui::Shape, out: &mut Vec<(String, egui::Pos2)>) {
        match shape {
            egui::Shape::Vec(list) => list.iter().for_each(|s| texts(s, out)),
            egui::Shape::Text(t) => {
                out.push((t.galley.job.text.clone(), t.pos + t.galley.size() / 2.))
            }
            _ => {}
        }
    }
    fn frame(
        app: &mut Manager,
        ctx: &egui::Context,
        events: Vec<egui::Event>,
    ) -> Vec<(String, egui::Pos2)> {
        let input = egui::RawInput {
            // Tall enough to need no scrolling.
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200., 3000.),
            )),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| app.draw(ui));
        out.textures_delta.clear();
        let mut list = Vec::new();
        out.shapes.iter().for_each(|s| texts(&s.shape, &mut list));
        list
    }
    fn click(app: &mut Manager, ctx: &egui::Context, label: &str) {
        frame(app, ctx, vec![]);
        let list = frame(app, ctx, vec![]);
        // Headings repeat some labels, the button comes last.
        let (_, pos) = list
            .iter()
            .rev()
            .find(|(t, _)| t.starts_with(label))
            .unwrap_or_else(|| panic!("„{label}“ fehlt in {list:?}"));
        for pressed in [true, false] {
            let button = egui::Event::PointerButton {
                pos: *pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            frame(app, ctx, vec![egui::Event::PointerMoved(*pos), button]);
        }
    }
    fn settle(app: &mut Manager, ctx: &egui::Context) {
        for _ in 0..500 {
            frame(app, ctx, vec![]);
            if !app.versions.occupied() && app.inventory.is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("Vorgang endet nicht")
    }
    fn select(app: &mut Manager, ctx: &egui::Context, root: &std::path::Path) {
        ctx.run_ui(Default::default(), |ui| {
            app.select(ui, Game::folder(root.into()))
        })
        .textures_delta
        .clear();
        settle(app, ctx);
    }
    #[test]
    fn overview_leads_a_new_user_and_names_open_points() {
        let t = tempfile::tempdir().unwrap();
        let (data, root) = (t.path().join("data"), t.path().join("Mein Spiel"));
        fs::create_dir_all(&root).unwrap();
        let ctx = egui::Context::default();
        let shown = |app: &mut Manager, text: &str| {
            let list = frame(app, &ctx, vec![]);
            list.iter().any(|(t, _)| t.contains(text))
        };
        let mut app = Manager::new(data.clone());
        app.system = Some(System::default());
        assert!(shown(&mut app, "Erste Schritte"));
        assert!(shown(&mut app, "Für kein Spiel ist ein Profil aktiv"));
        assert!(!shown(&mut app, "offenen Punkte") && !shown(&mut app, "Offene Punkte"));

        Book::set_active(&data, &root, "Leise", &Profile::default()).unwrap();
        app.overview.outdated();
        assert!(!shown(&mut app, "Erste Schritte"));
        assert!(shown(&mut app, "Keine offenen Punkte"));
        assert!(shown(&mut app, "Mein Spiel") && shown(&mut app, "Profil „Leise“"));

        let journal = serde_json::json!({"game": root, "state": "Wechsel läuft", "rows": []});
        storage::save(&data.join("backups/1/journal.json"), &journal).unwrap();
        let start = Report {
            time: 1,
            game: t.path().join("Anderes Spiel"),
            profile: "Leise".into(),
            outcome: Outcome::Blocked,
            notes: vec!["Grund".into()],
            indicator: false,
        };
        storage::save(&data.join("starts/1.json"), &start).unwrap();
        app.overview.outdated();
        app.starts_read = None;
        assert!(shown(&mut app, "DLL-Wechsel unterbrochen · Mein Spiel"));
        assert!(shown(&mut app, "Spielstart angehalten") && shown(&mut app, "Grund"));
        // The interrupted swap already explains why the same game was stopped.
        app.starts.1.as_mut().unwrap().game = root;
        assert!(!shown(&mut app, "Spielstart angehalten"));
        assert!(!shown(&mut app, "Keine offenen Punkte"));
        click(&mut app, &ctx, "Zu den Sicherungen");
        assert_eq!(app.page, 6);
    }
    #[test]
    fn game_page_always_names_the_next_step() {
        let t = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut app = Manager::new(t.path().into());
        app.system = Some(System::default());
        app.page = 1;
        let shown = |app: &mut Manager, text: &str| {
            let list = frame(app, &ctx, vec![]);
            list.iter().any(|(t, _)| t.contains(text))
        };
        assert!(shown(&mut app, "Gesucht wurde in Steam"));
        app.loading = true;
        assert!(!shown(&mut app, "Gesucht wurde") && shown(&mut app, "Suche nach installierten"));
        app.loading = false;
        app.games = ["Nordlicht", "Kap"].map(|n| Game::folder(n.into())).into();
        assert!(shown(&mut app, "2 Spiele") && shown(&mut app, "Ein Spiel in der Liste anklicken"));
        app.query = " nord ".into();
        assert!(shown(&mut app, "1 von 2 Spielen") && !shown(&mut app, "Kap"));
        app.query = "xyz".into();
        assert!(shown(&mut app, "Kein Spiel passt"));
        // Only the pages about one game name it at the top.
        app.game = Some(Game::folder("Tiefsee".into()));
        for page in 0..PAGES.len() {
            app.page = page;
            let named = frame(&mut app, &ctx, vec![])
                .iter()
                .filter(|(t, _)| t == "Tiefsee")
                .count();
            assert_eq!(named > 0, (1..5).contains(&page), "{page}");
        }
    }
    #[test]
    fn moved_and_updated_games_are_asked_about() {
        const NAME: &str = library::NAMES[0];
        let t = tempfile::tempdir().unwrap();
        let base = t.path().canonicalize().unwrap();
        let (data, common) = (base.join("data"), base.join("A/steamapps/common"));
        let old = common.join("Demo");
        fs::create_dir_all(&old).unwrap();
        let own = dll(NAME, [3, 7, 0, 0], b"");
        fs::write(old.join(NAME), &own).unwrap();
        let build = |steamapps: &str, build: u32| {
            let text =
                format!(r#""AppState" {{ "appid" "42" "installdir" "Demo" "buildid" "{build}" }}"#);
            fs::write(base.join(steamapps).join("appmanifest_42.acf"), text).unwrap()
        };
        build("A/steamapps", 1);
        let item = catalog::put(&data, 0, &dll(NAME, [310, 1, 0, 0], b""), "Test").unwrap();
        let mut p = Profile::default();
        p.dlls.insert(old.join(NAME), item.sha);
        let runner = crate::library::Runner::default();
        crate::activation::activate(&data, &old, "Alt", &p, None, &runner, None).unwrap();
        fs::create_dir_all(base.join("B/steamapps")).unwrap();
        fs::rename(&common, base.join("B/steamapps/common")).unwrap();
        build("B/steamapps", 1);
        let new = base.join("B/steamapps/common/Demo");

        let ctx = egui::Context::default();
        let mut app = Manager::new(data);
        app.system = Some(System::default());
        let shown = |app: &mut Manager, text: &str| {
            let list = frame(app, &ctx, vec![]);
            list.iter().any(|(t, _)| t.contains(text))
        };
        select(&mut app, &ctx, &new);
        app.page = 3;
        assert!(shown(&mut app, "die kein Original ist") && !shown(&mut app, "passen bereits"));
        click(&mut app, &ctx, "Spiel ansehen");
        assert_eq!(app.page, 1);
        assert!(shown(&mut app, "Wurde dieses Spiel verschoben?"));
        click(&mut app, &ctx, "Ja, Wechsel und Profile");
        settle(&mut app, &ctx);
        assert!(
            app.message.contains("Wechsel übertragen"),
            "{}",
            app.message
        );
        assert!(!shown(&mut app, "Wurde dieses Spiel verschoben?"));
        app.page = 3;
        assert!(shown(&mut app, "Aktiv im Spiel: Alt"));

        // Steam has updated the game and our version is still there.
        build("B/steamapps", 2);
        select(&mut app, &ctx, &new);
        app.page = 3;
        click(&mut app, &ctx, "Löschen …");
        assert!(shown(&mut app, "seit dem DLL-Wechsel aktualisiert"));
        click(&mut app, &ctx, "Endgültig löschen");
        assert!(!app.versions.occupied());
        click(&mut app, &ctx, "Trotzdem die gesicherte Datei");
        click(&mut app, &ctx, "Endgültig löschen");
        settle(&mut app, &ctx);
        assert!(app.message.contains("gelöscht"), "{}", app.message);
        assert_eq!(fs::read(new.join(NAME)).unwrap(), own);
    }
    #[test]
    fn no_page_stretches_its_text() {
        fn check(shape: &egui::Shape) {
            match shape {
                egui::Shape::Vec(list) => list.iter().for_each(check),
                egui::Shape::Text(t) => {
                    assert!(!t.galley.job.justify, "{}", t.galley.job.text)
                }
                _ => {}
            }
        }
        let t = tempfile::tempdir().unwrap();
        let mut app = Manager::new(t.path().into());
        app.system = Some(System::default());
        app.game = Some(Game::folder(t.path().join("game")));
        app.inventory = Some(Inventory::default());
        let ctx = egui::Context::default();
        for page in 0..PAGES.len() {
            app.page = page;
            let mut out = ctx.run_ui(Default::default(), |ui| app.draw(ui));
            out.textures_delta.clear();
            out.shapes.iter().for_each(|s| check(&s.shape));
        }
    }
    #[test]
    fn confirms_the_folder_and_takes_over_profiles_by_mouse() {
        let t = tempfile::tempdir().unwrap();
        let base = t.path().canonicalize().unwrap();
        let (data, root) = (base.join("data"), base.join("Ablage/Spiel"));
        fs::create_dir_all(&data).unwrap();
        fs::create_dir_all(root.join("bin")).unwrap();
        fs::create_dir_all(base.join("Ablage/Anderes/EasyAntiCheat")).unwrap();
        Book::save(&data, &root.join("bin"), "Alt", &Profile::default(), None).unwrap();

        let ctx = egui::Context::default();
        let mut app = Manager::new(data.clone());
        app.page = 1;
        select(&mut app, &ctx, &root);
        let shown = frame(&mut app, &ctx, vec![]);
        for text in ["Easy Anti-Cheat erkannt", root.to_str().unwrap()] {
            assert!(shown.iter().any(|(t, _)| t.starts_with(text)), "{shown:?}");
        }
        click(&mut app, &ctx, "Ja, vollständiger");
        settle(&mut app, &ctx);
        assert!(app.inventory.as_ref().unwrap().protected.is_empty());
        click(&mut app, &ctx, "Bestätigung zurücknehmen");
        settle(&mut app, &ctx);
        assert!(!app.inventory.as_ref().unwrap().protected.is_empty());
        click(&mut app, &ctx, "Profile übernehmen");
        settle(&mut app, &ctx);
        assert!(app.message.contains("übernommen"), "{}", app.message);
        assert!(app.former.is_empty());
        let book = Book::open(&data, &root).unwrap();
        assert!(book.profiles.contains_key("Alt"));
    }
    #[test]
    fn activates_and_closes_an_interrupted_swap_by_mouse() {
        let t = tempfile::tempdir().unwrap();
        let (data, root) = (t.path().join("data"), t.path().join("game"));
        fs::create_dir_all(&data).unwrap();
        fs::create_dir_all(&root).unwrap();
        let path = root.join("nvngx_dlss.dll");
        let file = |v| dll("nvngx_dlss.dll", [v, 1, 0, 0], b"");
        fs::write(&path, file(3)).unwrap();
        let item = catalog::put(&data, 0, &file(310), "Test").unwrap();
        let mut p = Profile::default();
        p.dlls.insert(path.clone(), item.sha.clone());
        Book::save(&data, &root, "Neu", &p, None).unwrap();

        let ctx = egui::Context::default();
        let mut app = Manager::new(data.clone());
        app.system = Some(System::default());
        app.page = 3;
        select(&mut app, &ctx, &root);
        click(&mut app, &ctx, "Neu");
        click(&mut app, &ctx, "Spiel beendet, Offline");
        assert_eq!(fs::read(&path).unwrap(), file(3));
        click(&mut app, &ctx, "Aktivieren");
        settle(&mut app, &ctx);
        assert!(app.message.contains("ist aktiv"), "{}", app.message);
        assert_eq!(fs::read(&path).unwrap(), file(310));
        let shown = frame(&mut app, &ctx, vec![]);
        assert!(shown.iter().any(|(t, _)| t == "Aktiv im Spiel: Neu"));

        let (dir, mut s) = crate::swap::snapshots(&data).remove(0);
        s.state = "Wechsel läuft".into();
        storage::save(&dir.join("journal.json"), &s).unwrap();
        app.page = 6;
        settle(&mut app, &ctx);
        click(&mut app, &ctx, "Aktuellen Stand übernehmen");
        click(&mut app, &ctx, "Stand übernehmen und abschließen");
        settle(&mut app, &ctx);
        assert!(!crate::swap::snapshots(&data)[0].1.open());
        click(&mut app, &ctx, "Wiederherstellen");
        click(&mut app, &ctx, "Wiederherstellen");
        settle(&mut app, &ctx);
        assert_eq!(fs::read(&path).unwrap(), file(3));
        assert!(
            app.message.contains("verlangt andere DLLs"),
            "{}",
            app.message
        );
    }
    #[test]
    fn unsaved_input_is_never_dropped_without_asking() {
        let t = tempfile::tempdir().unwrap();
        let base = t.path().canonicalize().unwrap();
        let (data, one, two) = (base.join("data"), base.join("Eins"), base.join("Zwei"));
        for dir in [&data, &one, &two] {
            fs::create_dir_all(dir).unwrap();
        }
        let fps = |fps| Profile {
            fps,
            ..Default::default()
        };
        Book::save(&data, &one, "Alt", &fps(30), None).unwrap();
        let ctx = egui::Context::default();
        let mut app = Manager::new(data.clone());
        app.system = Some(System::default());
        app.page = 3;
        select(&mut app, &ctx, &one);
        let asks = |app: &mut Manager| {
            frame(app, &ctx, vec![]);
            let list = frame(app, &ctx, vec![]);
            list.iter()
                .any(|(t, _)| t == "Änderungen nicht gespeichert")
        };
        // Looking around asks nothing.
        for label in ["Standard", "Alt", "Qualität", "Balanced", "Alt"] {
            click(&mut app, &ctx, label);
            assert!(!asks(&mut app), "{label}");
        }
        assert_eq!(app.editor.draft.fps, 30);

        app.editor.draft.fps = 45;
        click(&mut app, &ctx, "Standard");
        assert!(asks(&mut app));
        click(&mut app, &ctx, "Hier bleiben");
        assert!(!asks(&mut app));
        assert_eq!(
            (app.editor.name.as_str(), app.editor.draft.fps),
            ("Alt", 45)
        );
        click(&mut app, &ctx, "Balanced");
        click(&mut app, &ctx, "Verwerfen und weiter");
        assert!(!asks(&mut app));
        assert_eq!(app.editor.draft, Profile::preset(2));

        // Other pages keep the draft and only remind.
        click(&mut app, &ctx, "Alt");
        app.editor.draft.fps = 50;
        app.page = 2;
        assert!(!asks(&mut app));
        let list = frame(&mut app, &ctx, vec![]);
        assert!(
            list.iter()
                .any(|(t, _)| t.contains("noch nicht gespeichert"))
        );

        // Another game.
        let choose = |app: &mut Manager| {
            ctx.run_ui(Default::default(), |ui| {
                app.select(ui, Game::folder(two.clone()))
            })
            .textures_delta
            .clear()
        };
        choose(&mut app);
        assert!(asks(&mut app));
        assert_eq!(app.game.as_ref().unwrap().root, one);
        click(&mut app, &ctx, "Speichern und weiter");
        settle(&mut app, &ctx);
        assert_eq!(app.game.as_ref().unwrap().root, two);
        assert_eq!(Book::open(&data, &one).unwrap().profiles["Alt"], fps(50));

        // The window.
        let close = |app: &mut Manager| {
            let mut input = egui::RawInput::default();
            let view = input.viewports.entry(egui::ViewportId::ROOT).or_default();
            view.events.push(egui::ViewportEvent::Close);
            let mut out = ctx.run_ui(input, |ui| app.guard_close(ui.ctx()));
            out.textures_delta.clear();
            out.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .contains(&egui::ViewportCommand::CancelClose)
        };
        app.page = 3;
        assert!(!close(&mut app));
        app.editor.draft.fps = 70;
        assert!(close(&mut app) && asks(&mut app));
        click(&mut app, &ctx, "Verwerfen und weiter");
        assert!(app.closing && !close(&mut app));
    }
    #[test]
    fn renames_and_deletes_the_active_profile_by_mouse() {
        let t = tempfile::tempdir().unwrap();
        let base = t.path().canonicalize().unwrap();
        let (data, root) = (base.join("data"), base.join("game"));
        fs::create_dir_all(&data).unwrap();
        fs::create_dir_all(&root).unwrap();
        let path = root.join("nvngx_dlss.dll");
        let file = |v| dll("nvngx_dlss.dll", [v, 1, 0, 0], b"");
        fs::write(&path, file(3)).unwrap();
        let item = catalog::put(&data, 0, &file(310), "Test").unwrap();
        let mut p = Profile::default();
        p.dlls.insert(path.clone(), item.sha);
        let runner = library::Runner::default();
        crate::activation::activate(&data, &root, "Alt", &p, None, &runner, None).unwrap();

        let ctx = egui::Context::default();
        let mut app = Manager::new(data.clone());
        app.system = Some(System::default());
        app.page = 3;
        select(&mut app, &ctx, &root);
        let mut other = Manager::new(data.clone());
        other.system = Some(System::default());
        other.page = 3;
        select(&mut other, &ctx, &root);

        click(&mut app, &ctx, "Umbenennen");
        for _ in 0..3 {
            frame(&mut app, &ctx, vec![]);
        }
        app.editor.new_name("Frisch");
        click(&mut app, &ctx, "Name übernehmen");
        assert!(
            app.message.contains("heißt jetzt „Frisch“"),
            "{}",
            app.message
        );
        assert!(Book::open(&data, &root).unwrap().is_active("Frisch"));
        // The other window notices, but keeps input of its own.
        other.editor.draft.fps = 44;
        other.starts_read = None;
        let list = frame(&mut other, &ctx, vec![]);
        assert!(
            list.iter().any(|(t, _)| t == "Aktiv im Spiel: Frisch"),
            "{list:?}"
        );
        assert!(
            list.iter()
                .any(|(t, _)| t.contains("in einem anderen Fenster"))
        );
        assert_eq!(other.editor.draft.fps, 44);
        click(&mut other, &ctx, "Speichern");
        assert!(
            other.message.contains("gelöscht oder umbenannt"),
            "{}",
            other.message
        );
        assert!(
            !Book::open(&data, &root)
                .unwrap()
                .profiles
                .contains_key("Alt")
        );

        click(&mut app, &ctx, "Löschen");
        let list = frame(&mut app, &ctx, vec![]);
        assert!(
            list.iter()
                .any(|(t, _)| t.contains("Original 3.1.0.0") || t.contains("→ Original")),
            "{list:?}"
        );
        click(&mut app, &ctx, "Endgültig löschen");
        settle(&mut app, &ctx);
        assert!(app.message.contains("kein Profil aktiv"), "{}", app.message);
        assert_eq!(fs::read(&path).unwrap(), file(3));
        assert_eq!(app.editor.name, "Standard");
        assert!(app.versions.pinned().is_empty() && !app.unsaved());
        let book = Book::open(&data, &root).unwrap();
        assert!(book.active.is_none() && !book.profiles.contains_key("Frisch"));
        // Without own input the other window follows.
        other.editor.draft.fps = 0;
        click(&mut other, &ctx, "Standard");
        assert!(other.leaving.is_none());
    }
    #[test]
    fn says_before_the_start_whether_steam_knows_the_launcher() {
        let t = tempfile::tempdir().unwrap();
        let base = t.path().canonicalize().unwrap();
        let (data, root) = (base.join("data"), base.join("Spiel"));
        fs::create_dir_all(&data).unwrap();
        fs::create_dir_all(&root).unwrap();
        let steam = library::Steam {
            dir: base.join("Steam"),
            app: 42,
            ..Default::default()
        };
        let config = steam.dir.join("userdata/7/config");
        fs::create_dir_all(&config).unwrap();
        let ctx = egui::Context::default();
        let mut app = Manager::new(data.clone());
        app.system = Some(System::default());
        app.page = 3;
        select(&mut app, &ctx, &root);
        app.game.as_mut().unwrap().steams = vec![steam];
        let mut shown = |options: Option<&str>| {
            if let Some(o) = options {
                let text = format!(r#""U" {{ "apps" {{ "42" {{ "LaunchOptions" "{o}" }} }} }}"#);
                fs::write(config.join("localconfig.vdf"), text).unwrap();
            }
            app.launcher.outdated();
            for _ in 0..500 {
                frame(&mut app, &ctx, vec![]);
                if app.launcher.found.is_some() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            let list = frame(&mut app, &ctx, vec![]);
            move |text: &str| list.iter().any(|(t, _)| t.contains(text))
        };
        let on = shown(None);
        assert!(on("lässt sich nicht feststellen") && on("In Steam starten"));
        assert!(!on("Trotzdem"));
        let on = shown(Some("mangohud %command%"));
        assert!(on("steht nicht in den Startoptionen") && on("Trotzdem in Steam starten"));
        assert!(on("mangohud %command%"));
        let program = std::env::current_exe().unwrap();
        let line = steam::line(&program, &root) + " %command%";
        let on = shown(Some(&line));
        assert!(on("Der Profilstarter steht in den Startoptionen") && !on("Trotzdem"));
    }
    #[test]
    fn a_damaged_default_for_new_games_is_never_overwritten() {
        let t = tempfile::tempdir().unwrap();
        let base = t.path().canonicalize().unwrap();
        let (data, root) = (base.join("data"), base.join("Spiel"));
        fs::create_dir_all(&data).unwrap();
        fs::create_dir_all(&root).unwrap();
        let file = data.join("global.json");
        let ctx = egui::Context::default();
        // Cut off, and from a newer version.
        for content in ["{\"schema\":2,\"fps\":6", "{\"schema\":9}"] {
            fs::write(&file, content).unwrap();
            let mut app = Manager::new(data.clone());
            app.system = Some(System::default());
            app.page = 3;
            select(&mut app, &ctx, &root);
            let list = frame(&mut app, &ctx, vec![]);
            assert!(list.iter().any(|(t, _)| t == file.to_str().unwrap()));
            assert_eq!(app.editor.draft, Profile::default());
            app.editor.draft.fps = 90;
            click(&mut app, &ctx, "Als globale Vorgabe");
            assert!(
                app.message.contains("Vorgabe nicht gespeichert"),
                "{}",
                app.message
            );
            assert_eq!(fs::read_to_string(&file).unwrap(), content);
            click(&mut app, &ctx, "Datei beiseitelegen und neu beginnen");
            assert!(app.message.contains(".bad"), "{}", app.message);
            assert_eq!(app.editor.draft.fps, 90);
            click(&mut app, &ctx, "Als globale Vorgabe");
            assert_eq!(crate::book::global(&data).unwrap().unwrap().fps, 90);
            let kept = library::entries(&data)
                .filter(|p| p.extension() == Some("bad".as_ref()))
                .any(|p| fs::read_to_string(p).unwrap() == content);
            assert!(kept);
        }
    }
}
