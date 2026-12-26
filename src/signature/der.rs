//! As much of DER, the form of certificates, as the check of a signature needs.
//! Certificates of old apps break its finer rules, so only the structure counts.

pub const SEQUENCE: u8 = 0x30;
pub const SET: u8 = 0x31;
pub const INTEGER: u8 = 0x02;
pub const OCTETS: u8 = 0x04;
pub const OID: u8 = 0x06;

/// One element.
#[derive(Clone, Copy)]
pub struct Element<'a> {
    pub tag: u8,
    pub content: &'a [u8],
    /// With its tag and length.
    pub whole: &'a [u8],
}

/// The elements that stand one after the other; ends at the first damaged one.
#[derive(Clone)]
pub struct Elements<'a>(pub &'a [u8]);

impl<'a> Iterator for Elements<'a> {
    type Item = Element<'a>;

    fn next(&mut self) -> Option<Element<'a>> {
        let (tag, first) = (*self.0.first()?, *self.0.get(1)?);
        let (start, length) = if first < 0x80 {
            (2, usize::from(first))
        } else {
            let count = usize::from(first & 0x7f);
            if !(1..=4).contains(&count) {
                return None;
            }
            let bytes = self.0.get(2..2 + count)?;
            let length = bytes.iter().fold(0, |n, byte| n << 8 | usize::from(*byte));
            (2 + count, length)
        };
        let (whole, rest) = self.0.split_at_checked(start.checked_add(length)?)?;
        self.0 = rest;
        Some(Element {
            tag,
            content: &whole[start..],
            whole,
        })
    }
}

impl<'a> Elements<'a> {
    /// The next element, if it has this tag: its content.
    pub fn tagged(&mut self, tag: u8) -> Option<&'a [u8]> {
        self.next().filter(|e| e.tag == tag).map(|e| e.content)
    }

    /// The next element if it has this tag; otherwise it stays.
    pub fn optional(&mut self, tag: u8) -> Option<Element<'a>> {
        if *self.0.first()? == tag {
            self.next()
        } else {
            None
        }
    }
}

/// What a certificate says about itself: the elements from its serial number on.
fn fields(certificate: &[u8]) -> Option<Elements<'_>> {
    let certificate = Elements(certificate).tagged(SEQUENCE)?;
    let mut fields = Elements(Elements(certificate).tagged(SEQUENCE)?);
    fields.optional(0xa0); // version
    Some(fields)
}

/// A certificate's public key, with its kind (SubjectPublicKeyInfo).
pub fn public_key(certificate: &[u8]) -> Option<&[u8]> {
    // serial number, algorithm, issuer, validity, subject
    let key = fields(certificate)?.nth(5)?;
    (key.tag == SEQUENCE).then_some(key.whole)
}

/// A certificate's issuer and serial number, by which signatures name it.
pub fn issuer_and_serial(certificate: &[u8]) -> Option<(&[u8], &[u8])> {
    let mut fields = fields(certificate)?;
    let serial = fields.next()?.whole;
    Some((fields.nth(1)?.whole, serial))
}
