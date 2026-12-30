use super::{unsaved::Leave, unusable::Unusable, *};
use crate::{
    activation::{self, Outlook, State},
    library::{Runner, RunnerKind},
    profile::support::{self, Feature, Support},
    swap,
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
    /// The question about a game update that was answered with yes.
    agreed: Option<String>,
    broken: Option<String>,
    /// The saved profile that the draft came from, as this window read it.
    origin: Option<(String, Profile)>,
    /// What another window made of a name, once the user was told. `None` stands for deleted.
    seen: Option<(String, Option<Profile>)>,
    ask: Option<Ask>,
    /// Name and settings that can be left without losing any input.
    clean: (String, Profile),
    /// The default for new games cannot be read.
    global: Option<Unusable>,
}
/// A question about the profile in the editor.
enum Ask {
    Rename(String),
    Delete,
}
impl Editor {
    pub fn load(&mut self, root: &Path, game: &Game) -> anyhow::Result<()> {
        *self = Self::default();
        self.check_global(root);
        match Book::open(root, &game.root) {
            Ok(b) => self.book = b,
            Err(e) => {
                self.broken = Some(format!("{e:#}"));
                return Err(e);
            }
        };
        self.open_first();
        Ok(())
    }
    fn check_global(&mut self, data: &Path) {
        self.global = Unusable::split(book::global_file(data), book::global(data)).1
    }
    /// The active profile, otherwise any.
    fn open_first(&mut self) {
        let list = &self.book.profiles;
        let first = list.contains_key(&self.book.selected);
        let name = if first {
            Some(self.book.selected.clone())
        } else {
            list.keys().next().cloned()
        };
        match name {
            Some(name) => self.open(&name),
            None => self.start("Standard".into(), Profile::default()),
        }
    }
    pub fn open(&mut self, name: &str) {
        if let Some(p) = self.book.profiles.get(name).cloned() {
            self.start(name.into(), p.clone());
            self.origin = Some((name.into(), p));
        }
    }
    /// Settings that are not saved under this name.
    pub fn start(&mut self, name: String, mut draft: Profile) {
        draft.dlls.retain(|_, sha| !sha.is_empty());
        self.clean = (name.clone(), draft.clone());
        self.name = name;
        self.draft = draft;
        self.origin = None;
        self.seen = None;
        self.ask = None;
    }
    pub fn start_unsaved(&mut self, name: String, draft: Profile) {
        self.start(name, draft);
        self.clean = Default::default()
    }
    pub fn differs(&self, draft: &Profile) -> bool {
        self.broken.is_none() && (self.name.trim() != self.clean.0.trim() || *draft != self.clean.1)
    }
    /// The user has decided about the input so far.
    pub fn keep(&mut self, dlls: std::collections::BTreeMap<PathBuf, String>) {
        self.draft.dlls = dlls;
        self.clean = (self.name.clone(), self.draft.clone())
    }
    /// Shows what another window made of the profile. Returns whether anything changed.
    pub fn follow(&mut self) -> bool {
        let Some((name, p)) = &self.origin else {
            return false;
        };
        match self.book.profiles.get(name) {
            Some(now) if now == p => return false,
            Some(_) => self.open(&name.clone()),
            None => self.open_first(),
        }
        true
    }
    /// Reads the file again without touching the draft. Returns whether the profile in the editor
    /// is gone and another one took its place.
    pub fn reload(&mut self, root: &Path) -> bool {
        if self.broken.is_none()
            && let Ok(book) = Book::open(root, &self.book.root)
        {
            self.book = book
        }
        let name = self.name.trim();
        if self.book.profiles.get(name) == Some(&self.draft) {
            self.origin = Some((name.into(), self.draft.clone()));
            self.clean = (name.into(), self.draft.clone());
            self.seen = None;
        }
        // Deleted here a moment ago, not in another window.
        let deleted = matches!(self.ask, Some(Ask::Delete))
            && self
                .origin
                .as_ref()
                .is_some_and(|(name, _)| !self.book.profiles.contains_key(name));
        if deleted {
            self.open_first()
        }
        deleted
    }
    /// The version of this name that may be replaced.
    fn known(&self, name: &str) -> Option<&Profile> {
        match (&self.seen, &self.origin) {
            (Some((n, p)), _) if n == name => p.as_ref(),
            (_, Some((n, p))) if n == name => Some(p),
            _ => None,
        }
    }
    /// Says once what would be lost by storing the draft. The second attempt goes through.
    fn conflict(&mut self, data: &Path) -> Option<String> {
        self.ask = None;
        self.reload(data);
        let name = self.name.trim().to_owned();
        let current = self.book.profiles.get(&name);
        let why = book::conflict(&name, current, self.known(&name), &self.draft)?;
        self.seen = Some((name, current.cloned()));
        Some(why)
    }
    #[cfg(test)]
    pub fn new_name(&mut self, name: &str) {
        self.ask = Some(Ask::Rename(name.into()))
    }
    pub fn save(&mut self, data: &Path) -> anyhow::Result<()> {
        if let Some(why) = self.conflict(data) {
            anyhow::bail!(why)
        }
        self.name = self.name.trim().to_owned();
        let known = self.known(&self.name);
        self.book = Book::save(data, &self.book.root, &self.name, &self.draft, known)?;
        self.origin = Some((self.name.clone(), self.draft.clone()));
        self.clean = (self.name.clone(), self.draft.clone());
        self.seen = None;
        Ok(())
    }
    fn rename(&mut self, data: &Path, new: &str) -> anyhow::Result<()> {
        let Some((old, known)) = self.origin.clone() else {
            return Ok(());
        };
        let renamed = activation::rename(data, &self.book.root, &old, new, &known);
        match renamed {
            Ok(book) => {
                self.book = book;
                self.name = new.trim().to_owned();
                self.clean.0 = self.name.clone();
                self.origin = Some((self.name.clone(), known));
                self.seen = None;
                self.ask = None;
                Ok(())
            }
            Err(e) => {
                self.reload(data);
                Err(e)
            }
        }
    }
}
/// Asks for a place and writes the settings there. `None` if the user changed their mind.
fn export(name: &str, p: &Profile) -> Option<anyhow::Result<String>> {
    let plain = |c: char| {
        if "/\\:*?\"<>|".contains(c) || c.is_control() {
            '_'
        } else {
            c
        }
    };
    let file: String = name.trim().chars().map(plain).collect();
    let mut path = rfd::FileDialog::new()
        .add_filter("Profil", &["json"])
        .set_file_name(format!("{}.json", file.trim_start_matches('.')))
        .save_file()?;
    if path.extension().is_none() {
        path.set_extension("json");
        // The dialog has asked about another name.
        if path.exists() {
            return Some(Err(anyhow::anyhow!("{} gibt es schon.", path.display())));
        }
    }
    let mut text = format!("Exportiert nach {}", path.display());
    if p.pins().next().is_some() {
        text += "\nDie DLL-Auswahl ist nicht enthalten, sie gehört zu diesem Computer.";
    }
    if !p.lsfg_profile.is_empty() {
        text += "\nDer Name des lsfg-vk-Profils ist nicht enthalten, er gehört zu diesem Computer.";
    }
    Some(p.export(&path).map(|()| text))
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
        theme::checkbox(ui, on, label);
        ui.weak(text);
    });
}
/// Effect and requirement of each entry in `profile::FG`.
const FG_TEXT: [&str; 11] = [
    "Das Spiel entscheidet selbst.",
    "Schaltet DLSS Frame Generation im Spiel ab.",
    "Zwischenbilder von NVIDIA. Das Spiel muss DLSS Frame Generation anbieten. 2× braucht RTX 40, höhere Faktoren RTX 50.",
    "Zwischenbilder aus dem Treiber für Vulkan, auch für Spiele ohne eigenes FG. Braucht RTX 40 oder neuer. FG im Spiel ausschalten.",
    "Zwischenbilder über den Layer nv-vfg-vk. Braucht eine RTX-Karte und den installierten Layer und kostet etwa ein Bild Verzögerung. FG im Spiel ausschalten.",
    "Zwischenbilder über lsfg-vk. Braucht den installierten Layer und Lossless Scaling aus Steam. FG im Spiel ausschalten.",
    "Lädt ein OptiScaler, das schon im Spielordner liegt. Alles Weitere steht im Menü des Mods.",
    "Lädt DLSS Unlocked, das schon im Spielordner liegt. Alles Weitere steht im Menü des Mods.",
    "DLSS Frame Generation auf RTX 30. Braucht das installierte dlssg-open und eine passende DXVK-NVAPI.",
    "Smooth Motion auf RTX 30. Braucht den SM86-Layer passend zum Treiber. FG im Spiel ausschalten.",
    "Proton lädt OptiScaler selbst und legt es im Prefix ab. Braucht GE-Proton ab 11-12 oder CachyOS-Proton ab 20261014.",
];
const HDR_TEXT: [&str; 4] = [
    "Das Spiel und Proton entscheiden selbst.",
    "Gibt das HDR des Spiels aus. Braucht einen HDR-Bildschirm und GE- oder CachyOS-Proton, mit anderem Proton Gamescope.",
    "Rechnet normale Bilder in HDR um. Braucht den installierten Layer nv-hdr-vk und einen HDR-Bildschirm. Nur für Spiele ohne eigenes HDR.",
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
            theme::text_field(
                ui,
                egui::TextEdit::singleline(&mut p.version).desired_width(120.),
            );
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
                theme::text_field(
                    ui,
                    egui::TextEdit::singleline(&mut p.lsfg_profile).desired_width(200.),
                );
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
fn doubts(p: &Profile, s: &System, inv: &Inventory, sandboxed: bool) -> Vec<String> {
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
    let wanted = [
        (p.fg == 3, "nv_present"),
        (p.fg == 4, "vfg"),
        (p.fg == 5, "lsfg"),
        (p.fg == 9, "sm86"),
        (p.hdr == 2, "hdrvk"),
    ];
    if sandboxed {
        if p.gamescope || p.gamemode || p.hud || wanted.iter().any(|(on, _)| *on) {
            list.push("Steam läuft als Flatpak und sieht Programme und Layer vom System nicht. Ob Gamescope, GameMode, MangoHud oder der gewählte Layer dort vorhanden sind, kann die App nicht prüfen. Fehlende Programme lässt der Profilstarter weg und meldet das.".into())
        }
        return list;
    }
    for (on, key) in wanted {
        if on && !layers.contains(key) {
            list.push(format!("Kein passendes Layer-Manifest gefunden · {key}"))
        }
    }
    list
}
/// Without its profile nothing else reminds of the files that are still swapped.
fn aside(file: &Path, root: &Path, swapped: &[PathBuf]) -> String {
    let mut text = format!("Alte Profildatei: {}", file.display());
    if !swapped.is_empty() {
        let short = |p: &PathBuf| p.strip_prefix(root).unwrap_or(p).display().to_string();
        let files: Vec<_> = swapped.iter().map(short).collect();
        text += &format!(
            "\nIm Spiel liegen noch getauschte DLLs: {}. Für die Originale ein Profil ohne DLL-Auswahl aktivieren oder den Wechsel unter „Sicherungen“ wiederherstellen.",
            files.join(", ")
        )
    }
    text
}
enum Request {
    Activate,
    Delete,
    Open(Box<Leave>),
    Catalog,
    Backups,
    Game,
}
impl Manager {
    pub(super) fn profile_page(&mut self, ui: &mut Ui) {
        if self.game.is_none() {
            ui.label("Ein Profil speichert die Startoptionen und die gewünschte DLL-Auswahl für ein Spiel.");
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
        self.read_launcher(ui);
        let request = ui
            .add_enabled_ui(!self.versions.busy, |ui| self.profile_editor(ui))
            .inner;
        match request {
            Some(Request::Open(to)) => self.leave(ui, *to),
            Some(Request::Catalog) => self.page = 2,
            Some(Request::Backups) => self.page = 6,
            Some(Request::Game) => self.page = 1,
            Some(Request::Activate) => {
                let g = self.game.as_ref().unwrap();
                let (root, runner) = (g.root.clone(), g.runner_info.clone());
                let e = &mut self.editor;
                if let Some(why) = e.conflict(&self.root) {
                    self.message = why;
                    return;
                }
                e.name = e.name.trim().to_owned();
                let (name, draft) = (e.name.clone(), e.draft.clone());
                let known = e.known(&name).cloned();
                let agreed = self.editor.agreed.take();
                self.write_task(ui, move |data| {
                    let (known, agreed) = (known.as_ref(), agreed.as_deref());
                    activation::activate(data, &root, &name, &draft, known, &runner, agreed)
                })
            }
            Some(Request::Delete) => {
                let root = self.editor.book.root.clone();
                if let Some((name, known)) = self.editor.origin.clone() {
                    let agreed = self.editor.agreed.take();
                    self.write_task(ui, move |data| {
                        activation::remove(data, &root, &name, &known, agreed.as_deref())
                    })
                }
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
                    Ok(path) => {
                        let held = swap::swapped(&swap::snapshots(&self.root), &g.root);
                        aside(&path, &g.root, &held)
                    }
                    Err(e) => format!("{e:#}"),
                };
                self.versions.set_picks(editor.draft.dlls.clone());
            }
            return None;
        }
        if let Some(global) = &editor.global
            && let Some(result) = global.show(ui, "Um eine neue Vorgabe zu speichern,")
        {
            editor.check_global(&self.root);
            self.message = result.unwrap_or_else(|e| e)
        }
        editor.draft.dlls = self.versions.pinned();
        card(ui, |ui| active_state(ui, editor));
        let mut request = None;
        ui.horizontal_wrapped(|ui| {
            ui.label("Profil bearbeiten");
            for name in editor.book.profiles.keys() {
                let shown = editor.origin.as_ref().is_some_and(|(n, _)| n == name);
                let label = if editor.book.is_active(name) {
                    format!("{name}  ·  aktiv")
                } else {
                    name.clone()
                };
                if ui.selectable_label(shown, label).clicked() {
                    request = Some(Request::Open(Leave::Profile(name.clone()).into()))
                }
            }
            if ui
                .button("Importieren …")
                .on_hover_text("Liest eine exportierte Profildatei")
                .clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("Profil", &["json"])
                    .pick_file()
            {
                match Profile::import(&path) {
                    Ok(p) => {
                        let name = path.file_stem().unwrap_or_default().to_string_lossy();
                        request = Some(Request::Open(Leave::Draft(name.into_owned(), p).into()));
                        self.message = "Einstellungen importiert, aber noch nicht gespeichert. Eigene Befehle und Dateipfade werden nie übernommen.".into()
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
                    request = Some(Request::Open(Leave::Preset(i).into()))
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Name");
            theme::text_field(
                ui,
                egui::TextEdit::singleline(&mut editor.name).desired_width(240.),
            );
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
                let saved = book::save_global(&self.root, &editor.draft);
                editor.check_global(&self.root);
                self.message = match saved {
                    Ok(_) => "Vorgabe für neue Spiele gespeichert".into(),
                    Err(e) => format!("Vorgabe nicht gespeichert. {e:#}"),
                }
            }
        });
        self.message = manage(ui, editor, &self.root).unwrap_or(std::mem::take(&mut self.message));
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
        let Some(inv) = &self.inventory else {
            ui.spinner();
            return request;
        };
        // The launcher checks the programs again where it runs.
        let sandboxed = g.sandboxed();
        let has = |tool: &str| {
            sandboxed
                || self
                    .system
                    .as_ref()
                    .is_none_or(|s| s.tools.iter().any(|t| t == tool))
        };
        let state = State {
            root: &g.root,
            inventory: inv,
            installed: &self.versions.installed,
            catalog: &self.versions.all,
            history: &self.versions.history,
            runner: &g.runner_info,
        };
        let outlook = activation::outlook(&editor.draft, &state, has);
        if matches!(editor.ask, Some(Ask::Delete)) {
            let back = activation::outlook(&Profile::default(), &state, |_| true);
            delete_card(ui, editor, &back, &mut request);
        }
        let doubts = self
            .system
            .as_ref()
            .map(|s| doubts(&editor.draft, s, inv, sandboxed))
            .unwrap_or_default();
        let p = &editor.draft;
        let current = editor.book.active.as_ref() == Some(p)
            && editor.book.selected == editor.name
            && outlook.changes.is_empty();
        activation_card(
            ui,
            editor.name.trim(),
            (&mut editor.ack, &mut editor.confirmed, &mut editor.agreed),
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
        let app = std::env::current_exe().ok().and_then(program_file);
        if !g.steams.is_empty() {
            card(ui, |ui| {
                let done = steam::launcher_card(
                    ui,
                    g,
                    &self.launcher,
                    (app.as_deref(), &self.root),
                    (current, editor.book.active.is_some()),
                );
                if let Err(e) = done {
                    self.message = format!("{e:#}")
                }
            });
        }
        card(ui, terms);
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
                if let Err(e) = start_card(ui, g, &plan.preview(), current, umu, app.as_deref()) {
                    self.message = format!("{e:#}")
                }
            });
        }
        request
    }
}
/// Which profile counts in the game, and how the one in the editor relates to it.
fn active_state(ui: &mut Ui, editor: &Editor) {
    let book = &editor.book;
    let name = &book.selected;
    if let Some(d) = &book.active_damaged {
        ui.colored_label(
            Color32::LIGHT_RED,
            format!("Das aktive Profil „{name}“ ist nicht lesbar. Ein anderes aktivieren."),
        );
        ui.weak(&d.reason);
        return;
    }
    let Some(active) = &book.active else {
        ui.strong("Kein Profil aktiv");
        ui.label("Ein Profil wirkt erst nach „Aktivieren“. Bis dahin startet der Profilstarter das Spiel ohne Profil und meldet das. Liegen noch getauschte DLLs im Spiel, prüft er sie vorher und hält notfalls an.");
        return;
    };
    ui.label(
        egui::RichText::new(format!("Aktiv im Spiel: {name}"))
            .color(GREEN)
            .strong()
            .size(18.),
    );
    let shown = editor.name.trim();
    if shown != name {
        ui.label(format!(
            "Unten bearbeitest du „{shown}“. Bis zum Aktivieren gilt im Spiel weiter „{name}“."
        ));
    } else if *active != editor.draft {
        ui.colored_label(
            Color32::YELLOW,
            "Unten stehen Änderungen, die noch nicht aktiviert sind. Im Spiel gilt der Stand vom letzten Aktivieren.",
        );
    } else {
        ui.label("Unten siehst du genau die Einstellungen, die im Spiel gelten.");
    }
    if editor.differs(&editor.draft) {
        ui.colored_label(Color32::YELLOW, "Nicht gespeicherte Eingaben");
    }
    if let Some((name, p)) = &editor.origin
        && book.profiles.get(name) != Some(p)
    {
        ui.colored_label(
            Color32::YELLOW,
            format!("„{name}“ wurde inzwischen in einem anderen Fenster geändert, umbenannt oder gelöscht."),
        );
    }
}
const TERMS: [(&str, &str); 10] = [
    (
        "Profil",
        "Ein Satz Einstellungen für ein Spiel. Erst „Aktivieren“ macht ihn wirksam.",
    ),
    (
        "Profilstarter",
        "Ein kurzer Befehl in den Startoptionen von Steam. Er startet das Spiel mit dem aktiven Profil.",
    ),
    (
        "DLL",
        "Programmdatei, die ein Spiel mitlädt. DLSS steckt in solchen Dateien, deshalb lässt sich die Version tauschen.",
    ),
    (
        "Super Resolution (SR)",
        "Rechnet das Bild in kleinerer Auflösung und vergrößert es. Bringt mehr FPS.",
    ),
    (
        "Ray Reconstruction (RR)",
        "Entfernt das Rauschen von Raytracing, also von berechnetem Licht und Spiegelungen.",
    ),
    (
        "Frame Generation (FG)",
        "Fügt berechnete Zwischenbilder ein. Das Bild läuft flüssiger, die Steuerung reagiert dadurch nicht schneller.",
    ),
    (
        "Modell",
        "Das neuronale Netz hinter DLSS, benannt mit Buchstaben. Andere Modelle sehen anders aus und kosten anders viel Leistung.",
    ),
    (
        "Proton",
        "Lässt Windows-Spiele unter Linux laufen. Der Prefix ist der Ordner mit dem nachgebildeten Windows eines Spiels.",
    ),
    (
        "Layer",
        "Zusatzmodul für die Grafikschnittstelle Vulkan, zum Beispiel für HDR oder Zwischenbilder.",
    ),
    (
        "Reflex",
        "Technik von NVIDIA, die die Verzögerung zwischen Eingabe und Bild verringert.",
    ),
];
fn terms(ui: &mut Ui) {
    ui.collapsing("Begriffe kurz erklärt", |ui| {
        for (term, text) in TERMS {
            ui.strong(term);
            ui.label(text);
        }
    });
}
/// Buttons for the saved profile in the editor. Returns a message for the user.
fn manage(ui: &mut Ui, editor: &mut Editor, data: &Path) -> Option<String> {
    let mut message = None;
    let saved = editor.origin.as_ref().map(|(name, _)| name.clone());
    ui.horizontal_wrapped(|ui| {
        let mut button = |label: &str, hint: &str| {
            ui.add_enabled(saved.is_some(), egui::Button::new(label))
                .on_hover_text(hint)
                .on_disabled_hover_text("Zuerst speichern")
                .clicked()
        };
        if button(
            "Umbenennen …",
            "Ändert nur den Namen, auch beim aktiven Profil",
        ) {
            editor.ask = saved.clone().map(Ask::Rename)
        }
        if button("Löschen …", "Fragt vorher nach") {
            editor.ask = Some(Ask::Delete)
        }
        if ui
            .button("Exportieren …")
            .on_hover_text("Speichert die Einstellungen als Datei, ohne DLL-Auswahl und Pfade")
            .clicked()
        {
            message =
                export(&editor.name, &editor.draft).map(|r| r.unwrap_or_else(|e| format!("{e:#}")))
        }
    });
    if let (Some(Ask::Rename(new)), Some(old)) = (&mut editor.ask, &saved) {
        let (mut done, mut cancel) = (None, false);
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("Neuer Name für „{old}“"));
            let field = theme::text_field(ui, egui::TextEdit::singleline(new).desired_width(240.));
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.button("Name übernehmen").clicked() || enter {
                done = Some(new.clone())
            }
            cancel = ui.button("Abbrechen").clicked();
        });
        if let Some(new) = done {
            message = Some(match editor.rename(data, &new) {
                Ok(()) => format!("„{old}“ heißt jetzt „{}“.", new.trim()),
                Err(e) => format!("{e:#}"),
            })
        } else if cancel {
            editor.ask = None
        }
    }
    message
}
/// Asks before a profile goes. `back` is what it takes to give the game its own files again.
fn delete_card(ui: &mut Ui, editor: &mut Editor, back: &Outlook, request: &mut Option<Request>) {
    let Some((name, _)) = &editor.origin else {
        editor.ask = None;
        return;
    };
    let active = editor.book.is_active(name);
    let mut cancel = false;
    card(ui, |ui| {
        ui.strong(format!("Profil „{name}“ löschen?"));
        if active {
            ui.label("Dieses Profil ist aktiv. Es wird beim Löschen auch abgeschaltet.");
            if back.steps.is_empty() {
                if back.blockers.is_empty() {
                    ui.label("Die DLLs im Spiel sind schon die Originale.");
                }
            } else {
                ui.label("Vorher kommen die Originale zurück, dazu muss das Spiel beendet sein:");
                for step in &back.steps {
                    ui.monospace(step);
                }
            }
            ui.label("Danach startet der Profilstarter das Spiel ohne Profil und meldet das jedes Mal, bis du ein anderes Profil aktivierst oder den Eintrag aus den Startoptionen löschst.");
        } else {
            ui.label("Das Spiel und das aktive Profil bleiben, wie sie sind.");
        }
        let mut blocked = active && !back.blockers.is_empty();
        if blocked {
            for blocker in &back.blockers {
                ui.colored_label(Color32::LIGHT_RED, blocker);
            }
        }
        blocked |= active && !after_update(ui, back, &mut editor.agreed);
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(!blocked, egui::Button::new("Endgültig löschen"))
                .clicked()
            {
                *request = Some(Request::Delete)
            }
            cancel = ui.button("Abbrechen").clicked();
        });
    });
    if cancel {
        editor.ask = None
    }
}
/// Asks before a file goes back that may have come with an update of the game.
fn after_update(ui: &mut Ui, outlook: &Outlook, agreed: &mut Option<String>) -> bool {
    let Some(question) = &outlook.question else {
        return true;
    };
    ui.colored_label(Color32::YELLOW, question);
    let mut yes = agreed.as_ref() == Some(question);
    theme::checkbox(ui, &mut yes, "Trotzdem die gesicherte Datei zurückholen");
    *agreed = yes.then(|| question.clone());
    yes
}
fn activation_card(
    ui: &mut Ui,
    name: &str,
    (ack, confirmed, agreed): (&mut bool, &mut Vec<String>, &mut Option<String>),
    p: &Profile,
    (outlook, doubts): (&Outlook, &[String]),
    current: bool,
    request: &mut Option<Request>,
) {
    card(ui, |ui| {
        ui.strong("Aktivieren");
        if outlook.steps.is_empty() && !outlook.blockers.is_empty() {
            ui.label("Übernimmt die Startoptionen. Vorher ist noch etwas zu klären:");
        } else if current {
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
            ui.horizontal(|ui| {
                if ui.link("Sicherungen öffnen").clicked() {
                    *request = Some(Request::Backups)
                }
                if ui.link("Spiel ansehen").clicked() {
                    *request = Some(Request::Game)
                }
            });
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
            theme::checkbox(
                ui,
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
        let agreed = after_update(ui, outlook, agreed);
        if name.is_empty() {
            ui.label("Zuerst oben einen Namen eintragen.");
        }
        if ui
            .add_enabled(
                *ack && agreed && !name.is_empty(),
                egui::Button::new("Aktivieren"),
            )
            .clicked()
        {
            *request = Some(Request::Activate)
        }
    });
}
/// The file to start this program by. Linux adds " (deleted)" to the path once an update has replaced
/// the file, and the new one has the path without it.
pub(super) fn program_file(reported: PathBuf) -> Option<PathBuf> {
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
    app: Option<&Path>,
) -> anyhow::Result<()> {
    ui.strong(if g.steams.is_empty() {
        "Spiel starten"
    } else {
        "Startoptionen ohne Profilstarter"
    });
    ui.monospace(preview);
    ui.weak("Angeforderte Optionen. Ob sie wirken, zeigt erst das Spiel, zum Beispiel über die DLSS-Anzeige.");
    if !current {
        ui.label("Zuerst „Aktivieren“ wählen, dann lässt sich die Zeile kopieren.");
        return Ok(());
    }
    if ui
        .button("Startoptionen kopieren")
        .on_hover_text("Feste Zeile ohne Prüfung der Dateien. Ein Profilwechsel ändert sie nicht.")
        .clicked()
    {
        ui.ctx().copy_text(preview.into())
    }
    if !g.steams.is_empty() {
        return Ok(());
    }
    let Some(app) = app else {
        ui.colored_label(Color32::YELLOW, steam::MOVED);
        return Ok(());
    };
    let starter = steam::line(app, &g.root);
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
        direct.command(app, &g.root, &path)?.spawn()?;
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
