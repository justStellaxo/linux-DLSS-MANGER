//! Reads parts of a large file on a web server, so that a few files can be taken from an archive.
use super::{Limits, Progress, agent, refused};
use anyhow::{Context, Result, ensure};
use std::{
    collections::VecDeque,
    io::{Error, Read, Seek, SeekFrom},
    sync::atomic::Ordering::Relaxed,
};
use ureq::ResponseExt;

const BLOCK: u64 = 1 << 20;
/// The wanted files take up about 4 MiB. More than this means a manipulated archive.
const TOTAL: u64 = 100 << 20;
/// Blocks kept in memory.
const KEPT: usize = 8;

pub struct Remote<'a> {
    agent: ureq::Agent,
    url: String,
    len: u64,
    at: u64,
    blocks: VecDeque<(u64, Vec<u8>)>,
    progress: &'a Progress,
}
impl<'a> Remote<'a> {
    pub fn open(url: &str, https: bool, limits: &Limits, progress: &'a Progress) -> Result<Self> {
        let mut r = Self {
            agent: agent(https, limits),
            url: url.into(),
            len: 1,
            at: 0,
            blocks: VecDeque::new(),
            progress,
        };
        r.load(0)?;
        Ok(r)
    }
    /// Loads the block with this number and learns the length of the file.
    fn load(&mut self, n: u64) -> Result<()> {
        let done = self.progress.done.load(Relaxed);
        ensure!(
            !self.progress.cancelled.load(Relaxed),
            "Download abgebrochen"
        );
        ensure!(done < TOTAL, "Datei ist größer als erlaubt");
        let (first, last) = (n * BLOCK, (n + 1) * BLOCK - 1);
        let mut response = self
            .agent
            .get(&self.url)
            .header("User-Agent", "Linux-DLSS-Manager")
            .header("Accept-Encoding", "identity")
            .header("Range", format!("bytes={first}-{last}"))
            .call()
            .map_err(refused)?;
        // "bytes 0-1048575/289406976"
        let range = response.headers().get("Content-Range");
        let range = range.and_then(|r| r.to_str().ok()?.strip_prefix("bytes "));
        let (range, len) = range
            .and_then(|r| r.split_once('/'))
            .context("Der Server liefert keine Teile von Dateien")?;
        let len: u64 = len.parse().context("Unbekannte Dateigröße")?;
        let end = (last + 1).min(len);
        ensure!(
            range == format!("{first}-{}", end.saturating_sub(1)) && first < end,
            "Der Server hat einen falschen Teil geliefert"
        );
        // The address behind the redirect answers the next requests directly.
        self.url = response.get_uri().to_string();
        let mut data = Vec::new();
        response
            .body_mut()
            .as_reader()
            .take(BLOCK)
            .read_to_end(&mut data)
            .context("Download unterbrochen, bitte erneut versuchen")?;
        ensure!(
            data.len() as u64 == end - first && (n == 0 || len == self.len),
            "Download unvollständig, bitte erneut versuchen"
        );
        self.len = len;
        self.progress.done.store(done + end - first, Relaxed);
        self.blocks.truncate(KEPT - 1);
        self.blocks.push_front((n, data));
        Ok(())
    }
}
impl Read for Remote<'_> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        if self.at >= self.len {
            return Ok(0);
        }
        let n = self.at / BLOCK;
        if !self.blocks.iter().any(|(known, _)| *known == n) {
            self.load(n).map_err(|e| Error::other(format!("{e:#}")))?
        }
        let block = self.blocks.iter().find(|(known, _)| *known == n);
        let rest = &block.unwrap().1[(self.at % BLOCK) as usize..];
        let count = rest.len().min(out.len());
        out[..count].copy_from_slice(&rest[..count]);
        self.at += count as u64;
        Ok(count)
    }
}
impl Seek for Remote<'_> {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let at = match to {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(n) => self.len.checked_add_signed(n),
            SeekFrom::Current(n) => self.at.checked_add_signed(n),
        };
        self.at = at.ok_or(std::io::ErrorKind::InvalidInput)?;
        Ok(self.at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::Write,
        net::TcpListener,
        sync::{Arc, atomic::AtomicUsize},
        thread,
        time::Duration,
    };
    /// Answers range requests. Returns the address and the number of requests.
    fn serve(file: Vec<u8>, ranges: bool) -> (String, Arc<AtomicUsize>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/x", l.local_addr().unwrap());
        let count = Arc::new(AtomicUsize::new(0));
        let seen = count.clone();
        thread::spawn(move || {
            for s in l.incoming() {
                let mut s = s.unwrap();
                let mut request = [0; 4096];
                let n = s.read(&mut request).unwrap_or(0);
                let text = String::from_utf8_lossy(&request[..n]).to_lowercase();
                let Some((_, range)) = text.split_once("range: bytes=") else {
                    continue;
                };
                seen.fetch_add(1, Relaxed);
                let (a, b) = range.lines().next().unwrap().split_once('-').unwrap();
                let a: usize = a.parse().unwrap();
                let b = (b.trim().parse::<usize>().unwrap() + 1).min(file.len());
                let range = match ranges {
                    true => format!("Content-Range: bytes {a}-{}/{}\r\n", b - 1, file.len()),
                    false => String::new(),
                };
                let head = format!(
                    "HTTP/1.1 206 Partial Content\r\n{range}Content-Length: {}\r\nConnection: close\r\n\r\n",
                    b - a
                );
                let _ = s.write_all(&[head.as_bytes(), &file[a..b]].concat());
            }
        });
        (url, count)
    }
    const LIMITS: Limits = Limits {
        connect: Duration::from_secs(5),
        stall: Duration::from_secs(5),
    };
    #[test]
    fn takes_one_file_out_of_a_large_archive() {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let plain = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        for (name, len) in [("a", 5 << 20), ("bin/x64/b", 3 << 19), ("c", 4 << 20)] {
            zip.start_file(name, plain).unwrap();
            zip.write_all(&vec![name.len() as u8; len]).unwrap();
        }
        let file = zip.finish().unwrap().into_inner();
        let (url, count) = serve(file, true);
        let p = Progress::default();
        let remote = Remote::open(&url, false, &LIMITS, &p).unwrap();
        let mut archive = zip::ZipArchive::new(remote).unwrap();
        let mut b = Vec::new();
        let mut entry = archive.by_name("bin/x64/b").unwrap();
        entry.read_to_end(&mut b).unwrap();
        assert_eq!(b, vec![9; 3 << 19]);
        assert!(count.load(Relaxed) <= 6, "{}", count.load(Relaxed));
        assert!(p.done.load(Relaxed) < 6 << 20);
    }
    #[test]
    fn refuses_servers_without_ranges_and_stops_on_cancel() {
        let p = Progress::default();
        let (url, _) = serve(vec![1; 10], false);
        assert!(Remote::open(&url, false, &LIMITS, &p).is_err());
        let (url, _) = serve(vec![1; 3 << 20], true);
        let mut r = Remote::open(&url, false, &LIMITS, &p).unwrap();
        r.seek(SeekFrom::End(-1)).unwrap();
        assert_eq!(r.read(&mut [0; 9]).unwrap(), 1);
        assert!(r.seek(SeekFrom::Current(-(4 << 20))).is_err());
        p.cancel();
        r.seek(SeekFrom::Start(1 << 20)).unwrap();
        let e = r.read(&mut [0; 9]).unwrap_err().to_string();
        assert!(e.contains("abgebrochen"), "{e}");
    }
}
