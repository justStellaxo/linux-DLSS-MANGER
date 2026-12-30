//! Everything taken from upstream projects in one place: revisions, card
//! tables, package names and commands. Read from the sources of the pinned
//! commits. When upstream changes, this is the file to correct.

use crate::pci::{Generation, chip_of};
use crate::report::{Family, UnlockId};
use serde::{Deserialize, Serialize};

/// A pinned state of an upstream project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Upstream {
    pub name: String,
    pub url: String,
    pub commit: String,
    pub version: String,
}

/// How well the commands of a plan are proven.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Proof {
    /// Taken from upstream's documentation and build files, never executed.
    ReadFromUpstreamSources,
    BuiltOnTestMachine,
    ConfirmedOnHardware,
}

/// Kernel modules that open the tensor rate before the NVIDIA driver binds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unlocker {
    GpuUnlock,
    TuringUnlock,
}

/// `kernel/gpu_unlock/recipes.c` in 2.0.0.
const GPU_UNLOCK_CARDS: &[u16] = &[
    // TU102, TU104, TU106
    0x1e03, 0x1e04, 0x1e07, 0x1e2d, 0x1e2e, 0x1e81, 0x1e82, 0x1e84, 0x1e87, 0x1e89, 0x1ec2, 0x1ec7,
    0x1f02, 0x1f03, 0x1f06, 0x1f07, 0x1f08, 0x1f42, 0x1f47, //
    // AD102, AD103, AD104, AD106, AD107
    0x2684, 0x2685, 0x2689, 0x2702, 0x2704, 0x2705, 0x2709, 0x2757, 0x2782, 0x2783, 0x2786, 0x2803,
    0x2805, 0x2882, 0x28a0, 0x28e0, 0x28e1, //
    // GA102, GA103
    0x2200, 0x2203, 0x2204, 0x2205, 0x2206, 0x2207, 0x2208, 0x220a, 0x220d, 0x2216, 0x222b, 0x222f,
    0x2414, //
    // GA104
    0x2480, 0x2482, 0x2483, 0x2484, 0x2486, 0x2487, 0x2488, 0x2489, 0x248a, 0x248c, 0x248d, 0x248e,
    0x249c, 0x249d, 0x249f, 0x24a0, 0x24a4, 0x24ac, 0x24ad, 0x24af, 0x24bf, 0x24c0, 0x24c7, 0x24c8,
    0x24c9, 0x24dc, 0x24dd, 0x24df, 0x24e0, //
    // GA106
    0x2501, 0x2503, 0x2504, 0x2505, 0x2507, 0x2508, 0x2509, 0x252f, 0x2544,
];

/// `kernel/turing_unlock/main.c` in 2.0.0.
const TURING_UNLOCK_CARDS: &[u16] = &[
    0x1e03, 0x1e04, 0x1e07, 0x1e2d, 0x1e2e, 0x1e81, 0x1e82, 0x1e84, 0x1e87, 0x1e89, 0x1ec2, 0x1ec7,
    0x1f02, 0x1f03, 0x1f06, 0x1f07, 0x1f08, 0x1f42, 0x1f47,
];

/// SHA-256 sums that gpu-unlock's own Arch and RPM packaging pin for the NVIDIA
/// downloads. Its Debian build does not check them.
pub(crate) const GPU_UNLOCK_INPUT_SUMS: &str = "\
7e118923c7a23edc36114d63273a46e3e04e9af98695a42203e7ac2dfe9fc1dc  NVIDIA-kernel-module-source-610.43.03.tar.xz
e084451db730a6df29d3d74f655749c4d236e3c945f7d94b5205e84318fe2f90  NVIDIA-Linux-x86_64-610.43.03-no-compat32.run
";

/// Reports of failing module builds start with this kernel version.
pub(crate) const GPU_UNLOCK_BROKEN_FROM_KERNEL: (u32, u32) = (7, 4);

/// How far the commands in this file have been tried out, unless a plan says
/// otherwise in [`crate::Plan::proof`].
pub const PROOF: Proof = Proof::ReadFromUpstreamSources;

pub const P2P_DRIVER_VERSION: &str = "620.85.02";
pub const P2P_URL: &str = "https://github.com/aikitoria/open-gpu-kernel-modules/tree/620.85.02-p2p";
pub const P2P_GUIDE_URL: &str =
    "https://github.com/Cinderella-Man/how-to-enable-p2p-on-nvidia-gpus";
/// CUDA refuses P2P between two chips of one generation although the driver says
/// OK. Outside reports: RTX 5070 Ti with RTX 5060 Ti on driver 620.85.02, and
/// different RTX 30 chips. The README of the patch only names pairs of one chip.
pub(crate) const P2P_CHIPS_URL: &str = "https://github.com/Cinderella-Man/how-to-enable-p2p-on-nvidia-gpus/blob/main/docs/procedure.md#t5-cuda-and-the-integrity-test";
/// Names the nvidia-utils package that every packaging of turing-unlock needs.
/// Its address answered with a web page instead of the file on 2026-12-30.
pub(crate) const TURING_INPUTS_URL: &str = "https://github.com/nlzy/turing-unlock/blob/417f333263ff169e8f449c931b70db9dfd7b8ef4/firmware/artifacts-610.43.03.json";
/// How Resizable BAR is switched on in the firmware, and which cards need a new
/// video BIOS for it.
pub const BAR_URL: &str =
    "https://www.nvidia.com/en-us/geforce/news/geforce-rtx-30-series-resizable-bar-support/";
pub const BAR_TOOL_URL: &str = "https://github.com/noon-at-cgn/geforce-bar1-resize";
pub const NVDRIVER_URL: &str = "https://github.com/nvdriver/nvdriver";
pub const NVDRIVER_INSTALL_URL: &str =
    "https://github.com/nvdriver/nvdriver/blob/master/docs/INSTALL.md";
