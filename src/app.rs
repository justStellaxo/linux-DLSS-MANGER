mod evidence;
mod folder;
mod measure;
mod profiles;
pub mod theme;
mod unlocks;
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
    Operation(Result<String, String>),
    Doctor(String),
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
    versions: versions::Versions,
    unlocks: unlocks::Unlocks,
    /// Output of the last `doctor` call.
    doctor: Option<String>,
    root: PathBuf,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    games: Vec<Game>,
    game: Option<Game>,
    manual: Vec<PathBuf>,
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
    /// Last start of the selected game and of any game, with the time of reading.
    starts: (Option<Report>, Option<Report>),
    starts_read: Option<Instant>,
    /// Folders inside the selected game with profiles that could be taken over.
    former: Vec<PathBuf>,
}
impl Manager {
    pub fn new(root: PathBuf) -> Self {
        let (tx, rx) = mpsc::channel();
        let manual = storage::load(&root.join("folders.json")).unwrap_or_default();
        let (unlocks, message) = unlocks::Unlocks::new(&root);
        Self {
            measure: Default::default(),
            editor: Default::default(),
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
            starts: (None, None),
            starts_read: None,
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
                Event::Operation(result) => {
                    self.versions.done(&self.root);
                    self.editor.reload(&self.root);
                    if let Some(game) = self.game.clone() {
                        self.select(ui, game)
                    }
                    // Keep the window open so that a failure is seen.
                    self.closing &= result.is_ok();
                    self.message = result.unwrap_or_else(|e| e);
                }
                Event::Doctor(text) => self.doctor = Some(text),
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
                    if let Some(game) = &self.game {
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
                                    ui.label(&self.message);
                                });
                            if ui.small_button("×").clicked() {
                                self.message.clear()
                            }
                        }
                    });
                }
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
                            4 => self.measurements(ui),
                            7 => self.unlocks_page(ui),
                            _ => unreachable!(),
                        }
                    });
            });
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
    /// Closing during a swap would leave an open operation behind.
    fn guard_close(&mut self, ctx: &egui::Context) {
        if !self.versions.writing {
            if self.closing {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close)
            }
        } else if ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.closing = true;
            self.message = "Dateien werden noch gewechselt. Das Fenster schließt danach.".into();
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
            body(ui);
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
        let paths = self.manual.clone();
        self.loading = true;
        self.work(ui, move || Event::Library(library::discover(paths)));
        self.work(ui, || Event::System(system::detect()));
    }
    fn select(&mut self, ui: &Ui, game: Game) {
        self.inventory = None;
        self.starts_read = None;
        self.runtime.clear();
        let dir = game.root.clone();
        let data = self.root.clone();
        self.message.clear();
        if self.game.as_ref().is_none_or(|g| g.root != dir) {
            self.versions.reset();
            if let Err(e) = self.measure.load(&self.runs_path(&game)) {
                self.message = e.to_string()
            }
            if let Err(e) = self.editor.load(&self.root, &game) {
                self.message = format!("{e:#}")
            }
            self.versions.set_picks(self.editor.draft.dlls.clone());
        }
        self.game = Some(game);
        self.work(ui, move || {
            let inv = crate::confirm::inventory(&data, &dir);
            let inspected = crate::activation::inspect(&inv);
            Event::Scan(dir, inv, inspected)
        });
    }
    fn add(&mut self, ui: &Ui) {
        if let Some(path) = rfd::FileDialog::new()
            .pick_folder()
            .and_then(|p| p.canonicalize().ok())
            && path.parent().is_some()
        {
            if !self.manual.contains(&path) {
                self.manual.push(path.clone())
            }
            if let Err(e) = storage::save(&self.root.join("folders.json"), &self.manual) {
                self.message = e.to_string();
                return;
            }
            self.select(ui, Game::folder(path));
            self.page = 1;
            self.refresh(ui);
        }
    }
    fn overview(&mut self, ui: &mut Ui) {
        ui.columns(3, |cols| {
            let metrics = [
                ("Installationen", self.games.len().to_string(), 1),
                (
                    "Grafikgeräte",
                    self.system
                        .as_ref()
                        .and_then(|s| s.report.as_ref())
                        .map_or("…".into(), |r| r.cards.len().to_string()),
                    5,
                ),
                ("DLLs im Katalog", self.versions.count().to_string(), 2),
            ];
            for (col, (title, count, next)) in cols.iter_mut().zip(metrics) {
                card(col, |ui| {
                    ui.label(RichText::new(count).color(GREEN).size(34.).strong());
                    if ui.link(title).clicked() {
                        self.page = next
                    }
                });
            }
        });
        if let Some(r) = self
            .starts
            .1
            .as_ref()
            .filter(|r| r.outcome != Outcome::Started)
        {
            card(ui, |ui| {
                ui.heading("Letzter Spielstart");
                start_report(ui, r);
            });
        }
        card(ui, |ui| {
            ui.heading("Spielebibliothek");
            if self.games.is_empty() {
                ui.label("Füge einen Spielordner hinzu oder suche nach installierten Spielen. Beim Scan bleiben die Dateien unverändert.");
            } else {
                let mut selected = None;
                for g in self.games.iter().take(4) {
                    ui.horizontal_wrapped(|ui| {
                        if ui.link(&g.name).clicked() {
                            selected = Some(g.clone())
                        }
                        ui.weak(&g.launcher);
                    });
                }
                if let Some(g) = selected {
                    self.select(ui, g);
                    self.page = 1
                }
            }
            ui.horizontal_wrapped(|ui| {
                if ui.button("Bibliothek öffnen").clicked() {
                    self.page = 1;
                }
                if ui.button("+  Spielordner").clicked() {
                    self.add(ui)
                }
                if ui
                    .add_enabled(!self.loading, egui::Button::new("Aktualisieren"))
                    .clicked()
                {
                    self.refresh(ui)
                }
            });
        });
        card(ui, |ui| {
            ui.heading("Grafiksystem");
            if let Some(s) = &self.system {
                if s.report.as_ref().is_none_or(|r| r.cards.is_empty()) {
                    ui.label(
                        "Kein PCI-Grafikgerät sichtbar. Lokale Dateien und Profile sind verfügbar.",
                    );
                }
                for hint in s.advice() {
                    ui.label(hint);
                }
                ui.weak(format!(
                    "{}   ·   {} erkannte Vulkan-Layer",
                    s.session,
                    s.layers.len()
                ));
            } else {
                ui.spinner();
            }
            if ui.link("Zur Treiberdiagnose").clicked() {
                self.page = 5
            }
            let unlocks = if self.unlocks.has_open_checks() {
                "Unlocks · Einrichtung prüfen"
            } else {
                "Unlocks für NVIDIA-Karten"
            };
            if ui.link(unlocks).clicked() {
                self.page = 7
            }
        });
        ui.columns(2, |cols| {
            card(&mut cols[0], |ui| {
                ui.heading("Versionen vergleichen");
                ui.label(
                    "MangoHud-Aufnahmen nach Spielprofil auswerten und Frametimes vergleichen.",
                );
                if ui.link("Zu den Messungen").clicked() {
                    self.page = 4
                }
            });
            card(&mut cols[1], |ui| {
                ui.heading("Wiederherstellung");
                ui.label(
                    "Gesicherte DLLs prüfen und den Stand vor einem Wechsel wiederherstellen.",
                );
                if ui.link("Sicherungen öffnen").clicked() {
                    self.page = 6
                }
            });
        });
        ui.collapsing("Datenspeicher", |ui| {
            ui.monospace(self.root.display().to_string());
        });
    }
    fn library_page(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.query).hint_text("Name oder Launcher"));
            if ui.button("+  Ordner").clicked() {
                self.add(ui)
            }
            if ui
                .add_enabled(!self.loading, egui::Button::new("Neu suchen"))
                .clicked()
            {
                self.refresh(ui)
            }
        });
        let q = self.query.to_lowercase();
        let mut picked = None;
        egui::ScrollArea::vertical()
            .id_salt("library")
            .max_height(225.)
            .show(ui, |ui| {
                for g in &self.games {
                    if !format!("{} {}", g.name, g.launcher)
                        .to_lowercase()
                        .contains(&q)
                    {
                        continue;
                    }
                    let selected = self.game.as_ref().is_some_and(|a| a.root == g.root);
                    if ui
                        .selectable_label(selected, format!("{}    ·    {}", g.name, g.launcher))
                        .on_hover_text(g.root.display().to_string())
                        .clicked()
                    {
                        picked = Some(g.clone());
                    }
                }
            });
        if let Some(g) = picked {
            self.select(ui, g)
        }
        if self.games.is_empty() && !self.loading {
            ui.label("Keine Installationen gefunden. Füge einen Spielordner hinzu.");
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
                    if self.manual.contains(&g.root)
                        && ui.button("Ordner aus Liste lösen").clicked()
                    {
                        self.manual.retain(|p| p != &g.root);
                        if let Err(e) = storage::save(&self.root.join("folders.json"), &self.manual)
                        {
                            self.message = e.to_string()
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
        }
    }
    fn system_page(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui.button("Erneut prüfen").clicked() {
                self.refresh(ui);
            }
            for tool in ["nvhdr", "nvvfg"] {
                if ui
                    .add_enabled(
                        system::find_layer_tool(tool).is_some(),
                        egui::Button::new(format!("{tool} doctor")),
                    )
                    .on_hover_text("Startet die Prüfung des externen Werkzeugs. Sie rechnet ein Testbild auf der Karte und kann über eine Minute dauern.")
                    .on_disabled_hover_text(format!("{tool} ist nicht installiert"))
                    .clicked()
                {
                    self.doctor = Some(format!("{tool} doctor läuft …"));
                    self.work(ui, move || Event::Doctor(system::run_doctor(tool)));
                }
            }
        });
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
        for (title, details) in [
            ("Empfehlungen je Architektur", s.advice().join("\n")),
            ("PCI-Geräte", s.cards()),
            ("NVIDIA Management Library", s.smi.clone()),
            ("Kernelmodule und Parameter", s.modules()),
            ("Vulkan · alle sichtbaren Geräte", s.vulkan.clone()),
            ("Layer-Manifeste", s.layers.join("  ·  ")),
            (
                "Sitzung und Werkzeuge",
                format!("{}   ·   {}", s.session, s.tools.join(", ")),
            ),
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

    fn texts(shape: &egui::Shape, out: &mut Vec<(String, egui::Pos2)>) {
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
            if !app.versions.busy && app.inventory.is_some() {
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
        assert!(shown.iter().any(|(t, _)| t == "Aktiv · Neu"));

        let (dir, mut s) = crate::swap::snapshots(&data).remove(0);
        s.state = "Wechsel läuft".into();
        storage::save(&dir.join("journal.json"), &s).unwrap();
        app.page = 6;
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
}
