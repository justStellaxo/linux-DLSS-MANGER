//! Origin of a library: checks Authenticode signatures down to pinned root certificates.
//!
//! Not checked: whether a certificate was revoked later. That would need a network request.
use pki_types::{
    CertificateDer, SignatureVerificationAlgorithm, TrustAnchor, UnixTime, alg_id, pem::PemObject,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256, Sha384, Sha512};
use std::sync::LazyLock;
use webpki::{EndEntityCert, KeyUsage, anchor_from_trusted_cert, ring as alg};

mod cms;
#[cfg(test)]
pub mod testca;
#[cfg(test)]
mod tests;
use cms::{INTEGER, OCTETS, OID, SEQUENCE, SET, Signed, Tlv, list};

/// Raised when the check changes, so that stored results are renewed.
pub const REVISION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Signature {
    /// Unchanged and signed by NVIDIA Corporation. `time` is the confirmed time of signing.
    Nvidia {
        time: Option<String>,
    },
    /// Changed after signing, or not signed by the holder of the certificate.
    Broken(String),
    /// Unchanged, but signed by someone else. `trusted` if the name was confirmed.
    Foreign {
        name: String,
        trusted: bool,
    },
    Unsigned,
    /// Nothing is known about the origin.
    Unchecked(String),
}
impl Signature {
    pub fn nvidia(&self) -> bool {
        matches!(self, Self::Nvidia { .. })
    }
    pub fn broken(&self) -> bool {
        matches!(self, Self::Broken(_))
    }
    pub fn label(&self) -> String {
        match self {
            Self::Nvidia { time: Some(t) } => format!("Von NVIDIA signiert, unverändert ({t})"),
            Self::Nvidia { time: None } => "Von NVIDIA signiert, unverändert".into(),
            Self::Broken(why) => format!("Signatur beschädigt · {why}"),
            Self::Foreign {
                name,
                trusted: true,
            } => format!("Von jemand anderem signiert · {name}"),
            Self::Foreign { name, .. } => {
                format!("Von jemand anderem signiert · nennt sich „{name}“, Name nicht bestätigt")
            }
            Self::Unsigned => "Nicht signiert".into(),
            Self::Unchecked(why) => format!("Signatur nicht prüfbar · {why}"),
        }
    }
}

const NVIDIA: &str = "NVIDIA Corporation";
/// The certificate table of a genuine file has about 20 KiB.
const TABLE_MAX: usize = 1 << 20;

struct Trust {
    code: Vec<TrustAnchor<'static>>,
    time: Vec<TrustAnchor<'static>>,
}
/// Roots of all signatures NVIDIA has published in NVIDIA/DLSS and NVIDIA-RTX/Streamline since 2021.
static ROOTS: LazyLock<Trust> = LazyLock::new(|| {
    let [g4, assured, entrust] = [
        include_bytes!("signature/roots/digicert-trusted-root-g4.pem").as_slice(),
        include_bytes!("signature/roots/digicert-assured-id-root-ca.pem"),
        include_bytes!("signature/roots/entrust-net-2048.pem"),
    ]
    .map(|pem| anchor(&CertificateDer::from_pem_slice(pem).expect("embedded certificate")));
    #[allow(unused_mut)]
    let mut trust = Trust {
        code: vec![g4.clone(), assured.clone()],
        // Entrust only confirmed the time of some signatures.
        time: vec![g4, assured, entrust],
    };
    #[cfg(test)]
    {
        trust.code.push(testca::root());
        trust.time.push(testca::root());
    }
    trust
});
fn anchor(cert: &CertificateDer<'_>) -> TrustAnchor<'static> {
    anchor_from_trusted_cert(cert)
        .expect("valid root certificate")
        .to_owned()
}
/// NVIDIA certificates whose keys were stolen in 2022 and used for malware.
/// https://www.bleepingcomputer.com/news/security/malware-now-using-nvidias-stolen-code-signing-certificates/
const STOLEN: [[u8; 16]; 2] = [
    0x43bb437d609866286dd839e1d00309f5_u128.to_be_bytes(),
    0x14781bc862e8dc503a559346f5dcc518_u128.to_be_bytes(),
];

const SPC_INDIRECT_DATA: &[u8] = &[0x2b, 6, 1, 4, 1, 0x82, 0x37, 2, 1, 4];
const SPC_PE_IMAGE: &[u8] = &[0x2b, 6, 1, 4, 1, 0x82, 0x37, 2, 1, 15];
const NESTED: &[u8] = &[0x2b, 6, 1, 4, 1, 0x82, 0x37, 2, 4, 1];
const TIMESTAMP: &[u8] = &[0x2b, 6, 1, 4, 1, 0x82, 0x37, 3, 3, 1];
const COUNTERSIGNATURE: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 1, 9, 6];
const TST_INFO: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 1, 9, 16, 1, 4];
const CONTENT_TYPE: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 1, 9, 3];
const MESSAGE_DIGEST: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 1, 9, 4];
const RSA_PSS: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 1, 1, 10];
const ORGANIZATION: &[u8] = &[0x55, 4, 10];
const COMMON_NAME: &[u8] = &[0x55, 4, 3];
const CODE_SIGNING: &[u8] = &[0x2b, 6, 1, 5, 5, 7, 3, 3];
const TIME_STAMPING: &[u8] = &[0x2b, 6, 1, 5, 5, 7, 3, 8];

