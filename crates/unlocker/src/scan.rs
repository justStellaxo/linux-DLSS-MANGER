//! Turns [`Sources`] into a [`Report`]. Reads files, runs nothing.

use crate::klog::{self, EventKind, Log, Outcome};
use crate::pci::{Generation, NVIDIA, chip_of, device_name, normalize_pci};
use crate::report::*;
use crate::sources::Sources;
use crate::targets::{self, Targets};
use crate::upstream::{GPU_UNLOCK_BROKEN_FROM_KERNEL, Unlocker};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

const MAX_FILE: u64 = 8 << 20;
const MODULES: &[&str] = &[
    "nvidia",
    "nvidia_drm",
    "nvidia_rs",
    "nvidia_rs_drm",
    "nvidia_rs_modeset",
    "nouveau",
    "nova_core",
    "nova_drm",
    "gpu_unlock",
    "turing_unlock",
];
/// BAR1 without resizing.
const SMALL_BAR: u64 = 256 << 20;

/// Regular files only, so a pipe or device in the tree cannot block the scan.
pub(crate) fn read(path: impl AsRef<Path>) -> Option<String> {
    let path = path.as_ref();
    if !fs::metadata(path).ok()?.is_file() {
        return None;
    }
    let mut raw = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(MAX_FILE)
        .read_to_end(&mut raw)
        .ok()?;
    Some(String::from_utf8_lossy(&raw).trim().to_owned())
}

fn entries(dir: impl AsRef<Path>) -> Vec<PathBuf> {
    let mut list: Vec<_> = fs::read_dir(dir)
        .map(|d| d.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    list.sort();
    list
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn link_name(path: PathBuf) -> Option<String> {
    fs::read_link(path)
        .ok()
        .map(|p| file_name(&p))
        .filter(|n| !n.is_empty())
}

/// Evidence text without terminal codes, control characters and excess length.
pub(crate) fn clean(text: &str) -> String {
    clean_to(text, 300)
}

fn clean_to(text: &str, limit: usize) -> String {
    strip_ansi(text)
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(limit)
        .collect::<String>()
        .trim()
        .to_owned()
}

pub(crate) fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            out.push(c);
        } else if chars.next_if_eq(&'[').is_some() {
            // Parameters end at the first byte from '@' to '~'.
            for c in chars.by_ref() {
                if ('@'..='~').contains(&c) {
                    break;
                }
            }
        } else {
            chars.next();
        }
    }
    out
}

fn hex(text: &str) -> Option<u64> {
    let text = text.trim();
    u64::from_str_radix(text.strip_prefix("0x").unwrap_or(text), 16).ok()
}

fn switched_on(value: &str) -> bool {
    match value.trim() {
        "Y" | "y" => true,
        "N" | "n" | "" => false,
        v => v
            .strip_prefix("0x")
            .map_or_else(|| v.parse().ok(), |h| u64::from_str_radix(h, 16).ok())
            .is_some_and(|v: u64| v != 0),
    }
}

fn display_devices(sys: &Path) -> Vec<PathBuf> {
    entries(sys.join("bus/pci/devices"))
        .into_iter()
        .filter(|d| read(d.join("class")).is_some_and(|c| c.starts_with("0x03")))
        .collect()
}

fn asleep(device: &Path) -> bool {
    read(device.join("power/runtime_status")).is_some_and(|s| s == "suspended")
}

pub(crate) fn any_nvidia_card_asleep(sys: &Path) -> bool {
    display_devices(sys)
        .iter()
        .any(|d| read(d.join("vendor")).as_deref() == Some("0x10de") && asleep(d))
}

pub(crate) struct SmiCard {
    pub index: u32,
    pub name: String,
    pub driver: String,
    pub memory: Option<u64>,
}

/// Keyed by normalized address. The index only serves to read the P2P matrix
/// that comes from the same tool.
fn smi_cards(text: &str) -> BTreeMap<String, SmiCard> {
    text.lines()
        .filter_map(|line| {
            let (index, rest) = line.split_once(',')?;
            let (pci, rest) = rest.split_once(',')?;
            let (rest, memory) = rest.rsplit_once(',')?;
            let (name, driver) = rest.rsplit_once(',')?;
            let mib = memory.trim().trim_end_matches("MiB").trim().parse::<u64>();
            Some((
                normalize_pci(pci)?,
                SmiCard {
                    index: index.trim().parse().ok()?,
                    name: clean(name),
                    driver: clean(driver),
                    memory: mib.ok().and_then(|m| m.checked_mul(1 << 20)),
                },
            ))
        })
        .collect()
}

/// What is known about one unlock module on this machine.
struct ModuleView {
    unlocker: Unlocker,
    loaded: bool,
    built: bool,
    source: bool,
    /// `None`: the module is loaded, but the parameter cannot be read.
    parameter: Option<Targets>,
    command_line: Targets,
    /// The last value in boot files wins, as on the kernel command line.
    next_boot: Targets,
}

impl ModuleView {
    /// In effect for this boot. The parameter is what the module really got.
    fn now(&self) -> Option<&Targets> {
        if self.loaded {
            self.parameter.as_ref()
        } else {
            Some(&self.command_line)
        }
    }

