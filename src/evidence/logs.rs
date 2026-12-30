//! Parsers for the logs. Only line formats that were read in the upstream sources are used.
use chrono::{Local, NaiveDateTime, TimeZone, Utc};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Confidence {
    /// Cannot be assigned to this game with certainty.
    Unclear,
    /// The component knows the value. Nothing shows that it was used.
    Loaded,
    /// The component says that it applied the value or handed it out.
    Applied,
    /// The component reports a result, for example generated frames.
    Observed,
}

/// What a finding says, in a form that can be compared with a requested option.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fact {
    /// Driver setting by id. `asked` means that the game or DLSS got this value.
    Drs {
        id: u32,
        value: u32,
        asked: bool,
    },
    /// The game or DLSS asked for this setting and got nothing.
    DrsRefused(u32),
    /// The complete list of settings that DXVK-NVAPI took over.
    DrsList(Vec<u32>),
    /// A value, by the name of the variable that requests it.
    Value(&'static str, String),
    /// A function, by the name of the variable that switches it on.
    Switch(&'static str, bool),
    /// The function is there, but nothing shows that it worked.
    Partly(&'static str),
    Info,
}

#[derive(Clone, Debug)]
pub struct Finding {
    pub fact: Fact,
    pub what: String,
    pub value: String,
    pub source: PathBuf,
    /// Seconds since 1970.
    pub time: Option<i64>,
    pub confidence: Confidence,
}

// DXVK-NVAPI: jp7677/dxvk-nvapi 1e0dc821, the lines used are the same in v0.9.0 to v0.9.3.
//   src/util/util_log.cpp: "---------- 2026-12-30 14:03:11 ----------" in local time, then
//     "<seconds>.<ms>:<pid>:<tid>:info:nvapi64:<message>"
//   src/nvapi.cpp: "DXVK-NVAPI <version> NVAPI <compiler ...> (<game.exe>)"
//   src/nvapi/nvapi_adapter.cpp: "NvAPI Device: <name> (<major>.<minor>.<patch>)"
//   src/nvapi_drs.cpp: "Applying the following DRS settings ... (<n> total):", then n lines
//     "    0x<id>/<description> = 0x<value>", and for every request
//     "<-NvAPI_DRS_GetSetting (0x<id>/<description> = 0x<value>): OK" or "...): Setting not found"
//   src/util/util_ngx_debug.h: "Set <name> in registry to 0x<value>"
//   src/util/util_env.cpp: "GPU Architecture overriden to <arch> via DXVK_NVAPI_GPU_ARCH, ..."
//   src/nvapi/nvapi_vulkan_low_latency_device.cpp: "... Vulkan Low-Latency with VkNvLowLatency2 ..."
// The architecture that DXVK-NVAPI detects on its own is not logged.
pub fn nvapi(parts: &[String], source: &Path, since: i64) -> Vec<Finding> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    // Set once a program started to write after the run began. The file only grows at the end.
    let mut time = None;
    for part in parts {
        // Lists of settings that are being read, by process and thread.
        let mut lists: BTreeMap<String, (usize, Vec<u32>)> = BTreeMap::new();
        for line in part.lines() {
            if let Some(date) = line
                .strip_prefix("---------- ")
                .and_then(|l| l.strip_suffix(" ----------"))
            {
                time = date_time(date)
                    .and_then(|d| Local.from_local_datetime(&d).earliest())
                    .map(|d| d.timestamp())
                    .filter(|t| *t >= since);
                continue;
            }
            let mut fields = line.splitn(6, ':');
            let (Some(_), Some(pid), Some(tid), Some("info"), Some("nvapi64" | "nvapi"), Some(msg)) = (
                fields.next(),
                fields.next(),
                fields.next(),
                fields.next(),
                fields.next(),
                fields.next(),
            ) else {
                continue;
            };
            if time.is_none() {
                continue;
            }
            let mut add = |fact: Fact, what: &str, value: String, confidence| {
                if seen.insert((fact.clone(), what.to_owned(), value.clone())) {
                    out.push(Finding {
                        fact,
                        what: what.into(),
                        value,
                        source: source.into(),
                        time,
                        confidence,
                    });
                }
            };
            let thread = format!("{pid}:{tid}");
            if let Some(entry) = msg.strip_prefix("    0x") {
                let Some((count, ids)) = lists.get_mut(&thread) else {
                    continue;
                };
                let Some((id, value)) = setting(entry) else {
                    lists.remove(&thread);
                    continue;
                };
                ids.push(id);
                let complete = (ids.len() == *count).then(|| ids.clone());
                let fact = Fact::Drs {
                    id,
                    value,
                    asked: false,
                };
                add(fact, &name(id), text(id, value), Confidence::Loaded);
                if let Some(ids) = complete {
                    lists.remove(&thread);
                    let count = ids.len().to_string();
                    let what = "Geladene Treibervorgaben";
                    add(Fact::DrsList(ids), what, count, Confidence::Loaded);
                }
                continue;
            }
            if let Some(count) = msg
                .strip_prefix(
                    "Applying the following DRS settings when requested by the application (",
                )
                .and_then(|m| m.strip_suffix(" total):"))
                .and_then(|n| n.parse().ok())
            {
                lists.insert(thread, (count, vec![]));
            } else if let Some(m) = msg.strip_prefix("<-NvAPI_DRS_GetSetting (0x") {
                if let Some((id, value)) = m.strip_suffix("): OK").and_then(setting) {
                    let fact = Fact::Drs {
                        id,
                        value,
                        asked: true,
                    };
                    add(fact, &name(id), text(id, value), Confidence::Applied);
                } else if let Some(id) = m
                    .strip_suffix("): Setting not found")
                    .and_then(|m| hex(m.split_once('/')?.0))
                    // Games ask for many settings that no profile can request.
                    .filter(|id| DRS.iter().any(|d| d.1 == *id))
                {
                    let value = "abgefragt, keine Vorgabe vorhanden".into();
                    add(Fact::DrsRefused(id), &name(id), value, Confidence::Applied);
                }
            } else if let Some((name, version)) = msg
                .strip_prefix("NvAPI Device: ")
                .and_then(|m| m.strip_suffix(')')?.rsplit_once(" ("))
            {
                add(Fact::Info, "Grafikkarte", name.into(), Confidence::Applied);
                // DXVK-NVAPI reports 999.99 for Mesa's driver because games reject its real version.
                let version = if version.starts_with("999.99.") {
                    "Mesa NVK, Version wird nicht gemeldet".into()
                } else {
                    driver(version)
                };
                add(Fact::Info, "Treiber", version, Confidence::Applied);
            } else if let Some((version, exe)) = msg
                .strip_prefix("DXVK-NVAPI ")
                .and_then(|m| m.split_once(" NVAPI "))
                .and_then(|(v, m)| Some((v, m.strip_suffix(')')?.split_once(" (")?.1)))
            {
                let value = format!("{version} in {exe}");
                add(Fact::Info, "DXVK-NVAPI", value, Confidence::Applied);
            } else if let Some((name, value)) = msg
                .strip_prefix("Set ")
                .and_then(|m| m.split_once(" in registry to 0x"))
                && let Some(name) = indicator(name)
                && let Some(value) = hex(value)
            {
                let shown = if value == 0 { "aus" } else { "an" };
                let fact = Fact::Value(name, value.to_string());
                add(
                    fact,
                    indicator_title(name),
                    shown.into(),
                    Confidence::Applied,
                );
            } else if let Some(name) = msg
                .strip_prefix("Failed to set ")
                .and_then(|m| m.strip_suffix(" registry key"))
                .and_then(indicator)
            {
                let value = "Eintrag fehlgeschlagen".to_owned();
                let fact = Fact::Value(name, value.clone());
                add(fact, indicator_title(name), value, Confidence::Applied);
            } else if let Some((arch, _)) = msg
                .strip_prefix("GPU Architecture overriden to ")
                .and_then(|m| m.split_once(" via DXVK_NVAPI_GPU_ARCH"))
            {
                let fact = Fact::Value("DXVK_NVAPI_GPU_ARCH", arch.into());
                let what = "Vorgetäuschte Architektur";
                add(fact, what, arch.into(), Confidence::Applied);
            } else if msg.contains("Vulkan Low-Latency with ") {
                let ready = msg.starts_with("Successfully initialized");
                let (on, value) = if msg.contains("VkFakeReflex") && ready {
                    (false, "nur vorgetäuscht, Latenz unverändert")
                } else if msg.contains("VkNvLowLatency2") && ready {
                    (true, "Layer gefunden und eingerichtet")
                } else if msg.contains("VkNvLowLatency2") && msg.ends_with("layer is not present") {
                    (false, "Layer nicht gefunden")
                } else {
                    continue;
                };
                let fact = Fact::Switch("DXVK_NVAPI_VKREFLEX", on);
                add(fact, "Reflex für Vulkan", value.into(), Confidence::Applied);
            }
        }
    }
    out
}
/// `<id>/<description> = 0x<value>`, the description is free text.
fn setting(entry: &str) -> Option<(u32, u32)> {
    let (id, rest) = entry.split_once('/')?;
    Some((hex(id)?, hex(rest.rsplit_once(" = 0x")?.1)?))
}
fn hex(text: &str) -> Option<u32> {
    u32::from_str_radix(text, 16).ok()
}
fn date_time(text: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S").ok()
}
/// NVIDIA writes the last number with two digits: 620.73.04.
fn driver(version: &str) -> String {
    let parts: Vec<_> = version.split('.').map(|p| format!("{p:0>2}")).collect();
    parts.join(".").trim_end_matches(".00").into()
}
fn indicator_title(name: &str) -> &'static str {
    match name {
        "ShowDlssIndicator" => "DLSS-Anzeige",
        _ => "Frame-Generation-Anzeige",
    }
}
/// Names that `DXVK_NVAPI_SET_NGX_DEBUG_OPTIONS` accepts and the registry value behind them.
pub fn indicator(name: &str) -> Option<&'static str> {
    match name {
        "DLSSIndicator" | "ShowDlssIndicator" => Some("ShowDlssIndicator"),
        "DLSSGIndicator" | "DLSSG_IndicatorText" => Some("DLSSG_IndicatorText"),
        _ => None,
    }
}