type Algorithm = &'static dyn SignatureVerificationAlgorithm;
/// Grouped by hash, see `Hash::algorithms`.
static ALGORITHMS: [Algorithm; 7] = [
    alg::RSA_PKCS1_2048_8192_SHA256,
    alg::ECDSA_P256_SHA256,
    alg::ECDSA_P384_SHA256,
    alg::RSA_PKCS1_2048_8192_SHA384,
    alg::ECDSA_P256_SHA384,
    alg::ECDSA_P384_SHA384,
    alg::RSA_PKCS1_2048_8192_SHA512,
];
#[derive(Clone, Copy, Debug, PartialEq)]
enum Hash {
    Sha256,
    Sha384,
    Sha512,
}
impl Hash {
    fn new(oid: &[u8]) -> Result<Self, Fault> {
        match oid {
            [0x60, 0x86, 0x48, 1, 0x65, 3, 4, 2, 1] => Ok(Self::Sha256),
            [0x60, 0x86, 0x48, 1, 0x65, 3, 4, 2, 2] => Ok(Self::Sha384),
            [0x60, 0x86, 0x48, 1, 0x65, 3, 4, 2, 3] => Ok(Self::Sha512),
            _ => Err(unknown("veraltetes oder unbekanntes Prüfsummenverfahren")),
        }
    }
    fn digest(self, parts: &[&[u8]]) -> Vec<u8> {
        fn run<D: Digest>(parts: &[&[u8]]) -> Vec<u8> {
            let mut d = D::new();
            parts.iter().for_each(|p| d.update(p));
            d.finalize().to_vec()
        }
        match self {
            Self::Sha256 => run::<Sha256>(parts),
            Self::Sha384 => run::<Sha384>(parts),
            Self::Sha512 => run::<Sha512>(parts),
        }
    }
    fn algorithms(self) -> &'static [Algorithm] {
        match self {
            Self::Sha256 => &ALGORITHMS[..3],
            Self::Sha384 => &ALGORITHMS[3..6],
            Self::Sha512 => &ALGORITHMS[6..],
        }
    }
}

/// Why a signature was not confirmed.
#[derive(Debug)]
enum Fault {
    Broken(String),
    Unknown(String),
}
fn broken(why: &str) -> Fault {
    Fault::Broken(why.into())
}
fn unknown(why: &str) -> Fault {
    Fault::Unknown(why.into())
}
impl From<Fault> for Signature {
    fn from(f: Fault) -> Self {
        match f {
            Fault::Broken(s) => Self::Broken(s),
            Fault::Unknown(s) => Self::Unchecked(s),
        }
    }
}

