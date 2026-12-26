//! Checks who signed an APK and that nothing in it was changed since, as
//! Android does: <https://source.android.com/docs/security/features/apksigning>.
//! The newest scheme that the file uses counts: v3, v2, or v1 (signed JAR).

mod der;
mod jar;
mod key;

use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    os::unix::fs::FileExt,
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
    thread,
};

use serde::Serialize;
use sha2::{Digest, Sha256, Sha512};

use key::Hash;

const MAGIC: &[u8] = b"APK Sig Block 42";
const V2: u32 = 0x7109_871a;
const V3: u32 = 0xf053_68c0;
/// In what a v2 signer signs: that the file has a newer signature as well.
const ALSO_SIGNED_WITH: u32 = 0xbeef_f00d;
const CHUNK: u64 = 1 << 20;
/// Far above what signatures take.
const MAX_BLOCK: u64 = 64 << 20;
/// Also far above it.
const MAX_DIRECTORY: u64 = 256 << 20;

/// Why a file does not pass, as the end of "FILE cannot be trusted: ...".
type Checked<T> = std::result::Result<T, String>;

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Signature {
    /// `v1`, `v2` or `v3`.
    pub scheme: &'static str,
    /// SHA-256 of each signer's certificate, in hexadecimal, as F-Droid's
    /// index and `apksigner` give it.
    pub signers: BTreeSet<String>,
}

/// The signer of a file whose every byte is as it was signed.
pub fn verify(path: &Path) -> Checked<Signature> {
    check(path, true)
}

/// The signer that a file names, for one that was verified when it was
/// installed. Quick, also for a file of gigabytes.
pub fn signer(path: &Path) -> Checked<Signature> {
    check(path, false)
}

fn check(path: &Path, contents: bool) -> Checked<Signature> {
    let apk = Apk::open(path)?;
    let blocks = apk.signature_blocks()?;
    let (scheme, block) = match (blocks.get(&V3), blocks.get(&V2)) {
        (Some(block), _) => ("v3", block),
        (None, Some(block)) => ("v2", block),
        (None, None) => {
            let signers = jar::check(path, &apk, contents)?;
            return Ok(Signature {
                scheme: "v1",
                signers,
            });
        }
    };
    let mut block = Reader(block);
    let mut list = Reader(block.item()?);
    let mut signers = BTreeSet::new();
    // By hash, what the file's contents have to come to.
    let mut digests: BTreeMap<Hash, Vec<u8>> = BTreeMap::new();
    while !list.0.is_empty() {
        let signer = Signer::check(list.item()?, scheme)?;
        if *digests.entry(signer.hash).or_insert(signer.digest.clone()) != signer.digest {
            return Err("its signers signed different contents".into());
        }
        signers.insert(signer.certificate);
    }
    if signers.is_empty() {
        return Err("its signature names no signer".into());
    }
    if contents {
        for (hash, digest) in digests {
            if apk.digest(hash)? != digest {
                return Err("it was changed after it was signed".into());
            }
        }
    }
    Ok(Signature { scheme, signers })
}

/// Where the parts of the ZIP file are.
struct Apk {
    file: File,
    /// The signing block's start, or the directory's where there is none.
    entries_end: u64,
    directory: u64,
    /// The end record.
    end: u64,
    size: u64,
    /// How many entries the directory claims.
    entries: u16,
}

impl Apk {
    fn open(path: &Path) -> Checked<Self> {
        let file = File::open(path).map_err(|error| error.to_string())?;
        let size = file.metadata().map_err(|error| error.to_string())?.len();
        // The end record is the last thing, but for a comment of up to 64 KiB.
        let start = size.saturating_sub(22 + 0xffff);
        let tail = read(&file, start, size - start)?;
        let mut ends = (0..tail.len().saturating_sub(21))
            .filter(|i| tail[*i..].starts_with(b"PK\x05\x06"))
            .filter(|i| i + 22 + usize::from(u16_at(&tail, i + 20)) == tail.len());
        // With two, programs could read two different apps from one file.
        let (Some(at), None) = (ends.next(), ends.next()) else {
            return Err("it is not a sound ZIP file".into());
        };
        let end = start + at as u64;
        let directory = u64::from(u32_at(&tail, at + 16));
        let length = u64::from(u32_at(&tail, at + 12));
        if directory + length != end || length > MAX_DIRECTORY {
            return Err("it is not a sound ZIP file".into());
        }
        Ok(Self {
            file,
            entries_end: directory,
            directory,
            end,
            size,
            entries: u16_at(&tail, at + 10),
        })
        .and_then(Self::with_block)
    }

