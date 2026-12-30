//! The block "Letzter Lauf" and the choice of how much a run writes to its logs.
use super::*;
use crate::{
    evidence::{Check, Confidence, Level, Report, SourceState, State},
    library::RunnerKind,
    profile::support,
};

#[derive(Default)]
pub(super) enum LastRun {
    #[default]
    Unread,
    Reading,
    Ready(Result<Option<Box<Report>>, String>),
}

/// Draws the block and returns the run to read next, 0 is the newest one. `start` is the last start
/// that the launcher reported, in seconds since 1970.
pub(super) fn last_run(ui: &mut Ui, state: &LastRun, start: Option<i64>) -> Option<usize> {
    let mut next = None;
    let shown = match state {
        LastRun::Ready(Ok(Some(r))) => Some(r),
        _ => None,
    };
    let index = shown.map_or(0, |r| r.index);
    card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.strong(if index == 0 {
                "Letzter Lauf"
            } else {
                "Früherer Lauf"
            });
            if matches!(state, LastRun::Unread | LastRun::Reading) {
                ui.spinner();
                return;
            }
            if ui.small_button("Neu auswerten").clicked() {
                next = Some(index);
            }
            if let Some(r) = shown {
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
                ui.label("Noch kein Lauf aufgezeichnet: Das Spiel einmal mit aktivem Profil über den Profilstarter starten, danach steht hier, was die Protokolle zeigen.");
            }
            LastRun::Ready(Ok(Some(r))) => {
                // The launcher writes its report right after it has prepared the logs.
                let begun = r.record.started_ms.div_euclid(1000);
                if let Some(later) = start.filter(|t| index == 0 && *t > begun + 3) {
                    ui.colored_label(
                        Color32::YELLOW,
                        format!(
                            "Danach wurde das Spiel noch einmal gestartet ({}). „Neu auswerten“ zeigt diesen Start, falls er Protokolle hat.",
                            clock(later, "%d.%m.%Y %H:%M")
                        ),
                    );
                }
                run(ui, r)
            }
        }
    });
    next
}

fn run(ui: &mut Ui, r: &Report) {
    let begun = r.record.started_ms.div_euclid(1000);
    ui.weak(format!(
        "{}   ·   {}   ·   Profil „{}“",
        clock(begun, "%d.%m.%Y %H:%M"),
        match r.record.runner.kind {
            RunnerKind::Native => "Linux-Version des Spiels".into(),
            _ => support::title(&r.record.runner),
        },
        r.record.profile,
    ));
    for (state, title, color) in [
        (
            State::Contradicted,
            "Protokoll widerspricht",
            Color32::LIGHT_RED,
        ),
        (State::Confirmed, "Im Protokoll bestätigt", GREEN),
        (State::NoEvidence, "Nicht feststellbar", Color32::GRAY),
    ] {
        let mut checks: Vec<_> = r.checks.iter().filter(|c| c.state == state).collect();
        if checks.is_empty() {
            continue;
        }
        ui.add_space(6.);
        ui.colored_label(color, title);
        // Options with the same answer share one.
        while let Some(first) = checks.first() {
            let reason = &first.reason;
            let (same, rest): (Vec<&Check>, Vec<&Check>) =
                checks.iter().partition(|c| c.reason == *reason);
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.y = 3.;
                for c in same {
                    let line = ui.label(format!("{}: {}", c.what, c.wanted));
                    if let Some(source) = &c.source {
                        let time = c.time.map(|t| clock(t, " · %H:%M:%S")).unwrap_or_default();
                        line.on_hover_text(format!("{}{time}", source.display()));
                    }
                }
                ui.weak(format!("{} {}", reason.text, reason.help).trim_end());
            });
            checks = rest;
        }
    }
    if !r.record.skipped.is_empty() {
        ui.add_space(6.);
        ui.colored_label(Color32::GRAY, "Weggelassen");
        for sentence in &r.record.skipped {
            ui.label(sentence);
        }
    }
    ui.add_space(6.);
    ui.collapsing("Quellen und weitere Angaben", |ui| {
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
        if r.sources.is_empty() {
            ui.weak("Keine der Optionen dieses Laufs schreibt ein Protokoll.");
        }
        for (key, value) in &r.record.kept {
            ui.weak(format!(
                "{key} war beim Start schon gesetzt und blieb unverändert: {value}"
            ));
        }
    });
    if !r.checks.is_empty() {
        ui.weak("Bestätigt heißt: Die Einstellung kam an. Über Bildqualität und Leistung sagt ein Protokoll nichts. „Nicht feststellbar“ heißt nicht unwirksam. Läuft das Spiel noch, können Einträge dazukommen.");
    }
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
    ui.weak("Grundlage für „Letzter Lauf“ auf der Seite „Spiele“. Kurz schreibt nur wenige Zeilen und ist die Vorgabe. Ausführlich schaltet zusätzlich NVIDIAs Fehlersuche für Smooth Motion ein und kann Leistung kosten.");
}
#[test]
fn draws_every_state() {
    use crate::evidence::{Finding, Reason, Source};
    let ctx = egui::Context::default();
    let draw = |state: &LastRun| {
        let mut choice = Level::default();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            last_run(ui, state, Some(100));
            level(ui, &mut choice);
        });
        out.textures_delta.clear();
        assert_eq!(choice, Level::Basic);
        format!("{:?}", out.shapes)
    };
    let states = [State::Contradicted, State::Confirmed, State::NoEvidence];
    let report = Report {
        total: 2,
        record: crate::evidence::Record {
            skipped: vec!["Reflex: nicht angefordert, weil …".into()],
            ..Default::default()
        },
        checks: states
            .map(|state| Check {
                what: "Super Resolution, Modell".into(),
                wanted: "K".into(),
                state,
                reason: Reason {
                    text: "Notiz".into(),
                    help: "Hilfe".into(),
                },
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
    for title in [
        "widerspricht",
        "bestätigt",
        "Nicht feststellbar",
        "Notiz Hilfe",
        "nicht angefordert, weil",
        "Unbekannter Runner",
        "noch einmal gestartet",
        "Bildqualität",
    ] {
        assert!(text.contains(title), "{title}");
    }
    assert!(draw(&LastRun::Unread).contains("Letzter Lauf"));
    assert!(draw(&LastRun::Ready(Ok(None))).contains("Noch kein Lauf"));
    assert!(draw(&LastRun::Ready(Err("kaputt".into()))).contains("kaputt"));
    draw(&LastRun::Reading);
}