    fn requests(&self, card: &Card) -> bool {
        self.requests_now(card) || self.next_boot.names(self.unlocker, &card.pci, card.device)
    }

    fn requests_now(&self, card: &Card) -> bool {
        self.now()
            .is_some_and(|t| t.names(self.unlocker, &card.pci, card.device))
    }
}

pub(crate) struct Context<'a> {
    pub sources: &'a Sources,
    pub host: Host,
    log: Log,
    views: Vec<ModuleView>,
    pub smi: BTreeMap<String, SmiCard>,
    dracut: bool,
}

pub fn scan(sources: &Sources) -> Report {
    let smi = smi_cards(&strip_ansi(
        sources.smi_query.as_deref().unwrap_or_default(),
    ));
    let mut context = context(sources, smi);
    let mut cards = cards(&context);
    context.host.iommu = iommu(sources, &cards);
    context.host.invalid_targets = invalid_targets(&context, &cards);
    let candidates = cards
        .iter()
        .filter(|c| c.vendor == NVIDIA && Unlocker::GpuUnlock.supports(c.device))
        .count();
    for card in cards.iter_mut().filter(|c| c.vendor == NVIDIA) {
        let mut unlocks = vec![tensor_unlock(&context, 0, card, candidates)];
        if card.generation == Generation::Turing {
            unlocks.push(tensor_unlock(&context, 1, card, candidates));
        }
        unlocks.push(resizable_bar(&context, card));
        if card.driver == DriverKind::Nvdriver {
            unlocks.extend(nvdriver_unlocks(&context, card));
        }
        card.unlocks = unlocks;
    }
    let pairs = crate::p2p::pairs(&context, &cards);
    Report {
        schema: SCHEMA,
        taken_at: sources.taken_at,
        host: context.host,
        cards,
        pairs,
    }
}

fn context(sources: &Sources, smi: BTreeMap<String, SmiCard>) -> Context<'_> {
    let Sources {
        sys, proc, root, ..
    } = sources;
    let kernel = read(proc.join("sys/kernel/osrelease")).unwrap_or_default();
    let boot_id = read(proc.join("sys/kernel/random/boot_id")).filter(|b| !b.is_empty());
    let log = klog::parse(
        sources.kernel_log.as_deref().unwrap_or_default(),
        boot_id.as_deref(),
    );
    let distribution = distribution(root);
    let boot_method = boot_method(root, &distribution);
    let built = built_modules(root, &kernel);
    let mut settings = Vec::new();
    let views = Unlocker::ALL
        .map(|u| module_view(sources, u, &built, &mut settings))
        .into();
    let last_sleep = log.events.iter().rev().find_map(|e| match e.kind {
        EventKind::Sleep(kind) => Some(Sleep { kind, time: e.time }),
        _ => None,
    });
    let host = Host {
        distribution,
        boot_method,
        secure_boot: secure_boot(sys),
        iommu: Iommu::Unknown,
        kernel_log: match &sources.kernel_log {
            _ if log.readable => LogAccess::Readable,
            Some(_) => LogAccess::NoPermission,
            None => LogAccess::NotAvailable,
        },
        boot_id,
        suspend_count: read(sys.join("power/suspend_stats/success")).and_then(|c| c.parse().ok()),
        last_sleep,
        kernel_headers: !kernel.is_empty()
            && root
                .join("lib/modules")
                .join(&kernel)
                .join("build")
                .is_dir(),
        modules: modules(sources, &built),
        targets: settings,
        invalid_targets: Vec::new(),
        kernel,
    };
    // Ubuntu 26.04 has mkinitramfs as well; there update-initramfs comes from
    // the dracut package and calls dracut.
    let dracut = host.distribution.family == Family::Debian
        && root.join("usr/bin/dracut").exists()
        && read(root.join("usr/sbin/update-initramfs")).is_none_or(|t| t.contains("dracut"));
    Context {
        sources,
        host,
        log,
        views,
        smi,
        dracut,
    }
}

fn distribution(root: &Path) -> Distribution {
    let text = read(root.join("etc/os-release"))
        .or_else(|| read(root.join("usr/lib/os-release")))
        .unwrap_or_default();
    let field = |key: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
            .map(|v| v.trim().trim_matches(['"', '\'']).to_ascii_lowercase())
            .unwrap_or_default()
    };
    let id = clean(&field("ID"));
    let like = field("ID_LIKE");
    // Same order and names as in upstream's `make install`.
    let family = std::iter::once(id.as_str())
        .chain(like.split_whitespace())
        .find_map(|name| match name {
            "arch" => Some(Family::Arch),
            "debian" | "ubuntu" => Some(Family::Debian),
            "fedora" | "rhel" | "centos" => Some(Family::Fedora),
            _ => None,
        })
        .unwrap_or(Family::Other);
    Distribution {
        id,
        family,
        image_based: root.join("run/ostree-booted").exists(),
    }
}