    /// Finds the signing block, which stands before the directory.
    fn with_block(mut self) -> Checked<Self> {
        if self.directory < 32 {
            return Ok(self);
        }
        let foot = read(&self.file, self.directory - 24, 24)?;
        if &foot[8..] == MAGIC {
            let size = u64_at(&foot, 0);
            let start = size
                .checked_add(8)
                .filter(|_| (24..=MAX_BLOCK).contains(&size))
                .and_then(|size| self.directory.checked_sub(size))
                .ok_or("its signature is damaged")?;
            if u64_at(&read(&self.file, start, 8)?, 0) != size {
                return Err("its signature is damaged".into());
            }
            self.entries_end = start;
        }
        Ok(self)
    }

    /// The signing block's entries by their number.
    fn signature_blocks(&self) -> Checked<BTreeMap<u32, Vec<u8>>> {
        let mut blocks = BTreeMap::new();
        if self.entries_end == self.directory {
            return Ok(blocks);
        }
        let length = self.directory - self.entries_end - 32;
        let data = read(&self.file, self.entries_end + 8, length)?;
        let mut data = Reader(&data);
        while !data.0.is_empty() {
            let size = u64_at(data.take(8)?, 0);
            let size = usize::try_from(size).map_err(|_| "its signature is damaged")?;
            let mut pair = Reader(data.take(size)?);
            let id = pair.number()?;
            // One program could read the first and another one the last.
            if blocks.insert(id, pair.0.to_vec()).is_some() && [V2, V3].contains(&id) {
                return Err("its signature is there twice".into());
            }
        }
        Ok(blocks)
    }

    /// The digest over everything but the signing block: of the digests of
    /// pieces of 1 MiB, which are made on all processor cores.
    fn digest(&self, hash: Hash) -> Checked<Vec<u8>> {
        let mut pieces = Vec::new();
        for (start, end) in [
            (0, self.entries_end),
            (self.directory, self.end),
            (self.end, self.size),
        ] {
            let mut at = start;
            while at < end {
                pieces.push((at, CHUNK.min(end - at)));
                at += CHUNK;
            }
        }
        let next = AtomicU64::new(0);
        let work = || -> Checked<Vec<(usize, Vec<u8>)>> {
            let mut done = Vec::new();
            let mut buffer = vec![0; CHUNK as usize + 5];
            loop {
                let i = next.fetch_add(1, Ordering::Relaxed) as usize;
                let Some((at, length)) = pieces.get(i).copied() else {
                    return Ok(done);
                };
                let piece = &mut buffer[..length as usize + 5];
                piece[0] = 0xa5;
                piece[1..5].copy_from_slice(&(length as u32).to_le_bytes());
                self.file
                    .read_exact_at(&mut piece[5..], at)
                    .map_err(|error| error.to_string())?;
                if at == self.end {
                    // Signed as if the block were not there yet.
                    piece[21..25].copy_from_slice(&(self.entries_end as u32).to_le_bytes());
                }
                done.push((i, hash.of(piece)));
            }
        };
        let threads = thread::available_parallelism().map_or(1, |n| n.get().min(16));
        let mut digests = thread::scope(|scope| {
            let workers: Vec<_> = (0..threads).map(|_| scope.spawn(work)).collect();
            let mut all = Vec::with_capacity(pieces.len());
            for worker in workers {
                all.extend(worker.join().map_err(|_| "the check failed")??);
            }
            Ok::<_, String>(all)
        })?;
        digests.sort();
        let mut whole = vec![0x5a];
        whole.extend((pieces.len() as u32).to_le_bytes());
        whole.extend(digests.into_iter().flat_map(|(_, digest)| digest));
        Ok(hash.of(&whole))
    }
}

/// One signer of a v2 or v3 signature.
struct Signer {
    certificate: String,
    hash: Hash,
    digest: Vec<u8>,
}