// Ids and values: NVIDIA/nvapi 51e5aae4, NvApiDriverSettings.h.
const DRS: [(&str, u32, &str); 18] = [
    (
        "NGX_DLSS_SR_OVERRIDE",
        0x10e41e01,
        "Super Resolution, Vorgaben",
    ),
    ("NGX_DLSS_SR_MODE", 0x10afb768, "Super Resolution, Modus"),
    (
        "NGX_DLSS_SR_OVERRIDE_RENDER_PRESET_SELECTION",
        0x10e41df3,
        "Super Resolution, Modell",
    ),
    (
        "NGX_DLSS_SR_OVERRIDE_SCALING_RATIO",
        0x10e41df5,
        "Super Resolution, Skalierung",
    ),
    (
        "NGX_DLSS_RR_OVERRIDE",
        0x10e41e02,
        "Ray Reconstruction, Vorgaben",
    ),
    ("NGX_DLSS_RR_MODE", 0x10bd9423, "Ray Reconstruction, Modus"),
    (
        "NGX_DLSS_RR_OVERRIDE_RENDER_PRESET_SELECTION",
        0x10e41df7,
        "Ray Reconstruction, Modell",
    ),
    (
        "NGX_DLSS_RR_OVERRIDE_SCALING_RATIO",
        0x10c7d4a2,
        "Ray Reconstruction, Skalierung",
    ),
    (
        "NGX_DLSS_FG_OVERRIDE",
        0x10e41e03,
        "Frame Generation, Vorgaben",
    ),
    (
        "NGX_DLSS_FG_OVERRIDE_RENDER_PRESET_SELECTION",
        0x10e41df1,
        "Frame Generation, Modell",
    ),
    ("NGX_DLSSG_MODE", 0x10308298, "Frame Generation, Modus"),
    (
        "NGX_DLSSG_MULTI_FRAME_COUNT",
        0x104d6667,
        "Frame Generation, zusätzliche Bilder",
    ),
    (
        "NGX_DLSSG_DYNAMIC_MULTI_FRAME_COUNT_MAX",
        0x10562d0f,
        "Frame Generation, höchstens zusätzliche Bilder",
    ),
    (
        "NGX_DLSSG_DYNAMIC_TARGET_FRAME_RATE",
        0x10cf4125,
        "Frame Generation, Ziel-FPS",
    ),
    (
        "NGX_DLSS_NR_OVERRIDE",
        0x10e41e04,
        "Neural Rendering, Vorgaben",
    ),
    (
        "NGX_DLSS_NR_OVERRIDE_RENDER_PRESET_SELECTION",
        0x10e41df8,
        "Neural Rendering, Modell",
    ),
    (
        "NGX_DLSS_NR_SL_OVERRIDE",
        0x10e41e05,
        "Neural Rendering über Streamline",
    ),
    ("SL_DLSS_OVERRIDE", 0x10e41e06, "Streamline, Vorgaben"),
];
const LATEST: u32 = 0x00ff_ffff;
const FG_MODE: u32 = 0x10308298;
const TARGET: u32 = 0x10cf4125;
const TARGET_AUTO: u32 = 0x0100_0000;
const FG_MODES: [&str; 5] = ["disabled", "off", "on", "auto", "dynamic"];