fn boot_method(root: &Path, distribution: &Distribution) -> BootMethod {
    let exists = |names: &[&str]| names.iter().any(|n| root.join(n).exists());
    match distribution.family {
        _ if distribution.image_based => BootMethod::Manual,
        // Reading grub.d is a Debian addition to grub-mkconfig, so look for it.
        Family::Debian
            if exists(&["etc/default/grub"])
                && ["usr/sbin/grub-mkconfig", "usr/bin/grub-mkconfig"]
                    .iter()
                    .any(|p| {
                        read(root.join(p)).is_some_and(|t| t.contains("/default/grub.d/"))
                    }) =>
        {
            BootMethod::GrubDropIn
        }
        Family::Fedora if exists(&["usr/sbin/grubby", "usr/bin/grubby", "sbin/grubby"]) => {
            BootMethod::Grubby
        }
        _ => BootMethod::Manual,
    }
}

fn secure_boot(sys: &Path) -> SecureBoot {
    if !sys.join("firmware/efi").is_dir() {
        // Only meaningful if sysfs is there at all.
        return if sys.join("firmware").is_dir() || sys.join("bus").is_dir() {
            SecureBoot::NoUefi
        } else {
            SecureBoot::Unknown
        };
    }
    let variable = "firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c";
    // Four bytes of attributes, then the value.
    match fs::read(sys.join(variable)).ok().as_deref() {
        Some([_, _, _, _, 0]) => SecureBoot::Off,
        Some([_, _, _, _, 1]) => SecureBoot::On,
        _ => SecureBoot::Unknown,
    }
}

fn iommu(sources: &Sources, cards: &[Card]) -> Iommu {
    let groups = sources.sys.join("kernel/iommu_groups");
    if !groups.is_dir() {
        return Iommu::Unknown;
    }
    if entries(&groups).is_empty() {
        return Iommu::Off;
    }
    let types: BTreeSet<_> = cards
        .iter()
        .filter(|c| c.vendor == NVIDIA)
        .filter_map(|c| {
            let device = sources.sys.join("bus/pci/devices").join(&c.pci);
            read(device.join("iommu_group/type"))
        })
        .collect();
    if types.iter().any(|t| t.starts_with("DMA")) {
        return Iommu::Translated;
    }
    if !types.is_empty() && types.iter().all(|t| t == "identity") {
        return Iommu::Passthrough;
    }
    let line = read(sources.proc.join("cmdline")).unwrap_or_default();
    if line
        .split_whitespace()
        .any(|w| matches!(w, "iommu=pt" | "iommu.passthrough=1"))
    {
        Iommu::Passthrough
    } else {
        Iommu::Unknown
    }
}

/// Names of unlock modules that depmod knows for the running kernel.
fn built_modules(root: &Path, kernel: &str) -> BTreeSet<String> {
    if kernel.is_empty() || kernel.contains('/') {
        return BTreeSet::new();
    }
    let dir = root.join("lib/modules").join(kernel);
    let index = read(dir.join("modules.dep")).unwrap_or_default();
    let listed = index
        .lines()
        .filter_map(|l| l.split_once(':'))
        .map(|(path, _)| PathBuf::from(path));
    let on_disk = ["updates/dkms", "updates", "extra"]
        .iter()
        .flat_map(|d| entries(dir.join(d)));
    listed
        .chain(on_disk)
        .filter_map(|p| {
            file_name(&p)
                .split_once(".ko")
                .map(|n| n.0.replace('-', "_"))
        })
        .filter(|n| MODULES.contains(&n.as_str()))
        .collect()
}

fn modules(sources: &Sources, built: &BTreeSet<String>) -> Vec<Module> {
    let mut list = Vec::new();
    for name in MODULES {
        let dir = sources.sys.join("module").join(name);
        let loaded = dir.is_dir();
        let built = built.contains(*name);
        if !loaded && !(built && name.ends_with("_unlock")) {
            continue;
        }
        let mut parameters: BTreeMap<_, _> = entries(dir.join("parameters"))
            .into_iter()
            .take(512)
            .filter_map(|p| Some((clean(&file_name(&p)), clean(&read(&p)?))))
            .collect();
        if *name == "nvidia"
            && let Some(keys) = registry_dwords(&sources.proc)
        {
            parameters.insert("RegistryDwords".into(), keys);
        }
        list.push(Module {
            name: name.to_string(),
            loaded,
            built,
            version: read(dir.join("version")).map(|v| clean(&v)),
            parameters,
        });
    }
    list
}

pub(crate) fn registry_dwords(proc: &Path) -> Option<String> {
    let text = read(proc.join("driver/nvidia/params"))?;
    let value = text
        .lines()
        .find_map(|l| l.strip_prefix("RegistryDwords:"))?;
    Some(clean(value.trim().trim_matches('"'))).filter(|v| !v.is_empty())
}

