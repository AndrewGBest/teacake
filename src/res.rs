//! The two binary formats inside an APK that name the app: the compiled
//! `AndroidManifest.xml` and the string values of `resources.arsc`.
//!
//! The input is untrusted. Every read is bounds-checked and returns `None`
//! past the end, and nothing is allocated from a size the file claims.

use std::collections::HashMap;

const CHUNK_STRINGS: u16 = 0x0001;
const CHUNK_TABLE: u16 = 0x0002;
const CHUNK_XML: u16 = 0x0003;
const CHUNK_START_ELEMENT: u16 = 0x0102;
const CHUNK_RESOURCE_MAP: u16 = 0x0180;
const CHUNK_PACKAGE: u16 = 0x0200;
const CHUNK_TYPE: u16 = 0x0201;

const TYPE_REFERENCE: u8 = 0x01;
const TYPE_STRING: u8 = 0x03;

const ATTR_LABEL: u32 = 0x0101_0001;
const ATTR_NAME: u32 = 0x0101_0003;
const ATTR_VERSION_CODE: u32 = 0x0101_021b;
const ATTR_VERSION_NAME: u32 = 0x0101_021c;
const ATTR_VERSION_CODE_MAJOR: u32 = 0x0101_0576;

const FLAG_SPARSE: u8 = 0x01;
const FLAG_OFFSET16: u8 = 0x02;
const ENTRY_COMPLEX: u16 = 0x0001;
const ENTRY_COMPACT: u16 = 0x0008;

fn u8_at(b: &[u8], at: usize) -> Option<u8> {
    b.get(at).copied()
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        b.get(at..at.checked_add(2)?)?.try_into().ok()?,
    ))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        b.get(at..at.checked_add(4)?)?.try_into().ok()?,
    ))
}

fn usize_at(b: &[u8], at: usize) -> Option<usize> {
    usize::try_from(u32_at(b, at)?).ok()
}

/// One chunk: its type, header size and bytes, header included.
struct Chunk<'a> {
    kind: u16,
    header: usize,
    data: &'a [u8],
}

/// The chunks laid end to end in `data`; stops at the first malformed one.
fn chunks(data: &[u8]) -> impl Iterator<Item = Chunk<'_>> {
    let mut rest = data;
    std::iter::from_fn(move || {
        let kind = u16_at(rest, 0)?;
        let header = usize::from(u16_at(rest, 2)?);
        let size = usize_at(rest, 4)?;
        if header < 8 || size < header {
            return None;
        }
        let data = rest.get(..size)?;
        rest = &rest[size..];
        Some(Chunk { kind, header, data })
    })
}

struct Strings<'a> {
    data: &'a [u8],
    count: usize,
    start: usize,
    utf8: bool,
}

impl<'a> Strings<'a> {
    fn new(chunk: &Chunk<'a>) -> Option<Self> {
        Some(Self {
            data: chunk.data,
            count: usize_at(chunk.data, 8)?,
            utf8: u32_at(chunk.data, 16)? & 0x100 != 0,
            start: usize_at(chunk.data, 20)?,
        })
    }

    fn get(&self, index: u32) -> Option<String> {
        let index = usize::try_from(index).ok().filter(|i| *i < self.count)?;
        // The offsets follow the 28-byte header.
        let mut at = self
            .start
            .checked_add(usize_at(self.data, 28 + index.checked_mul(4)?)?)?;
        if self.utf8 {
            // Length in UTF-16 units, then in bytes; the high bit adds a byte.
            at += if u8_at(self.data, at)? & 0x80 != 0 {
                2
            } else {
                1
            };
            let mut length = usize::from(u8_at(self.data, at)?);
            at += 1;
            if length & 0x80 != 0 {
                length = (length & 0x7f) << 8 | usize::from(u8_at(self.data, at)?);
                at += 1;
            }
            let bytes = self.data.get(at..at.checked_add(length)?)?;
            Some(String::from_utf8_lossy(bytes).into_owned())
        } else {
            let mut length = usize::from(u16_at(self.data, at)?);
            at += 2;
            if length & 0x8000 != 0 {
                length = (length & 0x7fff) << 16 | usize::from(u16_at(self.data, at)?);
                at += 2;
            }
            let bytes = self.data.get(at..at.checked_add(length.checked_mul(2)?)?)?;
            let units: Vec<u16> = bytes
                .as_chunks()
                .0
                .iter()
                .map(|b| u16::from_le_bytes(*b))
                .collect();
            Some(String::from_utf16_lossy(&units))
        }
    }
}

