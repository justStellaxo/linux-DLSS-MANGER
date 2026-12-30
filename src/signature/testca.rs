//! TEST DATA ONLY. A certificate authority with throwaway keys, created anew in every test run.
//! It signs the synthetic files of `testpe`. Nothing here comes from NVIDIA.
use super::{
    cms::{FIELD0, FIELD1},
    *,
};
use ring::{
    rand::SystemRandom,
    signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, KeyPair},
};

const EC_P256: &[u8] = &[
    6, 7, 0x2a, 0x86, 0x48, 0xce, 0x3d, 2, 1, 6, 8, 0x2a, 0x86, 0x48, 0xce, 0x3d, 3, 1, 7,
];
const ECDSA_SHA256: &[u8] = &[6, 8, 0x2a, 0x86, 0x48, 0xce, 0x3d, 4, 3, 2];
const SHA256: &[u8] = &[6, 9, 0x60, 0x86, 0x48, 1, 0x65, 3, 4, 2, 1];

pub fn tlv(tag: u8, parts: &[&[u8]]) -> Vec<u8> {
    let body = parts.concat();
    let mut out = vec![tag];
    match body.len() {
        n @ 0..=127 => out.push(n as u8),
        n @ 128..=255 => out.extend([0x81, n as u8]),
        n => out.extend([0x82, (n >> 8) as u8, n as u8]),
    }
    out.extend(body);
    out
}
fn seq(parts: &[&[u8]]) -> Vec<u8> {
    tlv(SEQUENCE, parts)
}
fn oid(body: &[u8]) -> Vec<u8> {
    tlv(OID, &[body])
}
fn name(organization: &str) -> Vec<u8> {
    let value = tlv(0x0c, &[organization.as_bytes()]);
    seq(&[&tlv(SET, &[&seq(&[&oid(ORGANIZATION), &value])])])
}

struct Holder {
    key: EcdsaKeyPair,
    name: Vec<u8>,
    serial: u8,
    cert: Vec<u8>,
}
impl Holder {
    fn sign(&self, message: &[u8]) -> Vec<u8> {
        let random = SystemRandom::new();
        self.key.sign(&random, message).unwrap().as_ref().to_vec()
    }
}
/// `years` as in "20" to "30" for 2020 to 2030.
fn issue(
    by: Option<&Holder>,
    organization: &str,
    serial: u8,
    years: (u8, u8),
    authority: bool,
    usage: Option<&[u8]>,
) -> Holder {
    let random = SystemRandom::new();
    let way = &ECDSA_P256_SHA256_ASN1_SIGNING;
    let pkcs8 = EcdsaKeyPair::generate_pkcs8(way, &random).unwrap();
    let key = EcdsaKeyPair::from_pkcs8(way, pkcs8.as_ref(), &random).unwrap();
    let mut holder = Holder {
        key,
        name: name(organization),
        serial,
        cert: vec![],
    };
    let day = |y| tlv(0x17, &[format!("{y:02}0101000000Z").as_bytes()]);
    let mut extensions = Vec::new();
    if authority {
        extensions.extend(seq(&[
            &oid(&[0x55, 0x1d, 0x13]),
            &tlv(1, &[&[0xff]]),
            &tlv(OCTETS, &[&seq(&[&tlv(1, &[&[0xff]])])]),
        ]))
    }
    if let Some(u) = usage {
        let list = seq(&[&oid(u)]);
        extensions.extend(seq(&[&oid(&[0x55, 0x1d, 0x25]), &tlv(OCTETS, &[&list])]))
    }
    let point = [&[0], holder.key.public_key().as_ref()].concat();
    let body = seq(&[
        &tlv(FIELD0, &[&tlv(INTEGER, &[&[2]])]),
        &tlv(INTEGER, &[&[serial]]),
        &seq(&[ECDSA_SHA256]),
        by.map_or(&holder.name, |b| &b.name),
        &seq(&[&day(years.0), &day(years.1)]),
        &holder.name,
        &seq(&[&seq(&[EC_P256]), &tlv(3, &[&point])]),
        &tlv(0xa3, &[&seq(&[&extensions])]),
    ]);
    let signature = [vec![0], by.unwrap_or(&holder).sign(&body)].concat();
    holder.cert = seq(&[&body, &seq(&[ECDSA_SHA256]), &tlv(3, &[&signature])]);
    holder
}
struct Authority {
    root: Holder,
    middle: Holder,
    clock: Holder,
}
static AUTHORITY: LazyLock<Authority> = LazyLock::new(|| {
    let root = issue(None, "Test Root", 1, (0, 49), true, None);
    let middle = issue(
        Some(&root),
        "Test Issuer",
        2,
        (0, 49),
        true,
        Some(CODE_SIGNING),
    );
    let clock = issue(
        Some(&root),
        "Test Clock",
        3,
        (0, 49),
        false,
        Some(TIME_STAMPING),
    );
    Authority {
        root,
        middle,
        clock,
    }
});
pub fn root() -> TrustAnchor<'static> {
    anchor(&AUTHORITY.root.cert.as_slice().into())
}
fn attribute(kind: &[u8], value: &[u8]) -> Vec<u8> {
    seq(&[&oid(kind), &tlv(SET, &[value])])
}
fn signed(
    by: &Holder,
    certs: &[&[u8]],
    kind: &[u8],
    content: &[u8],
    unsigned: impl FnOnce(&[u8]) -> Vec<u8>,
) -> Vec<u8> {
    let hash = |b: &[u8]| Hash::Sha256.digest(&[b]);
    let body = list(content).next().unwrap().body;
    let attributes = [
        attribute(CONTENT_TYPE, &oid(kind)),
        attribute(MESSAGE_DIGEST, &tlv(OCTETS, &[&hash(body)])),
    ]
    .concat();
    let signature = by.sign(&tlv(SET, &[&attributes]));
    let issuer = list(list(&by.cert).next().unwrap().body).next().unwrap();
    let issuer = list(issuer.body).all().unwrap()[3].raw;
    let signer = seq(&[
        &tlv(INTEGER, &[&[1]]),
        &seq(&[issuer, &tlv(INTEGER, &[&[by.serial]])]),
        &seq(&[SHA256]),
        &tlv(FIELD0, &[&attributes]),
        &seq(&[ECDSA_SHA256]),
        &tlv(OCTETS, &[&signature]),
        &unsigned(&signature),
    ]);
    let data = seq(&[
        &tlv(INTEGER, &[&[1]]),
        &tlv(SET, &[&seq(&[SHA256])]),
        &seq(&[&oid(kind), &tlv(FIELD0, &[content])]),
        &tlv(FIELD0, certs),
        &tlv(SET, &[&signer]),
    ]);
    let signed_data = [0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 1, 7, 2];
    seq(&[&oid(&signed_data), &tlv(FIELD0, &[&data])])
}