fn module_view(
    sources: &Sources,
    unlocker: Unlocker,
    built: &BTreeSet<String>,
    settings: &mut Vec<TargetSetting>,
) -> ModuleView {
    let dir = sources.sys.join("module").join(unlocker.module());
    let loaded = dir.is_dir();
    let mut add = |place, value: &str| {
        settings.push(TargetSetting {
            unlocker,
            place,
            // Room for a whole kernel command line: plans merge this list.
            value: clean_to(value, 4096),
        })
    };
    let parameter = read(dir.join("parameters/targets")).map(|value| {
        let parsed = targets::parse(&value);
        if parsed != Targets::None {
            add(TargetPlace::ModuleParameter, &value);
        }
        parsed
    });
    let line = read(sources.proc.join("cmdline")).unwrap_or_default();
    let command_line = match targets::values(&line, unlocker.option()).last() {
        Some(value) => {
            add(TargetPlace::CommandLine, value);
            targets::parse(value)
        }
        None => Targets::None,
    };
    let mut next_boot = Targets::None;
    let root = &sources.root;
    let configs = |dir: &str, extension: &str| {
        entries(root.join(dir))
            .into_iter()
            .filter(|p| p.extension().is_some_and(|e| e == extension))
            .collect::<Vec<_>>()
    };
    let files = std::iter::once(root.join("etc/default/grub"))
        .chain(configs("etc/default/grub.d", "cfg"))
        .chain([root.join("etc/kernel/cmdline")])
        .chain(configs("boot/loader/entries", "conf"));
    for path in files {
        let text = read(&path).unwrap_or_default();
        let shown = path.strip_prefix(root).unwrap_or(&path);
        for value in text
            .lines()
            .filter(|l| !l.trim_start().starts_with('#'))
            .flat_map(|l| targets::values(l, unlocker.option()))
        {
            let place = TargetPlace::File {
                path: format!("/{}", shown.display()),
            };
            add(place, &value);
            next_boot = targets::parse(&value);
        }
    }
    let source = entries(root.join("usr/src")).iter().any(|p| {
        file_name(p)
            .strip_prefix(unlocker.project())
            .is_some_and(|v| v.starts_with('-'))
    });
    ModuleView {
        unlocker,
        loaded,
        built: loaded || built.contains(unlocker.module()),
        source,
        parameter,
        command_line,
        next_boot,
    }
}

fn cards(context: &Context) -> Vec<Card> {
    let Sources {
        sys, proc, root, ..
    } = context.sources;
    let ids = ["usr/share/misc/pci.ids", "usr/share/hwdata/pci.ids"]
        .iter()
        .find_map(|p| read(root.join(p)))
        .unwrap_or_default();
    let proc_version = read(proc.join("driver/nvidia/version")).unwrap_or_default();
    let mut list = Vec::new();
    for dir in display_devices(sys) {
        let Some(pci) = normalize_pci(&file_name(&dir)) else {
            continue;
        };
        let id = |name| {
            read(dir.join(name))
                .and_then(|v| hex(&v))
                .and_then(|v| u16::try_from(v).ok())
        };
        let (Some(vendor), Some(device)) = (id("vendor"), id("device")) else {
            continue;
        };
        let chip = (vendor == NVIDIA).then(|| chip_of(device)).flatten();
        let bound = link_name(dir.join("driver"));
        let module = link_name(dir.join("driver/module")).or_else(|| bound.clone());
        let driver = driver_kind(bound.as_deref(), module.as_deref(), &proc_version);
        let smi = context.smi.get(&pci);
        let name = smi
            .map(|s| s.name.clone())
            .filter(|n| !n.is_empty())
            .or_else(|| device_name(&ids, vendor, device).map(|n| clean(&n)));
        let laptop_name = name
            .as_deref()
            .is_some_and(|n| n.contains("Laptop") || n.contains("Mobile"));
        let module_version = module
            .as_ref()
            .and_then(|m| read(sys.join("module").join(m).join("version")))
            .map(|v| clean(&v));
        let from_smi = smi.map(|s| s.driver.clone()).filter(|d| !d.is_empty());
        let from_proc = || first_version(&proc_version);
        let driver_version = match driver {
            // The module's own version is nvdriver's, not NVIDIA's.
            DriverKind::Nvdriver => from_smi.or_else(from_proc).or(module_version),
            _ if driver.is_nvidia() => module_version.or_else(from_proc).or(from_smi),
            _ => module_version,
        };
        list.push(Card {
            vendor,
            device,
            name,
            chip: chip.map(|c| c.name.into()),
            generation: chip.map_or(Generation::Other, |c| c.generation),
            mobile: chip.is_some_and(|c| c.mobile) || laptop_name,
            boot_display: read(dir.join("boot_vga")).as_deref() == Some("1"),
            module: module.map(|m| clean(&m)),
            driver,
            driver_version,
            bar1_bytes: bar1(&dir),
            // Reading this file wakes a sleeping card.
            bar1_max_bytes: (!asleep(&dir)).then(|| bar1_max(&dir)).flatten(),
            vram_bytes: smi.and_then(|s| s.memory),
            tensor_rate: None,
            unlocks: Vec::new(),
            pci,
        });
    }
    list.sort_by(|a, b| a.pci.cmp(&b.pci));
    list.dedup_by(|a, b| a.pci == b.pci);
    list
}