/// A text attribute: written in place, or a resource to look up.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Text {
    Literal(String),
    Resource(u32),
}

/// What the manifest says about the app.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Manifest {
    pub package: String,
    /// The part's name; none for a base APK.
    pub split: Option<String>,
    pub version_code: u64,
    pub version_name: Option<Text>,
    pub label: Option<Text>,
    /// The base does not work without its other parts.
    pub split_required: bool,
    /// It has a screen to start with. Add-ons for other apps have none.
    pub has_start: bool,
}

struct Attribute {
    name: String,
    id: Option<u32>,
    text: Option<String>,
    kind: u8,
    value: u32,
}

impl Attribute {
    fn text(&self) -> Option<Text> {
        match self.kind {
            TYPE_REFERENCE => Some(Text::Resource(self.value)),
            TYPE_STRING => self.text.clone().map(Text::Literal),
            _ => None,
        }
    }
}

pub fn manifest(data: &[u8]) -> Option<Manifest> {
    if u16_at(data, 0)? != CHUNK_XML {
        return None;
    }
    let header = usize::from(u16_at(data, 2)?);
    let mut strings = None;
    let mut ids: Vec<u32> = Vec::new();
    let mut found = Manifest::default();
    let mut in_application = false;
    for chunk in chunks(data.get(header..)?) {
        match chunk.kind {
            CHUNK_STRINGS if strings.is_none() => strings = Strings::new(&chunk),
            CHUNK_RESOURCE_MAP => {
                ids = chunk.data[chunk.header..]
                    .as_chunks()
                    .0
                    .iter()
                    .map(|b| u32::from_le_bytes(*b))
                    .collect();
            }
            CHUNK_START_ELEMENT => {
                let (element, attributes) = start_element(&chunk, strings.as_ref()?, &ids)?;
                in_application |= element == "application";
                // What the app asks to see of others (<queries>) also has categories.
                if element == "category" && !in_application {
                    continue;
                }
                read_element(&mut found, &element, &attributes);
                if found.has_start {
                    break;
                }
            }
            _ => {}
        }
    }
    (!found.package.is_empty()).then_some(found)
}

fn start_element(
    chunk: &Chunk<'_>,
    strings: &Strings<'_>,
    ids: &[u32],
) -> Option<(String, Vec<Attribute>)> {
    let body = chunk.data.get(chunk.header..)?;
    let element = strings.get(u32_at(body, 4)?)?;
    let first = usize::from(u16_at(body, 8)?);
    let size = usize::from(u16_at(body, 10)?);
    let count = usize::from(u16_at(body, 12)?);
    let mut attributes = Vec::new();
    for i in 0..count {
        let a = body.get(first + i * size..)?;
        let name = u32_at(a, 4)?;
        let kind = u8_at(a, 15)?;
        let value = u32_at(a, 16)?;
        attributes.push(Attribute {
            id: usize::try_from(name).ok().and_then(|n| ids.get(n)).copied(),
            name: strings.get(name).unwrap_or_default(),
            text: if kind == TYPE_STRING {
                strings.get(value)
            } else {
                None
            },
            kind,
            value,
        });
    }
    Some((element, attributes))
}

fn read_element(found: &mut Manifest, element: &str, attributes: &[Attribute]) {
    for a in attributes {
        match (element, a.id, a.name.as_str()) {
            ("manifest", _, "package") => found.package = a.text.clone().unwrap_or_default(),
            ("manifest", _, "split") => found.split = a.text.clone().filter(|s| !s.is_empty()),
            ("manifest", Some(ATTR_VERSION_CODE), _) => {
                found.version_code = found.version_code & !0xffff_ffff | u64::from(a.value);
            }
            ("manifest", Some(ATTR_VERSION_CODE_MAJOR), _) => {
                found.version_code = found.version_code & 0xffff_ffff | u64::from(a.value) << 32;
            }
            ("manifest", Some(ATTR_VERSION_NAME), _) => found.version_name = a.text(),
            ("manifest" | "application", _, "isSplitRequired") => {
                found.split_required |= a.value != 0;
            }
            ("application", Some(ATTR_LABEL), _) => found.label = a.text(),
            // MAIN alone does not start an app from a menu
            ("category", Some(ATTR_NAME), _) => {
                found.has_start |= matches!(
                    a.text.as_deref(),
                    Some(
                        "android.intent.category.LAUNCHER"
                            | "android.intent.category.LEANBACK_LAUNCHER"
                            | "android.intent.category.HOME"
                    )
                );
            }
            _ => {}
        }
    }
}

