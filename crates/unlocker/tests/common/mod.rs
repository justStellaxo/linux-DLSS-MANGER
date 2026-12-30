//! Fake sysfs and procfs trees.
#![allow(dead_code)]

use gpu_unlocker::*;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

pub const BOOT: &str = "0a7f8060-ae98-4227-8596-b36dfc8444cd";
pub const KERNEL: &str = "6.17.0-20-generic";
pub const OPEN: &str = "NVRM version: NVIDIA UNIX Open Kernel Module for x86_64  610.43.02  Release Build\nGCC version: gcc 15";
pub const AMPERE: &str = "0000:03:00.0";
pub const BLACKWELL_1: &str = "0000:01:00.0";
pub const BLACKWELL_2: &str = "0000:02:00.0";
pub const MIB: u64 = 1 << 20;

pub struct Machine {
    dir: tempfile::TempDir,
    pub sources: Sources,
}

impl Machine {
    /// Ubuntu with GRUB, UEFI without Secure Boot, a readable but empty log.
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut sources = Sources::below(dir.path());
        sources.taken_at = 10_000;
        sources.kernel_log = Some("Linux version 6.17.0\n".into());
        let m = Self { dir, sources };
        m.write("proc/sys/kernel/osrelease", KERNEL);
        m.write("proc/sys/kernel/random/boot_id", BOOT);
        m.write("proc/cmdline", "BOOT_IMAGE=/vmlinuz root=UUID=secret quiet");
        m.write(
            "etc/os-release",
            "NAME=\"Ubuntu\"\nID=ubuntu\nID_LIKE=debian\n",
        );
        m.write(
            "etc/default/grub",
            "GRUB_CMDLINE_LINUX_DEFAULT=\"quiet splash\"\n",
        );
        m.write(
            "usr/sbin/grub-mkconfig",
            "for x in ${sysconfdir}/default/grub.d/*.cfg ; do",
        );
        m.write(&format!("lib/modules/{KERNEL}/build/Makefile"), "");
        m.write("sys/power/suspend_stats/success", "0");
        m.dir("sys/kernel/iommu_groups");
        m.dir("sys/bus/pci/devices");
        m.secure_boot(false);
        m
    }

    /// Two RTX 5060 Ti and one RTX 3060 Ti with NVIDIA's stock open driver.
    pub fn example() -> Self {
        Self::example_with(0x2489)
    }

    pub fn example_with(ampere: u16) -> Self {
        let mut m = Self::new();
        m.write("proc/driver/nvidia/version", OPEN);
        m.write("sys/module/nvidia/version", "610.43.02");
        m.card(BLACKWELL_1, 0x2d04, "nvidia");
        m.card(BLACKWELL_2, 0x2d04, "nvidia");
        m.card(AMPERE, ampere, "nvidia");
        m.write("sys/bus/pci/devices/0000:01:00.0/boot_vga", "1");
        for pci in [BLACKWELL_1, BLACKWELL_2] {
            m.bar(pci, 16384 * MIB, Some(0x7fc0));
        }
        m.bar(AMPERE, 256 * MIB, Some(0x3fc0));
        m.sources.smi_query = Some(
            "0, 00000000:01:00.0, NVIDIA GeForce RTX 5060 Ti, 610.43.02, 16311\n\
             1, 00000000:02:00.0, NVIDIA GeForce RTX 5060 Ti, 610.43.02, 16311\n\
             2, 00000000:03:00.0, NVIDIA GeForce RTX 3060 Ti, 610.43.02, 8192\n"
                .into(),
        );
        m.matrix([
            ["X", "GNS", "CNS"],
            ["GNS", "X", "CNS"],
            ["CNS", "CNS", "X"],
        ]);
        m
    }

    pub fn path(&self, path: &str) -> PathBuf {
        self.dir.path().join(path)
    }

    pub fn dir(&self, path: &str) {
        fs::create_dir_all(self.path(path)).unwrap();
    }

    pub fn write(&self, path: &str, text: impl AsRef<[u8]>) {
        let path = self.path(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    pub fn remove(&self, path: &str) {
        let path = self.path(path);
        if path.is_dir() {
            fs::remove_dir_all(path).unwrap();
        } else {
            fs::remove_file(path).unwrap();
        }
    }

    pub fn card(&self, pci: &str, device: u16, driver: &str) {
        self.device(pci, 0x10de, device, driver);
    }

    pub fn device(&self, pci: &str, vendor: u16, device: u16, driver: &str) {
        let base = format!("sys/bus/pci/devices/{pci}");
        self.write(&format!("{base}/class"), "0x030000\n");
        self.write(&format!("{base}/vendor"), format!("0x{vendor:04x}\n"));
        self.write(&format!("{base}/device"), format!("0x{device:04x}\n"));
        if !driver.is_empty() {
            let bound = format!("sys/bus/pci/drivers/{driver}");
            self.dir(&bound);
            let module = driver.replace('-', "_");
            self.dir(&format!("sys/module/{module}"));
            let link = self.path(&bound).join("module");
            if !link.exists() {
                symlink(self.path(&format!("sys/module/{module}")), link).unwrap();
            }
            symlink(self.path(&bound), self.path(&base).join("driver")).unwrap();
        }
    }

    pub fn bar(&self, pci: &str, size: u64, mask: Option<u64>) {
        let base = format!("sys/bus/pci/devices/{pci}");
        let start = 0x40_0000_0000u64;
        let end = start + size - 1;
        self.write(
            &format!("{base}/resource"),
            format!("0x00000000a0000000 0x00000000a0ffffff 0x0000000000040200\n0x{start:016x} 0x{end:016x} 0x000000000014220c\n0x0 0x0 0x0\n"),
        );
        if let Some(mask) = mask {
            self.write(
                &format!("{base}/resource1_resize"),
                format!("{mask:016x}\n"),
            );
        }
    }

    pub fn matrix(&mut self, cells: [[&str; 3]; 3]) {
        let mut text = String::from(" \t\u{1b}[4mGPU0\tGPU1\tGPU2\u{1b}[0m\t\n");
        for (at, row) in cells.iter().enumerate() {
            text += &format!(" GPU{at}\t{}\t\n", row.join("\t"));
        }
        text += "\nLegend:\n\n  X    = Self\n  OK   = Status Ok\n";
        self.sources.smi_p2p_read = Some(text.clone());
        self.sources.smi_p2p_write = Some(text);
    }

    /// Module loaded in this boot with the given `targets`.
    pub fn load(&self, module: &str, targets: &str) {
        self.write(&format!("sys/module/{module}/version"), "2.0.0");
        self.write(&format!("sys/module/{module}/parameters/targets"), targets);
        self.write(
            "proc/cmdline",
            format!("quiet {module}.targets={targets} splash"),
        );
    }

    /// Kernel messages, one second apart, starting at 1000.
    pub fn log(&mut self, messages: &[&str]) {
        let mut text = String::new();
        for (at, message) in std::iter::once(&"Linux version 6.17.0")
            .chain(messages)
            .enumerate()
        {
            let line = serde_json::json!({
                "__REALTIME_TIMESTAMP": ((1000 + at as u64) * 1_000_000).to_string(),
                "_BOOT_ID": BOOT.replace('-', ""),
                "_HOSTNAME": "secret-host",
                "MESSAGE": message,
            });
            text += &format!("{line}\n");
        }
        self.sources.kernel_log = Some(text);
    }

    pub fn secure_boot(&self, on: bool) {
        self.write(
            "sys/firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c",
            [6, 0, 0, 0, u8::from(on)],
        );
    }

    pub fn scan(&self) -> Report {
        scan(&self.sources)
    }

    pub fn root(&self) -> &Path {
        self.dir.path()
    }
}

pub fn unlock<'a>(report: &'a Report, pci: &str, id: UnlockId) -> &'a Unlock {
    report.card(pci).unwrap().unlock(id).unwrap()
}

pub fn gpu<'a>(report: &'a Report, pci: &str) -> &'a Unlock {
    unlock(report, pci, UnlockId::GpuUnlock)
}
