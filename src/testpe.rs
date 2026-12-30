//! Minimal x86-64 DLL image with an export name and a version resource. Contains no code.
fn put(b: &mut [u8], at: usize, bytes: &[u8]) {
    b[at..at + bytes.len()].copy_from_slice(bytes)
}
fn dwords(b: &mut [u8], at: usize, values: &[u32]) {
    for (i, v) in values.iter().enumerate() {
        put(b, at + 4 * i, &v.to_le_bytes())
    }
}
/// `tail` is appended after the image to get distinct files of the same version.
pub fn dll(name: &str, version: [u16; 4], tail: &[u8]) -> Vec<u8> {
    const RVA: u32 = 0x1000;
    const RAW: usize = 0x200;
    let mut b = vec![0; 0x400];
    put(&mut b, 0, b"MZ");
    dwords(&mut b, 0x3c, &[0x40]);
    put(&mut b, 0x40, b"PE\0\0");
    put(&mut b, 0x44, &0x8664_u16.to_le_bytes());
    put(&mut b, 0x46, &1_u16.to_le_bytes());
    put(&mut b, 0x54, &240_u16.to_le_bytes());
    put(&mut b, 0x56, &0x2022_u16.to_le_bytes());
    let opt = 0x58;
    put(&mut b, opt, &0x20b_u16.to_le_bytes());
    put(&mut b, opt + 24, &0x1_8000_0000_u64.to_le_bytes());
    dwords(&mut b, opt + 32, &[0x1000, 0x200]);
    put(&mut b, opt + 48, &6_u16.to_le_bytes());
    dwords(&mut b, opt + 56, &[0x2000, 0x200]);
    put(&mut b, opt + 68, &2_u16.to_le_bytes());
    dwords(&mut b, opt + 108, &[16]);
    dwords(&mut b, opt + 112, &[RVA, 40]);
    dwords(&mut b, opt + 128, &[RVA + 0x80, 0x100]);
    let section = opt + 240;
    put(&mut b, section, b".rdata");
    dwords(&mut b, section + 8, &[0x200, RVA, 0x200, RAW as u32]);
    dwords(&mut b, section + 36, &[0x4000_0040]);
    // Export directory, name at +0x40.
    dwords(&mut b, RAW + 12, &[RVA + 0x40, 1]);
    put(&mut b, RAW + 0x40, name.as_bytes());
    // Resource tree: type 16 (version), id 1, language 1033.
    let res = RAW + 0x80;
    for (at, id, next) in [
        (0, 16, 0x8000_0018),
        (0x18, 1, 0x8000_0030),
        (0x30, 1033, 0x48),
    ] {
        put(&mut b, res + at + 14, &1_u16.to_le_bytes());
        dwords(&mut b, res + at + 16, &[id, next]);
    }
    dwords(&mut b, res + 0x48, &[RVA + 0x80 + 0x58, 92, 0, 0]);
    let info = res + 0x58;
    put(&mut b, info, &92_u16.to_le_bytes());
    put(&mut b, info + 2, &52_u16.to_le_bytes());
    for (i, c) in "VS_VERSION_INFO".encode_utf16().enumerate() {
        put(&mut b, info + 6 + 2 * i, &c.to_le_bytes());
    }
    let [major, minor, patch, build] = version.map(u32::from);
    let (high, low) = (major << 16 | minor, patch << 16 | build);
    dwords(
        &mut b,
        info + 40,
        &[0xfeef_04bd, 0x1_0000, high, low, high, low, 0x3f, 0, 4, 2],
    );
    b.extend_from_slice(tail);
    b
}
