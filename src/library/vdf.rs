//! Small readers for the two Valve formats that steamlocate does not cover well enough.
const DEPTH: usize = 32;

/// Direct children of the first top-level object in a text VDF, values only.
pub fn fields(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut key: Option<String> = None;
    let mut depth = 0_usize;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' => {
                depth += 1;
                key = None
            }
            '}' => {
                depth = depth.saturating_sub(1);
                key = None;
                if depth == 0 {
                    break;
                }
            }
            '/' if chars.peek() == Some(&'/') => while chars.next().is_some_and(|c| c != '\n') {},
            '"' => {
                let mut token = String::new();
                loop {
                    match chars.next() {
                        None => return out,
                        Some('"') => break,
                        Some('\\') => match chars.next() {
                            None => return out,
                            Some('n') => token.push('\n'),
                            Some('t') => token.push('\t'),
                            Some(c) => token.push(c),
                        },
                        Some(c) => token.push(c),
                    }
                }
                match key.take() {
                    Some(k) if depth == 1 => out.push((k, token)),
                    Some(_) => {}
                    None => key = Some(token),
                }
            }
            _ => {}
        }
    }
    out
}

/// Passes every text value with the names of the objects around it. `None` if the file is damaged.
pub fn walk(text: &str, mut visit: impl FnMut(&[String], &str, String)) -> Option<()> {
    let mut path: Vec<String> = Vec::new();
    let mut key: Option<String> = None;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' => path.push(key.take()?),
            '}' => {
                path.pop()?;
                key = None
            }
            '/' if chars.peek() == Some(&'/') => while chars.next().is_some_and(|c| c != '\n') {},
            '"' => {
                let mut token = String::new();
                loop {
                    match chars.next()? {
                        '"' => break,
                        '\\' => token.push(chars.next()?),
                        c => token.push(c),
                    }
                }
                match key.take() {
                    Some(name) => visit(&path, &name, token),
                    None => key = Some(token),
                }
            }
            _ => {}
        }
    }
    (path.is_empty() && text.contains('{')).then_some(())
}

/// Names of the objects at the given depth, for example the tools in `compatibilitytool.vdf`.
pub fn objects(text: &str, wanted: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut last = String::new();
    let mut depth = 0_usize;
    for (i, part) in text.split('"').enumerate() {
        if i % 2 == 1 {
            last = part.into();
            continue;
        }
        for c in part.chars() {
            match c {
                '{' => {
                    if depth == wanted {
                        out.push(std::mem::take(&mut last))
                    }
                    depth += 1
                }
                '}' => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
    }
    out
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shortcut {
    pub id: u32,
    pub name: String,
    pub exe: String,
    pub dir: String,
    pub options: String,
}

struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (head, tail) = self.0.split_at_checked(n)?;
        self.0 = tail;
        Some(head)
    }
    fn text(&mut self) -> Option<String> {
        let end = self.0.iter().position(|b| *b == 0)?;
        let s = String::from_utf8_lossy(self.take(end)?).into_owned();
        self.take(1)?;
        Some(s)
    }
    /// Consumes a value. Unknown types end the parse because their length is not known.
    fn skip(&mut self, kind: u8, depth: usize) -> Option<()> {
        match kind {
            0 => {
                if depth == 0 {
                    return None;
                }
                loop {
                    let kind = self.take(1)?[0];
                    if matches!(kind, 8 | 11) {
                        return Some(());
                    }
                    self.text()?;
                    self.skip(kind, depth - 1)?
                }
            }
            1 => self.text().map(drop),
            2 | 3 | 4 | 6 => self.take(4).map(drop),
            7 | 10 => self.take(8).map(drop),
            _ => None,
        }
    }
    fn shortcut(&mut self) -> Option<Shortcut> {
        let mut s = Shortcut::default();
        loop {
            let kind = self.take(1)?[0];
            if matches!(kind, 8 | 11) {
                return Some(s);
            }
            let key = self.text()?.to_ascii_lowercase();
            match (kind, key.as_str()) {
                (2, "appid") => s.id = u32::from_le_bytes(self.take(4)?.try_into().ok()?),
                (1, "appname") => s.name = self.text()?,
                (1, "exe") => s.exe = self.text()?,
                (1, "startdir") => s.dir = self.text()?,
                (1, "launchoptions") => s.options = self.text()?,
                _ => self.skip(kind, DEPTH)?,
            }
        }
    }
}

/// Reads `shortcuts.vdf`. A damaged file yields the entries before the damage.
pub fn shortcuts(data: &[u8]) -> Vec<Shortcut> {
    let mut out = Vec::new();
    let mut r = Reader(data);
    if r.take(1) != Some(&[0]) || r.text().is_none() {
        return out;
    }
    while r.take(1) == Some(&[0]) && r.text().is_some() {
        let Some(s) = r.shortcut() else { break };
        out.push(s)
    }
    out
}

#[cfg(test)]
pub fn sample(entries: &[(u32, &str, &str, &str)]) -> Vec<u8> {
    let mut b = b"\0shortcuts\0".to_vec();
    for (i, (id, name, exe, dir)) in entries.iter().enumerate() {
        b.extend(format!("\0{i}\0\x02appid\0").bytes());
        b.extend(id.to_le_bytes());
        b.extend(format!("\x01AppName\0{name}\0\x01Exe\0{exe}\0\x01StartDir\0{dir}\0").bytes());
        b.extend(b"\x02IsHidden\0\x01\x02\0\0\0tags\0\x010\0Favorit\0\x08\x08");
    }
    b.extend(b"\x08\x08");
    b
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn binary_shortcuts_and_every_truncation() {
        let data = sample(&[
            (0x0102_0801, "Eins", "\"/g/a.exe\"", "/g"),
            (u32::MAX, "Zwei", "/g/b", ""),
        ]);
        let all = shortcuts(&data);
        assert_eq!(all.len(), 2);
        assert_eq!(
            (all[0].id, all[1].name.as_str(), all[0].dir.as_str()),
            (0x0102_0801, "Zwei", "/g")
        );
        for n in 0..data.len() {
            assert!(all.starts_with(&shortcuts(&data[..n])));
        }
        for n in 0..data.len() {
            let mut broken = data.clone();
            broken[n] ^= 0xff;
            shortcuts(&broken);
        }
    }
    #[test]
    fn hostile_nesting_is_bounded() {
        let mut data = b"\0shortcuts\0\0".to_vec();
        data.extend(b"0\0".iter().chain(&b"\0x\0".repeat(200_000)));
        assert!(shortcuts(&data).is_empty());
        assert!(fields(&"{".repeat(100_000)).is_empty());
    }
    #[test]
    fn text_fields_only_from_the_first_level() {
        let text = "\"AppState\"\n{ // hinweis \"x\"\n \"installdir\" \"A \\\"B\\\"\" \"UserConfig\" { \"installdir\" \"falsch\" } \"StateFlags\" \"6\" }";
        assert_eq!(
            fields(text),
            [
                ("installdir".into(), "A \"B\"".into()),
                ("StateFlags".into(), "6".into())
            ]
        );
        for n in 0..text.len() {
            fields(&text[..n]);
            objects(&text[..n], 1);
        }
        assert_eq!(objects(text, 1), ["UserConfig"]);
    }
}
