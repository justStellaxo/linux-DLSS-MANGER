//! The block "Letzter Lauf" and the choice of how much a run writes to its logs.
use super::*;
use crate::evidence::{Confidence, Level, Report, SourceState, State};

#[allow(dead_code)] // Until the launcher and the game page call it.
#[derive(Default)]
pub(super) enum LastRun {
    #[default]
    Unread,
    Reading,
    Ready(Result<Option<Box<Report>>, String>),
}

/// Draws the block and returns the run to read next, 0 is the newest one.
#[allow(dead_code)] // Until the launcher and the game page call it.
pub(super) fn last_run(ui: &mut Ui, state: &LastRun) -> Option<usize> {
    let mut next = None;
    card(ui, |ui| {
        let index = match state {
            LastRun::Ready(Ok(Some(r))) => r.index,
            _ => 0,
        };
        ui.horizontal_wrapped(|ui| {
            ui.strong(if index == 0 {
                "Letzter Lauf"
            } else {
                "Früherer Lauf"
            });
            if matches!(state, LastRun::Reading) {
                ui.spinner();
            } else if ui
                .small_button(if matches!(state, LastRun::Unread) {
                    "Protokolle auswerten"
                } else {
                    "Neu auswerten"
                })
                .clicked()
            {
                next = Some(index);
            }
            if let LastRun::Ready(Ok(Some(r))) = state {
                if r.index + 1 < r.total && ui.small_button("Älterer Lauf").clicked() {
                    next = Some(r.index + 1);
                }
                if r.index > 0 && ui.small_button("Neuerer Lauf").clicked() {
                    next = Some(r.index - 1);
                }
            }
        });
        match state {
            LastRun::Unread | LastRun::Reading => {}
            LastRun::Ready(Err(e)) => {
                ui.colored_label(Color32::LIGHT_RED, e);
                ui.weak("Ohne lesbares Protokoll ist keine Aussage über diesen Lauf möglich.");
            }
            LastRun::Ready(Ok(None)) => {
                ui.label("Noch kein Lauf aufgezeichnet. Starte das Spiel mit einem aktiven Profil, das mindestens eine Startoption setzt und Protokolle erlaubt.");
            }
            LastRun::Ready(Ok(Some(r))) => run(ui, r),
        }
    });
    next
}

fn run(ui: &mut Ui, r: &Report) {
    ui.weak(format!(
        "Profil {}   ·   gestartet {}",
        r.record.profile,
        clock(r.record.started_ms.div_euclid(1000), "%d.%m.%Y %H:%M:%S")
    ));
    for (state, title, color) in [
        (
            State::Contradicted,
            "Protokoll widerspricht",
            Color32::LIGHT_RED,
        ),
        (State::Confirmed, "Im Protokoll bestätigt", GREEN),
        (State::NoEvidence, "Kein Nachweis", Color32::GRAY),
    ] {
        let mut checks = r.checks.iter().filter(|c| c.state == state).peekable();
        if checks.peek().is_none() {
            continue;
        }
        ui.add_space(4.);
        ui.colored_label(color, title);
        for c in checks {
            let line = ui.label(format!("{}: {}   ·   {}", c.what, c.wanted, c.note));
            if let Some(source) = &c.source {
                let time = c.time.map(|t| clock(t, " · %H:%M:%S")).unwrap_or_default();
                line.on_hover_text(format!("{}{time}", source.display()));
            }
        }
        if state == State::NoEvidence {
            ui.weak("Kein Nachweis heißt nicht, dass die Option unwirksam war. Es wurde nur nichts gefunden, was sie belegt.");
        }
    }
    ui.collapsing("Weitere Angaben und Quellen", |ui| {
        for f in &r.findings {
            let certainty = match f.confidence {
                Confidence::Unclear => "Zuordnung unsicher",
                Confidence::Loaded => "geladen",
                Confidence::Applied => "gemeldet",
                Confidence::Observed => "ausgeführt",
            };
            let time = f.time.map(|t| clock(t, "%H:%M:%S   ")).unwrap_or_default();
            ui.label(format!("{time}{}: {}   ·   {certainty}", f.what, f.value))
                .on_hover_text(f.source.display().to_string());
        }
        for s in &r.sources {
            ui.weak(format!("{}: {}", s.name, source_state(s.state)))
                .on_hover_text(s.path.display().to_string());
        }
    });
    ui.weak("Ein Protokolleintrag belegt, dass eine Einstellung übernommen wurde. Über Bildqualität und Leistung sagt er nichts. Läuft das Spiel noch, können Einträge hinzukommen.");
}
fn source_state(state: SourceState) -> &'static str {
    match state {
        SourceState::Read => "ausgewertet",
        SourceState::Partly => "sehr groß, nur Anfang und Ende ausgewertet",
        SourceState::Missing => "kein Protokoll vorhanden",
        SourceState::Empty => "Protokoll ist leer",
        SourceState::Older => "Protokoll ist älter als dieser Lauf und zählt nicht",
        SourceState::Unreadable => "Protokoll nicht lesbar",
        SourceState::NotEvaluated => "Protokoll vorhanden, Aufbau unbekannt, nicht ausgewertet",
    }
}
fn clock(seconds: i64, format: &str) -> String {
    chrono::DateTime::from_timestamp(seconds, 0)
        .map(|t| t.with_timezone(&chrono::Local).format(format).to_string())
        .unwrap_or_default()
}

