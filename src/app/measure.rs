use super::{unusable::Unusable, *};
use crate::{
    bench::{self, Run},
    profile, wording,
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
    /// The stored runs cannot be read.
    failed: Option<Unusable>,
    base: f64,
    after: f64,
    precision: usize,
}
impl Measure {
    pub fn load(&mut self, path: &std::path::Path) -> anyhow::Result<()> {
        let (runs, failed) = Unusable::split(path.into(), bench::load(path));
        *self = Self {
            runs,
            failed,
            ..Default::default()
        };
        match &self.failed {
            Some(u) => Err(anyhow::anyhow!(u.why.clone())),
            None => Ok(()),
        }
    }
    pub fn compute(&mut self, ui: &mut Ui) {
        ui.collapsing("Tensor-Durchsatz vergleichen",|ui|{
            ui.label("Extern gemessene GEMM-Werte in TFLOPS · gleiche GPU, Matrixgröße, FP32-Akkumulation, Leistungsgrenze und Taktbedingungen vorausgesetzt.");
            ui.horizontal_wrapped(|ui|{
                for (n,title) in ["BF16","FP16","TF32"].iter().enumerate(){ui.selectable_value(&mut self.precision,n,*title);}
                ui.label("Vorher");ui.add(egui::DragValue::new(&mut self.base).range(0.0..=99999.0));
                ui.label("Nachher");ui.add(egui::DragValue::new(&mut self.after).range(0.0..=99999.0));
            });
            if self.base>0.&&self.after>0.{ui.colored_label(GREEN,format!("{} % Durchsatz",format!("{:+.1}",(self.after/self.base-1.)*100.).replace('.',",")));}
            ui.weak("Turing mit FP16 vergleichen. Die Rechnung liefert keine Aussage zu Spiel-FPS oder zur Ursache der Änderung.");
        });
    }
}
/// How a run stores its time, always in UTC.
const DATE: &str = "%F %R UTC";
fn local(date: &str) -> String {
    chrono::NaiveDateTime::parse_from_str(date, DATE).map_or(date.into(), |t| {
        let t = t.and_utc().with_timezone(&chrono::Local);
        t.format("%d.%m.%Y %H:%M").to_string()
    })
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
            ui.label("Wähle ein Spiel, um die Bildraten verschiedener Profile zu vergleichen.");
            if ui.button("Spiel auswählen").clicked() {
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
        if let Some(u) = &m.failed {
            if let Some(result) = u.show(ui, "Für neue Messungen") {
                let loaded = self.measure.load(&path);
                self.message = result
                    .and_then(|text| loaded.map(|_| text).map_err(|e| format!("{e:#}")))
                    .unwrap_or_else(|e| e)
            }
            return;
        }
        let mut requested = None;
        card(ui, |ui| {
            ui.heading("MangoHud · Vergleich");
            ui.label("Gleiche Szene, Auflösung und Einstellungen verwenden. Nach dem Aufwärmen pro Variante mindestens drei Durchläufe mit log_interval=0 aufzeichnen.");
            ui.horizontal_wrapped(|ui| {
                ui.label("Szenario");
                theme::text_field(
                    ui,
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
                theme::text_field(
                    ui,
                    egui::TextEdit::singleline(&mut m.notes)
                        .hint_text("Artefakte, Latenz, Abstürze"),
                );
                theme::checkbox(ui, &mut m.stable, "Stabil und ohne sichtbare Fehler");
            });
            theme::checkbox(
                ui,
                &mut m.confirmed,
                &format!(
                    "Aufnahmen entsprechen dem aktuellen Entwurf „{}“, den installierten Dateien und diesem System",
                    self.editor.name
                ),
            );
            let ready = !m.pending && self.inventory.is_some();
            if !ready {
                ui.spinner();
            }
            let missing = if m.scene.trim().is_empty() {
                Some("Zuerst oben das Szenario eintragen.")
            } else if ready && !self.versions.matches() {
                Some(
                    "Die gewählten DLLs sind nicht im Spiel eingesetzt. Zuerst das Profil aktivieren.",
                )
            } else if !m.confirmed {
                Some("Zuerst den Haken darüber setzen.")
            } else {
                None
            };
            let button = egui::Button::new("CSV-Dateien hinzufügen");
            let clicked = ui.add_enabled(ready && missing.is_none(), button).clicked();
            if let Some(text) = missing {
                ui.weak(text);
            }
            if clicked {
                requested = rfd::FileDialog::new()
                    .add_filter("MangoHud", &["csv"])
                    .pick_files();
            }
            ui.weak(
                "Der Messpunkt hängt von der Layer-Reihenfolge ab. FPS messen keine Eingabelatenz.",
            );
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
                            date: chrono::Utc::now().format(DATE).to_string(),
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
                    "{} FPS Median   ·   {} FPS 1%-Low   ·   {} ms p99",
                    wording::decimal(group.fps, 1),
                    wording::decimal(group.low, 1),
                    wording::decimal(group.p99, 1)
                ));
                ui.weak(format!(
                    "{}   ·   {} bis {} FPS   ·   {}",
                    match group.n {
                        1 => "1 Lauf".into(),
                        n => format!("{n} Läufe"),
                    },
                    wording::decimal(group.min, 1),
                    wording::decimal(group.max, 1),
                    run.versions
                ));
            });
        }
        if groups.is_empty() && !m.runs.is_empty() {
            ui.label("Für einen Vergleich oben Szenario und Messpunkt eintragen oder unten bei einem Lauf „Szenario auswählen“ drücken.");
        } else if !groups.is_empty() && !recommend {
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
        if m.runs.is_empty() {
            ui.label("Noch keine Läufe gespeichert.");
        }
        for (n, r) in m.runs.iter().enumerate().rev() {
            ui.push_id(n, |ui| {
                ui.collapsing(
                    format!(
                        "{} · {} · {} · {} FPS",
                        local(&r.date),
                        r.name,
                        r.scene,
                        wording::decimal(r.stats.avg, 1)
                    ),
                    |ui| {
                        if r.system != system {
                            ui.colored_label(Color32::YELLOW, "Andere System- oder Spielversion");
                        }
                        ui.label(format!(
                            "{} · {} Stichproben · VRAM-Spitze {} GiB",
                            POINTS.get(r.point).unwrap_or(&"unbekannt"),
                            r.stats.n,
                            r.stats.peak.map_or("–".into(), |v| wording::decimal(v, 2))
                        ));
                        ui.label(&r.versions);
                        if !r.notes.is_empty() {
                            ui.label(&r.notes);
                        }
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
fn stored_times_are_shown_in_local_time() {
    let utc = chrono::DateTime::from_timestamp(1_798_570_800, 0).unwrap();
    let shown = utc.with_timezone(&chrono::Local).format("%d.%m.%Y %H:%M");
    assert_eq!(local(&utc.format(DATE).to_string()), shown.to_string());
    assert_eq!(local("gestern"), "gestern");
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
    let why = &measure.failed.as_ref().unwrap().why;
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