/// The string a resource stands for: in `language` (as "de") where the app
/// has it, else in its default language.
pub fn string(table: &[u8], id: u32, language: Option<&str>) -> Option<String> {
    let mut id = id;
    // References can point at references; a loop ends here.
    for _ in 0..8 {
        match lookup(table, id, language)? {
            Text::Literal(text) => return Some(text),
            Text::Resource(next) => id = next,
        }
    }
    None
}

fn lookup(table: &[u8], id: u32, language: Option<&str>) -> Option<Text> {
    if u16_at(table, 0)? != CHUNK_TABLE {
        return None;
    }
    let (package, kind, entry) = (id >> 24, (id >> 16 & 0xff) as u8, (id & 0xffff) as u16);
    let mut strings = None;
    let mut by_language: HashMap<[u8; 2], Text> = HashMap::new();
    for chunk in chunks(table.get(usize::from(u16_at(table, 2)?)..)?) {
        match chunk.kind {
            CHUNK_STRINGS if strings.is_none() => strings = Strings::new(&chunk),
            CHUNK_PACKAGE if u32_at(chunk.data, 8) == Some(package) => {
                for inner in chunks(&chunk.data[chunk.header..]) {
                    if inner.kind != CHUNK_TYPE || u8_at(inner.data, 8) != Some(kind) {
                        continue;
                    }
                    let Some((tag, value)) = type_entry(&inner, entry, strings.as_ref()?) else {
                        continue;
                    };
                    by_language.entry(tag).or_insert(value);
                }
            }
            _ => {}
        }
    }
    let wanted = language.and_then(|l| <[u8; 2]>::try_from(l.as_bytes().get(..2)?).ok());
    wanted
        .and_then(|l| by_language.get(&l).cloned())
        .or_else(|| by_language.get(&[0, 0]).cloned())
        .or_else(|| by_language.get(b"en").cloned())
        .or_else(|| by_language.into_values().next())
}

/// The value one configuration has for an entry, with its language.
fn type_entry(chunk: &Chunk<'_>, entry: u16, strings: &Strings<'_>) -> Option<([u8; 2], Text)> {
    let data = chunk.data;
    let flags = u8_at(data, 9)?;
    let count = usize_at(data, 12)?;
    let entries = usize_at(data, 16)?;
    // The configuration starts at 20: size, mcc, mnc, then the language.
    let tag = [u8_at(data, 28)?, u8_at(data, 29)?];
    let index = usize::from(entry);
    let offset = if flags & FLAG_SPARSE != 0 {
        (0..count.min(data.len() / 4)).find_map(|i| {
            let at = chunk.header + i * 4;
            (u16_at(data, at)? == entry).then(|| Some(usize::from(u16_at(data, at + 2)?) * 4))?
        })?
    } else if index >= count {
        return None;
    } else if flags & FLAG_OFFSET16 != 0 {
        let offset = u16_at(data, chunk.header + index * 2)?;
        (offset != u16::MAX).then(|| usize::from(offset) * 4)?
    } else {
        let offset = u32_at(data, chunk.header + index * 4)?;
        (offset != u32::MAX).then_some(offset as usize)?
    };
    let at = entries.checked_add(offset)?;
    let entry_flags = u16_at(data, at.checked_add(2)?)?;
    let (kind, value) = if entry_flags & ENTRY_COMPACT != 0 {
        ((entry_flags >> 8) as u8, u32_at(data, at + 4)?)
    } else if entry_flags & ENTRY_COMPLEX != 0 {
        return None;
    } else {
        let value = at + usize::from(u16_at(data, at)?);
        (u8_at(data, value + 3)?, u32_at(data, value + 4)?)
    };
    let text = match kind {
        TYPE_STRING => Text::Literal(strings.get(value)?),
        TYPE_REFERENCE => Text::Resource(value),
        _ => return None,
    };
    Some((tag, text))
}