/// The choice belongs to a profile.
#[allow(dead_code)] // Until the launcher and the game page call it.
pub(super) fn level(ui: &mut Ui, level: &mut Level) {
    ui.horizontal_wrapped(|ui| {
        ui.label("Protokoll beim Start");
        for (value, name) in [
            (Level::Off, "Aus"),
            (Level::Basic, "Kurz"),
            (Level::Detail, "Ausführlich"),
        ] {
            ui.selectable_value(level, value, name);
        }
    });
    ui.weak("Kurz schreibt nur wenige Zeilen und ist die Vorgabe. Ausführlich schaltet zusätzlich NVIDIAs Fehlersuche für Smooth Motion ein, kann Leistung kosten und ist deshalb aus.");
}
#[test]
fn draws_every_state() {
    use crate::evidence::{Check, Finding, Source};
    let ctx = egui::Context::default();
    let draw = |state: &LastRun| {
        let mut choice = Level::default();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            last_run(ui, state);
            level(ui, &mut choice);
        });
        out.textures_delta.clear();
        assert_eq!(choice, Level::Basic);
        format!("{:?}", out.shapes)
    };
    let states = [State::Contradicted, State::Confirmed, State::NoEvidence];
    let report = Report {
        total: 2,
        checks: states
            .map(|state| Check {
                what: "Super Resolution, Modell".into(),
                wanted: "K".into(),
                state,
                note: "Notiz".into(),
                source: Some("/x/nvapi64.log".into()),
                time: Some(1),
            })
            .into(),
        findings: vec![Finding {
            fact: crate::evidence::Fact::Info,
            what: "Treiber".into(),
            value: "620.73.04".into(),
            source: "/x/nvapi64.log".into(),
            time: None,
            confidence: Confidence::Applied,
        }],
        sources: vec![Source {
            name: "DXVK-NVAPI",
            path: "/x/nvapi64.log".into(),
            state: SourceState::Read,
        }],
        ..Default::default()
    };
    let text = draw(&LastRun::Ready(Ok(Some(Box::new(report)))));
    for title in ["widerspricht", "bestätigt", "Kein Nachweis", "Bildqualität"] {
        assert!(text.contains(title), "{title}");
    }
    assert!(draw(&LastRun::Unread).contains("Protokolle auswerten"));
    assert!(draw(&LastRun::Ready(Ok(None))).contains("Noch kein Lauf"));
    assert!(draw(&LastRun::Ready(Err("kaputt".into()))).contains("kaputt"));
    draw(&LastRun::Reading);
}
