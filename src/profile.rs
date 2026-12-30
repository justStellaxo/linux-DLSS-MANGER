use crate::{
    catalog,
    evidence::Level,
    library::{Runner, RunnerKind},
    storage,
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    process::Command,
};

pub mod support;
use support::{Feature, Support};

pub const PRESETS: [&str; 6] = [
    "Spielstandard",
    "Qualität",
    "Balanced",
    "Performance",
    "Niedrige Latenz",
    "Performance + FG",
];
/// What a template sets, in the order of `PRESETS`.
pub const PRESET_HINTS: [&str; 6] = [
    "Ändert nichts am Spiel.",
    "Super Resolution auf Quality mit Modell K.",
    "Super Resolution auf Balanced mit Modell K.",
    "Super Resolution auf Performance mit Modell M. Auf RTX 20 und 30 kostet M oft mehr Rechenzeit als K.",
    "Schaltet DLSS Frame Generation ab. Reflex zusätzlich im Spielmenü einschalten.",
    "Super Resolution auf Performance mit Modell M, dazu DLSS Frame Generation 2×. Braucht RTX 40 oder neuer.",
];
pub const MODES: [&str; 7] = [
    "Performance",
    "Balanced",
    "Quality",
    "Spielstandard",
    "DLAA",
    "Ultra Performance",
    "Eigene Skalierung",
];
pub const FG: [&str; 11] = [
    "Spielstandard",
    "Aus",
    "DLSS FG / MFG",
    "Smooth Motion",
    "Video FG · nv-vfg-vk",
    "Lossless Scaling · lsfg-vk",
    "OptiScaler · selbst installiert",
    "DLSS Unlocked",
    "dlssg-open · Ampere",
    "Smooth Motion · SM86",
    "OptiScaler · über Proton",
];
pub const HDR: [&str; 4] = [
    "Spielstandard",
    "Natives HDR",
    "TrueHDR · nv-hdr-vk",
    "HDR deaktivieren",
];
pub const RUNTIME: [&str; 3] = [
    "Lokale Spieldateien",
    "GE / CachyOS Upgrade",
    "NVIDIA NGX Updater",
];
pub const SR: [&str; 6] = ["–", "J", "K", "L", "M", "Latest"];
pub const RR: [&str; 5] = ["–", "D", "E", "F", "Latest"];
pub const FM: [&str; 5] = ["–", "A", "B", "C", "Latest"];
pub const PROXY: [&str; 7] = [
    "dxgi", "version", "winmm", "dbghelp", "d3d12", "wininet", "winhttp",
];
pub const VFG_QUALITY: [&str; 4] = ["Vorgabe des Layers", "Niedrig", "Mittel", "Hoch"];
/// Range the TrueHDR layer accepts. It ignores other values.
const NITS: std::ops::RangeInclusive<u16> = 400..=2000;

