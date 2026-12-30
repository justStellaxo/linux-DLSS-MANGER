//! Reads the parts of CMS (RFC 5652) and RFC 3161 structures that a signature check needs.
//! Everything borrows from the input, so a hostile length cannot cause an allocation.
use der::{Decode, Header, Reader, SliceReader};

/// Oversized lists only occur in hostile files.
const MANY: usize = 64;

pub const SEQUENCE: u8 = 0x30;
pub const SET: u8 = 0x31;
pub const OID: u8 = 0x06;
pub const OCTETS: u8 = 0x04;
pub const INTEGER: u8 = 0x02;
pub const FIELD0: u8 = 0xa0;
pub const FIELD1: u8 = 0xa1;

#[derive(Clone, Copy, Debug)]
pub struct Tlv<'a> {
    pub tag: u8,
    /// With tag and length.
    pub raw: &'a [u8],
    pub body: &'a [u8],
}
/// Reads one element after the other.
pub struct List<'a>(Option<SliceReader<'a>>);
impl<'a> List<'a> {
    pub fn new(body: &'a [u8]) -> Self {
        // An empty body is an empty list.
        Self(SliceReader::new(body).ok())
    }
    pub fn next(&mut self) -> Option<Tlv<'a>> {
        let raw = self.0.as_mut()?.tlv_bytes().ok()?;
        let mut inner = SliceReader::new(raw).ok()?;
        let len = Header::decode(&mut inner).ok()?.length();
        Some(Tlv {
            tag: *raw.first()?,
            raw,
            body: inner.read_slice(len).ok()?,
        })
    }
    pub fn take(&mut self, tag: u8) -> Option<Tlv<'a>> {
        self.next().filter(|t| t.tag == tag)
    }
    /// Skips the element if it has this tag.
    pub fn optional(&mut self, tag: u8) -> Option<Tlv<'a>> {
        let mut ahead = Self(self.0.clone());
        let found = ahead.take(tag)?;
        *self = ahead;
        Some(found)
    }
    pub fn all(mut self) -> Option<Vec<Tlv<'a>>> {
        let mut out = Vec::new();
        while self.0.as_ref().is_some_and(|r| !r.is_finished()) {
            if out.len() == MANY {
                return None;
            }
            out.push(self.next()?)
        }
        Some(out)
    }
}
pub fn list(body: &[u8]) -> List<'_> {
    List::new(body)
}

pub struct Attribute<'a> {
    pub oid: &'a [u8],
    pub values: &'a [u8],
}
/// `SignedData` with its only signer.
pub struct Signed<'a> {
    /// Type and value of the signed content.
    pub kind: &'a [u8],
    pub content: Tlv<'a>,
    pub certs: Vec<&'a [u8]>,
    pub issuer: &'a [u8],
    pub serial: &'a [u8],
    pub digest: &'a [u8],
    /// The signed attributes as stored, with the tag of an implicit field.
    pub attributes_raw: &'a [u8],
    pub attributes: Vec<Attribute<'a>>,
    pub algorithm: &'a [u8],
    pub signature: &'a [u8],
    pub unsigned: Vec<Attribute<'a>>,
}
fn attributes(body: &[u8]) -> Option<Vec<Attribute<'_>>> {
    list(body)
        .all()?
        .into_iter()
        .map(|a| {
            let mut l = list((a.tag == SEQUENCE).then_some(a.body)?);
            Some(Attribute {
                oid: l.take(OID)?.body,
                values: l.take(SET)?.body,
            })
        })
        .collect()
}
/// The object identifier of an `AlgorithmIdentifier`.
pub fn algorithm(t: Tlv<'_>) -> Option<&[u8]> {
    (t.tag == SEQUENCE)
        .then(|| list(t.body).take(OID))?
        .map(|o| o.body)
}
impl<'a> Signed<'a> {
    /// Returns the structure and the number of bytes it takes up in `data`.
    pub fn parse(data: &'a [u8]) -> Option<(Self, usize)> {
        const SIGNED_DATA: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 1, 7, 2];
        let outer = list(data).take(SEQUENCE)?;
        let mut info = list(outer.body);
        if info.take(OID)?.body != SIGNED_DATA {
            return None;
        }
        let mut d = list(list(info.take(FIELD0)?.body).take(SEQUENCE)?.body);
        d.take(INTEGER)?;
        d.take(SET)?;
        let mut encapsulated = list(d.take(SEQUENCE)?.body);
        let kind = encapsulated.take(OID)?.body;
        let content = list(encapsulated.take(FIELD0)?.body).next()?;
        let certs = match d.optional(FIELD0) {
            Some(c) => list(c.body).all()?.iter().map(|c| c.raw).collect(),
            None => vec![],
        };
        d.optional(FIELD1);
        let mut signers = list(d.take(SET)?.body);
        let mut s = list(signers.take(SEQUENCE)?.body);
        if signers.next().is_some() {
            return None;
        }
        s.take(INTEGER)?;
        let mut id = list(s.take(SEQUENCE)?.body);
        let issuer = id.take(SEQUENCE)?.body;
        let serial = id.take(INTEGER)?.body;
        let digest = algorithm(s.next()?)?;
        let signed = s.take(FIELD0)?;
        let algorithm = algorithm(s.next()?)?;
        let signature = s.take(OCTETS)?.body;
        let unsigned = match s.optional(FIELD1) {
            Some(u) => attributes(u.body)?,
            None => vec![],
        };
        Some((
            Self {
                kind,
                content,
                certs,
                issuer,
                serial,
                digest,
                attributes_raw: signed.raw,
                attributes: attributes(signed.body)?,
                algorithm,
                signature,
                unsigned,
            },
            outer.raw.len(),
        ))
    }
    /// The only value of an attribute that must occur exactly once.
    pub fn attribute(&self, oid: &[u8]) -> Option<Tlv<'a>> {
        let mut found = self.attributes.iter().filter(|a| a.oid == oid);
        let values = found.next()?.values;
        if found.next().is_some() {
            return None;
        }
        let mut l = list(values);
        let first = l.next()?;
        l.next().is_none().then_some(first)
    }
}