/// The bound driver decides. nvdriver also writes "Open Kernel Module" to
/// `/proc/driver/nvidia/version`, so that text only separates the two flavours
/// of the original module.
fn driver_kind(bound: Option<&str>, module: Option<&str>, proc_version: &str) -> DriverKind {
    let Some(bound) = bound else {
        return DriverKind::None;
    };
    if bound == "nvidia_rs" || module == Some("nvidia_rs") {
        return DriverKind::Nvdriver;
    }
    match bound {
        "nvidia" if proc_version.contains("nvdriver") => DriverKind::NvidiaUnknown,
        "nvidia" if proc_version.contains("Open Kernel Module") => DriverKind::NvidiaOpen,
        "nvidia" if proc_version.contains("NVRM version:") => DriverKind::NvidiaProprietary,
        "nvidia" => DriverKind::NvidiaUnknown,
        "nouveau" => DriverKind::Nouveau,
        "vfio-pci" => DriverKind::Vfio,
        "amdgpu" => DriverKind::Amdgpu,
        "xe" => DriverKind::Xe,
        "i915" => DriverKind::I915,
        // Nova's PCI driver carries the name of its module, nova_core.
        name if name.to_ascii_lowercase().starts_with("nova") => DriverKind::Nova,
        name => DriverKind::Other { name: clean(name) },
    }
}

fn first_version(text: &str) -> Option<String> {
    text.lines()
        .find(|l| l.contains("NVRM version:"))?
        .split_whitespace()
        .find(|w| w.contains('.') && w.bytes().all(|c| c.is_ascii_digit() || c == b'.'))
        .map(String::from)
}

fn bar1(device: &Path) -> Option<u64> {
    let text = read(device.join("resource"))?;
    let mut line = text.lines().nth(1)?.split_whitespace();
    let (start, end) = (hex(line.next()?)?, hex(line.next()?)?);
    (end > start)
        .then(|| (end - start).checked_add(1))
        .flatten()
}

/// Bit n of the mask stands for 2^(n+20) bytes.
fn bar1_max(device: &Path) -> Option<u64> {
    let mask = hex(&read(device.join("resource1_resize"))?)?;
    let bit = mask.checked_ilog2()?;
    1u64.checked_shl(bit + 20)
}

/// Finds the card an entry was meant for although the module ignores it.
fn meant_for(entry: &str, card: &Card) -> bool {
    normalize_pci(entry).is_some_and(|e| e == card.pci)
        || normalize_pci(&format!("0000:{entry}")).is_some_and(|e| e == card.pci)
        || normalize_pci(&format!("0000:0{entry}")).is_some_and(|e| e == card.pci)
}

fn invalid_targets(context: &Context, cards: &[Card]) -> Vec<InvalidTarget> {
    let mut list = Vec::new();
    let mut add = |unlocker, entry: String| {
        let item = InvalidTarget { unlocker, entry };
        if !list.contains(&item) {
            list.push(item);
        }
    };
    for view in &context.views {
        let current = view.now().into_iter();
        for targets in current.chain([&view.command_line, &view.next_boot]) {
            let Targets::List { valid, invalid } = targets else {
                continue;
            };
            for entry in invalid {
                add(view.unlocker, entry.clone());
            }
            for entry in valid {
                let supported = cards.iter().any(|c| {
                    c.pci == *entry && c.vendor == NVIDIA && view.unlocker.supports(c.device)
                });
                if !supported {
                    add(view.unlocker, entry.clone());
                }
            }
        }
    }
    for event in &context.log.events {
        if let EventKind::NoSuchCard { unlocker, entry } = &event.kind {
            add(*unlocker, entry.clone());
        }
    }
    list
}

fn parameter_evidence(module: &str, name: &str, value: &str) -> Evidence {
    Evidence {
        source: Source::ModuleParameter {
            module: module.into(),
        },
        time: None,
        raw: format!("{name}={value}"),
    }
}

