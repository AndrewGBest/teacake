//! Checks signatures with the kinds of keys that Android knows.

use rsa::{BoxedUint, PublicKey, pkcs8::DecodePublicKey, signature::hazmat::PrehashVerifier};
use sha1::Sha1;
use sha2::{Sha256, Sha384, Sha512};

use super::Checked;
use super::der::{Elements, INTEGER, OID, SEQUENCE};

/// From weak to strong.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Hash {
    Sha1,
    Sha256,
    Sha384,
    Sha512,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    RsaPss,
    RsaPkcs1,
    Ecdsa,
    Dsa,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Algorithm {
    pub kind: Kind,
    pub hash: Hash,
}

const RSA: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01];
const EC: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01];
const DSA: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x38, 0x04, 0x01];
/// What Android refuses, or nobody could check in a reasonable time.
const RSA_SIZES: std::ops::RangeInclusive<usize> = 1024..=16384;

/// The algorithms of v2 and v3 signatures by their number. Those for fs-verity
/// are left out: they only come along with one of these.
pub fn algorithm(id: u32) -> Option<Algorithm> {
    let (kind, hash) = match id {
        0x0101 => (Kind::RsaPss, Hash::Sha256),
        0x0102 => (Kind::RsaPss, Hash::Sha512),
        0x0103 => (Kind::RsaPkcs1, Hash::Sha256),
        0x0104 => (Kind::RsaPkcs1, Hash::Sha512),
        0x0201 => (Kind::Ecdsa, Hash::Sha256),
        0x0202 => (Kind::Ecdsa, Hash::Sha512),
        0x0301 => (Kind::Dsa, Hash::Sha256),
        _ => return None,
    };
    Some(Algorithm { kind, hash })
}

/// The kind of signatures that v1 makes with a key.
pub fn kind(key: &[u8]) -> Option<Kind> {
    match parts(key)?.0 {
        RSA => Some(Kind::RsaPkcs1),
        EC => Some(Kind::Ecdsa),
        DSA => Some(Kind::Dsa),
        _ => None,
    }
}

/// The key's kind and the key itself.
fn parts(key: &[u8]) -> Option<(&[u8], &[u8])> {
    let mut key = Elements(Elements(key).tagged(SEQUENCE)?);
    let kind = Elements(key.tagged(SEQUENCE)?).tagged(OID)?;
    // A bit string starts with how many of its last bits do not count.
    let bits = key.tagged(0x03)?;
    Some((kind, bits.strip_prefix(&[0])?))
}

pub fn verify(key: &[u8], algorithm: Algorithm, message: &[u8], signature: &[u8]) -> Checked<()> {
    let right = match algorithm.kind {
        Kind::RsaPkcs1 => rsa(key).map(|key| {
            match algorithm.hash {
                Hash::Sha1 => key.pkcs1v15_verify::<Sha1>(message, signature),
                Hash::Sha256 => key.pkcs1v15_verify::<Sha256>(message, signature),
                Hash::Sha384 => key.pkcs1v15_verify::<Sha384>(message, signature),
                Hash::Sha512 => key.pkcs1v15_verify::<Sha512>(message, signature),
            }
            .is_ok()
        }),
        Kind::RsaPss => rsa(key).map(|key| {
            match algorithm.hash {
                Hash::Sha1 => key.pss_verify::<Sha1>(message, signature),
                Hash::Sha256 => key.pss_verify::<Sha256>(message, signature),
                Hash::Sha384 => key.pss_verify::<Sha384>(message, signature),
                Hash::Sha512 => key.pss_verify::<Sha512>(message, signature),
            }
            .is_ok()
        }),
        Kind::Ecdsa => ecdsa(key, &algorithm.hash.of(message), signature),
        Kind::Dsa => dsa::VerifyingKey::from_public_key_der(key).ok().map(|key| {
            dsa::Signature::try_from(signature).is_ok_and(|signature| {
                key.verify_prehash(&algorithm.hash.of(message), &signature)
                    .is_ok()
            })
        }),
    };
    match right {
        Some(true) => Ok(()),
        Some(false) => Err("its signature is wrong".into()),
        None => Err("its signature is of an unknown kind".into()),
    }
}

fn rsa(key: &[u8]) -> Option<PublicKey> {
    let (RSA, key) = parts(key)? else { return None };
    let mut numbers = Elements(Elements(key).tagged(SEQUENCE)?);
    let mut number = || {
        let bytes = numbers.tagged(INTEGER)?;
        let zeros = bytes.iter().take_while(|byte| **byte == 0).count();
        Some(BoxedUint::from_be_slice_vartime(&bytes[zeros..]))
    };
    PublicKey::new_with_size_limits(number()?, number()?, RSA_SIZES).ok()
}

/// Each curve has its own types; none when the key is for another curve.
fn ecdsa(key: &[u8], hash: &[u8], signature: &[u8]) -> Option<bool> {
    macro_rules! curve {
        ($curve:ident) => {
            if let Ok(key) = $curve::ecdsa::VerifyingKey::from_public_key_der(key) {
                return Some(
                    $curve::ecdsa::Signature::from_der(signature)
                        .is_ok_and(|signature| key.verify_prehash(hash, &signature).is_ok()),
                );
            }
        };
    }
    curve!(p256);
    curve!(p384);
    curve!(p521);
    None
}
