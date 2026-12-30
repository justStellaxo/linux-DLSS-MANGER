use super::*;
use crate::{
    bench::{self, Run},
    profile,
};
const POINTS: [&str; 3] = [
    "Messpunkt unbekannt",
    "Gerenderte Frames",
    "Ausgegebene Frames",
];
#[derive(Default)]
pub(super) struct Measure {
    runs: Vec<Run>,
    scene: String,
    point: usize,
    notes: String,
    stable: bool,
    confirmed: bool,
    pending: bool,
    /// Why the stored runs cannot be read.
    failed: Option<String>,
    base: f64,
    after: f64,
    precision: usize,
}
impl Measure {
    pub fn load(&mut self, path: &std::path::Path) -> anyhow::Result<()> {
        *self = Self::default();
        match bench::load(path) {
            Ok(runs) => self.runs = runs,
            Err(e) => {
                self.failed = Some(format!("{e:#}"));
                return Err(e);
            }
        }
        Ok(())
    }
    pub fn compute(&mut self, ui: &mut Ui) {
        ui.collapsing("Tensor-Durchsatz vergleichen",|ui|{
            ui.label("Extern gemessene GEMM-Werte in TFLOPS · gleiche GPU, Matrixgröße, FP32-Akkumulation, Leistungsgrenze und Taktbedingungen vorausgesetzt.");
            ui.horizontal_wrapped(|ui|{
                for (n,title) in ["BF16","FP16","TF32"].iter().enumerate(){ui.selectable_value(&mut self.precision,n,*title);}
                ui.label("Vorher");ui.add(egui::DragValue::new(&mut self.base).range(0.0..=99999.0));
                ui.label("Nachher");ui.add(egui::DragValue::new(&mut self.after).range(0.0..=99999.0));
            });
            if self.base>0.&&self.after>0.{ui.colored_label(GREEN,format!("{:+.1} % Durchsatz",(self.after/self.base-1.)*100.));}
            ui.weak("Turing mit FP16 vergleichen. Die Rechnung liefert keine Aussage zu Spiel-FPS oder zur Ursache der Änderung.");
        });
    }
}
/// Runs are only compared within the same key, and it is stored with each run.
/// Changing the format would separate all earlier runs from new ones.
fn system_key(game: &Game, system: &System) -> String {
    format!(
        "{} · {} · {} · {}",
        game.build
            .map_or("Build unbekannt".into(), |n| n.to_string()),
        game.runner,
        system.smi,
        system.vulkan
    )
}
impl Manager {
    pub fn runs_path(&self, game: &Game) -> PathBuf {
        self.root
            .join("runs")
            .join(format!("{}.json", profile::id(&game.root)))
    }
    pub fn measured(&mut self, path: PathBuf, result: Result<Vec<Run>, String>) {
        if self.game.as_ref().is_none_or(|g| self.runs_path(g) != path) {
            return;
        }
        self.measure.pending = false;
        match result {
            Ok(rows) => {
                self.measure.runs = rows;
                self.measure.confirmed = false;
                self.message = "Messungen gespeichert".into();
            }
            Err(e) => self.message = e,
        }
    }
    pub fn measurements(&mut self, ui: &mut Ui) {
        let Some(g) = self.game.as_ref() else {
            ui.label("Wähle ein Spiel, um die Laufzeiten verschiedener Profile zu vergleichen.");
            if ui.button("Zur Bibliothek").clicked() {
                self.page = 1
            }
            self.measure.compute(ui);
            return;
        };
        let Some(sys) = self.system.as_ref() else {
            ui.spinner();
            return;
        };
        let path = self.runs_path(g);
        let system = system_key(g, sys);
        let m = &mut self.measure;
        if let Some(why) = &m.failed {
            let mut new = false;
            card(ui, |ui| {
                ui.colored_label(Color32::LIGHT_RED, why);
                ui.monospace(path.display().to_string());
                ui.label("Die App überschreibt diese Datei nicht. Für neue Messungen kannst du sie beiseitelegen. Sie bleibt dann im selben Ordner erhalten und endet auf .bad.");
                new = ui.button("Datei beiseitelegen und neu beginnen").clicked();
            });
            if new {
                self.message = match storage::set_aside(&path).and_then(|kept| {
                    self.measure.load(&path)?;
                    Ok(kept)
                }) {
                    Ok(kept) => format!("Alte Messdatei aufbewahrt: {}", kept.display()),
                    Err(e) => format!("{e:#}"),
                }
            }
            return;
        }
        let mut requested = None;
        card(ui, |ui| {
            ui.heading("MangoHud · Vergleich");
            ui.label("Gleiche Szene, Auflösung und Einstellungen verwenden. Nach dem Aufwärmen pro Variante mindestens drei Durchläufe mit log_interval=0 aufzeichnen.");
            ui.horizontal_wrapped(|ui| {
                ui.label("Szenario");
                ui.add(
                    egui::TextEdit::singleline(&mut m.scene)
                        .hint_text("z. B. Hafen · 1440p · Hoch"),
                );
                egui::ComboBox::from_id_salt("point")
                    .selected_text(POINTS[m.point])
                    .show_ui(ui, |ui| {
                        for (n, title) in POINTS.iter().enumerate() {
                            ui.selectable_value(&mut m.point, n, *title);
                        }
                    });
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Notiz");
                ui.add(
                    egui::TextEdit::singleline(&mut m.notes)
                        .hint_text("Artefakte, Latenz, Abstürze"),
                );
                ui.checkbox(&mut m.stable, "Stabil und ohne sichtbare Fehler");
            });
            ui.checkbox(&mut m.confirmed,format!("Aufnahmen entsprechen dem aktuellen Entwurf „{}“, den installierten Dateien und diesem System",self.editor.name));
            if m.pending {
                ui.spinner();
            }
            if ui
                .add_enabled(
                    !m.scene.trim().is_empty()
                        && m.confirmed
                        && !m.pending
                        && self.inventory.is_some()
                        && self.versions.matches(),
                    egui::Button::new("CSV-Dateien hinzufügen"),
                )
                .clicked()
            {
                requested = rfd::FileDialog::new()
                    .add_filter("MangoHud", &["csv"])
                    .pick_files();
            }
            ui.weak("Die Messstelle hängt von der Layer-Reihenfolge ab. FPS messen keine Eingabelatenz.");
        });
        if let Some(files) = requested {
            let (dlls, versions) = self.versions.snapshot();
            let mut profile = self.editor.draft.clone();
            profile.dlls = if profile.runtime == 0 {
                dlls
            } else {
                Default::default()
            };
            let (scene, point, notes, stable, name) = (
                m.scene.clone(),
                m.point,
                m.notes.clone(),
                m.stable,
                self.editor.name.clone(),
            );
            m.pending = true;
            self.work(ui, move || {
                let result = (|| -> anyhow::Result<Vec<Run>> {
                    let mut new = Vec::new();
                    for f in files {
                        let stats = bench::import(&f)?;
                        new.push(Run {
                            profile: profile.clone(),
                            name: name.clone(),
                            scene: scene.clone(),
                            system: system.clone(),
                            point,
                            notes: notes.clone(),
                            stable,
                            stats,
                            date: chrono::Utc::now().format("%F %R UTC").to_string(),
                            versions: versions.clone(),
                        });
                    }
                    bench::add(&path, new)
                })();
                Event::Measured(path, result.map_err(|e| format!("{e:#}")))
            });
            return;
        }
        let groups = bench::compare(&m.runs, &system, &m.scene, m.point);
        let recommend = bench::recommendation(&groups, m.point);
        let best = groups.first().map_or(1., |r| r.fps);
        let mut take = None;
        for (idx, group) in groups.iter().enumerate() {
            let run = group.sample;
            card(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.strong(&run.name);
                    if idx == 0 && recommend {
                        ui.colored_label(GREEN, "Empfohlen nach stabilen Läufen");
                    }
                    if !group.stable {
                        ui.colored_label(Color32::LIGHT_RED, "Stabilität offen");
                    }
                    if ui.button("Als Entwurf laden").clicked() {
                        take = Some(run.clone())
                    }
                });
                ui.add(egui::ProgressBar::new((group.fps / best) as f32).fill(GREEN));
                ui.label(format!(
                    "{:.1} FPS Median   ·   {:.1} FPS 1%-Low   ·   {:.1} ms p99",
                    group.fps, group.low, group.p99
                ));
                ui.weak(format!(
                    "{} Läufe   ·   {:.1} bis {:.1} FPS   ·   {}",
                    group.n, group.min, group.max, run.versions
                ));
            });
        }
        if !recommend {
            ui.weak("Empfehlung erst bei bekanntem Messpunkt, wiederholbarem Vorteil und vergleichbaren 1%-Lows.");
        }
        if let Some(r) = take {
            self.editor.name = r.name;
            self.versions.set_picks(r.profile.dlls.clone());
            self.editor.draft = r.profile;
            self.editor.ack = false;
            self.page = 3;
        }
        ui.heading("Alle Läufe");
        for (n, r) in m.runs.iter().enumerate().rev() {
            ui.push_id(n, |ui| {
                ui.collapsing(
                    format!(
                        "{} · {} · {} · {:.1} FPS",
                        r.date, r.name, r.scene, r.stats.avg
                    ),
                    |ui| {
                        if r.system != system {
                            ui.colored_label(Color32::YELLOW, "Andere System- oder Spielversion");
                        }
                        ui.label(format!(
                            "{} · {} Stichproben · VRAM-Spitze {} GiB",
                            POINTS.get(r.point).unwrap_or(&"unbekannt"),
                            r.stats.n,
                            r.stats.peak.map_or("–".into(), |v| format!("{v:.2}"))
                        ));
                        ui.label(&r.versions);
                        ui.label(&r.notes);
                        if r.point < POINTS.len() && ui.button("Szenario auswählen").clicked() {
                            m.scene = r.scene.clone();
                            m.point = r.point;
                        }
                    },
                )
            });
        }
        m.compute(ui);
    }
}
#[test]
fn stored_runs_load_and_still_belong_to_the_same_driver() {
    let t = tempfile::tempdir().unwrap();
    let file = t.path().join("runs.json");
    // As written by 1.0.0-alpha.1.
    let old = r#"[{"profile":{"sr":2,"mode":1},"name":"K","scene":"Hafen",
        "system":"Build unbekannt ·  · 00000000:01:00.0, NVIDIA GeForce RTX 3080 Ti, 610.43.02, 12288 MiB · driverName = NVIDIA",
        "point":1,"notes":"","stable":true,
        "stats":{"n":100,"avg":70.0,"low":45.0,"p99":16.0,"peak":null,"fingerprint":"a"},
        "date":"2026-12-29 10:00 UTC","versions":"SR 310.9"}]"#;
    let mut measure = Measure::default();
    std::fs::write(&file, &old[..99]).unwrap();
    assert!(measure.load(&file).is_err());
    let why = measure.failed.as_ref().unwrap();
    assert!(why.contains("unvollständig"), "{why}");
    std::fs::write(&file, old).unwrap();
    measure.load(&file).unwrap();
    let game = Game {
        runner: String::new(),
        ..Game::folder(t.path().into())
    };
    let mut system = System {
        smi: "00000000:01:00.0, NVIDIA GeForce RTX 3080 Ti, 610.43.02, 12288 MiB".into(),
        vulkan: "driverName = NVIDIA".into(),
        ..Default::default()
    };
    let same = |system: &System| {
        let key = system_key(&game, system);
        bench::compare(&measure.runs, &key, "Hafen", 1).len()
    };
    assert_eq!(same(&system), 1);
    system.smi = system.smi.replace("610.43.02", "620.85.02");
    assert_eq!(same(&system), 0);
}