fn tensor_unlock(context: &Context, view: usize, card: &Card, candidates: usize) -> Unlock {
    let other = &context.views[1 - view];
    let view = &context.views[view];
    let unlocker = view.unlocker;
    let host = &context.host;
    let availability = if unlocker.supports(card.device) {
        Availability::Yes {
            maturity: if card.generation == Generation::Ampere {
                Maturity::Stable
            } else {
                Maturity::Experimental
            },
        }
    } else {
        // Ids outside the known blocks have no generation to judge by.
        let known = card.chip.is_some() && !unlocker.covers(card.generation);
        Availability::No {
            reason: if known {
                NoReason::GenerationUnsupported
            } else {
                NoReason::NotInTable
            },
        }
    };
    let mut evidence: Vec<_> = host
        .targets
        .iter()
        .filter(|s| {
            s.unlocker == unlocker
                && targets::parse(&s.value).names(unlocker, &card.pci, card.device)
        })
        .map(|s| Evidence {
            source: match &s.place {
                TargetPlace::ModuleParameter => Source::ModuleParameter {
                    module: unlocker.module().into(),
                },
                TargetPlace::CommandLine => Source::CommandLine,
                TargetPlace::File { path } => Source::BootFile { path: path.clone() },
            },
            time: None,
            raw: format!("{}={}", unlocker.option(), s.value),
        })
        .collect();

    let verdict = context
        .log
        .events
        .iter()
        .enumerate()
        .rev()
        .find_map(|(at, e)| match &e.kind {
            EventKind::Card {
                unlocker: u,
                pci,
                outcome,
            } if *u == unlocker && *pci == card.pci => Some((at, e, *outcome)),
            _ => None,
        });
    let requested_now = view.requests_now(card);
    let mut hurdles = Vec::new();
    let (state, after_suspend) = if let Some((at, event, outcome)) = verdict {
        evidence.push(Evidence {
            source: Source::KernelLog,
            time: event.time,
            raw: event.raw.clone(),
        });
        judge(context, at, outcome)
    } else {
        let asked = requested_now && view.built;
        let state = if view.loaded && view.parameter.is_none() {
            Some(UnknownReason::ParameterUnreadable {
                name: unlocker.option().into(),
            })
        } else if asked && !context.log.readable {
            Some(UnknownReason::LogUnreadable)
        } else {
            None
        }
        .map(|reason| State::Unknown { reason })
        .unwrap_or(if view.requests(card) {
            State::Requested
        } else if view.built || view.source {
            State::InstalledNotRequested
        } else {
            State::NotPresent
        });
        (state, sleep_without_verdict(context))
    };

    if !context.log.readable
        && matches!(
            state,
            State::Unknown {
                reason: UnknownReason::LogUnreadable
            }
        )
    {
        hurdles.push(Hurdle::LogUnreadable);
    }
    for entry in &host.invalid_targets {
        if entry.unlocker == unlocker && meant_for(&entry.entry, card) {
            hurdles.push(Hurdle::InvalidTarget {
                entry: entry.entry.clone(),
            });
        }
    }
    let mut cautions = Vec::new();
    if availability.is_yes() {
        if view.requests(card) && other.requests(card) {
            hurdles.push(Hurdle::ConflictingUnlock {
                other: other.unlocker.id(),
            });
        }
        if view.requests(card) && verdict.is_none() {
            if !requested_now {
                hurdles.push(Hurdle::RebootPending);
            } else if view.built && !view.loaded {
                hurdles.push(Hurdle::ModuleNotLoaded);
            }
        }
        if !view.built {
            install_hurdles(context, view, &mut hurdles);
        }
        if !card.driver.is_nvidia() && card.driver != DriverKind::None {
            hurdles.push(Hurdle::NotBoundToNvidia);
        }
        cautions = tensor_cautions(context, unlocker, card, candidates);
    }
    Unlock {
        id: unlocker.id(),
        availability,
        state,
        evidence,
        after_suspend,
        hurdles,
        cautions,
    }
}

fn install_hurdles(context: &Context, view: &ModuleView, hurdles: &mut Vec<Hurdle>) {
    let host = &context.host;
    if view.source || view.requests_anything() {
        hurdles.push(Hurdle::ModuleNotBuiltForKernel);
    }
    if host.secure_boot == SecureBoot::On {
        hurdles.push(Hurdle::SecureBootOn);
    }
    if !host.kernel_headers {
        hurdles.push(Hurdle::KernelHeadersMissing);
    }
    if view.unlocker == Unlocker::GpuUnlock
        && kernel_version(&host.kernel).is_some_and(|v| v >= GPU_UNLOCK_BROKEN_FROM_KERNEL)
    {
        hurdles.push(Hurdle::KernelTooNew {
            kernel: clean(&host.kernel),
        });
    }
    if host.distribution.family == Family::Other {
        hurdles.push(Hurdle::DistributionWithoutPackage);
    } else if host.distribution.image_based {
        hurdles.push(Hurdle::ImageBasedSystem);
    }
    if view.unlocker == Unlocker::TuringUnlock && context.dracut {
        hurdles.push(Hurdle::DracutNotCovered);
    }
}

impl ModuleView {
    fn requests_anything(&self) -> bool {
        self.command_line != Targets::None || self.next_boot != Targets::None
    }
}

