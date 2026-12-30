use crate::{catalog, storage};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    process::Command,
};

pub const PRESETS: [&str; 6] = [
    "Spielstandard",
    "Qualität",
    "Balanced",
    "Performance",
    "Niedrige Latenz",
    "Maximum FPS",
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
pub const FG: [&str; 10] = [
    "Spielstandard",
    "Aus",
    "DLSS FG / MFG",
    "Smooth Motion",
    "Video FG · nv-vfg-vk",
    "Lossless Scaling · lsfg-vk",
    "OptiScaler / OptiFG",
    "DLSS Unlocked",
    "dlssg-open · Ampere",
    "Smooth Motion · SM86",
];
pub const HDR: [&str; 4] = [
    "Spielstandard",
    "Natives HDR · Wayland",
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
pub const PROXY: [&str; 3] = ["dxgi", "version", "winmm"];

pub const SCHEMA: u64 = 2;
type Names = [(&'static str, &'static [&'static str]); 9];
/// Stored names in the order of the lists above. Reordering is safe, renaming breaks saved profiles.
const NAMES: Names = [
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
        ],
    ),
    ("model", &["default", "A", "B", "C", "latest"]),
    ("hdr", &["default", "native", "truehdr", "off"]),
    ("runtime", &["local", "proton_upgrade", "ngx_updater"]),
    ("proxy", &["dxgi", "version", "winmm"]),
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
const ALPHA1: Names = [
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
    pub hdr: usize,
    pub nits: u16,
    pub saturation: i16,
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
    pub hud: bool,
    pub log: bool,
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
            hdr: 0,
            nits: 800,
            saturation: 0,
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
            hud: false,
            log: false,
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
        for (n, (field, names)) in NAMES.iter().enumerate() {
            let Some(raw) = v.get_mut(*field) else {
                continue;
            };
            let name = if schema == 1 {
                raw.as_u64()
                    .and_then(|i| ALPHA1[n].1.get(i as usize).copied())
            } else {
                raw.as_str()
            };
            let index = name
                .and_then(|name| names.iter().position(|k| *k == name))
                .with_context(|| format!("Unbekannter Wert {raw} für „{field}“"))?;
            *raw = index.into();
        }
        let known = Profile::serialize(&Self::default(), serde_json::value::Serializer)?;
        if let Some(field) = v.keys().find(|k| known.get(k.as_str()).is_none()) {
            bail!("Unbekannte Einstellung „{field}“, vermutlich aus einer neueren Version")
        }
        Ok(Profile::deserialize(Value::Object(v))?)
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
    pub env: Env,
    pub wrappers: Vec<String>,
}
impl Plan {
    pub fn preview(&self) -> String {
        self.env
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .chain(self.wrappers.iter().cloned())
            .chain(["%command%".into()])
            .collect::<Vec<_>>()
            .join(" ")
    }
    pub fn command(&self, argv: Vec<std::ffi::OsString>) -> Result<Command> {
        ensure!(!argv.is_empty(), "Spielbefehl fehlt");
        let mut args = self.wrappers.iter().map(Into::into).chain(argv);
        let mut cmd = Command::new(args.next().unwrap());
        cmd.args(args);
        let mut env = self.env.clone();
        if let Some(first) = env.get_mut("VK_INSTANCE_LAYERS")
            && let Ok(old) = std::env::var("VK_INSTANCE_LAYERS")
            && !old.is_empty()
        {
            first.push(':');
            first.push_str(&old)
        }
        if let Some(ours) = env.get_mut("WINEDLLOVERRIDES")
            && let Ok(old) = std::env::var("WINEDLLOVERRIDES")
        {
            *ours = merge_overrides(&old, ours)
        }
        if let Some(overrides) = env.get_mut("DXVK_NVAPI_DRS_SETTINGS") {
            let inherited = std::env::var("DXVK_NVAPI_DRS_SETTINGS").unwrap_or_default();
            let mut keys = Vec::new();
            for setting in overrides.split(',') {
                let key = setting.split('=').next().unwrap();
                keys.push(key.to_owned());
                cmd.env_remove(format!("DXVK_NVAPI_DRS_{key}"));
            }
            for item in inherited.split(',').filter(|v| v.contains('=')) {
                if !keys
                    .iter()
                    .any(|k| item.split('=').next().unwrap().eq_ignore_ascii_case(k))
                {
                    overrides.push(',');
                    overrides.push_str(item)
                }
            }
        }
        cmd.envs(env);
        Ok(cmd)
    }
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
            4 => {
                p.fg = 1;
                p.reflex = true
            }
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
                && self.proxy < PROXY.len(),
            "Unbekannte Profiloption"
        );
        ensure!(
            (33..=100).contains(&self.scale)
                && (2..=6).contains(&self.multiplier)
                && (1..=1000).contains(&self.target)
                && self.fps <= 1000
                && (100..=4000).contains(&self.nits)
                && (-100..=100).contains(&self.saturation),
            "Profilwert außerhalb des Bereichs"
        );
        Ok(())
    }
    pub fn plan(&self) -> Result<Plan> {
        self.validate()?;
        let mut env = Env::new();
        let mut wrappers = vec![];
        let mut drs = Vec::new();
        if self.runtime != 0 {
            ensure!(
                self.dlls.values().all(String::is_empty),
                "Lokale DLL-Auswahl und automatisches Upgrade schließen sich aus"
            )
        }
        if self.runtime == 1 {
            ensure!(
                self.version.len() <= 32
                    && self
                        .version
                        .split('.')
                        .all(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit())),
                "Upgrade-Version muss numerisch sein"
            );
            env.insert("PROTON_DLSS_UPGRADE".into(), self.version.clone());
        }
        ensure!(
            !(self.sl_upgrade && matches!(self.fg, 6 | 7)),
            "Streamline-Upgrade kollidiert mit OptiScaler"
        );
        for (enabled, key) in [
            (self.nvapi, "PROTON_ENABLE_NVAPI"),
            (self.hags, "WINEHAGS"),
            (self.reflex, "DXVK_NVAPI_VKREFLEX"),
            (self.runtime == 2, "PROTON_ENABLE_NGX_UPDATER"),
            (self.sl_upgrade, "PROTON_STREAMLINE_UPGRADE"),
            (self.ser, "DXVK_NVAPI_D3D12_NV_SHADER_EXTN"),
            (
                self.wayland || matches!(self.hdr, 1 | 2),
                "PROTON_ENABLE_WAYLAND",
            ),
            (self.hdr == 3, "DXVK_NO_HDR"),
            (self.log, "PROTON_LOG"),
        ] {
            if enabled {
                env.insert(key.into(), "1".into());
            }
        }
        if self.nvk {
            env.insert(
                "NVK_EXPERIMENTAL".into(),
                if self.nvk_compat {
                    "dlss,dlss_backwards_compat"
                } else {
                    "dlss"
                }
                .into(),
            );
        }
        if self.indicator {
            env.insert(
                "DXVK_NVAPI_SET_NGX_DEBUG_OPTIONS".into(),
                "DLSSIndicator=1024,DLSSGIndicator=2".into(),
            );
        }
        for (key, preset, mode) in [
            ("SR", SR[self.sr], self.mode),
            ("RR", RR[self.rr], self.rr_mode),
        ] {
            if preset != "–" || mode != 3 {
                drs.push(format!("NGX_DLSS_{key}_OVERRIDE=on"));
                if preset != "–" {
                    drs.push(format!(
                        "NGX_DLSS_{key}_OVERRIDE_RENDER_PRESET_SELECTION=render_preset_{preset}"
                    ))
                }
                if mode != 3 {
                    drs.push(format!("NGX_DLSS_{key}_MODE={mode}"));
                }
                if mode == 6 {
                    drs.push(format!(
                        "NGX_DLSS_{key}_OVERRIDE_SCALING_RATIO={}",
                        self.scale
                    ));
                }
            }
        }
        if self.streamline {
            drs.push("SL_DLSS_OVERRIDE=on".into())
        }
        if self.nr {
            drs.extend([
                "NGX_DLSS_NR_OVERRIDE=on".into(),
                "NGX_DLSS_NR_SL_OVERRIDE=on".into(),
                "NGX_DLSS_NR_OVERRIDE_RENDER_PRESET_SELECTION=render_preset_latest".into(),
            ]);
        }
        match self.fg {
            1 => drs.push("NGX_DLSSG_MODE=off".into()),
            2 => {
                drs.push("NGX_DLSS_FG_OVERRIDE=on".into());
                if self.model != 0 {
                    drs.push(format!(
                        "NGX_DLSS_FG_OVERRIDE_RENDER_PRESET_SELECTION=render_preset_{}",
                        FM[self.model]
                    ));
                }
                let extra = self.multiplier - 1;
                if self.dynamic {
                    drs.extend([
                        "NGX_DLSSG_MODE=dynamic".into(),
                        format!("NGX_DLSSG_DYNAMIC_MULTI_FRAME_COUNT_MAX={extra}"),
                        format!("NGX_DLSSG_DYNAMIC_TARGET_FRAME_RATE={}", self.target),
                    ]);
                } else {
                    drs.extend([
                        "NGX_DLSSG_MODE=on".into(),
                        format!("NGX_DLSSG_MULTI_FRAME_COUNT={extra}"),
                    ]);
                }
            }
            3 | 9 => {
                env.insert("NVPRESENT_ENABLE_SMOOTH_MOTION".into(), "1".into());
                if self.fg == 9 {
                    for k in [
                        "NVPRESENT_SM86",
                        "NVPRESENT_QUEUE_FAMILY",
                        "DISABLE_LAYER_NV_PRESENT_1",
                    ] {
                        env.insert(k.into(), "1".into());
                    }
                }
            }
            4 => {
                ensure!(self.multiplier <= 4, "VFG unterstützt höchstens 4×");
                env.insert("NV_VFG_VK".into(), "1".into());
                env.insert("NV_VFG_VK_MULTIPLIER".into(), self.multiplier.to_string());
            }
            5 => {
                env.insert("LSFGVK_ENV".into(), "1".into());
                env.insert("LSFGVK_MULTIPLIER".into(), self.multiplier.to_string());
            }
            6 | 7 => {
                env.insert(
                    "WINEDLLOVERRIDES".into(),
                    format!("{}=n,b", PROXY[self.proxy]),
                );
            }
            8 => {
                env.insert("DXVK_NVAPI_GPU_ARCH".into(), "AD100".into());
                env.insert("NVCUDA_LITE_CC".into(), "8.9".into());
                env.insert("DXVK_NVAPI_CUBIN_RETARGET_SM".into(), "86".into());
            }
            _ => {}
        }
        if self.hdr == 2 {
            if self.fg == 4 {
                env.insert(
                    "VK_INSTANCE_LAYERS".into(),
                    "VK_LAYER_NVHDRVK_sdr_to_hdr".into(),
                );
            } else {
                env.insert("NV_HDR_VK".into(), "1".into());
            }
            env.insert("NV_HDR_VK_PEAK_NITS".into(), self.nits.to_string());
            env.insert("NV_HDR_VK_SATURATION".into(), self.saturation.to_string());
        }
        if !drs.is_empty() {
            env.insert("DXVK_NVAPI_DRS_SETTINGS".into(), drs.join(","));
        }
        if self.fps > 0 {
            env.insert("DXVK_FRAME_RATE".into(), self.fps.to_string());
            env.insert("VKD3D_FRAME_RATE".into(), self.fps.to_string());
        }
        if self.gamemode {
            wrappers.push("gamemoderun".into())
        }
        if self.gamescope {
            wrappers.push("gamescope".into());
            if matches!(self.hdr, 1 | 2) {
                wrappers.push("--hdr-enabled".into());
            }
            if self.hud {
                wrappers.push("--mangoapp".into())
            }
            wrappers.push("--".into())
        } else if self.hud {
            wrappers.push("mangohud".into())
        }
        Ok(Plan { env, wrappers })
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
        ];
        for ((field, names), len) in NAMES.iter().zip(lengths) {
            let unique: std::collections::BTreeSet<_> = names.iter().collect();
            assert_eq!((names.len(), unique.len()), (len, len), "{field}");
            let old = ALPHA1.iter().find(|o| o.0 == *field).unwrap();
            assert!(old.1.iter().all(|n| names.contains(n)), "{field}");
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
            ..Default::default()
        };
        let v = serde_json::to_value(&p).unwrap();
        assert_eq!(v["schema"], 2);
        assert_eq!(v["sr"], "K");
        assert_eq!(v["fg"], "smooth_motion_sm86");
        assert_eq!(v["rr_mode"], "default");
        assert_eq!(serde_json::from_value::<Profile>(v).unwrap(), p);
        let old = serde_json::json!({"sr":2,"fg":9,"hdr":3,"mode":1,"proxy":2});
        assert_eq!(serde_json::from_value::<Profile>(old).unwrap(), p);
    }
    #[test]
    fn unknown_values_are_refused_instead_of_replaced() {
        for v in [
            serde_json::json!({"schema":2,"sr":"Z"}),
            serde_json::json!({"schema":2,"sr":2}),
            serde_json::json!({"schema":2,"vfg_quality":"high"}),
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