pub fn name(id: u32) -> String {
    DRS.iter()
        .find(|d| d.1 == id)
        .map_or_else(|| format!("Treibervorgabe 0x{id:x}"), |d| d.2.into())
}
/// Id and number of a setting as `DXVK_NVAPI_DRS_SETTINGS` names it. Both may also be numbers.
pub fn drs(key: &str, value: &str) -> Option<(u32, u32)> {
    let id = match DRS.iter().find(|d| d.0.eq_ignore_ascii_case(key)) {
        Some(d) => d.1,
        None => number(key)?,
    };
    let value = value.to_ascii_lowercase();
    let number = if let Some(preset) = value.strip_prefix("render_preset_") {
        match preset.as_bytes() {
            b"latest" => LATEST,
            [letter @ b'a'..=b'z'] => (letter - b'a' + 1).into(),
            _ => return None,
        }
    } else if id == FG_MODE
        && let Some(mode) = FG_MODES.iter().position(|m| *m == value)
    {
        mode as u32
    } else {
        match value.as_str() {
            "off" => 0,
            "on" => 1,
            "auto" if id == TARGET => TARGET_AUTO,
            digits => self::number(digits)?,
        }
    };
    Some((id, number))
}
/// As `parsedword` in src/util/util_string.cpp of DXVK-NVAPI reads it.
fn number(text: &str) -> Option<u32> {
    match text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        Some(digits) => hex(digits),
        None => text.parse().ok(),
    }
}
pub fn text(id: u32, value: u32) -> String {
    let Some((key, _, _)) = DRS.iter().find(|d| d.1 == id) else {
        return value.to_string();
    };
    if key.ends_with("PRESET_SELECTION") {
        return match value {
            0 => "aus".into(),
            LATEST => "neuestes".into(),
            1..=26 => char::from(b'A' + value as u8 - 1).to_string(),
            _ => value.to_string(),
        };
    }
    if id == FG_MODE {
        let names = ["keine Vorgabe", "aus", "an", "automatisch", "dynamisch"];
        return names
            .get(value as usize)
            .map_or(value.to_string(), |n| n.to_string());
    }
    if key.ends_with("_MODE") {
        return crate::profile::MODES
            .get(value as usize)
            .map_or(value.to_string(), |n| n.to_string());
    }
    match value {
        TARGET_AUTO if id == TARGET => "automatisch".into(),
        1..=5 if key.contains("MULTI_FRAME_COUNT") => format!("{value} (Faktor {}×)", value + 1),
        _ if key.ends_with("RATIO") => format!("{value} %"),
        0 if key.ends_with("OVERRIDE") => "aus".into(),
        1 if key.ends_with("OVERRIDE") => "an".into(),
        _ => value.to_string(),
    }
}