/// Position of the parts of a PE file that a signature does not cover.
struct Layout<'a> {
    /// The file without them, in order.
    covered: [&'a [u8]; 3],
    /// Empty without a signature.
    table: &'a [u8],
}
fn number(data: &[u8], at: usize) -> Option<usize> {
    let bytes = data.get(at..at.checked_add(4)?)?;
    usize::try_from(u32::from_le_bytes(bytes.try_into().ok()?)).ok()
}
fn layout(data: &[u8]) -> Result<Layout<'_>, Fault> {
    let header = || {
        let pe = number(data, 0x3c)?;
        let optional = pe.checked_add(24)?;
        let magic = data.get(optional..optional.checked_add(2)?)?;
        let directory = optional.checked_add(match magic {
            [0x0b, 1] => 128,
            [0x0b, 2] => 144,
            _ => return None,
        })?;
        let known = data.get(pe..pe + 4)? == b"PE\0\0" && number(data, directory - 36)? > 4;
        Some((optional + 64, directory)).filter(|_| known)
    };
    let (checksum, directory) = header().ok_or_else(|| unknown("kein vollständiges PE-Abbild"))?;
    let incomplete = || unknown("kein vollständiges PE-Abbild");
    let start = number(data, directory).ok_or_else(incomplete)?;
    let size = number(data, directory + 4).ok_or_else(incomplete)?;
    let (start, end) = match (start, size) {
        (0, 0) => (data.len(), data.len()),
        _ => (start, start.saturating_add(size)),
    };
    if start < directory + 8 || end > data.len() {
        return Err(broken("die Signatur ist abgeschnitten"));
    }
    if end < data.len() {
        return Err(broken("hinter der Signatur stehen weitere Daten"));
    }
    if size > TABLE_MAX {
        return Err(unknown("ungewöhnlich große Signatur"));
    }
    Ok(Layout {
        covered: [
            &data[..checksum],
            &data[checksum + 4..directory],
            &data[directory + 8..start],
        ],
        table: &data[start..end],
    })
}
/// The signatures in the certificate table.
fn blobs(mut table: &[u8]) -> Result<Vec<&[u8]>, Fault> {
    let mut out = Vec::new();
    while !table.is_empty() {
        let len = number(table, 0).unwrap_or(0);
        if len < 8 || len > table.len() || out.len() == 8 {
            return Err(broken("die Signaturtabelle ist fehlerhaft"));
        }
        if table[4..8] != [0, 2, 2, 0] {
            return Err(unknown("unbekannte Art von Signatur"));
        }
        out.push(&table[8..len]);
        table = &table[len.next_multiple_of(8).min(table.len())..];
    }
    Ok(out)
}

