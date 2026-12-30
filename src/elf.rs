//! Name and version of a Linux library, read without loading it.
use anyhow::{Context, Result, ensure};

pub struct Library {
    /// The name the library gives itself, for example `libnvidia-ngx-dlss.so.310.9.16`.
    pub soname: String,
    /// Has the section `.nvsig`. NVIDIA's loader refuses libraries without it.
    pub signed: bool,
}
fn slice(data: &[u8], at: u64, len: u64) -> Option<&[u8]> {
    let end = at.checked_add(len)?;
    data.get(usize::try_from(at).ok()?..usize::try_from(end).ok()?)
}
fn number(data: &[u8], at: u64, len: u64) -> Option<u64> {
    let bytes = slice(data, at, len)?.iter().rev();
    Some(bytes.fold(0, |n, b| n << 8 | u64::from(*b)))
}
/// Text up to the terminating zero, at most 255 bytes.
fn text(data: &[u8], at: u64) -> Option<&str> {
    let rest = data.get(usize::try_from(at).ok()?..)?;
    let end = rest.iter().take(256).position(|b| *b == 0)?;
    std::str::from_utf8(&rest[..end]).ok()
}
fn soname(data: &[u8]) -> Option<String> {
    let (table, size, count) = (
        number(data, 0x20, 8)?,
        number(data, 0x36, 2)?,
        number(data, 0x38, 2)?,
    );
    let segments: Vec<_> = (0..count)
        .map_while(|i| slice(data, table.checked_add(i * size)?, 56))
        .collect();
    let dynamic = segments.iter().find(|s| number(s, 0, 4) == Some(2))?;
    let dynamic = slice(data, number(dynamic, 8, 8)?, number(dynamic, 32, 8)?)?;
    let entry = |tag| {
        let mut all = dynamic.as_chunks::<16>().0.iter();
        let found = all.find(|e| number(&e[..], 0, 8) == Some(tag))?;
        number(found, 8, 8)
    };
    // DT_STRTAB is an address in memory. Find the segment that puts it there.
    let (name, address) = (entry(14)?, entry(5)?);
    let start = segments.iter().find_map(|s| {
        let inside = address.checked_sub(number(s, 16, 8)?)?;
        (number(s, 0, 4)? == 1 && inside < number(s, 32, 8)?)
            .then(|| number(s, 8, 8)?.checked_add(inside))?
    })?;
    text(data, start.checked_add(name)?).map(Into::into)
}
fn section(data: &[u8], name: &str) -> Option<bool> {
    let (table, size, count, names) = (
        number(data, 0x28, 8)?,
        number(data, 0x3a, 2)?,
        number(data, 0x3c, 2)?,
        number(data, 0x3e, 2)?,
    );
    let header = |i: u64| slice(data, table.checked_add(i * size)?, 64);
    let names = number(header(names)?, 24, 8)?;
    Some((0..count).any(|i| {
        let find = || {
            let h = header(i)?;
            slice(data, number(h, 24, 8)?, number(h, 32, 8)?.max(1))?;
            text(data, names.checked_add(number(h, 0, 4)?)?)
        };
        find() == Some(name)
    }))
}
pub fn read(data: &[u8]) -> Result<Library> {
    // ELF, 64 bit, little endian, shared library, x86-64.
    ensure!(
        data.get(..6) == Some(b"\x7fELF\x02\x01") && data.get(16..20) == Some(&[3, 0, 0x3e, 0]),
        "keine Linux-Bibliothek für x86-64"
    );
    Ok(Library {
        soname: soname(data).context("Name der Linux-Bibliothek ist nicht lesbar")?,
        signed: section(data, ".nvsig").unwrap_or(false),
    })
}

/// Smallest library with these properties. TEST DATA, cannot be executed.
#[cfg(test)]
pub fn library(soname: &str, signed: bool, tail: &[u8]) -> Vec<u8> {
    let mut b = vec![0; 0x400];
    let mut put = |at: usize, bytes: &[u8]| b[at..at + bytes.len()].copy_from_slice(bytes);
    put(0, b"\x7fELF\x02\x01\x01");
    put(16, &[3, 0, 0x3e, 0]);
    put(0x20, &[0x40]);
    put(0x28, &[0, 1]);
    put(0x36, &[56, 0, 2, 0, 64, 0, 3, 0, 1, 0]);
    // Loads the whole file at address 0x1000, then names the dynamic table.
    put(0x40, &[1]);
    put(0x40 + 16, &[0, 0x10]);
    put(0x40 + 32, &[0, 4]);
    put(0x78, &[2]);
    put(0x78 + 8, &[0, 3]);
    put(0x78 + 32, &[48]);
    put(0x300, &[14, 0, 0, 0, 0, 0, 0, 0, 1]);
    put(0x310, &[5, 0, 0, 0, 0, 0, 0, 0, 0x80, 0x13]);
    put(0x381, soname.as_bytes());
    // Section 1 holds the names, section 2 the mark of NVIDIA.
    put(0x140 + 24, &[0x50, 3]);
    put(0x180, &[1]);
    put(0x180 + 24, &[0x60, 3]);
    put(0x180 + 32, &[8]);
    put(0x351, if signed { b".nvsig" } else { b".other" });
    b.extend(tail);
    b
}

#[cfg(test)]
mod tests {
    use super::*;
    const NAME: &str = "libnvidia-ngx-dlss.so.310.9.16";

    #[test]
    fn reads_name_and_mark() {
        for signed in [true, false] {
            let found = read(&library(NAME, signed, b"tail")).unwrap();
            assert_eq!((found.soname.as_str(), found.signed), (NAME, signed));
        }
    }
    #[test]
    fn damaged_input_never_panics() {
        let good = library(NAME, true, b"");
        for n in 0..good.len() {
            let _ = read(&good[..n]);
        }
        for at in 0..good.len() {
            for value in [0, 1, 0x7f, 0xff] {
                let mut b = good.clone();
                b[at] = value;
                let _ = read(&b);
            }
            let mut b = good.clone();
            let end = (at + 8).min(b.len());
            b[at..end].fill(0xff);
            let _ = read(&b);
        }
        for bad in [&b""[..], b"MZ", &crate::testpe::dll("x", [1; 4], b"")] {
            assert!(read(bad).is_err());
        }
    }
    #[test]
    #[ignore = "Needs a directory with genuine NVIDIA libraries in DLSS_TEST_NATIVE. Never loads them."]
    fn genuine_libraries() {
        let dir = std::env::var_os("DLSS_TEST_NATIVE").unwrap();
        let mut count = 0;
        for path in crate::library::entries(std::path::Path::new(&dir)) {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let found = read(&std::fs::read(&path).unwrap()).unwrap();
            println!("{name} · .nvsig {}", found.signed);
            assert_eq!(found.soname, name);
            assert_eq!(found.signed, !name.ends_with("310.6.0"));
            count += 1;
        }
        assert!(count > 0);
    }
}