/// How one of the two layers writes its log. Both share the format of a line.
pub struct Layer {
    /// Also the folder below `$XDG_STATE_HOME`.
    pub name: &'static str,
    pub switch: &'static str,
    /// Name of its test on the page "System".
    pub label: &'static str,
    prefix: &'static str,
    done: &'static str,
    refused: &'static str,
    /// Names in the "settings:" line and the variables behind them.
    values: &'static [(&'static str, &'static str, &'static str)],
}
// adds39939/nv-vfg-vk 5c6ec185 and adds39939/nv-hdr-vk 8902f146.
//   src/*.Layer/LayerLog.cs and src/*.Core/Diagnostics/LogBuffer.cs:
//     "nvvfg[<pid>] [<seconds since boot>.<µs>] info  <message>", the level is padded to six bytes
//   src/*.Layer/LayerRuntime.cs, first lines of a process:
//     "nv-vfg-vk <version> in <game.exe> (steam:<id> | no Steam app id), 2026-12-30 13:03:11 UTC"
//     "settings: enabled=on multiplier=2 quality=medium ..." or "settings: enabled=on peak_nits=800 ..."
//   src/*.Core/Diagnostics/LayerLogReport.cs, read back by the projects' own "doctor":
//     "device 1 swapchain 2: <size format colour space> with frame generation (...)" or
//     "... without frame generation, reason=<code>: ...", for HDR "... converted to HDR10 (...)" or
//     "... left as it is, reason=<code>: ..."
//   nv-vfg-vk src/NvVfgVk.Layer/SwapchainHooks.cs: "device 1 swapchain 2 destroyed: frames_generated=<n> ..."
//   nv-hdr-vk src/NvHdrVk.Layer/SwapchainHooks.cs and DeviceTables.cs:
//     "device 1 swapchain 2: converted by TrueHDR from present <n>", and if there is no TrueHDR
//     "device 1: ...: SDR is shown inside HDR as it is" or "... SDR is shown inside HDR instead"
pub const VFG: Layer = Layer {
    name: "nv-vfg-vk",
    switch: "NV_VFG_VK",
    label: "VFG",
    prefix: "nvvfg[",
    done: " with frame generation",
    refused: " without frame generation, reason=",
    values: &[
        ("multiplier", "NV_VFG_VK_MULTIPLIER", "Video FG, Faktor"),
        ("quality", "NV_VFG_VK_QUALITY", "Video FG, Qualität"),
    ],
};
pub const HDR: Layer = Layer {
    name: "nv-hdr-vk",
    switch: "NV_HDR_VK",
    label: "TrueHDR",
    prefix: "nvhdr[",
    done: " converted to HDR10",
    refused: " left as it is, reason=",
    values: &[
        (
            "peak_nits",
            "NV_HDR_VK_PEAK_NITS",
            "TrueHDR, Spitzenhelligkeit",
        ),
        ("saturation", "NV_HDR_VK_SATURATION", "TrueHDR, Sättigung"),
        ("contrast", "NV_HDR_VK_CONTRAST", "TrueHDR, Kontrast"),
        (
            "middle_grey",
            "NV_HDR_VK_MIDDLE_GREY",
            "TrueHDR, Mittelgrau",
        ),
    ],
};

