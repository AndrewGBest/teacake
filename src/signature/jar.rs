//! v1 signatures, those of signed JAR files. A manifest has the digest of each
//! file in the APK, a signature file has the manifest's, and a signature block
//! has the signature over that.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs::File,
    io::Read,
    path::Path,
};

use sha2::Digest;
use zip::ZipArchive;

use super::der::{self, Element, Elements, OCTETS, OID, SEQUENCE, SET};
use super::key::{self, Algorithm, Hash};
use super::{Apk, Checked, fingerprint};

const FOLDER: &str = "META-INF/";
const UNSIGNED: &str = "it is not signed";
const DAMAGED: &str = "its signature is damaged";
const CHANGED: &str = "it was changed after it was signed";
/// Far above what apps have.
const MAX_FILE: u64 = 64 << 20;

type Zip = ZipArchive<File>;

pub fn check(path: &Path, apk: &Apk, contents: bool) -> Checked<BTreeSet<String>> {
    let file = File::open(path).map_err(|error| error.to_string())?;
    let mut zip = ZipArchive::new(file).map_err(|error| error.to_string())?;
    // v1 signs files and not the ZIP around them. Whatever lets two programs
    // read different files from it has to go: another directory, a file that is
    // there twice, other data in front (a DEX file, CVE-2017-13156).
    let start = super::read(&apk.file, 0, apk.size.min(4))?;
    if zip.central_directory_start() != apk.directory
        || zip.len() != usize::from(apk.entries)
        || start != b"PK\x03\x04"
    {
        return Err("it is not a sound ZIP file".into());
    }
    let names: Vec<String> = zip.file_names().map(str::to_owned).collect();
    let blocks: Vec<(&str, &str)> = names
        .iter()
        .filter(|name| in_folder(name))
        .filter_map(|name| {
            let (stem, extension) = name.rsplit_once('.')?;
            let known = ["RSA", "DSA", "EC"].iter();
            known
                .into_iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
                .then_some((name.as_str(), stem))
        })
        .collect();
    let find = |wanted: &str| names.iter().find(|name| name.eq_ignore_ascii_case(wanted));
    let manifest_name = find("META-INF/MANIFEST.MF");
    let (Some(manifest_name), false) = (manifest_name, blocks.is_empty()) else {
        return Err(UNSIGNED.into());
    };
    let manifest = load(&mut zip, manifest_name)?;
    let mut signers = BTreeSet::new();
    for (block, stem) in blocks {
        let signed = find(&format!("{stem}.SF")).ok_or(DAMAGED)?;
        let signed = load(&mut zip, signed)?;
        let block = load(&mut zip, block)?;
        let certificate = signer(&block, &signed)?;
        signers.insert(fingerprint(certificate));
        let head = sections(&signed).into_iter().next().ok_or(DAMAGED)?;
        // Says which newer signatures the file has; they were taken away.
        let newer = value(&head, "X-Android-APK-Signed").unwrap_or_default();
        if newer
            .split(|byte| *byte == b',')
            .any(|id| [&b"2"[..], b"3"].contains(&id.trim_ascii()))
        {
            return Err("a part of its signature is missing".into());
        }
        let (hash, digest) = digest(&head, "-Digest-Manifest").ok_or(DAMAGED)?;
        if hash.of(&manifest) != digest {
            return Err(CHANGED.into());
        }
    }
    if contents {
        check_files(&mut zip, &manifest)?;
    }
    Ok(signers)
}

/// Whether a file is directly in the signature's folder.
fn in_folder(name: &str) -> bool {
    name.get(..FOLDER.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(FOLDER))
        && !name[FOLDER.len()..].contains('/')
}

fn load(zip: &mut Zip, name: &str) -> Checked<Vec<u8>> {
    let file = zip.by_name(name).map_err(|error| error.to_string())?;
    let mut data = Vec::new();
    file.take(MAX_FILE + 1)
        .read_to_end(&mut data)
        .map_err(|error| error.to_string())?;
    if data.len() as u64 > MAX_FILE {
        return Err(DAMAGED.into());
    }
    Ok(data)
}