impl Signer {
    /// Checks the signature over what is signed, which has the digest.
    fn check(signer: &[u8], scheme: &str) -> Checked<Self> {
        let mut signer = Reader(signer);
        let signed = signer.item()?;
        let versions = if scheme == "v3" { signer.take(8)? } else { &[] };
        let mut signatures = Reader(signer.item()?);
        let public_key = signer.item()?;

        let mut found = Vec::new();
        while !signatures.0.is_empty() {
            let mut signature = Reader(signatures.item()?);
            found.push((signature.number()?, signature.item()?));
        }
        let (algorithm, signature) = found
            .iter()
            .filter_map(|(id, signature)| Some((key::algorithm(*id)?, *signature)))
            .max_by_key(|(algorithm, _)| algorithm.hash)
            .ok_or("its signature is of an unknown kind")?;
        key::verify(public_key, algorithm, signed, signature)?;

        let mut signed = Reader(signed);
        let mut digests = Reader(signed.item()?);
        let mut certificates = Reader(signed.item()?);
        if scheme == "v3" && signed.take(8)? != versions {
            return Err("its signature contradicts itself".into());
        }
        let mut ids = Vec::new();
        let mut digest = None;
        while !digests.0.is_empty() {
            let mut entry = Reader(digests.item()?);
            let id = entry.number()?;
            ids.push(id);
            if key::algorithm(id) == Some(algorithm) {
                digest = Some(entry.item()?.to_vec());
            }
        }
        // Otherwise a stronger signature could have been taken away.
        if !ids.iter().eq(found.iter().map(|(id, _)| id)) {
            return Err("a part of its signature is missing".into());
        }
        let certificate = certificates.item()?;
        if der::public_key(certificate).ok_or("its certificate is damaged")? != public_key {
            return Err("its signature is not by the signer that it names".into());
        }
        if scheme == "v2" {
            let mut attributes = Reader(signed.item()?);
            while !attributes.0.is_empty() {
                let mut attribute = Reader(attributes.item()?);
                if attribute.number()? == ALSO_SIGNED_WITH && attribute.number()? == 3 {
                    return Err("a part of its signature is missing".into());
                }
            }
        }
        Ok(Self {
            certificate: fingerprint(certificate),
            hash: algorithm.hash,
            digest: digest.ok_or("its signature names no contents")?,
        })
    }
}

fn fingerprint(certificate: &[u8]) -> String {
    let digest = Sha256::digest(certificate);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn read(file: &File, at: u64, length: u64) -> Checked<Vec<u8>> {
    let mut data = vec![0; length as usize];
    file.read_exact_at(&mut data, at)
        .map_err(|error| error.to_string())?;
    Ok(data)
}

fn u16_at(data: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([data[at], data[at + 1]])
}

fn u32_at(data: &[u8], at: usize) -> u32 {
    u32::from(u16_at(data, at)) | u32::from(u16_at(data, at + 2)) << 16
}

fn u64_at(data: &[u8], at: usize) -> u64 {
    u64::from(u32_at(data, at)) | u64::from(u32_at(data, at + 4)) << 32
}

/// Takes numbers and parts with a length before them from the front.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, length: usize) -> Checked<&'a [u8]> {
        let (part, rest) = self
            .0
            .split_at_checked(length)
            .ok_or("its signature is damaged")?;
        self.0 = rest;
        Ok(part)
    }

    fn number(&mut self) -> Checked<u32> {
        Ok(u32_at(self.take(4)?, 0))
    }

    fn item(&mut self) -> Checked<&'a [u8]> {
        let length = self.number()? as usize;
        self.take(length)
    }
}

impl Hash {
    fn of(self, data: &[u8]) -> Vec<u8> {
        match self {
            Hash::Sha1 => sha1::Sha1::digest(data).to_vec(),
            Hash::Sha256 => Sha256::digest(data).to_vec(),
            Hash::Sha384 => sha2::Sha384::digest(data).to_vec(),
            Hash::Sha512 => Sha512::digest(data).to_vec(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/fixtures/{name}"))
    }

    /// A change in any place is noticed, but for the filling in the signing
    /// block, and no nonsense makes the check fail in another way.
    #[test]
    fn notices_every_change() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("changed.apk");
        for name in ["hello.apk", "jar-signed.apk"] {
            let path = fixture(name);
            let signed = verify(&path).unwrap();
            let apk = Apk::open(&path).unwrap();
            let block = apk.entries_end as usize..apk.directory as usize;
            let data = std::fs::read(&path).unwrap();
            for at in 0..data.len() {
                let mut changed = data.clone();
                changed[at] ^= 0x41;
                std::fs::write(&file, changed).unwrap();
                match verify(&file) {
                    Err(_) => {}
                    Ok(found) if name == "hello.apk" => {
                        assert!(block.contains(&at), "{name} at {at}");
                        assert_eq!(found, signed);
                    }
                    // v1 covers the files, not the ZIP around them.
                    Ok(found) => assert_eq!(found, signed),
                }
            }
        }
        for length in (0..8420).step_by(7) {
            let data = std::fs::read(fixture("hello.apk")).unwrap();
            std::fs::write(&file, &data[..length]).unwrap();
            assert!(verify(&file).is_err(), "{length}");
        }
    }
}