pub const SCHEMA: u64 = 2;
type Names<const N: usize> = [(&'static str, &'static [&'static str]); N];
/// Stored names in the order of the lists above. Reordering is safe, renaming breaks saved profiles.
const NAMES: Names<10> = [
    ("sr", &["default", "J", "K", "L", "M", "latest"]),
    ("rr", &["default", "D", "E", "F", "latest"]),
    ("mode", MODE_NAMES),
    ("rr_mode", MODE_NAMES),
    (
        "fg",
        &[
            "default",
            "off",
            "dlss_fg",
            "smooth_motion",
            "nv_vfg_vk",
            "lsfg_vk",
            "optiscaler",
            "dlss_unlocked",
            "dlssg_open",
            "smooth_motion_sm86",
            "optiscaler_proton",
        ],
    ),
    ("model", &["default", "A", "B", "C", "latest"]),
    ("hdr", &["default", "native", "truehdr", "off"]),
    ("runtime", &["local", "proton_upgrade", "ngx_updater"]),
    (
        "proxy",
        &[
            "dxgi", "version", "winmm", "dbghelp", "d3d12", "wininet", "winhttp",
        ],
    ),
    ("vfg_quality", &["default", "low", "medium", "high"]),
];
const MODE_NAMES: &[&str] = &[
    "performance",
    "balanced",
    "quality",
    "default",
    "dlaa",
    "ultra_performance",
    "custom",
];
/// List positions as 1.0.0-alpha.1 stored them. Frozen, used for migration only.
const ALPHA1: Names<9> = [
    ("sr", &["default", "J", "K", "L", "M", "latest"]),
    ("rr", &["default", "D", "E", "F", "latest"]),
    ("mode", ALPHA1_MODES),
    ("rr_mode", ALPHA1_MODES),
    (
        "fg",
        &[
            "default",
            "off",
            "dlss_fg",
            "smooth_motion",
            "nv_vfg_vk",
            "lsfg_vk",
            "optiscaler",
            "dlss_unlocked",
            "dlssg_open",
            "smooth_motion_sm86",
        ],
    ),
    ("model", &["default", "A", "B", "C", "latest"]),
    ("hdr", &["default", "native", "truehdr", "off"]),
    ("runtime", &["local", "proton_upgrade", "ngx_updater"]),
    ("proxy", &["dxgi", "version", "winmm"]),
];
const ALPHA1_MODES: &[&str] = &[
    "performance",
    "balanced",
    "quality",
    "default",
    "dlaa",
    "ultra_performance",
    "custom",
];

// `remote` keeps the derived field mapping available to the hand-written impls below.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, remote = "Self")]
pub struct Profile {
    pub sr: usize,
    pub rr: usize,
    pub mode: usize,
    pub rr_mode: usize,
    pub scale: u8,
    pub fg: usize,
    pub model: usize,
    pub multiplier: u8,
    pub dynamic: bool,
    pub target: u16,
    /// The driver derives the target from the display.
    pub target_auto: bool,
    pub vfg_quality: usize,
    /// Profile of the user's lsfg-vk configuration. Empty: the app sets the factor itself.
    pub lsfg_profile: String,
    /// SM86 starts switched off and is turned on in the game.
    pub sm86_toggle: bool,
    pub hdr: usize,
    pub nits: u16,
    pub saturation: i16,
    pub contrast: i16,
    pub middle_grey: u16,
    pub runtime: usize,
    pub version: String,
    pub proxy: usize,
    pub fps: u16,
    pub nvapi: bool,
    pub indicator: bool,
    pub streamline: bool,
    pub sl_upgrade: bool,
    pub nr: bool,
    pub reflex: bool,
    pub hags: bool,
    pub ser: bool,
    pub nvk: bool,
    pub nvk_compat: bool,
    pub gamemode: bool,
    pub gamescope: bool,
    /// 0 leaves the size to Gamescope.
    pub gamescope_width: u16,
    pub gamescope_height: u16,
    pub gamescope_fullscreen: bool,
    pub hud: bool,
    pub log: bool,
    /// How much the start writes for the page about the last run.
    pub logs: Level,
    pub wayland: bool,
    pub dlls: BTreeMap<PathBuf, String>,
}
impl Default for Profile {
    fn default() -> Self {
        Self {
            sr: 0,
            rr: 0,
            mode: 3,
            rr_mode: 3,
            scale: 67,
            fg: 0,
            model: 0,
            multiplier: 2,
            dynamic: false,
            target: 120,
            target_auto: false,
            vfg_quality: 0,
            lsfg_profile: String::new(),
            sm86_toggle: false,
            hdr: 0,
            nits: 800,
            saturation: 0,
            contrast: 0,
            middle_grey: 50,
            runtime: 0,
            version: "1".into(),
            proxy: 0,
            fps: 0,
            nvapi: false,
            indicator: false,
            streamline: false,
            sl_upgrade: false,
            nr: false,
            reflex: false,
            hags: false,
            ser: false,
            nvk: false,
            nvk_compat: false,
            gamemode: false,
            gamescope: false,
            gamescope_width: 0,
            gamescope_height: 0,
            gamescope_fullscreen: false,
            hud: false,
            log: false,
            logs: Level::default(),
            wayland: false,
            dlls: BTreeMap::new(),
        }
    }
}
impl Serialize for Profile {
    fn serialize<S: Serializer>(&self, out: S) -> Result<S::Ok, S::Error> {
        use serde::ser::Error;
        let mut v =
            Profile::serialize(self, serde_json::value::Serializer).map_err(S::Error::custom)?;
        for (field, names) in NAMES {
            let name = v[field]
                .as_u64()
                .and_then(|i| names.get(i as usize))
                .ok_or_else(|| S::Error::custom("Unbekannte Profiloption"))?;
            v[field] = (*name).into();
        }
        v["schema"] = SCHEMA.into();
        v.serialize(out)
    }
}
impl<'de> Deserialize<'de> for Profile {
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        let v = Map::deserialize(input)?;
        Self::from_map(v).map_err(serde::de::Error::custom)
    }
}
impl Profile {
    fn from_map(mut v: Map<String, Value>) -> Result<Self> {
        let schema = match v.remove("schema") {
            None => 1,
            Some(n) => n.as_u64().context("Formatangabe ungültig")?,
        };
        ensure!(
            (1..=SCHEMA).contains(&schema),
            "Mit einer neueren Version des DLSS Managers gespeichert"
        );
        for (field, names) in NAMES {
            let Some(raw) = v.get_mut(field) else {
                continue;
            };
            let name = if schema == 1 {
                let old = ALPHA1.iter().find(|o| o.0 == field);
                raw.as_u64()
                    .zip(old)
                    .and_then(|(i, old)| old.1.get(i as usize).copied())
            } else {
                raw.as_str()
            };
            let index = name
                .and_then(|name| names.iter().position(|k| *k == name))
                .with_context(|| format!("Unbekannter Wert {raw} für „{field}“"))?;
            *raw = index.into();
        }
        if let Some(raw) = v.get("logs") {
            Level::deserialize(raw)
                .with_context(|| format!("Unbekannter Wert {raw} für „logs“"))?;
        }
        let known = Profile::serialize(&Self::default(), serde_json::value::Serializer)?;
        if let Some(field) = v.keys().find(|k| known.get(k.as_str()).is_none()) {
            bail!("Unbekannte Einstellung „{field}“, vermutlich aus einer neueren Version")
        }
        // The parser explains a wrong value in English and does not name the setting.
        for (field, raw) in &v {
            let one = Map::from_iter([(field.clone(), raw.clone())]);
            ensure!(
                Profile::deserialize(Value::Object(one)).is_ok(),
                "Ungültiger Wert {raw} für „{field}“"
            )
        }
        let mut p = Profile::deserialize(Value::Object(v))?;
        // Earlier versions offered 100 to 4000.
        p.nits = p.nits.clamp(*NITS.start(), *NITS.end());
        Ok(p)
    }
    /// Pinned files. Everything else is meant to be the game's own version.
    pub fn pins(&self) -> impl Iterator<Item = (&PathBuf, &String)> {
        self.dlls.iter().filter(|(_, sha)| !sha.is_empty())
    }
    pub fn proxy_mod(&self) -> bool {
        matches!(self.fg, 6 | 7)
    }
    /// Swapped files or injected components that anti-cheat software may object to.
    pub fn mods(&self) -> bool {
        self.pins().next().is_some() || self.fg >= 4 || self.hdr == 2
    }
}
pub fn id(root: &Path) -> String {
    catalog::hash(root.as_os_str().as_encoded_bytes())
}
pub type Env = BTreeMap<String, String>;
#[derive(Default, Debug)]
pub struct Plan {
    /// For the game. Behind Gamescope, so that layers do not load into Gamescope itself.
    pub env: Env,
    pub wrappers: Vec<String>,
    /// One sentence per option that was left out for this runner.
    pub notes: Vec<String>,
    /// The same options for the page about the run, which must not call them ineffective.
    pub skipped: Vec<String>,
    /// Options for which nothing says whether this runner supports them.
    pub unsure: Vec<&'static str>,
}
impl Plan {
    /// Wrappers that put the variables behind them.
    fn nested(&self) -> bool {
        !self.env.is_empty() && self.wrappers.iter().any(|w| w == "gamescope")
    }
    /// The same start as a line for Steam, without what the launcher does at run time.
    pub fn preview(&self) -> String {
        let env = self.env.iter().map(|(k, v)| {
            let after = if k == LAYERS {
                ":$VK_INSTANCE_LAYERS"
            } else {
                ""
            };
            format!("{k}={}", quote(v, after))
        });
        let mut parts = Vec::new();
        if self.nested() {
            parts.extend(self.wrappers.iter().cloned());
            parts.push("env".into());
            parts.extend(env)
        } else {
            parts.extend(env);
            parts.extend(self.wrappers.iter().cloned())
        }
        parts.push("%command%".into());
        parts.join(" ")
    }
    pub fn command(&self, argv: Vec<std::ffi::OsString>) -> Result<Command> {
        ensure!(!argv.is_empty(), "Spielbefehl fehlt");
        let mut remove = Vec::new();
        let env = self.merged(&|key| std::env::var(key).ok(), &mut remove);
        let mut args: Vec<std::ffi::OsString> = self.wrappers.iter().map(Into::into).collect();
        if self.nested() {
            args.push("env".into());
            args.extend(env.iter().map(|(k, v)| format!("{k}={v}").into()))
        }
        args.extend(argv);
        let mut args = args.into_iter();
        let mut cmd = Command::new(args.next().unwrap());
        cmd.args(args);
        for key in remove {
            cmd.env_remove(key);
        }
        if !self.nested() {
            cmd.envs(env);
        }
        Ok(cmd)
    }
    /// Joins lists with what the user has set in Steam or the shell. `remove` gets the variables
    /// that would contradict the profile.
    fn merged(&self, inherited: &dyn Fn(&str) -> Option<String>, remove: &mut Vec<String>) -> Env {
        let mut env = self.env.clone();
        let old = |key: &str| inherited(key).filter(|v| !v.is_empty());
        if let (Some(ours), Some(old)) = (env.get_mut(LAYERS), old(LAYERS)) {
            *ours = format!("{ours}:{old}")
        }
        if let (Some(ours), Some(old)) = (env.get_mut("WINEDLLOVERRIDES"), old("WINEDLLOVERRIDES"))
        {
            *ours = merge_overrides(&old, ours)
        }
        if let Some(ours) = env.get_mut("DXVK_CONFIG") {
            // DXVK takes the last value of an option.
            if let Some(old) = old("DXVK_CONFIG") {
                *ours = format!("{};{ours}", old.trim_end_matches(';'))
            }
            // DXVK before 3.0 prefers this variable over its configuration.
            remove.push("DXVK_FRAME_RATE".into())
        }
        if let Some(ours) = env.get_mut(DRS) {
            let inherited = old(DRS).unwrap_or_default();
            let mut keys = Vec::new();
            for setting in ours.split(',') {
                let key = setting.split('=').next().unwrap();
                keys.push(key.to_owned());
                remove.push(format!("DXVK_NVAPI_DRS_{key}"));
            }
            for item in inherited.split(',').filter(|v| v.contains('=')) {
                let key = item.split('=').next().unwrap();
                if !keys.iter().any(|k| key.eq_ignore_ascii_case(k)) {
                    ours.push(',');
                    ours.push_str(item)
                }
            }
        }
        env
    }
    /// What the profile page says about options that could not be checked.
    pub fn doubt(&self, runner: &Runner) -> Option<String> {
        if self.unsure.is_empty() {
            return None;
        }
        let list = self.unsure.join(", ");
        Some(if runner.kind == RunnerKind::Unknown {
            format!(
                "Welches Proton oder Wine das Spiel startet, ist nicht bekannt. Ob diese Optionen ankommen, ließ sich nicht prüfen: {list}."
            )
        } else {
            format!(
                "Für {} ließ sich nicht prüfen, ob diese Optionen ankommen: {list}.",
                support::title(runner)
            )
        })
    }
}
const LAYERS: &str = "VK_INSTANCE_LAYERS";
const DRS: &str = "DXVK_NVAPI_DRS_SETTINGS";
/// Steam hands the line to a shell. `after` is meant for that shell and stays readable for it.
fn quote(value: &str, after: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "_-.,:=/+".contains(c);
    if after.is_empty() && !value.is_empty() && value.chars().all(plain) {
        return value.into();
    }
    let mut out = String::from("\"");
    for c in value.chars() {
        if "\"\\$`".contains(c) {
            out.push('\\')
        }
        out.push(c)
    }
    out + after + "\""
}
/// Keeps inherited entries for other DLLs, such as `dinput8=n,b` of another mod.
fn merge_overrides(inherited: &str, ours: &str) -> String {
    let plain = |name: &str| {
        let name = name.trim().to_ascii_lowercase();
        name.strip_suffix(".dll").map(String::from).unwrap_or(name)
    };
    let names = |entry: &str| -> Vec<String> {
        let list = entry.split('=').next().unwrap_or_default();
        list.split(',').map(plain).collect()
    };
    let taken: Vec<_> = ours.split(';').flat_map(names).collect();
    let mut merged = Vec::new();
    for entry in inherited.split(';').filter(|e| !e.trim().is_empty()) {
        let (list, mode) = entry.split_once('=').unwrap_or((entry, ""));
        let left: Vec<_> = list
            .split(',')
            .filter(|n| !taken.contains(&plain(n)))
            .map(str::trim)
            .collect();
        if !left.is_empty() {
            merged.push(format!("{}={mode}", left.join(",")))
        }
    }
    merged.push(ours.into());
    merged.join(";")
}
/// Also written with zeros by the launcher, the values stay in the prefix.
pub const INDICATOR: &str = "DXVK_NVAPI_SET_NGX_DEBUG_OPTIONS";
const LATEST: u32 = 0xffffff;

struct Builder<'a> {
    runner: &'a Runner,
    plan: Plan,
}
impl Builder<'_> {
    /// Notes an option that the runner does not support, so that it is never left out silently.
    fn want(&mut self, feature: Feature) -> bool {
        match support::check(feature, self.runner) {
            Support::Yes => true,
            Support::Unknown => {
                self.plan.unsure.push(support::rule(feature).label);
                true
            }
            Support::TooOld | Support::No => {
                let (now, later) = (support::conflict, support::skipped);
                self.plan.notes.push(now(feature, self.runner));
                self.plan.skipped.push(later(feature, self.runner));
                false
            }
        }
    }
    fn set(&mut self, key: &str, value: &str) {
        self.plan.env.insert(key.into(), value.into());
    }
    fn on(&mut self, key: &str) {
        self.set(key, "1")
    }
}
impl Profile {
    pub fn preset(i: usize) -> Self {
        let mut p = Self::default();
        match i {
            1 => {
                p.sr = 2;
                p.mode = 2
            }
            2 => {
                p.sr = 2;
                p.mode = 1
            }
            3 => {
                p.sr = 4;
                p.mode = 0
            }
            4 => p.fg = 1,
            5 => {
                p.sr = 4;
                p.mode = 0;
                p.fg = 2;
                p.multiplier = 2
            }
            _ => {}
        }
        p
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.sr < SR.len()
                && self.rr < RR.len()
                && self.mode < MODES.len()
                && self.rr_mode < MODES.len()
                && self.fg < FG.len()
                && self.hdr < HDR.len()
                && self.runtime < RUNTIME.len()
                && self.model < FM.len()
                && self.proxy < PROXY.len()
                && self.vfg_quality < VFG_QUALITY.len(),
            "Unbekannte Profiloption"
        );
        ensure!(
            (33..=100).contains(&self.scale)
                && (2..=6).contains(&self.multiplier)
                && (1..=1000).contains(&self.target)
                && self.fps <= 1000
                && NITS.contains(&self.nits)
                && (-100..=100).contains(&self.saturation)
                && (-100..=100).contains(&self.contrast)
                && (10..=100).contains(&self.middle_grey)
                && self.gamescope_width <= 16384
                && self.gamescope_height <= 16384,
            "Profilwert außerhalb des Bereichs"
        );
        ensure!(
            self.lsfg_profile.len() <= 100 && !self.lsfg_profile.chars().any(char::is_control),
            "Name des lsfg-vk-Profils ungültig"
        );
        Ok(())
    }
    /// General behaviour, as for a runner the app knows nothing about.
    pub fn plan(&self) -> Result<Plan> {
        self.plan_for(&Runner::default())
    }
    /// Start options for the runner that starts the game. App and launcher both decide here.
    pub fn plan_for(&self, runner: &Runner) -> Result<Plan> {
        self.validate()?;
        if self.runtime != 0 {
            ensure!(
                self.dlls.values().all(String::is_empty),
                "Lokale DLL-Auswahl und automatisches Upgrade schließen sich aus"
            )
        }
        ensure!(
            self.runtime != 1
                || self.version.len() <= 32
                    && self
                        .version
                        .split('.')
                        .all(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit())),
            "Upgrade-Version muss numerisch sein"
        );
        ensure!(
            !(self.sl_upgrade && matches!(self.fg, 6 | 7 | 10)),
            "Streamline-Upgrade kollidiert mit OptiScaler"
        );
        ensure!(
            self.fg != 4 || self.multiplier <= 4,
            "VFG unterstützt höchstens 4×"
        );
        let mut b = Builder {
            runner,
            plan: Plan::default(),
        };
        self.sources(&mut b);
        self.switches(&mut b);
        self.driver_settings(&mut b);
        self.frame_generation(&mut b);
        self.display(&mut b);
        self.wrap(&mut b.plan);
        Ok(b.plan)
    }
    fn sources(&self, b: &mut Builder) {
        if self.runtime == 1 && b.want(Feature::DlssUpgrade) {
            b.set("PROTON_DLSS_UPGRADE", &self.version)
        }
        if self.runtime == 2 && b.want(Feature::NgxUpdater) {
            b.on("PROTON_ENABLE_NGX_UPDATER")
        }
        if self.sl_upgrade {
            if self.runtime != 1 {
                b.plan.notes.push(
                    "Streamline-Upgrade · ohne Wirkung, Proton tauscht Streamline nur zusammen mit DLSS. Es hilft die Quelle „GE / CachyOS Upgrade“.".into(),
                );
                b.plan.skipped.push(
                    "Streamline-Upgrade: nicht angefordert, weil Proton Streamline nur zusammen mit DLSS tauscht. Es hilft die Quelle „GE / CachyOS Upgrade“.".into(),
                )
            } else if b.want(Feature::StreamlineUpgrade) {
                b.on("PROTON_STREAMLINE_UPGRADE")
            }
        }
    }
    fn switches(&self, b: &mut Builder) {
        if self.nvapi && b.want(Feature::ForceNvapi) {
            for key in support::nvapi_switches(b.runner) {
                b.on(key)
            }
        }
        for (enabled, feature, key) in [
            (self.hags, Feature::Hags, "WINEHAGS"),
            (self.reflex, Feature::Reflex, "DXVK_NVAPI_VKREFLEX"),
            (self.ser, Feature::Ser, "DXVK_NVAPI_D3D12_NV_SHADER_EXTN"),
            (self.log, Feature::ProtonLog, "PROTON_LOG"),
        ] {
            if enabled && b.want(feature) {
                b.on(key)
            }
        }
        if self.nvk {
            b.set(
                "NVK_EXPERIMENTAL",
                if self.nvk_compat {
                    "dlss,dlss_backwards_compat"
                } else {
                    "dlss"
                },
            )
        }
        if self.indicator && b.want(Feature::Indicator) {
            if b.runner.kind == RunnerKind::Native {
                b.set("__NGX_SHOW_INDICATOR", "1024")
            } else {
                b.set(INDICATOR, "DLSSIndicator=1024,DLSSGIndicator=2")
            }
        }
    }
    fn driver_settings(&self, b: &mut Builder) {
        let mut list = Vec::new();
        let mut set = |name: &str, id: u32, group: Option<Feature>, value: &str, number: u32| {
            list.push(match group {
                Some(g) if support::check(g, b.runner) == Support::TooOld => {
                    format!("0x{id:x}={number}")
                }
                _ => format!("{name}={value}"),
            })
        };
        let number = |letter: &str| match letter {
            "Latest" => LATEST,
            l => (l.as_bytes()[0] - b'A' + 1).into(),
        };
        let gap = support::preset_by_number(b.runner);
        let newer = ["PROTON_DLSS_UPGRADE", "PROTON_ENABLE_NGX_UPDATER"]
            .iter()
            .any(|key| b.plan.env.contains_key(*key));
        for (key, preset, mode, ids) in [
            (
                "SR",
                SR[self.sr],
                self.mode,
                [0x10e41e01, 0x10e41df3, 0x10afb768, 0x10e41df5],
            ),
            (
                "RR",
                RR[self.rr],
                self.rr_mode,
                [0x10e41e02, 0x10e41df7, 0x10bd9423, 0x10c7d4a2],
            ),
        ] {
            // GE and CachyOS add these for the newer files only while the variable is empty.
            if preset == "–" && mode == 3 && !newer {
                continue;
            }
            set(&format!("NGX_DLSS_{key}_OVERRIDE"), ids[0], None, "on", 1);
            if preset != "–" {
                let value = if gap && matches!(preset, "K" | "L" | "M") {
                    number(preset).to_string()
                } else {
                    format!("render_preset_{preset}")
                };
                let name = format!("NGX_DLSS_{key}_OVERRIDE_RENDER_PRESET_SELECTION");
                set(&name, ids[1], None, &value, number(preset))
            }
            if mode != 3 {
                let name = format!("NGX_DLSS_{key}_MODE");
                set(&name, ids[2], None, &mode.to_string(), mode as u32)
            }
            if mode == 6 {
                let name = format!("NGX_DLSS_{key}_OVERRIDE_SCALING_RATIO");
                let ratio = self.scale.to_string();
                set(
                    &name,
                    ids[3],
                    Some(Feature::RatioNames),
                    &ratio,
                    self.scale.into(),
                )
            }
        }
        if newer || self.fg == 2 {
            set("NGX_DLSS_FG_OVERRIDE", 0x10e41e03, None, "on", 1)
        }
        let fg = Some(Feature::FgNames);
        if self.fg == 1 {
            set("NGX_DLSSG_MODE", 0x10308298, fg, "off", 1)
        }
        if self.fg == 2 {
            if self.model != 0 {
                let name = "NGX_DLSS_FG_OVERRIDE_RENDER_PRESET_SELECTION";
                let letter = FM[self.model];
                let value = format!("render_preset_{letter}");
                set(name, 0x10e41df1, fg, &value, number(letter))
            }
            let extra = u32::from(self.multiplier - 1);
            if self.dynamic {
                set("NGX_DLSSG_MODE", 0x10308298, fg, "dynamic", 4);
                let name = "NGX_DLSSG_DYNAMIC_MULTI_FRAME_COUNT_MAX";
                set(name, 0x10562d0f, fg, &extra.to_string(), extra);
                let (value, number) = if self.target_auto {
                    ("auto".into(), 0x1000000)
                } else {
                    (self.target.to_string(), self.target.into())
                };
                let name = "NGX_DLSSG_DYNAMIC_TARGET_FRAME_RATE";
                set(name, 0x10cf4125, fg, &value, number)
            } else {
                set("NGX_DLSSG_MODE", 0x10308298, fg, "on", 2);
                let name = "NGX_DLSSG_MULTI_FRAME_COUNT";
                set(name, 0x104d6667, None, &extra.to_string(), extra)
            }
        }
        if self.streamline {
            let names = Some(Feature::StreamlineNames);
            set("SL_DLSS_OVERRIDE", 0x10e41e06, names, "on", 1)
        }
        if self.nr {
            let names = Some(Feature::NrNames);
            set("NGX_DLSS_NR_OVERRIDE", 0x10e41e04, names, "on", 1);
            set("NGX_DLSS_NR_SL_OVERRIDE", 0x10e41e05, names, "on", 1);
            let name = "NGX_DLSS_NR_OVERRIDE_RENDER_PRESET_SELECTION";
            set(name, 0x10e41df8, names, "render_preset_latest", LATEST)
        }
        if !list.is_empty() && b.want(Feature::Overrides) {
            b.set(DRS, &list.join(","))
        }
    }
    fn frame_generation(&self, b: &mut Builder) {
        let factor = self.multiplier.to_string();
        match self.fg {
            3 | 9 => {
                b.on("NVPRESENT_ENABLE_SMOOTH_MOTION");
                if self.fg == 9 {
                    b.on(if self.sm86_toggle {
                        "NVPRESENT_SM86_TOGGLE"
                    } else {
                        "NVPRESENT_SM86"
                    });
                    b.on("NVPRESENT_QUEUE_FAMILY");
                    b.on("DISABLE_LAYER_NV_PRESENT_1")
                }
            }
            4 => {
                b.on("NV_VFG_VK");
                b.set("NV_VFG_VK_MULTIPLIER", &factor);
                if self.vfg_quality != 0 {
                    let names = ["", "low", "medium", "high"];
                    b.set("NV_VFG_VK_QUALITY", names[self.vfg_quality])
                }
            }
            // Settings by variable replace the user's file, including the path to the model there.
            5 if self.lsfg_profile.trim().is_empty() => {
                b.on("LSFGVK_ENV");
                b.set("LSFGVK_MULTIPLIER", &factor)
            }
            5 => b.set("LSFGVK_PROFILE", self.lsfg_profile.trim()),
            6 | 7 if b.want(Feature::ProxyDll) => {
                b.set("WINEDLLOVERRIDES", &format!("{}=n,b", PROXY[self.proxy]));
                if self.fg == 7 && b.want(Feature::Nvcuda) {
                    b.on("PROTON_NVIDIA_NVCUDA")
                }
            }
            8 if b.want(Feature::DlssgOpen) => {
                b.set("DXVK_NVAPI_GPU_ARCH", "AD100");
                b.set("NVCUDA_LITE_CC", "8.9");
                b.set("DXVK_NVAPI_CUBIN_RETARGET_SM", "86")
            }
            10 if b.want(Feature::Optiscaler) => {
                b.on("PROTON_USE_OPTISCALER");
                if self.proxy != 0 {
                    b.set(
                        "PROTON_OPTISCALER_NAME",
                        &format!("{}.dll", PROXY[self.proxy]),
                    )
                }
            }
            _ => {}
        }
    }
    fn display(&self, b: &mut Builder) {
        const WAYLAND: &str = "PROTON_ENABLE_WAYLAND";
        let native = b.runner.kind == RunnerKind::Native;
        // Gamescope offers the game an X11 display. GE advises against Wine's Wayland driver there.
        if self.wayland {
            if self.gamescope {
                b.plan.notes.push(
                    "Wine Wayland · bleibt aus, weil Spiele in Gamescope über XWayland laufen. Zum Nutzen Gamescope abschalten.".into(),
                );
                b.plan.skipped.push(
                    "Wine Wayland: nicht angefordert, weil Spiele in Gamescope über XWayland laufen. Zum Nutzen Gamescope abschalten.".into(),
                )
            } else if b.want(Feature::Wayland) {
                b.on(WAYLAND)
            }
        }
        match self.hdr {
            1 if self.gamescope => {
                if !native {
                    b.on("DXVK_HDR")
                }
            }
            1 if b.want(Feature::NativeHdr) => {
                if b.runner.kind != RunnerKind::Wine {
                    b.on(WAYLAND)
                }
                b.on(if support::reads_proton_hdr(b.runner) {
                    "PROTON_ENABLE_HDR"
                } else {
                    "DXVK_HDR"
                })
            }
            2 if self.gamescope || b.want(Feature::TrueHdr) => {
                if !self.gamescope
                    && !matches!(b.runner.kind, RunnerKind::Wine | RunnerKind::Native)
                {
                    b.on(WAYLAND)
                }
                // Video FG has to come after this layer, the order of the list decides.
                if self.fg == 4 {
                    b.set(LAYERS, "VK_LAYER_NVHDRVK_sdr_to_hdr")
                } else {
                    b.on("NV_HDR_VK")
                }
                b.set("NV_HDR_VK_PEAK_NITS", &self.nits.to_string());
                b.set("NV_HDR_VK_SATURATION", &self.saturation.to_string());
                if self.contrast != 0 {
                    b.set("NV_HDR_VK_CONTRAST", &self.contrast.to_string())
                }
                if self.middle_grey != 50 {
                    b.set("NV_HDR_VK_MIDDLE_GREY", &self.middle_grey.to_string())
                }
            }
            3 if b.want(Feature::HdrOff) => {
                b.set("DXVK_HDR", "0");
                let switch = support::check(Feature::NoHdrSwitch, b.runner);
                if matches!(switch, Support::Yes | Support::Unknown) {
                    b.on("DXVK_NO_HDR")
                }
            }
            _ => {}
        }
        if self.fps > 0 && !self.gamescope {
            let n = self.fps;
            if b.want(Feature::FrameLimit) {
                b.set(
                    "DXVK_CONFIG",
                    &format!("dxgi.maxFrameRate={n};d3d9.maxFrameRate={n}"),
                );
                if support::check(Feature::FrameLimit12, b.runner) == Support::Unknown
                    || b.want(Feature::FrameLimit12)
                {
                    b.set("VKD3D_FRAME_RATE", &n.to_string())
                }
            }
        }
    }
    fn wrap(&self, plan: &mut Plan) {
        let w = &mut plan.wrappers;
        if self.gamemode {
            w.push("gamemoderun".into())
        }
        if self.gamescope {
            w.push("gamescope".into());
            for (flag, value) in [
                ("-W", self.gamescope_width),
                ("-H", self.gamescope_height),
                ("-r", self.fps),
            ] {
                if value > 0 {
                    w.extend([flag.into(), value.to_string()])
                }
            }
            for (enabled, flag) in [
                (self.gamescope_fullscreen, "-f"),
                (matches!(self.hdr, 1 | 2), "--hdr-enabled"),
                (self.hud, "--mangoapp"),
            ] {
                if enabled {
                    w.push(flag.into())
                }
            }
            w.push("--".into())
        } else if self.hud {
            w.push("mangohud".into())
        }
    }
    /// The settings without anything that belongs to this computer: the DLL selection consists of
    /// local paths, and the lsfg-vk profile is a name from the user's own configuration.
    pub fn shared(&self) -> Self {
        Self {
            dlls: BTreeMap::new(),
            lsfg_profile: String::new(),
            version: if self.runtime == 1 {
                self.version.clone()
            } else {
                Self::default().version
            },
            ..self.clone()
        }
    }
    /// Writes a file that `import` reads. It holds no name either, that is what the file is called.
    pub fn export(&self, path: &Path) -> Result<()> {
        let p = self.shared();
        p.plan()?;
        storage::save(path, &p)
    }
    pub fn import(path: &Path) -> Result<Self> {
        let v: Value = storage::load(path)?;
        if v.get("schema").or(v.get("mode")).is_some() {
            let mut p: Self = serde_json::from_value(v)?;
            p.validate()?;
            p.dlls.clear();
            return Ok(p);
        }
        ensure!(
            v.get("enable_nvapi").is_some() || v.get("dlss_mode").is_some(),
            "Unbekanntes Profilformat"
        );
        let flag = |name: &str| v[name].as_bool().unwrap_or(false);
        let index = |arr: &[&str], name: &str| {
            arr.iter()
                .position(|k| k.eq_ignore_ascii_case(v[name].as_str().unwrap_or("")))
                .unwrap_or_default()
        };
        let mut p = Self {
            nvapi: flag("enable_nvapi"),
            gamemode: flag("use_gamemode"),
            hud: flag("use_mangohud"),
            reflex: flag("enable_vkreflex"),
            hags: flag("enable_hags"),
            sr: index(&SR, "dlss_sr_preset"),
            rr: index(&RR, "dlss_rr_preset"),
            ..Default::default()
        };
        if flag("enable_smooth_motion") {
            p.fg = 3
        } else if v["dlss_fg_override"] == "on" {
            p.fg = 2
        }
        if let Some(ver) = v["proton_dlss_upgrade"].as_str() {
            p.runtime = 1;
            p.version = ver.into()
        } else if flag("enable_ngx_updater") {
            p.runtime = 2
        }
        Ok(p)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn defaults_do_not_override() {
        assert_eq!(Profile::default().plan().unwrap().preview(), "%command%")
    }
    #[test]
    fn stored_names_cover_every_option() {
        let lengths = [
            SR.len(),
            RR.len(),
            MODES.len(),
            MODES.len(),
            FG.len(),
            FM.len(),
            HDR.len(),
            RUNTIME.len(),
            PROXY.len(),
            VFG_QUALITY.len(),
        ];
        assert_eq!(NAMES.len(), lengths.len());
        for ((field, names), len) in NAMES.iter().zip(lengths) {
            let unique: std::collections::BTreeSet<_> = names.iter().collect();
            assert_eq!((names.len(), unique.len()), (len, len), "{field}");
            if let Some(old) = ALPHA1.iter().find(|o| o.0 == *field) {
                assert!(old.1.iter().all(|n| names.contains(n)), "{field}")
            }
        }
    }
    #[test]
    fn stores_names_and_reads_alpha1_positions() {
        let p = Profile {
            sr: 2,
            fg: 9,
            hdr: 3,
            mode: 1,
            proxy: 2,
            logs: Level::Detail,
            ..Default::default()
        };
        let v = serde_json::to_value(&p).unwrap();
        assert_eq!(v["schema"], 2);
        assert_eq!(v["sr"], "K");
        assert_eq!(v["fg"], "smooth_motion_sm86");
        assert_eq!(v["rr_mode"], "default");
        assert_eq!(v["logs"], "detail");
        assert_eq!(serde_json::from_value::<Profile>(v).unwrap(), p);
        // Neither alpha.1 nor the first files with names know the field `logs`.
        let p = Profile {
            logs: Level::Basic,
            ..p
        };
        for old in [
            serde_json::json!({"sr":2,"fg":9,"hdr":3,"mode":1,"proxy":2}),
            serde_json::json!({"schema":2,"sr":"K","fg":"smooth_motion_sm86","hdr":"off","mode":"balanced","proxy":"winmm"}),
        ] {
            assert_eq!(serde_json::from_value::<Profile>(old).unwrap(), p);
        }
    }
    #[test]
    fn export_can_be_imported_and_names_nothing_local() {
        let t = tempfile::tempdir().unwrap();
        let path = t.path().join("Mein Profil.json");
        let mut p = Profile {
            sr: 2,
            fg: 5,
            fps: 90,
            lsfg_profile: "/home/privat".into(),
            version: "/home/privat".into(),
            logs: Level::Detail,
            ..Default::default()
        };
        p.dlls.insert("/home/privat/x.dll".into(), "f00d".into());
        p.export(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("privat") && !text.contains("f00d"), "{text}");
        let back = Profile::import(&path).unwrap();
        assert_eq!(back, p.shared());
        assert_eq!((back.sr, back.fg, back.fps), (2, 5, 90));
        let bad = Profile {
            runtime: 1,
            version: "/home/privat".into(),
            ..Default::default()
        };
        assert!(bad.export(&t.path().join("bad.json")).is_err());
        assert!(!t.path().join("bad.json").exists());
    }
    #[test]
    fn unknown_values_are_refused_instead_of_replaced() {
        for v in [
            serde_json::json!({"schema":2,"sr":"Z"}),
            serde_json::json!({"schema":2,"sr":2}),
            serde_json::json!({"schema":2,"logs":"loud"}),
            serde_json::json!({"schema":2,"logs":1}),
            serde_json::json!({"schema":2,"future_option":"high"}),
            serde_json::json!({"schema":3}),
            serde_json::json!({"fg":10}),
            serde_json::json!({"fg":"dlss_fg"}),
        ] {
            assert!(serde_json::from_value::<Profile>(v.clone()).is_err(), "{v}");
        }
    }
    #[test]
    fn merges_dll_overrides() {
        let merge = |old| merge_overrides(old, "dxgi=n,b");
        assert_eq!(merge(""), "dxgi=n,b");
        assert_eq!(merge("dinput8=n,b"), "dinput8=n,b;dxgi=n,b");
        assert_eq!(merge("DXGI.dll,d3d9=b;x="), "d3d9=b;x=;dxgi=n,b");
    }
    #[test]
    fn mfg_and_scaling() {
        let p = Profile {
            fg: 2,
            multiplier: 4,
            mode: 6,
            scale: 58,
            ..Default::default()
        };
        let s = p.plan().unwrap().preview();
        assert!(s.contains("MULTI_FRAME_COUNT=3"));
        assert!(s.contains("RATIO=58"));
    }
    #[test]
    fn hdr_layer_order() {
        let p = Profile {
            fg: 4,
            hdr: 2,
            ..Default::default()
        };
        let plan = p.plan().unwrap();
        assert!(plan.env.contains_key("VK_INSTANCE_LAYERS"));
        assert!(!plan.env.contains_key("NV_HDR_VK"));
    }
    use support::tests::runner;
    fn line(p: &Profile, r: &Runner) -> String {
        p.plan_for(r).unwrap().preview()
    }
    fn ge(version: &str) -> Runner {
        runner(RunnerKind::GeProton, version)
    }
    fn valve(version: &str) -> Runner {
        runner(RunnerKind::ValveProton, version)
    }
    fn cachy(version: &str) -> Runner {
        runner(RunnerKind::CachyProton, version)
    }
    #[test]
    fn complete_lines_of_typical_profiles() {
        let quality = Profile::preset(1);
        let upscaling = "DXVK_NVAPI_DRS_SETTINGS=NGX_DLSS_SR_OVERRIDE=on,NGX_DLSS_SR_OVERRIDE_RENDER_PRESET_SELECTION=render_preset_K,NGX_DLSS_SR_MODE=2 %command%";
        assert_eq!(line(&quality, &valve("proton-11.0-3")), upscaling);
        assert_eq!(quality.plan().unwrap().preview(), upscaling);
        assert_eq!(
            line(&quality, &valve("proton-10.0-4")),
            upscaling.replace("render_preset_K", "11")
        );
        let everyday = Profile {
            fps: 117,
            hud: true,
            gamemode: true,
            indicator: true,
            runtime: 1,
            sl_upgrade: true,
            ..Profile::preset(5)
        };
        assert_eq!(
            line(&everyday, &ge("GE-Proton11-20")),
            "DXVK_CONFIG=\"dxgi.maxFrameRate=117;d3d9.maxFrameRate=117\" DXVK_NVAPI_DRS_SETTINGS=NGX_DLSS_SR_OVERRIDE=on,NGX_DLSS_SR_OVERRIDE_RENDER_PRESET_SELECTION=render_preset_M,NGX_DLSS_SR_MODE=0,NGX_DLSS_RR_OVERRIDE=on,NGX_DLSS_FG_OVERRIDE=on,NGX_DLSSG_MODE=on,NGX_DLSSG_MULTI_FRAME_COUNT=1 DXVK_NVAPI_SET_NGX_DEBUG_OPTIONS=DLSSIndicator=1024,DLSSGIndicator=2 PROTON_DLSS_UPGRADE=1 PROTON_STREAMLINE_UPGRADE=1 VKD3D_FRAME_RATE=117 gamemoderun mangohud %command%"
        );
        let hdr = Profile {
            hdr: 2,
            fg: 4,
            vfg_quality: 3,
            contrast: 10,
            middle_grey: 44,
            fps: 60,
            gamescope: true,
            gamescope_width: 2560,
            gamescope_height: 1440,
            gamescope_fullscreen: true,
            hud: true,
            ..Default::default()
        };
        let nested = "gamescope -W 2560 -H 1440 -r 60 -f --hdr-enabled --mangoapp -- env NV_HDR_VK_CONTRAST=10 NV_HDR_VK_MIDDLE_GREY=44 NV_HDR_VK_PEAK_NITS=800 NV_HDR_VK_SATURATION=0 NV_VFG_VK=1 NV_VFG_VK_MULTIPLIER=2 NV_VFG_VK_QUALITY=high VK_INSTANCE_LAYERS=\"VK_LAYER_NVHDRVK_sdr_to_hdr:$VK_INSTANCE_LAYERS\" %command%";
        assert_eq!(line(&hdr, &valve("proton-9.0-4")), nested);
        assert_eq!(line(&hdr, &Runner::native()), nested);
    }
    #[test]
    fn unsupported_options_never_reach_the_environment() {
        let all = Profile {
            sr: 2,
            fg: 7,
            hdr: 1,
            runtime: 1,
            nvapi: true,
            hags: true,
            reflex: true,
            ser: true,
            nr: true,
            log: true,
            indicator: true,
            wayland: true,
            fps: 60,
            ..Default::default()
        };
        let plan = all.plan_for(&valve("proton-9.0-2")).unwrap();
        let keys: Vec<_> = plan.env.keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            [
                "DXVK_CONFIG",
                "PROTON_FORCE_NVAPI",
                "PROTON_LOG",
                "WINEDLLOVERRIDES",
                "WINEHAGS"
            ]
        );
        for word in [
            "Vorgaben",
            "Upgrade",
            "Reflex",
            "Shader",
            "Wayland",
            "Natives HDR",
            "Anzeige",
            "DirectX 12",
            "Mehrfach-FG",
        ] {
            assert!(
                plan.notes.iter().any(|n| n.contains(word)),
                "{word}: {:?}",
                plan.notes
            )
        }
        assert_eq!(plan.unsure, ["Wine HAGS"]);
        // Every option that was left out also has its sentence for the page about the run.
        assert_eq!(plan.skipped.len(), plan.notes.len());
        assert!(
            plan.skipped
                .iter()
                .all(|s| s.contains(": nicht angefordert, weil ") && !s.contains("ohne Wirkung"))
        );
        let plan = all.plan_for(&Runner::native()).unwrap();
        let keys: Vec<_> = plan.env.keys().map(String::as_str).collect();
        assert_eq!(keys, ["__NGX_SHOW_INDICATOR"]);
        // Nothing is known: everything is requested as before, and the page says so.
        let plan = all.plan().unwrap();
        assert!(plan.notes.is_empty());
        for key in [
            "DXVK_NVAPI_DRS_SETTINGS",
            "PROTON_DLSS_UPGRADE",
            "PROTON_ENABLE_NVAPI",
            "PROTON_ENABLE_WAYLAND",
            "PROTON_ENABLE_HDR",
            "PROTON_NVIDIA_NVCUDA",
            "DXVK_NVAPI_VKREFLEX",
            "VKD3D_FRAME_RATE",
        ] {
            assert!(plan.env.contains_key(key), "{key}")
        }
        assert!(
            plan.doubt(&Runner::default())
                .unwrap()
                .contains("nicht bekannt")
        );
    }
    #[test]
    fn older_builds_get_numbers_for_names_they_do_not_know() {
        let p = Profile {
            fg: 2,
            dynamic: true,
            target_auto: true,
            model: 2,
            multiplier: 4,
            streamline: true,
            ..Default::default()
        };
        let drs = |r| p.plan_for(&r).unwrap().env[DRS].clone();
        assert_eq!(
            drs(ge("GE-Proton11-20")),
            "NGX_DLSS_FG_OVERRIDE=on,NGX_DLSS_FG_OVERRIDE_RENDER_PRESET_SELECTION=render_preset_B,NGX_DLSSG_MODE=dynamic,NGX_DLSSG_DYNAMIC_MULTI_FRAME_COUNT_MAX=3,NGX_DLSSG_DYNAMIC_TARGET_FRAME_RATE=auto,SL_DLSS_OVERRIDE=on"
        );
        assert_eq!(
            drs(valve("proton-10.0-4")),
            "NGX_DLSS_FG_OVERRIDE=on,0x10e41df1=2,0x10308298=4,0x10562d0f=3,0x10cf4125=16777216,0x10e41e06=1"
        );
    }
    #[test]
    fn hdr_depends_on_the_runner() {
        let keys = |hdr, gamescope, r: &Runner| {
            let p = Profile {
                hdr,
                gamescope,
                ..Default::default()
            };
            let plan = p.plan_for(r).unwrap();
            let env: Vec<_> = plan.env.iter().map(|(k, v)| format!("{k}={v}")).collect();
            (env.join(" "), plan.notes.len())
        };
        let steam = valve("proton-11.0-3");
        let (new, old) = (
            cachy("cachyos-11.0-20261204-slr"),
            cachy("cachyos-10.0-20260330-slr"),
        );
        for (hdr, scope, r, env, notes) in [
            (1, false, &steam, "", 1),
            (1, true, &steam, "DXVK_HDR=1", 0),
            (
                1,
                false,
                &ge("GE-Proton11-20"),
                "PROTON_ENABLE_HDR=1 PROTON_ENABLE_WAYLAND=1",
                0,
            ),
            (1, true, &ge("GE-Proton11-20"), "DXVK_HDR=1", 0),
            (
                1,
                false,
                &old,
                "PROTON_ENABLE_HDR=1 PROTON_ENABLE_WAYLAND=1",
                0,
            ),
            (1, false, &new, "DXVK_HDR=1 PROTON_ENABLE_WAYLAND=1", 0),
            (2, false, &steam, "", 1),
            (3, false, &steam, "DXVK_HDR=0", 0),
            (3, false, &ge("GE-Proton11-8"), "DXVK_HDR=0", 0),
            (
                3,
                false,
                &ge("GE-Proton11-9"),
                "DXVK_HDR=0 DXVK_NO_HDR=1",
                0,
            ),
            (3, false, &new, "DXVK_HDR=0 DXVK_NO_HDR=1", 0),
        ] {
            assert_eq!(
                keys(hdr, scope, r),
                (env.into(), notes),
                "{hdr} {scope} {r:?}"
            )
        }
    }
    #[test]
    fn external_methods() {
        let env = |p: Profile, r: &Runner| {
            let plan = p.plan_for(r).unwrap();
            let list: Vec<_> = plan.env.iter().map(|(k, v)| format!("{k}={v}")).collect();
            list.join(" ")
        };
        let new = ge("GE-Proton11-20");
        let fg = |fg| Profile {
            fg,
            ..Default::default()
        };
        assert_eq!(env(fg(10), &new), "PROTON_USE_OPTISCALER=1");
        let renamed = Profile { proxy: 6, ..fg(10) };
        assert_eq!(
            env(renamed, &new),
            "PROTON_OPTISCALER_NAME=winhttp.dll PROTON_USE_OPTISCALER=1"
        );
        assert_eq!(env(fg(10), &valve("proton-11.0-3")), "");
        assert_eq!(env(fg(5), &new), "LSFGVK_ENV=1 LSFGVK_MULTIPLIER=2");
        let named = Profile {
            lsfg_profile: "Mein Spiel".into(),
            ..fg(5)
        };
        assert_eq!(
            line(&named, &new),
            "LSFGVK_PROFILE=\"Mein Spiel\" %command%"
        );
        assert!(env(fg(9), &new).contains("NVPRESENT_SM86=1"));
        let toggle = Profile {
            sm86_toggle: true,
            ..fg(9)
        };
        let toggle = env(toggle, &new);
        assert!(toggle.contains("NVPRESENT_SM86_TOGGLE=1") && !toggle.contains("SM86=1"));
        assert_eq!(
            env(fg(7), &new),
            "PROTON_NVIDIA_NVCUDA=1 WINEDLLOVERRIDES=dxgi=n,b"
        );
        assert!(
            Profile {
                sl_upgrade: true,
                ..fg(10)
            }
            .plan()
            .is_err()
        );
        assert!(fg(10).mods() && !fg(10).proxy_mod());
    }
    #[test]
    fn upgrade_needs_its_source() {
        let mut p = Profile {
            sl_upgrade: true,
            ..Default::default()
        };
        let new = ge("GE-Proton11-20");
        let plan = p.plan_for(&new).unwrap();
        assert!(plan.env.is_empty() && plan.notes[0].contains("zusammen mit DLSS"));
        p.runtime = 1;
        assert_eq!(p.plan_for(&new).unwrap().env.len(), 3);
        // Without the newer files there is nothing to allow.
        assert!(p.plan_for(&valve("proton-11.0-3")).unwrap().env.is_empty());
    }
    #[test]
    fn older_profiles_load_with_defaults() {
        let old = |nits| serde_json::json!({"schema":2,"hdr":"truehdr","nits":nits});
        for (nits, want) in [(100, 400), (800, 800), (4000, 2000)] {
            let p: Profile = serde_json::from_value(old(nits)).unwrap();
            let want = Profile {
                hdr: 2,
                nits: want,
                ..Default::default()
            };
            assert_eq!(p, want);
            p.plan().unwrap();
        }
    }
    #[test]
    fn inherited_variables_are_joined() {
        let p = Profile {
            hdr: 2,
            fg: 4,
            fps: 60,
            sr: 2,
            ..Default::default()
        };
        let mut remove = Vec::new();
        let env = p.plan().unwrap().merged(
            &|key| {
                let value = match key {
                    "DXVK_CONFIG" => "dxgi.syncInterval=1;",
                    LAYERS => "VK_LAYER_x",
                    DRS => "ngx_dlss_sr_override=off,0x1=2",
                    _ => return None,
                };
                Some(value.into())
            },
            &mut remove,
        );
        assert_eq!(
            env["DXVK_CONFIG"],
            "dxgi.syncInterval=1;dxgi.maxFrameRate=60;d3d9.maxFrameRate=60"
        );
        assert_eq!(env[LAYERS], "VK_LAYER_NVHDRVK_sdr_to_hdr:VK_LAYER_x");
        assert!(env[DRS].ends_with(",0x1=2") && !env[DRS].contains("off"));
        assert!(remove.contains(&"DXVK_FRAME_RATE".into()));
    }
    #[test]
    fn quoting_for_a_shell() {
        assert_eq!(quote("a=b,c:1", ""), "a=b,c:1");
        assert_eq!(quote("$(x) \"`\\", ""), "\"\\$(x) \\\"\\`\\\\\"");
        assert_eq!(quote("a", ":$B"), "\"a:$B\"");
    }
    #[test]
    fn invalid_combination() {
        let mut p = Profile {
            fg: 6,
            sl_upgrade: true,
            ..Default::default()
        };
        assert!(p.plan().is_err());
        p.fg = 0;
        p.runtime = 1;
        p.version = "1;echo".into();
        assert!(p.plan().is_err());
    }
}