pub const NVDRIVER_PARAMETERS_URL: &str =
    "https://github.com/nvdriver/nvdriver/blob/master/docs/MODULE_PARAMETERS.md";

impl Unlocker {
    pub const ALL: [Self; 2] = [Self::GpuUnlock, Self::TuringUnlock];

    /// Name of the kernel module and prefix of its log messages.
    pub fn module(self) -> &'static str {
        match self {
            Self::GpuUnlock => "gpu_unlock",
            Self::TuringUnlock => "turing_unlock",
        }
    }

    /// Name of the project, its DKMS source and its packages.
    pub fn project(self) -> &'static str {
        match self {
            Self::GpuUnlock => "gpu-unlock",
            Self::TuringUnlock => "turing-unlock",
        }
    }

    /// Kernel command line key that names the cards.
    pub fn option(self) -> &'static str {
        match self {
            Self::GpuUnlock => "gpu_unlock.targets",
            Self::TuringUnlock => "turing_unlock.targets",
        }
    }

    pub fn id(self) -> UnlockId {
        match self {
            Self::GpuUnlock => UnlockId::GpuUnlock,
            Self::TuringUnlock => UnlockId::TuringUnlock,
        }
    }

    pub fn from_id(id: UnlockId) -> Option<Self> {
        Self::ALL.into_iter().find(|u| u.id() == id)
    }

    pub fn upstream(self) -> Upstream {
        let (url, commit) = match self {
            Self::GpuUnlock => (
                "https://github.com/Zagitta/gpu-unlock",
                "7eb51bccae0a0b7e599e084d971170e9a1e82d0c",
            ),
            Self::TuringUnlock => (
                "https://github.com/nlzy/turing-unlock",
                "417f333263ff169e8f449c931b70db9dfd7b8ef4",
            ),
        };
        Upstream {
            name: self.project().into(),
            url: url.into(),
            commit: commit.into(),
            version: "2.0.0".into(),
        }
    }

    /// Whether the module's own table contains the device id.
    pub fn supports(self, device: u16) -> bool {
        match self {
            Self::GpuUnlock => GPU_UNLOCK_CARDS.contains(&device),
            Self::TuringUnlock => TURING_UNLOCK_CARDS.contains(&device),
        }
    }

    pub(crate) fn covers(self, generation: Generation) -> bool {
        match self {
            Self::GpuUnlock => matches!(
                generation,
                Generation::Turing | Generation::Ampere | Generation::Ada
            ),
            Self::TuringUnlock => generation == Generation::Turing,
        }
    }

    /// turing-unlock was only run on a TU102 card by its author.
    pub(crate) fn tested_upstream(self, device: u16) -> bool {
        self == Self::GpuUnlock || chip_of(device).is_some_and(|c| c.name == "TU102")
    }

    /// Built on Ubuntu 26.04 with kernel 7.0 at the pinned commit: download,
    /// checksums, both packages and the module. Nothing was installed.
    pub(crate) fn proof(self, family: Family) -> Proof {
        match (self, family) {
            (Self::GpuUnlock, Family::Debian) => Proof::BuiltOnTestMachine,
            _ => PROOF,
        }
    }

    pub(crate) fn packages(self) -> [String; 2] {
        ["dkms", "firmware"].map(|p| format!("{}-{p}", self.project()))
    }
}

/// Upstream make target, `None` where upstream has no packaging.
pub(crate) fn install_target(family: Family) -> Option<&'static str> {
    match family {
        Family::Debian => Some("install-deb"),
        Family::Fedora => Some("install-rpm"),
        Family::Arch => Some("install-arch"),
        Family::Other => None,
    }
}

/// Tools the upstream make targets expect but do not install themselves.
pub(crate) fn build_tools(family: Family, kernel: &str) -> Option<Vec<String>> {
    let headers = |prefix: &str| {
        // Goes into a package name, so only what a kernel release may contain.
        let plain = kernel
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._+-".contains(&c));
        (plain && !kernel.is_empty()).then(|| format!("{prefix}{kernel}"))
    };
    let (mut argv, extra) = match family {
        Family::Debian => (
            vec![
                "apt-get", "install", "-y", "git", "make", "python3", "xz-utils",
            ],
            headers("linux-headers-"),
        ),
        Family::Fedora => (
            vec!["dnf", "install", "-y", "git", "make", "python3", "xz"],
            headers("kernel-devel-"),
        ),
        Family::Arch => (vec!["pacman", "-S", "--needed", "git", "base-devel"], None),
        Family::Other => return None,
    };
    argv.extend(extra.as_deref());
    Some(argv.into_iter().map(String::from).collect())
}

/// Succeeds as well if the packages are not installed, so that the way back can
/// be repeated.
pub(crate) fn remove_packages(family: Family, unlocker: Unlocker) -> Option<Vec<String>> {
    let [dkms, firmware] = unlocker.packages();
    let guarded = |query: &str, remove: &str| {
        let script =
            format!("{query} {dkms} >/dev/null 2>&1 || exit 0; exec {remove} {dkms} {firmware}");
        ["sh", "-c", &script].map(String::from).to_vec()
    };
    Some(match family {
        // Unlike apt-get, dpkg does not fail for packages it does not know.
        Family::Debian => ["dpkg", "--remove", &dkms, &firmware]
            .map(String::from)
            .to_vec(),
        Family::Fedora => guarded("rpm -q", "dnf remove -y"),
        Family::Arch => guarded("pacman -Qq", "pacman -R"),
        Family::Other => return None,
    })
}