/// The part of a shared log that can belong to a run.
pub struct Window<'a> {
    pub since: i64,
    pub until: Option<i64>,
    pub steam: Option<&'a str>,
    pub programs: &'a [String],
}
impl Window<'_> {
    /// `Some(false)` for another game, `None` if the log does not tell.
    fn owns(&self, game: &str, steam: Option<&str>) -> Option<bool> {
        if let (Some(own), Some(steam)) = (self.steam, steam) {
            return Some(own == steam);
        }
        self.programs
            .iter()
            .any(|p| p.eq_ignore_ascii_case(game))
            .then_some(true)
    }
}

/// One process that had the layer loaded.
#[derive(Default)]
struct Process {
    game: String,
    owned: Option<bool>,
    /// Date minus the clock used for the lines, to date the lines that follow.
    offset: f64,
    start: i64,
    enabled: Option<bool>,
    values: Vec<(&'static str, &'static str, String)>,
    done: Vec<(String, i64)>,
    refused: Vec<(String, i64)>,
    destroyed: usize,
    frames: u64,
    truehdr: Option<i64>,
    no_truehdr: Option<i64>,
}

pub fn layer(log: &str, source: &Path, layer: &Layer, window: &Window) -> Vec<Finding> {
    let mut open: BTreeMap<u32, Process> = BTreeMap::new();
    let mut all = Vec::new();
    for line in log.lines() {
        let Some((pid, clock, msg)) = layer_line(line, layer.prefix) else {
            continue;
        };
        if let Some((game, steam, start)) = first_line(msg, layer.name) {
            // The same process id again is a new process.
            all.extend(open.remove(&pid));
            if start >= window.since && window.until.is_none_or(|end| start < end) {
                let process = Process {
                    owned: window.owns(game, steam),
                    game: game.into(),
                    offset: start as f64 - clock,
                    start,
                    ..Default::default()
                };
                open.insert(pid, process);
            }
            continue;
        }
        // Without its first line a process has no date and no name.
        let Some(process) = open.get_mut(&pid) else {
            continue;
        };
        let time = (process.offset + clock) as i64;
        if let Some(settings) = msg.strip_prefix("settings: ") {
            for (key, value) in settings.split(' ').filter_map(|s| s.split_once('=')) {
                if key == "enabled" {
                    process.enabled = Some(value == "on");
                } else if let Some((_, var, what)) = layer.values.iter().find(|v| v.0 == key) {
                    process.values.push((var, what, value.into()));
                }
            }
            continue;
        }
        let Some(rest) = msg.strip_prefix("device ") else {
            continue;
        };
        if let Some((_, stats)) = rest.split_once(" destroyed: ") {
            if let Some(n) = stats
                .split(' ')
                .find_map(|s| s.strip_prefix("frames_generated="))
                .and_then(|n| n.parse::<u64>().ok())
            {
                process.destroyed += 1;
                process.frames = process.frames.saturating_add(n);
            }
        } else if rest.contains("SDR is shown inside HDR as it is")
            || rest.contains("SDR is shown inside HDR instead")
        {
            process.no_truehdr = Some(time);
        } else if let Some((_, said)) = rest
            .split_once(" swapchain ")
            .and_then(|(_, m)| m.split_once(": "))
        {
            if said.starts_with("converted by TrueHDR from present ") {
                process.truehdr = Some(process.truehdr.unwrap_or(time));
            } else if let Some((_, code)) = said.split_once(layer.refused) {
                let code = code.split([':', ' ']).next().unwrap_or_default();
                process.refused.push((code.into(), time));
            } else if let Some((request, _)) = said.split_once(layer.done) {
                let size = request.split(' ').next().unwrap_or_default();
                process.done.push((size.into(), time));
            }
        }
    }
    all.extend(open.into_values());
    let mut out = Vec::new();
    for process in all.into_iter().filter(|p| p.owned != Some(false)) {
        report(process, layer, source, &mut out);
    }
    out
}
fn layer_line<'a>(line: &'a str, prefix: &str) -> Option<(u32, f64, &'a str)> {
    let (pid, rest) = line.strip_prefix(prefix)?.split_once("] [")?;
    let (clock, rest) = rest.split_once("] ")?;
    let clock = clock.parse::<f64>().ok().filter(|c| c.is_finite())?;
    // "info  ", "warn  ", "error "
    Some((pid.parse().ok()?, clock, rest.get(6..)?))
}
fn first_line<'a>(msg: &'a str, name: &str) -> Option<(&'a str, Option<&'a str>, i64)> {
    let rest = msg.strip_prefix(name)?.strip_prefix(' ')?;
    let (_, rest) = rest.split_once(" in ")?;
    let (game, rest) = rest.rsplit_once(" (")?;
    let (steam, date) = rest.split_once("), ")?;
    let start = date_time(date.strip_suffix(" UTC")?)?;
    Some((
        game,
        steam.strip_prefix("steam:"),
        Utc.from_utc_datetime(&start).timestamp(),
    ))
}
fn report(p: Process, layer: &Layer, source: &Path, out: &mut Vec<Finding>) {
    let clear = p.owned.is_some();
    let mut add = |fact, what: &str, value: String, time, confidence| {
        out.push(Finding {
            fact,
            what: what.into(),
            value,
            source: source.into(),
            time: Some(time),
            confidence: if clear {
                confidence
            } else {
                Confidence::Unclear
            },
        });
    };
    for (var, what, value) in p.values {
        let fact = Fact::Value(var, value.clone());
        add(fact, what, shown(&value), p.start, Confidence::Applied);
    }
    let on = Fact::Switch(layer.switch, true);
    let off = Fact::Switch(layer.switch, false);
    let partly = Fact::Partly(layer.switch);
    let (applied, observed) = (Confidence::Applied, Confidence::Observed);
    let refused = p.refused.last().cloned();
    let disabled = p.enabled == Some(false);
    let (fact, value, time, confidence) = if layer.switch == VFG.switch {
        match (p.done.last(), refused) {
            _ if p.frames > 0 => {
                let time = p.done.first().map_or(p.start, |d| d.1);
                let value = format!("{} Zwischenbilder erzeugt", p.frames);
                (on, value, time, observed)
            }
            (Some((_, time)), _) if disabled => (
                off,
                "in den Einstellungen des Layers aus".into(),
                *time,
                applied,
            ),
            (Some((_, time)), _) if p.destroyed >= p.done.len() => {
                let value = "eingerichtet, aber keine Zwischenbilder erzeugt";
                (off, value.into(), *time, observed)
            }
            (Some((size, time)), _) => (on, format!("für {size} eingerichtet"), *time, applied),
            (None, Some((code, time))) => (off, refusal(&code), time, applied),
            (None, None) => (partly, LOADED.into(), p.start, applied),
        }
    } else {
        match (p.truehdr, p.no_truehdr, p.done.last(), refused) {
            (Some(time), ..) => (on, "SDR-Bilder umgerechnet".into(), time, observed),
            (_, Some(time), ..) => {
                let value = "TrueHDR nicht verfügbar, SDR unverändert in HDR gezeigt";
                (off, value.into(), time, applied)
            }
            (_, _, Some((_, time)), _) if disabled => (
                off,
                "in den Einstellungen des Layers aus".into(),
                *time,
                applied,
            ),
            (_, _, Some((_, time)), _) => {
                let value = "HDR10-Ausgabe eingerichtet, Umrechnung durch TrueHDR nicht belegt";
                (partly, value.into(), *time, applied)
            }
            (_, _, None, Some((code, time))) => (off, refusal(&code), time, applied),
            (_, _, None, None) => (partly, LOADED.into(), p.start, applied),
        }
    };
    let what = format!("{} in {}", layer.name, p.game);
    add(fact, &what, value, time, confidence);
}
/// The names the profile page uses for the quality of Video FG. Everything else stays as it is.
pub fn shown(value: &str) -> String {
    match value {
        "low" => "Niedrig",
        "medium" => "Mittel",
        "high" => "Hoch",
        _ => value,
    }
    .into()
}
const LOADED: &str = "Layer geladen, keine Bildausgabe protokolliert";

/// Codes from VfgRefusal.cs and ConversionRefusal.cs. Unknown ones are shown as they are.
fn refusal(code: &str) -> String {
    let reason = match code {
        "no-sdk" => "NVIDIA-SDK nicht gefunden",
        "sdk-failed" => "NVIDIA-SDK ließ sich nicht starten",
        "setup-failed" => "Einrichtung fehlgeschlagen",
        "no-device-support" => "Grafikkarte oder Treiber ungeeignet",
        "unsupported-format" | "not-an-sdr-format" => "Bildformat nicht unterstützt",
        "hdr" => "HDR-Format nicht unterstützt",
        "game-is-hdr" => "Spiel gibt selbst HDR aus",
        "no-hdr-format" => "Bildschirmausgabe bietet kein HDR10 an",
        "pass-through" => "Layer auf Durchreichen gestellt",
        "not-implemented" => "in dieser Fassung des Layers nicht enthalten",
        _ => return format!("abgelehnt ({code})"),
    };
    format!("abgelehnt, {reason} ({code})")
}
