use super::{
    testca::{Style, attach, blob, sign},
    *,
};
use crate::{library::NAMES, testpe::dll};
use std::path::PathBuf;

fn file() -> Vec<u8> {
    dll(NAMES[0], [310, 9, 16, 0], b"")
}
fn nvidia(time: &str) -> Signature {
    Signature::Nvidia {
        time: (!time.is_empty()).then(|| time.into()),
    }
}
fn why(s: Signature) -> String {
    match s {
        Signature::Broken(w) => format!("broken: {w}"),
        Signature::Unchecked(w) => format!("unchecked: {w}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn intact_signature_outlives_its_certificate() {
    // The certificate expired in 2022, the timestamp is from 2021.
    let signed = sign(file(), &Style::default());
    assert_eq!(check(&signed), nvidia("01.06.2021"));
    assert_eq!(check(&file()), Signature::Unsigned);
    // The checksum field is not covered, because signing itself changes it.
    let mut other = signed.clone();
    other[0x58 + 64] ^= 1;
    assert_eq!(check(&other), nvidia("01.06.2021"));
    let style = Style {
        years: (20, 49),
        stamp: None,
        ..Default::default()
    };
    assert_eq!(check(&sign(file(), &style)), nvidia(""));
}
#[test]
fn expired_without_a_valid_time_is_not_confirmed() {
    for stamp in [None, Some("20230601120000Z"), Some("19991231120000Z")] {
        let style = Style {
            stamp,
            ..Default::default()
        };
        let text = why(check(&sign(file(), &style)));
        assert!(text.starts_with("unchecked"), "{stamp:?} {text}");
    }
}
#[test]
fn any_change_of_the_file_breaks_the_signature() {
    let signed = sign(file(), &Style::default());
    let end = file().len();
    for at in [2, 0x58 + 70, 0x200, 0x3ff, end - 1] {
        let mut b = signed.clone();
        b[at] ^= 1;
        assert!(check(&b).broken(), "{at}");
    }
    let longer = [signed.as_slice(), b"extra"].concat();
    assert!(why(check(&longer)).contains("weitere Daten"));
    assert!(check(&signed[..signed.len() - 8]).broken());
    // The signature of another file.
    let other = blob(&dll(NAMES[0], [1, 0, 0, 0], b""), &Style::default());
    assert!(why(check(&attach(file(), &[other]))).contains("verändert"));
}
#[test]
fn forged_signature_values_are_noticed() {
    let good = blob(&file(), &Style::default());
    let (s, _) = Signed::parse(&good).unwrap();
    let place = |part: &[u8]| part.as_ptr() as usize - good.as_ptr() as usize;
    let last = place(s.signature) + s.signature.len() - 1;
    let attribute = place(s.attributes_raw) + s.attributes_raw.len() - 1;
    let content = place(s.content.body) + s.content.body.len() - 1;
    for at in [last, attribute, content] {
        let mut b = good.clone();
        b[at] ^= 1;
        assert!(check(&attach(file(), &[b])).broken(), "{at}");
    }
}
#[test]
fn other_signers_are_named_but_not_nvidia() {
    let style = |organization, trusted| Style {
        organization,
        trusted,
        ..Default::default()
    };
    let foreign = |name: &str, trusted| Signature::Foreign {
        name: name.into(),
        trusted,
    };
    let check = |s: &Style| check(&sign(file(), s));
    assert_eq!(check(&style("Mod Team", true)), foreign("Mod Team", true));
    assert_eq!(check(&style("Mod Team", false)), foreign("Mod Team", false));
    // The name alone proves nothing.
    let text = why(check(&style("NVIDIA Corporation", false)));
    assert!(text.contains("keiner hinterlegten Stelle"), "{text}");
    for near in ["NVIDIA Corporation Ltd", "NVIDIA", " NVIDIA Corporation"] {
        assert_eq!(check(&style(near, true)), foreign(near, true));
    }
    let tls = Style {
        usage: &[0x2b, 6, 1, 5, 5, 7, 3, 1],
        ..Default::default()
    };
    assert!(why(check(&tls)).starts_with("unchecked"));
}
#[test]
fn several_signatures() {
    let mine = Style {
        organization: "Studio",
        ..Default::default()
    };
    let both = [blob(&file(), &mine), blob(&file(), &Style::default())];
    assert!(check(&attach(file(), &both)).nvidia());
    let wrong = blob(&dll(NAMES[0], [1, 0, 0, 0], b""), &Style::default());
    assert!(check(&attach(file(), &[both[0].clone(), wrong])).broken());
    let mut padded = both[1].clone();
    padded.extend([0; 16]);
    let text = why(check(&attach(file(), &[padded])));
    assert!(text.contains("ungeschützte"), "{text}");
}
#[test]
fn damaged_input_never_panics() {
    let signed = sign(file(), &Style::default());
    for n in 0..signed.len() {
        assert!(!check(&signed[..n]).nvidia(), "{n}");
    }
    let start = file().len();
    for at in (0..0x200).chain(start..signed.len()) {
        for value in [0, 0x80, signed[at] ^ 1] {
            let mut b = signed.clone();
            b[at] = value;
            let _ = check(&b);
        }
    }
    // A length of 4 GiB in the certificate table.
    let huge = [&[0x30, 0x84, 0xff, 0xff, 0xff, 0xff][..], &[0; 64]].concat();
    assert!(why(check(&attach(file(), &[huge]))).contains("nicht lesbar"));
}
#[test]
fn results_are_stored_by_name() {
    let all = [
        nvidia("01.06.2021"),
        Signature::Broken("x".into()),
        Signature::Unsigned,
    ];
    let text = serde_json::to_string(&all).unwrap();
    assert!(
        text.contains(r#"{"Nvidia":{"time":"01.06.2021"}}"#),
        "{text}"
    );
    assert_eq!(serde_json::from_str::<Vec<Signature>>(&text).unwrap(), all);
}
#[test]
#[ignore = "Needs a directory with genuine NVIDIA DLLs in DLSS_TEST_DLLS. Never executes them."]
fn genuine_libraries() {
    let dir = PathBuf::from(std::env::var_os("DLSS_TEST_DLLS").unwrap());
    let mut count = 0;
    for path in crate::library::entries(&dir) {
        if path.extension().is_none_or(|e| e != "dll") {
            continue;
        }
        let mut b = std::fs::read(&path).unwrap();
        let start = std::time::Instant::now();
        let result = check(&b);
        println!(
            "{} · {} · {:?}",
            path.display(),
            result.label(),
            start.elapsed()
        );
        assert!(result.nvidia());
        let middle = b.len() / 2;
        b[middle] ^= 1;
        assert!(check(&b).broken());
        count += 1;
    }
    assert!(count > 0);
}
/// Everything except the digest of the file, for all versions NVIDIA has published.
#[test]
#[ignore = "Needs a directory with extracted signatures (*.p7) in DLSS_TEST_SIGNATURES"]
fn genuine_signatures() {
    let dir = PathBuf::from(std::env::var_os("DLSS_TEST_SIGNATURES").unwrap());
    let mut count = 0;
    for path in crate::library::entries(&dir) {
        let b = std::fs::read(&path).unwrap();
        let (s, _) = Signed::parse(&b).unwrap();
        let cert = s.signer().unwrap();
        let time = s.time(&ROOTS).unwrap().expect("timestamp");
        s.chain(&cert, &ROOTS.code, CODE_SIGNING, time)
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        count += 1;
    }
    println!("{count} Signaturen bestätigt");
    assert!(count > 0);
}