/// What a test signature looks like.
#[derive(Clone)]
pub struct Style {
    pub organization: &'static str,
    /// Issued by the test root. Otherwise the certificate vouches for itself.
    pub trusted: bool,
    pub years: (u8, u8),
    /// Time confirmed by the test clock, for example `20210601120000Z`.
    pub stamp: Option<&'static str>,
    pub usage: &'static [u8],
}
impl Default for Style {
    fn default() -> Self {
        Self {
            organization: "Nvidia Corporation",
            trusted: true,
            years: (20, 22),
            stamp: Some("20210601120000Z"),
            usage: CODE_SIGNING,
        }
    }
}
/// The signature for a file without one.
pub fn blob(file: &[u8], style: &Style) -> Vec<u8> {
    let a = &*AUTHORITY;
    let by = style.trusted.then_some(&a.middle);
    let holder = issue(
        by,
        style.organization,
        9,
        style.years,
        false,
        Some(style.usage),
    );
    let digest = Hash::Sha256.digest(&layout(file).ok().unwrap().covered);
    let content = seq(&[
        &seq(&[&oid(SPC_PE_IMAGE)]),
        &seq(&[&seq(&[SHA256]), &tlv(OCTETS, &[&digest])]),
    ]);
    let certs: [&[u8]; 2] = [&a.middle.cert, &holder.cert];
    signed(&holder, &certs, SPC_INDIRECT_DATA, &content, |signature| {
        let Some(time) = style.stamp else {
            return vec![];
        };
        let info = seq(&[
            &tlv(INTEGER, &[&[1]]),
            &oid(&[0x2a, 3]),
            &seq(&[
                &seq(&[SHA256]),
                &tlv(OCTETS, &[&Hash::Sha256.digest(&[signature])]),
            ]),
            &tlv(INTEGER, &[&[7]]),
            &tlv(0x18, &[time.as_bytes()]),
        ]);
        let info = tlv(OCTETS, &[&info]);
        let token = signed(&a.clock, &[&a.clock.cert], TST_INFO, &info, |_| vec![]);
        tlv(FIELD1, &[&attribute(TIMESTAMP, &token)])
    })
}
/// Appends certificate table entries to a file whose length is a multiple of eight.
pub fn attach(mut file: Vec<u8>, blobs: &[Vec<u8>]) -> Vec<u8> {
    let start = file.len();
    for b in blobs {
        file.extend((b.len() as u32 + 8).to_le_bytes());
        file.extend([0, 2, 2, 0]);
        file.extend(b);
        file.resize(file.len().next_multiple_of(8), 0);
    }
    let size = file.len() - start;
    let directory = number(&file, 0x3c).unwrap() + 24 + 144;
    file[directory..directory + 4].copy_from_slice(&(start as u32).to_le_bytes());
    file[directory + 4..directory + 8].copy_from_slice(&(size as u32).to_le_bytes());
    file
}
pub fn sign(mut file: Vec<u8>, style: &Style) -> Vec<u8> {
    file.resize(file.len().next_multiple_of(8), 0);
    let b = blob(&file, style);
    attach(file, &[b])
}
