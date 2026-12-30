use super::*;
use crate::{
    activation::{self, Outlook, State},
    library::{Runner, RunnerKind},
    profile::support::{self, Feature, Support},
    system::System,
};
use crate::{
    book::{self, Book},
    profile::{self, Profile},
};
use std::{
    ffi::OsStr,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Default)]
pub(super) struct Editor {
    book: Book,
    pub draft: Profile,
    pub name: String,
    pub ack: bool,
    /// What the confirmation was given for.
    confirmed: Vec<String>,
    broken: Option<String>,
}
impl Editor {
    pub fn load(&mut self, root: &std::path::Path, game: &Game) -> anyhow::Result<()> {
        *self = Self::default();
        let book = match Book::open(root, &game.root) {
            Ok(b) => b,
            Err(e) => {
                self.broken = Some(format!("{e:#}"));
                return Err(e);
            }
        };
        let first = book.profiles.first_key_value();
        if let Some((name, p)) = book.profiles.get_key_value(&book.selected).or(first) {
            self.name = name.clone();
            self.draft = p.clone();
        }
        self.book = book;
        Ok(())
    }
    /// Reads the file again without touching the draft.
    pub fn reload(&mut self, root: &std::path::Path) {
        if self.broken.is_none()
            && let Ok(book) = Book::open(root, &self.book.root)
        {
            self.book = book
        }
    }
    fn save(&mut self, data: &std::path::Path) -> anyhow::Result<()> {
        let name = self.name.trim();
        let known = self.book.profiles.get(name);
        match Book::save(data, &self.book.root, name, &self.draft, known) {
            Ok(book) => {
                self.name = name.to_owned();
                self.book = book;
                Ok(())
            }
            Err(e) => {
                self.reload(data);
                Err(e)
            }
        }
    }
}
fn choice(ui: &mut Ui, title: &str, idx: &mut usize, options: &[&str]) {
    ui.horizontal_wrapped(|ui| {
        let row = egui::vec2(150., ui.spacing().interact_size.y);
        ui.allocate_ui_with_layout(
            row,
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_min_width(row.x);
                ui.label(title)
            },
        );
        egui::ComboBox::from_id_salt(title)
            .width(212.)
            .selected_text(options[*idx])
            .show_ui(ui, |ui| {
                for (i, name) in options.iter().enumerate() {
                    ui.selectable_value(idx, i, *name);
                }
            });
    });
}
/// One sentence on what an option does and what it needs.
fn flag(ui: &mut Ui, on: &mut bool, label: &str, text: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(on, label);
        ui.weak(text);
    });
}
/// Effect and requirement of each entry in `profile::FG`.
const FG_TEXT: [&str; 11] = [
    "Das Spiel entscheidet selbst.",
    "Schaltet DLSS Frame Generation im Spiel ab.",
    "Zwischenbilder von NVIDIA. Das Spiel muss DLSS Frame Generation anbieten. 2× braucht RTX 40, höhere Faktoren RTX 50.",
    "Zwischenbilder aus dem Treiber für Vulkan, auch für Spiele ohne eigenes FG. Braucht RTX 40 oder neuer. FG im Spiel ausschalten.",
    "Zwischenbilder über das Layer nv-vfg-vk. Braucht eine RTX-Karte und das installierte Layer und kostet etwa ein Bild Verzögerung. FG im Spiel ausschalten.",
    "Zwischenbilder über lsfg-vk. Braucht das installierte Layer und Lossless Scaling aus Steam. FG im Spiel ausschalten.",
    "Lädt ein OptiScaler, das schon im Spielordner liegt. Alles Weitere steht im Menü des Mods.",
    "Lädt DLSS Unlocked, das schon im Spielordner liegt. Alles Weitere steht im Menü des Mods.",
    "DLSS Frame Generation auf RTX 30. Braucht das installierte dlssg-open und eine passende DXVK-NVAPI.",
    "Smooth Motion auf RTX 30. Braucht das SM86-Layer passend zum Treiber. FG im Spiel ausschalten.",
    "Proton lädt OptiScaler selbst und legt es im Prefix ab. Braucht GE-Proton ab 11-12 oder CachyOS-Proton ab 20261014.",
];
const HDR_TEXT: [&str; 4] = [
    "Das Spiel und Proton entscheiden selbst.",
    "Gibt das HDR des Spiels aus. Braucht einen HDR-Bildschirm und GE- oder CachyOS-Proton, mit anderem Proton Gamescope.",
    "Rechnet normale Bilder in HDR um. Braucht das installierte Layer nv-hdr-vk und einen HDR-Bildschirm. Nur für Spiele ohne eigenes HDR.",
    "Das Spiel bekommt keinen HDR-Bildschirm gemeldet.",
];
const SOURCE_TEXT: [&str; 3] = [
    "Es gelten die Dateien im Spielordner und die Auswahl im Katalog.",
    "Proton lädt eine neuere DLSS-Version und verwendet sie statt der Spieldatei. Braucht GE- oder CachyOS-Proton.",
    "Der Treiber lädt neuere DLSS-Versionen nach. GE empfiehlt dafür Treiber R620 oder neuer.",
];
fn options(ui: &mut Ui, p: &mut Profile, runner: &Runner) {
    card(ui, |ui| {
        ui.strong("Grundeinstellungen");
        if runner.kind == RunnerKind::Unknown {
            ui.weak("Proton-Version des Spiels nicht bekannt.");
        } else {
            ui.weak(format!("Das Spiel läuft mit: {}", support::title(runner)));
        }
        ui.add_space(4.);
        choice(ui, "Super Resolution", &mut p.mode, &profile::MODES);
        ui.weak("Berechnet das Bild kleiner und vergrößert es mit DLSS. Braucht eine RTX-Karte und DLSS im Spiel.");
        if p.mode == 6 {
            ui.add(egui::Slider::new(&mut p.scale, 33..=100).text("Skalierung in %"));
        }
        choice(ui, "SR-Modell", &mut p.sr, &profile::SR);
        ui.weak("„–“ lässt das Modell des Spiels. Auf RTX 20 und 30 zuerst K testen, L und M kosten dort oft mehr Rechenzeit.");
        ui.add_space(4.);
        choice(ui, "Frame Generation", &mut p.fg, &profile::FG);
        ui.weak(FG_TEXT[p.fg]);
        let own_factor = p.fg == 5 && !p.lsfg_profile.trim().is_empty();
        if matches!(p.fg, 2 | 4 | 5) && !own_factor {
            let max = if p.fg == 4 { 4 } else { 6 };
            p.multiplier = p.multiplier.min(max);
            ui.add(egui::Slider::new(&mut p.multiplier, 2..=max).text("Faktor"));
        }
        if matches!(p.fg, 6 | 7 | 10) {
            choice(ui, "Name der Proxy-DLL", &mut p.proxy, &profile::PROXY);
            ui.weak(if p.fg == 10 {
                "Unter diesem Namen lädt Proton OptiScaler. dxgi passt meistens."
            } else {
                "So heißt die Datei des Mods im Spielordner, ohne „.dll“."
            });
        }
        ui.add_space(4.);
        choice(ui, "HDR", &mut p.hdr, &profile::HDR);
        ui.weak(HDR_TEXT[p.hdr]);
        ui.add_space(4.);
        ui.add(egui::Slider::new(&mut p.fps, 0..=500).text("FPS-Limit"));
        ui.weak("0 heißt kein Limit. Begrenzt DirectX-Spiele, mit Gamescope auch alle anderen. Zwischenbilder zählen je nach Verfahren mit.");
        flag(
            ui,
            &mut p.hud,
            "MangoHud",
            "Zeigt FPS und Auslastung an. MangoHud muss installiert sein.",
        );
        flag(
            ui,
            &mut p.indicator,
            "DLSS-Anzeige",
            "Blendet im Spiel ein, welche DLSS-Version und welches Modell laufen.",
        );
        flag(
            ui,
            &mut p.gamemode,
            "GameMode",
            "Fordert beim Start den Spielemodus des Systems an. GameMode muss installiert sein.",
        );
    });
    card(ui, |ui| {
        let title = if advanced(p) {
            "Erweitert · Einstellungen geändert"
        } else {
            "Erweitert"
        };
        egui::CollapsingHeader::new(egui::RichText::new(title).strong())
            .id_salt("advanced")
            .show(ui, |ui| advanced_options(ui, p, runner));
    });
}
/// Whether something differs from the defaults that is only visible under "Erweitert".
fn advanced(p: &Profile) -> bool {
    let d = Profile::default();
    let basic = Profile {
        mode: p.mode,
        scale: p.scale,
        sr: p.sr,
        fg: p.fg,
        multiplier: p.multiplier,
        proxy: p.proxy,
        hdr: p.hdr,
        fps: p.fps,
        hud: p.hud,
        indicator: p.indicator,
        gamemode: p.gamemode,
        dlls: p.dlls.clone(),
        ..d
    };
    basic != *p
}
fn advanced_options(ui: &mut Ui, p: &mut Profile, runner: &Runner) {
    ui.strong("DLSS-Dateien");
    choice(ui, "Quelle", &mut p.runtime, &profile::RUNTIME);
    ui.weak(SOURCE_TEXT[p.runtime]);
    if p.runtime == 1 {
        ui.horizontal(|ui| {
            ui.label("Version · 1 für automatisch");
            ui.add(egui::TextEdit::singleline(&mut p.version).desired_width(120.));
        });
    }
    if p.runtime == 1 || p.sl_upgrade {
        flag(
            ui,
            &mut p.sl_upgrade,
            "Streamline-Upgrade",
            "Tauscht auch Streamline, für Spiele mit zu alter Fassung. Braucht GE-Proton ab 11-13.",
        );
    }
    flag(
        ui,
        &mut p.streamline,
        "Streamline-Vorgaben",
        "Erlaubt dem Treiber, Streamline-Dateien des Spiels durch neuere zu ersetzen.",
    );
    ui.add_space(8.);
    ui.strong("Ray Reconstruction");
    choice(ui, "Modus", &mut p.rr_mode, &profile::MODES);
    if p.rr_mode == 6 && p.mode != 6 {
        ui.add(egui::Slider::new(&mut p.scale, 33..=100).text("Skalierung in %"));
    }
    choice(ui, "RR-Modell", &mut p.rr, &profile::RR);
    ui.weak(
        "Entrauscht Raytracing mit DLSS. Wirkt nur in Spielen, die Ray Reconstruction anbieten.",
    );
    if matches!(p.fg, 2 | 4 | 5 | 9) {
        ui.add_space(8.);
        ui.strong("Frame Generation");
    }
    match p.fg {
        2 => {
            choice(ui, "FG-Modell", &mut p.model, &profile::FM);
            ui.weak("„–“ lässt das Modell des Spiels.");
            flag(
                ui,
                &mut p.dynamic,
                "Dynamischer Faktor",
                "Passt den Faktor bis zum eingestellten Höchstwert an. Braucht RTX 50 und ein Spiel, das ihn unterstützt.",
            );
            if p.dynamic {
                flag(
                    ui,
                    &mut p.target_auto,
                    "Ziel automatisch",
                    "Der Treiber wählt die Ziel-FPS selbst.",
                );
                if !p.target_auto {
                    ui.add(egui::Slider::new(&mut p.target, 30..=500).text("Ziel-FPS"));
                }
            }
        }
        4 => {
            choice(ui, "Qualität", &mut p.vfg_quality, &profile::VFG_QUALITY);
            ui.weak("Höhere Qualität kostet mehr Rechenzeit. Die Vorgabe des Layers ist Mittel.");
        }
        5 => {
            ui.horizontal(|ui| {
                ui.label("Profil aus lsfg-vk");
                ui.add(egui::TextEdit::singleline(&mut p.lsfg_profile).desired_width(200.));
            });
            ui.weak("Mit einem Namen gilt dieses Profil aus der eigenen lsfg-vk-Konfiguration. Ohne Namen setzt die App nur den Faktor, und die Konfigurationsdatei samt Pfad zu Lossless Scaling bleibt außen vor.");
        }
        9 => {
            flag(
                ui,
                &mut p.sm86_toggle,
                "Im Spiel umschaltbar",
                "Startet ausgeschaltet. Ein- und ausschalten mit dem Befehl „smtoggle“ aus dem SM86-Projekt.",
            );
        }
        _ => {}
    }
    if p.hdr == 2 {
        ui.add_space(8.);
        ui.strong("TrueHDR");
        ui.add(egui::Slider::new(&mut p.nits, 400..=2000).text("Spitzenhelligkeit in Nits"));
        ui.weak("Auf die Helligkeit des Bildschirms einstellen.");
        ui.add(egui::Slider::new(&mut p.middle_grey, 10..=100).text("Mittelgrau"));
        ui.weak("Helligkeit mittlerer Töne, Vorgabe 50.");
        ui.add(egui::Slider::new(&mut p.contrast, -100..=100).text("Kontrast"));
        ui.add(egui::Slider::new(&mut p.saturation, -100..=100).text("Sättigung"));
        ui.weak("0 lässt Kontrast und Sättigung unverändert.");
    }
    ui.add_space(8.);
    ui.strong("Gamescope");
    flag(
        ui,
        &mut p.gamescope,
        "In Gamescope starten",
        "Eigenes Fenster für das Spiel, auch für HDR mit jedem Proton. Gamescope muss installiert sein.",
    );
    if p.gamescope {
        ui.horizontal_wrapped(|ui| {
            ui.label("Auflösung");
            ui.add(egui::DragValue::new(&mut p.gamescope_width).range(0..=16384));
            ui.label("×");
            ui.add(egui::DragValue::new(&mut p.gamescope_height).range(0..=16384));
            for (w, h) in [(1920, 1080), (2560, 1440), (3440, 1440), (3840, 2160)] {
                if ui.small_button(format!("{w} × {h}")).clicked() {
                    (p.gamescope_width, p.gamescope_height) = (w, h)
                }
            }
        });
        if p.gamescope_width == 0 || p.gamescope_height == 0 {
            ui.colored_label(
                Color32::YELLOW,
                "Ohne Auflösung verwendet Gamescope 1280 × 720. Am besten die Auflösung des Bildschirms eintragen.",
            );
        }
        flag(
            ui,
            &mut p.gamescope_fullscreen,
            "Vollbild",
            "Gamescope füllt den Bildschirm.",
        );
    }
    ui.add_space(8.);
    ui.strong("Proton");
    for (on, label, text) in [
        (
            &mut p.wayland,
            "Wine Wayland",
            "Ausgabe ohne XWayland. Braucht GE- oder CachyOS-Proton und eine Wayland-Sitzung. Steam Input fällt dabei weg.",
        ),
        (
            &mut p.nvapi,
            "NVAPI erzwingen",
            "Nur nötig, wenn ein Spiel die NVIDIA-Karte nicht erkennt. Ab Proton 9 ist NVAPI ohnehin an.",
        ),
        (
            &mut p.reflex,
            "Reflex-Layer für Vulkan-Spiele",
            "Ergänzt NVIDIA Reflex in Vulkan-Spielen. DirectX-Spiele brauchen es nicht.",
        ),
        (
            &mut p.log,
            "Proton-Log",
            "Schreibt steam-<ID>.log ins Benutzerverzeichnis. Nur zur Fehlersuche, kostet Leistung.",
        ),
    ] {
        flag(ui, on, label, text);
    }
    ui.add_space(8.);
    evidence::level(ui, &mut p.logs);
    ui.add_space(8.);
    ui.strong("Experimentell");
    for (on, label, text) in [
        (
            &mut p.ser,
            "Shader Execution Reordering",
            "Erlaubt DirectX-12-Spielen mit Raytracing, SER zu verwenden. Braucht RTX 40 oder neuer.",
        ),
        (
            &mut p.nr,
            "DLSS Neural Rendering",
            "Erlaubt neuere Dateien und das neueste Modell. Laut NVIDIA nutzt es derzeit kein Spiel.",
        ),
        (
            &mut p.hags,
            "Wine HAGS",
            "Setzt WINEHAGS. Die Startskripte von Proton, GE und CachyOS lesen das nicht, eine Wirkung ist nicht belegt.",
        ),
        (
            &mut p.nvk,
            "DLSS mit Mesa NVK",
            "Nur für den freien Treiber NVK, nicht für den Treiber von NVIDIA.",
        ),
    ] {
        flag(ui, on, label, text);
    }
    if p.nvk {
        flag(
            ui,
            &mut p.nvk_compat,
            "Ältere GPU-Architekturen",
            "Schaltet in NVK den Kompatibilitätsmodus für DLSS ein.",
        );
    }
    ui.weak(match support::check(Feature::Omm, runner) {
        Support::Yes => "Opacity Micromaps · dieses Proton aktiviert sie von selbst, sobald Treiber und Spiel sie unterstützen. Einen Schalter gibt es nicht.",
        Support::TooOld | Support::No if runner.kind != RunnerKind::Native => "Opacity Micromaps · dieses Proton hat sie noch nicht. GE-Proton ab 11-1 aktiviert sie von selbst, sobald Treiber und Spiel sie unterstützen.",
        _ => "Opacity Micromaps · dafür gibt es keinen Schalter. Neuere Proton-Versionen aktivieren sie von selbst, sobald Treiber und Spiel sie unterstützen.",
    });
}
/// Reasons why requested options may stay without effect on this system.
fn doubts(p: &Profile, s: &System, inv: &Inventory) -> Vec<String> {
    let mut list = Vec::new();
    if p.proxy_mod() {
        let dll = format!("{}.dll", profile::PROXY[p.proxy]);
        if !inv.mods.contains(&dll) {
            list.push(format!(
                "{dll} wurde im Spielordner nicht gefunden. Der gewählte Mod ist vermutlich nicht installiert."
            ))
        }
    }
    let cards = s.rtx();
    if !cards.is_empty() {
        let need = match p.fg {
            2 if p.multiplier > 2 || p.dynamic => 50,
            2 | 3 => 40,
            _ => 0,
        };
        if !cards.iter().any(|g| *g >= need) {
            list.push(format!(
                "Für diesen Standardpfad ist mindestens RTX {need} vorgesehen."
            ))
        }
        if matches!(p.fg, 8 | 9) && !cards.contains(&30) {
            list.push("Keine passende Ampere-Karte nachgewiesen.".into())
        }
    }
    let layers = s.layers.join(" ").to_ascii_lowercase();
    for (on, key) in [
        (p.fg == 3, "nv_present"),
        (p.fg == 4, "vfg"),
        (p.fg == 5, "lsfg"),
        (p.fg == 9, "sm86"),
        (p.hdr == 2, "hdrvk"),
    ] {
        if on && !layers.contains(key) {
            list.push(format!("Kein passendes Layer-Manifest gefunden · {key}"))
        }
    }
    list
}
enum Request {
    Activate,
    Catalog,
    Backups,
}
impl Manager {
    pub(super) fn profile_page(&mut self, ui: &mut Ui) {
        if self.game.is_none() {
            ui.label("Ein Profil speichert die Startoptionen und die gewünschte DLL-Auswahl pro Installation.");
            if ui.button("Spiel auswählen").clicked() {
                self.page = 1
            }
            return;
        }
        if self.versions.busy {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Dateivorgang läuft …");
            });
        }
        let request = ui
            .add_enabled_ui(!self.versions.busy, |ui| self.profile_editor(ui))
            .inner;
        match request {
            Some(Request::Catalog) => self.page = 2,
            Some(Request::Backups) => self.page = 6,
            Some(Request::Activate) => {
                let g = self.game.as_ref().unwrap();
                let (root, runner) = (g.root.clone(), g.runner_info.clone());
                let e = &mut self.editor;
                e.name = e.name.trim().to_owned();
                let (name, draft) = (e.name.clone(), e.draft.clone());
                let known = e.book.profiles.get(&name).cloned();
                self.write_task(ui, move |data| {
                    activation::activate(data, &root, &name, &draft, known.as_ref(), &runner)
                })
            }
            None => {}
        }
    }
    fn profile_editor(&mut self, ui: &mut Ui) -> Option<Request> {
        let g = self.game.as_ref()?;
        let editor = &mut self.editor;
        if let Some(reason) = &editor.broken {
            ui.colored_label(Color32::LIGHT_RED, reason);
            ui.label("Die Datei bleibt erhalten. Beim Neuanfang wird sie umbenannt und liegt weiter im Datenordner unter „profiles“. Bei einer Datei aus einer neueren Version hilft ein Update der App.");
            if ui.button("Datei beiseitelegen und neu beginnen").clicked() {
                self.message = match book::set_aside(&self.root, &g.root)
                    .and_then(|path| editor.load(&self.root, g).map(|_| path))
                {
                    Ok(path) => format!("Alte Profildatei: {}", path.display()),
                    Err(e) => format!("{e:#}"),
                };
                self.versions.set_picks(editor.draft.dlls.clone());
            }
            return None;
        }
        if !editor.book.notice.is_empty() {
            ui.colored_label(Color32::YELLOW, &editor.book.notice);
        }
        let active = &editor.book.selected;
        if editor.book.active.is_some() {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(GREEN, format!("Aktiv · {active}"));
                if *active == editor.name && editor.book.active.as_ref() != Some(&editor.draft) {
                    ui.colored_label(Color32::YELLOW, "Änderungen noch nicht aktiviert");
                }
            });
        } else if editor.book.active_damaged.is_some() {
            ui.colored_label(
                Color32::LIGHT_RED,
                format!("Das aktive Profil „{active}“ ist nicht lesbar. Ein anderes aktivieren."),
            );
        } else {
            ui.weak("Noch kein Profil aktiv");
        }
        let mut reset = false;
        ui.horizontal_wrapped(|ui| {
            ui.label("Bearbeiten");
            for (name, p) in &editor.book.profiles {
                if ui.selectable_label(editor.name == *name, name).clicked() {
                    editor.name = name.clone();
                    editor.draft = p.clone();
                    reset = true;
                }
            }
            if ui.button("JSON importieren").clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("Profil", &["json"])
                    .pick_file()
            {
                match Profile::import(&path) {
                    Ok(p) => {
                        editor.draft = p;
                        editor.name = "Import".into();
                        reset = true;
                        self.message = "Optionen importiert. Eigene Befehle und Dateipfade bleiben ausgeschlossen.".into()
                    }
                    Err(e) => self.message = format!("{e:#}"),
                }
            }
        });
        let mut drop = None;
        for (name, d) in &editor.book.damaged {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(
                    Color32::YELLOW,
                    format!("„{name}“ ist nicht nutzbar · {}", d.reason),
                );
                if ui
                    .button("Eintrag entfernen")
                    .on_hover_text("Eine Kopie der bisherigen Datei bleibt im Datenordner")
                    .clicked()
                {
                    drop = Some(name.clone())
                }
            });
        }
        if let Some(name) = drop {
            match Book::remove_damaged(&self.root, &g.root, &name) {
                Ok(book) => editor.book = book,
                Err(e) => self.message = format!("{e:#}"),
            }
        }
        ui.horizontal_wrapped(|ui| {
            ui.label("Vorlagen");
            for (i, name) in profile::PRESETS.iter().enumerate() {
                if ui
                    .button(*name)
                    .on_hover_text(profile::PRESET_HINTS[i])
                    .clicked()
                {
                    editor.draft = Profile::preset(i);
                    editor.name = name.to_string();
                    reset = true;
                }
            }
        });
        if reset {
            self.versions.set_picks(editor.draft.dlls.clone());
        }
        editor.draft.dlls = self.versions.pinned();
        ui.horizontal_wrapped(|ui| {
            ui.label("Name");
            ui.text_edit_singleline(&mut editor.name);
            if ui
                .button("Speichern")
                .on_hover_text(
                    "Merkt sich die Einstellungen. Spiel und aktives Profil bleiben, wie sie sind.",
                )
                .clicked()
            {
                self.message = match editor.save(&self.root) {
                    Ok(_) => "Profil gespeichert. Wirksam wird es mit „Aktivieren“.".into(),
                    Err(e) => format!("{e:#}"),
                }
            }
            if ui
                .button("Als globale Vorgabe")
                .on_hover_text("Für neue Spiele, ohne lokale DLL-Pfade")
                .clicked()
            {
                let mut p = editor.draft.clone();
                p.dlls.clear();
                self.message = match p
                    .plan()
                    .and_then(|_| storage::save(&self.root.join("global.json"), &p))
                {
                    Ok(_) => "Vorgabe für neue Spiele gespeichert".into(),
                    Err(e) => format!("{e:#}"),
                }
            }
        });
        let mut request = None;
        let pins = editor.draft.pins().count();
        if ui
            .link(match pins {
                0 => "DLLs · Original des Spiels · Im Katalog ändern".into(),
                n => format!("DLLs · {n} festgelegt, übrige Original · Im Katalog ändern"),
            })
            .clicked()
        {
            request = Some(Request::Catalog)
        }
        let p = &editor.draft;
        let Some(inv) = &self.inventory else {
            ui.spinner();
            return request;
        };
        let has = |tool: &str| {
            self.system
                .as_ref()
                .is_none_or(|s| s.tools.iter().any(|t| t == tool))
        };
        let outlook = activation::outlook(
            p,
            &State {
                root: &g.root,
                inventory: inv,
                installed: &self.versions.installed,
                catalog: &self.versions.all,
                history: &self.versions.history,
                runner: &g.runner_info,
            },
            has,
        );
        let doubts = self
            .system
            .as_ref()
            .map(|s| doubts(p, s, inv))
            .unwrap_or_default();
        let current = editor.book.active.as_ref() == Some(p)
            && editor.book.selected == editor.name
            && outlook.changes.is_empty();
        activation_card(
            ui,
            editor.name.trim(),
            (&mut editor.ack, &mut editor.confirmed),
            p,
            (&outlook, &doubts),
            current,
            &mut request,
        );
        if let Some(r) = &self.starts.0 {
            card(ui, |ui| {
                ui.strong("Letzter Start über den Profilstarter");
                start_report(ui, r);
            });
        }
        options(ui, &mut editor.draft, &g.runner_info);
        // The line must start on this system, so it leaves out what the launcher would leave out.
        let mut shown = editor.draft.clone();
        activation::drop_missing(&mut shown, has);
        if let Ok(plan) = shown.plan_for(&g.runner_info) {
            let umu = self
                .system
                .as_ref()
                .is_some_and(|s| s.tools.iter().any(|t| t == "umu-run"));
            card(ui, |ui| {
                if let Err(e) = start_card(ui, g, &plan.preview(), current, umu) {
                    self.message = format!("{e:#}")
                }
            });
        }
        request
    }
}
fn activation_card(
    ui: &mut Ui,
    name: &str,
    (ack, confirmed): (&mut bool, &mut Vec<String>),
    p: &Profile,
    (outlook, doubts): (&Outlook, &[String]),
    current: bool,
    request: &mut Option<Request>,
) {
    card(ui, |ui| {
        ui.strong("Aktivieren");
        if current {
            ui.colored_label(GREEN, "Dieses Profil ist aktiv und die DLLs passen.");
        } else if outlook.steps.is_empty() {
            ui.label("Übernimmt die Startoptionen. Die DLLs im Spiel passen bereits.");
        } else {
            ui.label(
                "Übernimmt die Startoptionen und tauscht diese Dateien, jeweils mit Sicherung:",
            );
            for step in &outlook.steps {
                ui.monospace(step);
            }
        }
        for hint in outlook.hints.iter().chain(doubts) {
            ui.colored_label(Color32::YELLOW, hint);
        }
        for blocker in &outlook.blockers {
            ui.colored_label(Color32::LIGHT_RED, blocker);
        }
        if !outlook.blockers.is_empty() {
            if ui.link("Sicherungen öffnen").clicked() {
                *request = Some(Request::Backups)
            }
            return;
        }
        if current {
            return;
        }
        let external = p.fg >= 3 || p.hdr == 2 || p.nvk || p.nr;
        // The confirmation belongs to exactly this profile and these files.
        let mut subject = outlook.steps.clone();
        subject.push(serde_json::to_string(p).unwrap_or_default());
        if *confirmed != subject {
            *ack = false;
            *confirmed = subject
        }
        if external || !outlook.steps.is_empty() {
            ui.checkbox(
                ack,
                if external {
                    "Spiel beendet, Offline-Titel ohne Anti-Cheat, externe Komponenten geprüft, kein zweites FG"
                } else {
                    "Spiel beendet, Offline-Titel ohne Anti-Cheat, Quelle der DLLs geprüft"
                },
            );
        } else {
            *ack = true
        }
        if name.is_empty() {
            ui.label("Zuerst oben einen Namen eintragen.");
        }
        if ui
            .add_enabled(*ack && !name.is_empty(), egui::Button::new("Aktivieren"))
            .clicked()
        {
            *request = Some(Request::Activate)
        }
    });
}
/// The file to start this program by. Linux adds " (deleted)" to the path once an update has replaced
/// the file, and the new one has the path without it.
fn program_file(reported: PathBuf) -> Option<PathBuf> {
    if reported.exists() {
        return reported.is_file().then_some(reported);
    }
    let path = reported
        .as_os_str()
        .as_bytes()
        .strip_suffix(b" (deleted)")?;
    let path = PathBuf::from(OsStr::from_bytes(path));
    path.is_file().then_some(path)
}
fn start_card(
    ui: &mut Ui,
    g: &Game,
    preview: &str,
    current: bool,
    umu: bool,
) -> anyhow::Result<()> {
    ui.strong("Spiel starten");
    ui.monospace(preview);
    ui.weak("Angeforderte Optionen. Ob sie wirken, zeigt erst das Spiel, zum Beispiel über die DLSS-Anzeige.");
    if !current {
        ui.label("Zum Starten mit diesem Profil zuerst „Aktivieren“ wählen.");
        return Ok(());
    }
    if ui
        .button("Startoptionen kopieren")
        .on_hover_text("Feste Zeile ohne Prüfung der Dateien. Ein Profilwechsel ändert sie nicht.")
        .clicked()
    {
        ui.ctx().copy_text(preview.into())
    }
    let Some(app) = std::env::current_exe().ok().and_then(program_file) else {
        ui.colored_label(
            Color32::YELLOW,
            "Die Programmdatei liegt nicht mehr an ihrem Platz, deshalb bitte DLSS Manager schließen und neu öffnen.",
        );
        return Ok(());
    };
    let quoted = app.to_string_lossy().replace('\'', "'\"'\"'");
    let starter = format!("'{quoted}' --run {}", profile::id(&g.root));
    if g.steam.is_some() || g.shortcut.is_some() {
        let cmd = format!("{starter} %command%");
        ui.label("Einmal in Steam unter Eigenschaften → Startoptionen eintragen. Weitere Profilwechsel übernimmt der Starter.");
        ui.monospace(&cmd);
        if ui.button("Profilstarter kopieren").clicked() {
            ui.ctx().copy_text(cmd)
        }
        if let Some(id) = g.steam
            && ui
                .button("In Steam starten")
                .on_hover_text("Steam verwendet die dort gespeicherten Startoptionen")
                .clicked()
        {
            Command::new("steam")
                .args(["-applaunch", &id.to_string()])
                .spawn()
                .map_err(|e| anyhow::anyhow!("Steam ließ sich nicht starten ({e})"))?;
        }
        return Ok(());
    }
    ui.label("Im Launcher des Spiels einmal als vorangestellten Befehl eintragen, in Lutris „Command prefix“, in Heroic „Wrapper command“. Weitere Profilwechsel übernimmt der Starter.");
    ui.monospace(&starter);
    if ui.button("Profilstarter kopieren").clicked() {
        ui.ctx().copy_text(starter)
    }
    let direct = match direct(g, umu) {
        Ok(direct) => direct,
        Err(reason) => {
            ui.label(reason);
            return Ok(());
        }
    };
    let label = match direct {
        Direct::Linux => "Linux-Programm auswählen und starten …",
        Direct::Umu { .. } => "Programm auswählen und starten …",
    };
    if ui.button(label).clicked()
        && let Some(path) = rfd::FileDialog::new()
            .set_directory(&g.root)
            .pick_file()
            .and_then(|p| p.canonicalize().ok())
    {
        anyhow::ensure!(
            path.starts_with(&g.root),
            "Programm außerhalb des Spielordners"
        );
        direct.command(&app, &g.root, &path)?.spawn()?;
    }
    Ok(())
}
/// How the app may start a game that does not belong to Steam.
#[derive(Debug, PartialEq)]
enum Direct {
    Linux,
    /// With the same Proton and prefix as the game's launcher.
    Umu {
        proton: PathBuf,
        prefix: PathBuf,
    },
}
/// Another Proton could rebuild the prefix, so an unclear one is a reason not to offer the start.
fn direct(g: &Game, umu: bool) -> Result<Direct, String> {
    let r = &g.runner_info;
    let instead = format!("Das Spiel über {} starten.", g.launcher);
    let proton = match r.kind {
        RunnerKind::Native => return Ok(Direct::Linux),
        RunnerKind::Unknown if g.prefix.is_none() => return Ok(Direct::Linux),
        RunnerKind::Unknown => None,
        RunnerKind::Wine => {
            return Err(format!(
                "Kein Direktstart, weil dieses Spiel mit Wine läuft und die App nur Proton über umu-run starten kann. {instead}"
            ));
        }
        _ => r.path.clone().filter(|p| p.join("proton").is_file()),
    };
    let (Some(proton), Some(prefix)) = (proton, g.prefix.clone()) else {
        return Err(format!(
            "Kein Direktstart, weil Proton-Version oder Prefix dieses Spiels nicht bekannt sind. {instead}"
        ));
    };
    if g.launcher == "Bottles" {
        return Err(format!(
            "Kein Direktstart, weil Bottles seine Prefixes selbst verwaltet. {instead}"
        ));
    }
    if !umu {
        return Err(format!(
            "Kein Direktstart, weil umu-run nicht installiert ist. {instead}"
        ));
    }
    Ok(Direct::Umu { proton, prefix })
}
impl Direct {
    fn command(&self, app: &Path, root: &Path, program: &Path) -> anyhow::Result<Command> {
        let windows = program
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("exe"));
        let mut cmd = Command::new(app);
        cmd.arg("--run")
            .arg(profile::id(root))
            .current_dir(program.parent().unwrap_or(root));
        match self {
            Direct::Umu { proton, prefix } if windows => {
                cmd.arg("umu-run")
                    .env("PROTONPATH", proton)
                    .env("WINEPREFIX", prefix)
                    .env("GAMEID", "umu-default");
            }
            _ => anyhow::ensure!(
                !windows,
                "Windows-Programme startet die App hier nicht, weil sie Proton-Version und Prefix nicht kennt. Bitte den Launcher des Spiels verwenden."
            ),
        }
        cmd.arg(program);
        Ok(cmd)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn starter_survives_an_update_of_the_program() {
        let t = tempfile::tempdir().unwrap();
        let file = |name: &str| {
            let path = t.path().join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "").unwrap();
            path
        };
        let gone = |path: &Path| PathBuf::from(format!("{} (deleted)", path.display()));
        let app = file("bin/dlss-manager");
        assert_eq!(program_file(app.clone()), Some(app.clone()));
        assert_eq!(program_file(gone(&app)), Some(app));
        // Names that really end like this.
        for name in ["tools (deleted)/dlss-manager", "bin/other (deleted)"] {
            let app = file(name);
            assert_eq!(program_file(app.clone()), Some(app.clone()));
            assert_eq!(program_file(gone(&app)), Some(app));
        }
        let missing = t.path().join("bin/missing");
        assert_eq!(program_file(gone(&missing)), None);
        assert_eq!(program_file(missing), None);
        assert_eq!(program_file(gone(&t.path().join("bin"))), None);
        assert_eq!(program_file(t.path().into()), None);
    }
    #[test]
    fn direct_start_uses_the_launchers_proton_or_none() {
        let t = tempfile::tempdir().unwrap();
        let ge = t.path().join("GE-Proton11-20");
        std::fs::create_dir(&ge).unwrap();
        std::fs::write(ge.join("proton"), "").unwrap();
        let mut g = Game {
            launcher: "Lutris".into(),
            root: "/spiel".into(),
            prefix: Some("/prefix".into()),
            ..Default::default()
        };
        g.runner_info.kind = RunnerKind::GeProton;
        assert!(direct(&g, true).unwrap_err().contains("Lutris starten"));
        g.runner_info.path = Some(ge.clone());
        assert!(direct(&g, false).unwrap_err().contains("umu-run"));
        let start = direct(&g, true).unwrap();
        let cmd = start
            .command(Path::new("/app"), &g.root, Path::new("/spiel/bin/x.EXE"))
            .unwrap();
        let env: Vec<_> = cmd.get_envs().map(|(k, v)| (k, v.unwrap())).collect();
        assert!(env.contains(&("PROTONPATH".as_ref(), ge.as_os_str())));
        assert!(env.contains(&("WINEPREFIX".as_ref(), "/prefix".as_ref())));
        assert_eq!(cmd.get_args().nth(2).unwrap(), "umu-run");
        g.launcher = "Bottles".into();
        assert!(direct(&g, true).is_err());
        g.launcher = "Heroic".into();
        g.prefix = None;
        assert!(direct(&g, true).is_err());
        g.runner_info = Runner {
            kind: RunnerKind::Wine,
            ..Default::default()
        };
        assert!(direct(&g, true).unwrap_err().contains("Wine"));
        g.runner_info = Runner::native();
        let linux = direct(&g, false).unwrap();
        assert_eq!(linux, Direct::Linux);
        let run = |p: &str| linux.command(Path::new("/app"), &g.root, Path::new(p));
        assert!(run("/spiel/start.sh").is_ok());
        assert!(run("/spiel/x.exe").is_err());
    }
}