/// Text values of a name, cleaned for display.
fn names(name: &[u8], wanted: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    for set in list(name).all().unwrap_or_default() {
        for pair in list(set.body).all().unwrap_or_default() {
            let mut l = list(pair.body);
            if l.take(OID).is_some_and(|o| o.body == wanted)
                && let Some(v) = l.next()
            {
                let text = String::from_utf8_lossy(v.body);
                let clean = text.chars().filter(|c| !c.is_control() && *c != '\u{202e}');
                out.push(clean.take(80).collect())
            }
        }
    }
    out
}
impl Signed<'_> {
    /// Finds the certificate and checks that its key signed the content. Says nothing about trust.
    fn signer(&self) -> Result<CertificateDer<'_>, Fault> {
        let hash = Hash::new(self.digest)?;
        let kind = self.attribute(CONTENT_TYPE);
        let digest = self.attribute(MESSAGE_DIGEST);
        if kind.is_none_or(|k| k.body != self.kind)
            || digest.is_none_or(|d| d.tag != OCTETS || d.body != hash.digest(&[self.content.body]))
        {
            return Err(broken("die signierten Angaben passen nicht zusammen"));
        }
        for der in self.certs.iter().map(|c| CertificateDer::from(*c)) {
            let Ok(cert) = EndEntityCert::try_from(&der) else {
                continue;
            };
            if cert.issuer() != self.issuer || cert.serial() != self.serial {
                continue;
            }
            if STOLEN.iter().any(|s| s == self.serial) {
                return Err(broken("erstellt mit einem gestohlenen NVIDIA-Zertifikat"));
            }
            if self.algorithm == RSA_PSS {
                return Err(unknown("nicht unterstütztes Signaturverfahren"));
            }
            // Signed as a set, stored with the tag of the field.
            let message = [&[SET], &self.attributes_raw[1..]].concat();
            for a in hash.algorithms() {
                match cert.verify_signature(*a, &message, self.signature) {
                    Ok(()) => return Ok(der.clone()),
                    Err(webpki::Error::InvalidSignatureForPublicKey) => {
                        // An RSA key with 2048 bits takes 294 bytes. Shorter ones are refused unseen.
                        let key = cert.subject_public_key_info();
                        return Err(
                            if a.public_key_alg_id() == alg_id::RSA_ENCRYPTION && key.len() < 290 {
                                unknown("der Schlüssel ist zu kurz")
                            } else {
                                broken("die Unterschrift passt nicht zum Zertifikat")
                            },
                        );
                    }
                    Err(_) => {}
                }
            }
            return Err(unknown("nicht unterstütztes Signaturverfahren"));
        }
        Err(unknown("das Zertifikat des Unterzeichners fehlt"))
    }
    fn chain(
        &self,
        cert: &CertificateDer<'_>,
        roots: &[TrustAnchor<'static>],
        usage: &'static [u8],
        at: UnixTime,
    ) -> Result<(), webpki::Error> {
        let others: Vec<_> = self.certs.iter().map(|c| (*c).into()).collect();
        let usage = KeyUsage::required(usage);
        EndEntityCert::try_from(cert)?
            .verify_for_usage(&ALGORITHMS, roots, &others, at, usage, None, None)
            .map(|_| ())
    }
    /// The time confirmed by a timestamp service, or why there is none.
    fn time(&self, trust: &Trust) -> Result<Option<UnixTime>, Fault> {
        let mut found = self.unsigned.iter().filter(|a| a.oid == TIMESTAMP);
        let Some(token) = found.next() else {
            return if self.unsigned.iter().any(|a| a.oid == COUNTERSIGNATURE) {
                Err(unknown("älteres Zeitstempelverfahren"))
            } else {
                Ok(None)
            };
        };
        let bad = || unknown("der Zeitstempel ist nicht lesbar");
        let (token, _) = Signed::parse(token.values).ok_or_else(bad)?;
        if token.kind != TST_INFO || token.content.tag != OCTETS {
            return Err(bad());
        }
        let cert = token
            .signer()
            .map_err(|_| unknown("der Zeitstempel ist ungültig"))?;
        let info = || {
            let mut l = list(list(token.content.body).take(SEQUENCE)?.body);
            l.take(INTEGER)?;
            l.take(OID)?;
            let mut imprint = list(l.take(SEQUENCE)?.body);
            let hash = cms::algorithm(imprint.next()?)?;
            let digest = imprint.take(OCTETS)?.body;
            l.take(INTEGER)?;
            Some((hash, digest, l.take(0x18)?))
        };
        let (hash, digest, time) = info().ok_or_else(bad)?;
        if Hash::new(hash)?.digest(&[self.signature]) != digest {
            return Err(unknown("der Zeitstempel gehört zu einer anderen Signatur"));
        }
        let time = parse_time(time).ok_or_else(bad)?;
        token
            .chain(&cert, &trust.time, TIME_STAMPING, time)
            .map_err(|_| unknown("der Zeitstempel stammt von keiner hinterlegten Stelle"))?;
        Ok(Some(time))
    }
}
fn parse_time(t: Tlv<'_>) -> Option<UnixTime> {
    let text = std::str::from_utf8(t.body).ok()?.strip_suffix('Z')?;
    let whole = text.split('.').next()?;
    let time = chrono::NaiveDateTime::parse_from_str(whole, "%Y%m%d%H%M%S").ok()?;
    let seconds = u64::try_from(time.and_utc().timestamp()).ok()?;
    Some(UnixTime::since_unix_epoch(std::time::Duration::from_secs(
        seconds,
    )))
}
/// The digest algorithm and digest of the file named in an Authenticode signature.
fn file_digest(content: Tlv<'_>) -> Option<(&[u8], &[u8])> {
    let mut l = list((content.tag == SEQUENCE).then_some(content.body)?);
    let kind = cms::algorithm(l.next()?)?;
    let mut info = list(l.take(SEQUENCE)?.body);
    let hash = cms::algorithm(info.next()?)?;
    let digest = info.take(OCTETS)?.body;
    (kind == SPC_PE_IMAGE).then_some((hash, digest))
}
fn one(
    s: &Signed<'_>,
    covered: &[&[u8]],
    trust: &Trust,
    now: UnixTime,
) -> Result<Signature, Fault> {
    let content = (s.kind == SPC_INDIRECT_DATA).then(|| file_digest(s.content));
    let (hash, digest) = content
        .flatten()
        .ok_or_else(|| unknown("keine Signatur für Programmdateien"))?;
    if Hash::new(hash)?.digest(covered) != digest {
        return Err(broken("die Datei wurde nach dem Signieren verändert"));
    }
    let cert = s.signer()?;
    let subject = EndEntityCert::try_from(&cert).map(|c| c.subject().to_vec());
    let subject = subject.map_err(|_| unknown("das Zertifikat ist nicht lesbar"))?;
    let organizations = names(&subject, ORGANIZATION);
    let nvidia = matches!(&organizations[..], [o] if o.eq_ignore_ascii_case(NVIDIA));
    let name = organizations
        .into_iter()
        .chain(names(&subject, COMMON_NAME))
        .next()
        .unwrap_or_else(|| "ohne Namen".into());
    let (time, no_time) = match s.time(trust) {
        Ok(t) => (t, None),
        Err(Fault::Unknown(why) | Fault::Broken(why)) => (None, Some(why)),
    };
    match s.chain(&cert, &trust.code, CODE_SIGNING, time.unwrap_or(now)) {
        Ok(()) if nvidia => Ok(Signature::Nvidia {
            time: time.map(|t| {
                chrono::DateTime::from_timestamp(t.as_secs() as i64, 0)
                    .map(|t| t.format("%d.%m.%Y").to_string())
                    .unwrap_or_default()
            }),
        }),
        Ok(()) => Ok(Signature::Foreign {
            name,
            trusted: true,
        }),
        Err(_) if !nvidia => Ok(Signature::Foreign {
            name,
            trusted: false,
        }),
        Err(webpki::Error::CertExpired { .. }) => Err(Fault::Unknown(format!(
            "das Zertifikat ist abgelaufen und die Zeit der Signatur unbekannt{}",
            no_time.map(|w| format!(" ({w})")).unwrap_or_default()
        ))),
        Err(webpki::Error::UnknownIssuer) => Err(unknown(
            "nennt NVIDIA als Unterzeichner, aber das Zertifikat führt zu keiner hinterlegten Stelle",
        )),
        Err(_) => Err(unknown(
            "nennt NVIDIA als Unterzeichner, aber das Zertifikat ist dafür nicht gültig",
        )),
    }
}
/// Combines several signatures of the same file. One of NVIDIA proves the content.
fn best(all: Vec<Signature>) -> Signature {
    let rank = |s: &Signature| match s {
        Signature::Nvidia { .. } => 0,
        Signature::Broken(_) => 1,
        Signature::Foreign { trusted: true, .. } => 2,
        Signature::Foreign { .. } => 3,
        Signature::Unchecked(_) => 4,
        Signature::Unsigned => 5,
    };
    all.into_iter()
        .min_by_key(rank)
        .unwrap_or(Signature::Unsigned)
}
fn check_with(data: &[u8], trust: &Trust, now: UnixTime) -> Signature {
    let run = || {
        let file = layout(data)?;
        let mut all = Vec::new();
        for blob in blobs(file.table)? {
            let unreadable = || unknown("die Signatur ist nicht lesbar");
            let (first, used) = Signed::parse(blob).ok_or_else(unreadable)?;
            if blob[used..].len() > 7 || blob[used..].iter().any(|b| *b != 0) {
                // The rest of the entry is covered by no signature.
                return Err(unknown("die Signatur enthält ungeschützte Zusatzdaten"));
            }
            let mut check = |s: &Signed<'_>| {
                all.push(one(s, &file.covered, trust, now).unwrap_or_else(Signature::from))
            };
            check(&first);
            for extra in first.unsigned.iter().filter(|a| a.oid == NESTED) {
                for s in list(extra.values).all().unwrap_or_default().iter().take(8) {
                    match Signed::parse(s.raw) {
                        Some((s, _)) => check(&s),
                        None => return Err(unreadable()),
                    }
                }
            }
        }
        Ok(best(all))
    };
    run().unwrap_or_else(Signature::from)
}
/// Signature of a Windows library.
pub fn check(data: &[u8]) -> Signature {
    check_with(data, &ROOTS, UnixTime::now())
}