/// Compares every file with its digest in the manifest.
fn check_files(zip: &mut Zip, manifest: &[u8]) -> Checked<()> {
    let mut expected = HashMap::new();
    for section in sections(manifest).into_iter().skip(1) {
        let name = value(&section, "Name").ok_or(DAMAGED)?.to_vec();
        let digest = digest(&section, "-Digest");
        if expected.insert(name, digest).is_some() {
            return Err(DAMAGED.into());
        }
    }
    for i in 0..zip.len() {
        let mut file = zip.by_index(i).map_err(|error| error.to_string())?;
        let digest = expected.remove(file.name_raw());
        // As on Android, the signature's folder can have more in it.
        if file.name().ends_with('/') || (digest.is_none() && file.name().starts_with(FOLDER)) {
            continue;
        }
        let Some(Some((hash, digest))) = digest else {
            return Err(CHANGED.into());
        };
        let found = match hash {
            Hash::Sha1 => stream::<sha1::Sha1>(&mut file),
            Hash::Sha256 => stream::<sha2::Sha256>(&mut file),
            Hash::Sha384 => stream::<sha2::Sha384>(&mut file),
            Hash::Sha512 => stream::<sha2::Sha512>(&mut file),
        };
        if found? != digest {
            return Err(CHANGED.into());
        }
    }
    // Folders can be listed; a file that is listed has to be there.
    let gone = |(name, digest): &(Vec<u8>, _)| Option::is_some(digest) && !name.ends_with(b"/");
    if expected.into_iter().any(|entry| gone(&entry)) {
        return Err(CHANGED.into());
    }
    Ok(())
}

fn stream<D: Digest>(file: &mut impl Read) -> Checked<Vec<u8>> {
    let mut hasher = D::new();
    let mut buffer = vec![0; 1 << 16];
    loop {
        match file.read(&mut buffer) {
            Ok(0) => return Ok(hasher.finalize().to_vec()),
            Ok(length) => hasher.update(&buffer[..length]),
            Err(error) => return Err(error.to_string()),
        }
    }
}

type Section = BTreeMap<String, Vec<u8>>;

/// The sections of a manifest: lines of "Name: value", an empty line between
/// two sections. A line that starts with a space goes on with the one before.
fn sections(text: &[u8]) -> Vec<Section> {
    let mut sections = vec![Section::new()];
    let mut last: Option<String> = None;
    let mut rest = text;
    while !rest.is_empty() {
        let end = rest.iter().position(|byte| b"\r\n".contains(byte));
        let (line, mut after) = rest.split_at(end.unwrap_or(rest.len()));
        after = after
            .strip_prefix(b"\r\n")
            .or_else(|| after.get(1..))
            .unwrap_or_default();
        rest = after;
        if line.is_empty() {
            if sections.last().is_some_and(|section| !section.is_empty()) {
                sections.push(Section::new());
            }
            last = None;
            continue;
        }
        let Some(section) = sections.last_mut() else {
            continue;
        };
        if let Some(more) = line.strip_prefix(b" ") {
            if let Some(value) = last.as_ref().and_then(|name| section.get_mut(name)) {
                value.extend(more);
            }
        } else if let Some(colon) = line.iter().position(|byte| *byte == b':') {
            let name = String::from_utf8_lossy(&line[..colon]).to_ascii_lowercase();
            let value = &line[colon + 1..];
            section.insert(
                name.clone(),
                value.strip_prefix(b" ").unwrap_or(value).to_vec(),
            );
            last = Some(name);
        }
    }
    if sections.len() > 1 && sections.last().is_some_and(Section::is_empty) {
        sections.pop();
    }
    sections
}

fn value<'a>(section: &'a Section, name: &str) -> Option<&'a [u8]> {
    section.get(&name.to_ascii_lowercase()).map(Vec::as_slice)
}

/// The strongest digest that a section has.
fn digest(section: &Section, ending: &str) -> Option<(Hash, Vec<u8>)> {
    [
        ("SHA-512", Hash::Sha512),
        ("SHA-384", Hash::Sha384),
        ("SHA-256", Hash::Sha256),
        ("SHA1", Hash::Sha1),
        ("SHA-1", Hash::Sha1),
    ]
    .into_iter()
    .find_map(|(name, hash)| Some((hash, value(section, &format!("{name}{ending}"))?)))
    .and_then(|(hash, text)| Some((hash, base64(text)?)))
}

fn base64(text: &[u8]) -> Option<Vec<u8>> {
    let text = text.trim_ascii();
    let digits = text.iter().rposition(|byte| *byte != b'=')? + 1;
    let (mut data, mut bits, mut count) = (Vec::new(), 0u32, 0);
    for byte in &text[..digits] {
        let digit = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = bits << 6 | u32::from(digit);
        count += 6;
        if count >= 8 {
            count -= 8;
            data.push((bits >> count) as u8);
        }
    }
    Some(data)
}