fn kernel_version(release: &str) -> Option<(u32, u32)> {
    let mut parts = release.split(|c: char| !c.is_ascii_digit());
    Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

fn tensor_cautions(
    context: &Context,
    unlocker: Unlocker,
    card: &Card,
    candidates: usize,
) -> Vec<Caution> {
    use CautionKind::*;
    let mut kinds = Vec::new();
    match unlocker {
        Unlocker::GpuUnlock => {
            if card.generation == Generation::Ampere {
                kinds.push(HardCrashes);
            }
            if card.generation == Generation::Ada {
                kinds.extend([SilentWrongResults, SlowerAfterUnlock]);
            }
            if candidates > 1 {
                kinds.push(HardRebootWithTwoCards);
            }
            kinds.extend([
                CardLostAfterSuspend,
                BlankScreenAtBoot,
                HibernationNotCovered,
            ]);
            // The Arch and RPM packaging check the sums themselves.
            if !matches!(
                context.host.distribution.family,
                Family::Arch | Family::Fedora
            ) {
                kinds.push(DownloadsNotChecked);
            }
        }
        Unlocker::TuringUnlock => {
            kinds.extend([HardwareDamageWarning, NoSuspendHandling]);
            if !unlocker.tested_upstream(card.device) {
                kinds.push(CardNotTestedUpstream);
            }
        }
    }
    if card.mobile {
        kinds.push(LaptopPowersCardOff);
    }
    kinds.push(DriverLicense);
    kinds.into_iter().map(Caution::from).collect()
}

/// Weighs the last message about a card against sleep that came after it.
///
/// "unlocked again after resume" is logged before "PM: suspend exit", so only
/// the entry line of a suspend can serve as the limit.
fn judge(context: &Context, at: usize, outcome: Outcome) -> (State, AfterSuspend) {
    let sleeps = |events: &[klog::Event]| -> Vec<SleepKind> {
        events
            .iter()
            .filter_map(|e| match e.kind {
                EventKind::Sleep(kind) => Some(kind),
                _ => None,
            })
            .collect()
    };
    let earlier = sleeps(&context.log.events[..at]);
    let later = sleeps(&context.log.events[at + 1..]);
    let confirmed = outcome == Outcome::Unlocked && later.is_empty();
    let after = match (earlier.is_empty() && later.is_empty(), confirmed) {
        (true, _) => AfterSuspend::NoSuspendSeen,
        (false, true) => AfterSuspend::Confirmed,
        (false, false) => AfterSuspend::NotConfirmed,
    };
    let state = match outcome {
        Outcome::Failed(errno) => State::Failed { errno },
        Outcome::LeftAsIs => State::LostAfterResume,
        // Neither module acts after hibernation.
        Outcome::Unlocked if later.contains(&SleepKind::Hibernation) => State::LostAfterResume,
        Outcome::Unlocked if !later.is_empty() => State::Unknown {
            reason: UnknownReason::NotConfirmedAfterSuspend,
        },
        Outcome::Unlocked => State::Reported,
    };
    (state, after)
}

fn slept(host: &Host) -> bool {
    host.last_sleep.is_some()
        || host.suspend_count.is_some_and(|c| c > 0)
        // Without a log and without a counter nobody knows.
        || (host.kernel_log != LogAccess::Readable && host.suspend_count.is_none())
}

fn sleep_without_verdict(context: &Context) -> AfterSuspend {
    if slept(&context.host) {
        AfterSuspend::NotConfirmed
    } else {
        AfterSuspend::NoSuspendSeen
    }
}

/// For values read from the running system at scan time.
fn sleep_for_live_value(context: &Context) -> AfterSuspend {
    if slept(&context.host) {
        AfterSuspend::Confirmed
    } else {
        AfterSuspend::NoSuspendSeen
    }
}

fn resizable_bar(context: &Context, card: &Card) -> Unlock {
    let full = card.bar1_bytes.and_then(|bar| match card.vram_bytes {
        Some(vram) => Some(bar >= vram),
        None if bar <= SMALL_BAR => Some(false),
        // Largest window the card offers; the kernel lists no bigger one.
        None => (card.bar1_max_bytes == Some(bar)).then_some(true),
    });
    let yes = Availability::Yes {
        maturity: Maturity::Stable,
    };
    let availability = match (card.bar1_max_bytes, card.bar1_bytes) {
        (_, Some(bar)) if bar > SMALL_BAR => yes,
        (Some(max), _) if max > SMALL_BAR => yes,
        (Some(_), _) => Availability::No {
            reason: NoReason::BarNotResizable,
        },
        (None, _) => Availability::Unknown {
            reason: UnknownReason::NoResizeInformation,
        },
    };
    let state = match (full, card.bar1_bytes) {
        (Some(true), _) => State::Reported,
        (Some(false), _) => State::NotPresent,
        (None, None) => State::Unknown {
            reason: UnknownReason::BarSizeUnknown,
        },
        (None, Some(_)) => State::Unknown {
            reason: UnknownReason::VramSizeUnknown,
        },
    };
    let mut hurdles = Vec::new();
    if full == Some(false)
        && let (Some(bar1_bytes), Some(vram_bytes)) = (card.bar1_bytes, card.vram_bytes)
    {
        hurdles.push(Hurdle::BarTooSmall {
            pci: card.pci.clone(),
            bar1_bytes,
            vram_bytes,
        });
    }
    let raw = |name: &str, value: Option<u64>| value.map(|v| format!("{name}={v}"));
    let evidence = [
        raw("resource1", card.bar1_bytes),
        raw("resource1_resize_max", card.bar1_max_bytes),
    ]
    .into_iter()
    .flatten()
    .map(|raw| Evidence {
        source: Source::PciResource,
        time: Some(context.sources.taken_at),
        raw,
    })
    .collect();
    Unlock {
        id: UnlockId::ResizableBar,
        availability,
        state,
        evidence,
        after_suspend: sleep_for_live_value(context),
        hurdles,
        cautions: Vec::new(),
    }
}

/// Value of the first of several parameter names that nvdriver exposes.
fn nvdriver_parameter<'a>(host: &'a Host, names: &[&'a str]) -> Option<(&'a str, &'a str)> {
    let module = host.modules.iter().find(|m| m.name == "nvidia_rs")?;
    names
        .iter()
        .find_map(|n| Some((*n, module.parameters.get(*n)?.as_str())))
}

/// Whether nvdriver was asked for P2P on this card, with the lines that say so.
/// `None` if nothing about it could be read.
pub(crate) fn nvdriver_p2p(context: &Context, pci: &str) -> (Option<bool>, Vec<Evidence>) {
    let mut evidence = Vec::new();
    let mut on = None;
    for name in ["dyn_bar1_p2p", "force_p2p"] {
        if let Some((name, value)) = nvdriver_parameter(&context.host, &[name]) {
            evidence.push(parameter_evidence("nvidia_rs", name, value));
            on = Some(on == Some(true) || switched_on(value));
        }
    }
    let file = context.sources.proc.join("driver/nvidia/gpus").join(pci);
    let registry = read(file.join("registry")).unwrap_or_default();
    if let Some((line, value)) = registry
        .split([';', '\n'])
        .find_map(|l| Some((l, l.trim().split_once("DynBar1P2P=")?.1)))
    {
        evidence.push(Evidence {
            source: Source::NvdriverInformation,
            time: None,
            raw: clean(line),
        });
        on = Some(on == Some(true) || switched_on(value.trim_matches(['"', ' '])));
    }
    (on, evidence)
}

fn nvdriver_unlocks(context: &Context, card: &Card) -> Vec<Unlock> {
    let host = &context.host;
    let cautions = || {
        [
            CautionKind::NvdriverNotForDesktop,
            CautionKind::NvdriverFreeze,
        ]
        .map(Caution::from)
        .to_vec()
    };
    let rtx = matches!(
        card.generation,
        Generation::Turing | Generation::Ampere | Generation::Ada
    );
    let table: [(UnlockId, &[&str], bool); 4] = [
        (
            UnlockId::NvdriverTensor,
            &["unlock_tensor_fp32_acc", "unlock_ada_tensor"],
            rtx,
        ),
        (UnlockId::NvdriverNvenc, &["unlock_nvenc_sessions"], true),
        (
            UnlockId::NvdriverTpc,
            &["unlock_ada_tpc"],
            card.generation == Generation::Ada,
        ),
        (
            UnlockId::NvdriverResizableBar,
            &["enable_resizable_bar"],
            true,
        ),
    ];
    let requested = |on: Option<bool>, name: &str| match on {
        Some(true) => State::Requested,
        Some(false) => State::InstalledNotRequested,
        None => State::Unknown {
            reason: UnknownReason::ParameterUnreadable { name: name.into() },
        },
    };
    let availability = |available| {
        if available {
            Availability::Yes {
                maturity: Maturity::Experimental,
            }
        } else {
            Availability::No {
                reason: NoReason::GenerationUnsupported,
            }
        }
    };
    let mut list: Vec<Unlock> = table
        .into_iter()
        .map(|(id, names, available)| {
            let found = nvdriver_parameter(host, names);
            Unlock {
                id,
                availability: availability(available),
                state: requested(found.map(|f| switched_on(f.1)), names[0]),
                evidence: found
                    .map(|(name, value)| parameter_evidence("nvidia_rs", name, value))
                    .into_iter()
                    .collect(),
                after_suspend: sleep_without_verdict(context),
                hurdles: Vec::new(),
                cautions: cautions(),
            }
        })
        .collect();
    tensor_rate_line(context, card, &mut list[0]);
    let (on, evidence) = nvdriver_p2p(context, &card.pci);
    list.push(Unlock {
        id: UnlockId::NvdriverP2p,
        availability: availability(true),
        state: requested(on, "dyn_bar1_p2p"),
        evidence,
        after_suspend: sleep_without_verdict(context),
        hurdles: Vec::new(),
        cautions: cautions(),
    });
    list
}

/// nvdriver reports the rate it found when it started the card.
fn tensor_rate_line(context: &Context, card: &Card, unlock: &mut Unlock) {
    let file = context.sources.proc.join("driver/nvidia/gpus");
    let text = read(file.join(&card.pci).join("information")).unwrap_or_default();
    let Some(line) = text
        .lines()
        .find(|l| l.trim_start().starts_with("Tensor FP32-Acc Rate:"))
    else {
        return;
    };
    unlock.evidence.push(Evidence {
        source: Source::NvdriverInformation,
        time: None,
        raw: line.split_whitespace().collect::<Vec<_>>().join(" "),
    });
    let value = line.split_once(':').map_or("", |l| l.1.trim());
    match value {
        // Whether the value is refreshed after resume is not known.
        "full" if slept(&context.host) => {
            unlock.state = State::Unknown {
                reason: UnknownReason::NotConfirmedAfterSuspend,
            }
        }
        "full" => unlock.state = State::Reported,
        "half" if unlock.state == State::Requested => {
            unlock.hurdles.push(Hurdle::TensorRegistersLocked)
        }
        _ => {}
    }
}