/// Checks a signature block (PKCS #7) over `signed`; the signer's certificate.
fn signer<'a>(block: &'a [u8], signed: &[u8]) -> Checked<&'a [u8]> {
    let parts = Pkcs7::read(block).ok_or(DAMAGED)?;
    let hash = hash(parts.digest_algorithm).ok_or("its signature is of an unknown kind")?;
    let certificate = parts
        .certificates
        .clone()
        .find(|certificate| {
            der::issuer_and_serial(certificate.whole) == Some((parts.issuer, parts.serial))
        })
        .ok_or("its signature is not by the signer that it names")?
        .whole;
    let public_key = der::public_key(certificate).ok_or(DAMAGED)?;
    let algorithm = Algorithm {
        kind: key::kind(public_key).ok_or("its signature is of an unknown kind")?,
        hash,
    };
    match parts.attributes {
        None => key::verify(public_key, algorithm, signed, parts.signature)?,
        // Then these are signed, and have the digest of `signed`.
        Some(attributes) => {
            let digest = message_digest(attributes.content).ok_or(DAMAGED)?;
            if hash.of(signed) != digest {
                return Err(CHANGED.into());
            }
            let mut set = attributes.whole.to_vec();
            set[0] = SET;
            key::verify(public_key, algorithm, &set, parts.signature)?;
        }
    }
    Ok(certificate)
}

/// The parts of a signature block that count.
struct Pkcs7<'a> {
    certificates: Elements<'a>,
    issuer: &'a [u8],
    serial: &'a [u8],
    digest_algorithm: &'a [u8],
    attributes: Option<Element<'a>>,
    signature: &'a [u8],
}

impl<'a> Pkcs7<'a> {
    fn read(block: &'a [u8]) -> Option<Self> {
        let mut content = Elements(Elements(block).tagged(SEQUENCE)?);
        content.tagged(OID)?;
        let mut data = Elements(Elements(content.tagged(0xa0)?).tagged(SEQUENCE)?);
        data.next()?; // version
        data.tagged(SET)?; // digest algorithms
        data.tagged(SEQUENCE)?; // no contents: they are the signature file
        let certificates = Elements(data.optional(0xa0)?.content);
        data.optional(0xa1); // revocations
        let mut infos = Elements(data.tagged(SET)?);
        let mut info = Elements(infos.tagged(SEQUENCE)?);
        if infos.next().is_some() {
            return None;
        }
        info.next()?; // version
        let mut name = Elements(info.tagged(SEQUENCE)?);
        let (issuer, serial) = (name.next()?.whole, name.next()?.whole);
        let digest_algorithm = Elements(info.tagged(SEQUENCE)?).tagged(OID)?;
        let attributes = info.optional(0xa0);
        info.tagged(SEQUENCE)?; // signature algorithm, which the key tells
        Some(Self {
            certificates,
            issuer,
            serial,
            digest_algorithm,
            attributes,
            signature: info.tagged(OCTETS)?,
        })
    }
}

fn message_digest(attributes: &[u8]) -> Option<&[u8]> {
    const NAME: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x09, 0x04];
    let mut found = Elements(attributes).filter_map(|attribute| {
        let mut attribute = Elements(attribute.content);
        (attribute.tagged(OID)? == NAME).then(|| Elements(attribute.tagged(SET)?).tagged(OCTETS))?
    });
    let digest = found.next()?;
    found.next().is_none().then_some(digest)
}

fn hash(oid: &[u8]) -> Option<Hash> {
    match oid {
        [0x2b, 0x0e, 0x03, 0x02, 0x1a] => Some(Hash::Sha1),
        [0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, last] => match last {
            1 => Some(Hash::Sha256),
            2 => Some(Hash::Sha384),
            3 => Some(Hash::Sha512),
            _ => None,
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_manifests() {
        let text = b"Manifest-Version: 1.0\r\n\r\nName: a/long\r\n  name\r\nSHA1-Digest: aGk=\r\n\r\n\r\nName: b\nSHA-256-Digest: aGk=";
        let sections = sections(text);
        assert_eq!(sections.len(), 3);
        assert_eq!(value(&sections[1], "Name"), Some(&b"a/long name"[..]));
        assert_eq!(
            digest(&sections[1], "-Digest"),
            Some((Hash::Sha1, b"hi".to_vec()))
        );
        assert_eq!(
            digest(&sections[2], "-Digest"),
            Some((Hash::Sha256, b"hi".to_vec()))
        );
    }
}
