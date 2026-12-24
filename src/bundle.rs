//! What a bundle made by Google's bundletool holds: one app several times,
//! in variants for different versions of Android.

use std::collections::BTreeSet;

/// The parts to install, by their names in the bundle, from its `toc.pb` (a
/// `BuildApksResult` of bundletool's `commands.proto`). That is the variant
/// for the oldest Android: later ones only store the same app differently.
pub fn parts(toc: &[u8]) -> Option<BTreeSet<&str>> {
    let (mut oldest, mut found) = (u64::MAX, None);
    for variant in messages(toc, 1) {
        let paths: BTreeSet<&str> = messages(variant, 2)
            .flat_map(|module| messages(module, 2))
            // Field 3 is there for the parts of an app, and not for a whole one.
            .filter(|apk| messages(apk, 3).next().is_some())
            .filter_map(|apk| std::str::from_utf8(messages(apk, 2).next()?).ok())
            .collect();
        // targeting, sdk_version_targeting, value, min, Int32Value.value
        let sdk = [1, 1, 1, 1]
            .iter()
            .try_fold(variant, |message, field| messages(message, *field).next())
            .and_then(|min| Fields(min).find_map(|(field, value)| (field == 1).then_some(value)))
            .map_or(0, |value| match value {
                Value::Number(number) => number,
                Value::Bytes(_) => 0,
            });
        if !paths.is_empty() && (found.is_none() || sdk < oldest) {
            (oldest, found) = (sdk, Some(paths));
        }
    }
    found
}

/// The texts and messages in field `wanted` of a protocol buffers message.
fn messages(message: &[u8], wanted: u64) -> impl Iterator<Item = &[u8]> {
    Fields(message).filter_map(move |(field, value)| match value {
        Value::Bytes(bytes) if field == wanted => Some(bytes),
        _ => None,
    })
}

enum Value<'a> {
    Number(u64),
    Bytes(&'a [u8]),
}

/// The fields of a message; ends at the first one that makes no sense.
struct Fields<'a>(&'a [u8]);

impl<'a> Fields<'a> {
    fn number(&mut self) -> Option<u64> {
        let mut number = 0;
        for shift in (0..64).step_by(7) {
            let (byte, rest) = self.0.split_first()?;
            self.0 = rest;
            number |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Some(number);
            }
        }
        None
    }

    fn bytes(&mut self, length: u64) -> Option<&'a [u8]> {
        let (bytes, rest) = self.0.split_at_checked(usize::try_from(length).ok()?)?;
        self.0 = rest;
        Some(bytes)
    }
}

impl<'a> Iterator for Fields<'a> {
    type Item = (u64, Value<'a>);

    fn next(&mut self) -> Option<Self::Item> {
        let tag = self.number()?;
        let value = match tag & 7 {
            0 => Value::Number(self.number()?),
            1 => Value::Bytes(self.bytes(8)?),
            2 => {
                let length = self.number()?;
                Value::Bytes(self.bytes(length)?)
            }
            5 => Value::Bytes(self.bytes(4)?),
            _ => return None,
        };
        Some((tag >> 3, value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(number: u8, content: &[u8]) -> Vec<u8> {
        [&[number << 3 | 2, content.len() as u8], content].concat()
    }

    fn variant(sdk: u8, names: &[&str], kind: u8) -> Vec<u8> {
        let min = field(1, &[1 << 3, sdk]);
        let targeting = field(1, &field(1, &field(1, &min)));
        let apks = names
            .iter()
            .flat_map(|name| field(2, &[field(2, name.as_bytes()), field(kind, &[])].concat()))
            .collect::<Vec<u8>>();
        field(1, &[targeting, field(2, &apks)].concat())
    }

    #[test]
    fn takes_the_variant_for_the_oldest_android() {
        let toc = [
            variant(19, &["standalones/all.apk"], 4),
            variant(28, &["splits/base-master_2.apk", "splits/base-de.apk"], 3),
            variant(23, &["splits/base-master.apk", "splits/base-de.apk"], 3),
        ]
        .concat();
        let expected = BTreeSet::from(["splits/base-master.apk", "splits/base-de.apk"]);
        assert_eq!(parts(&toc), Some(expected));
    }

    #[test]
    fn says_nothing_about_a_whole_app_or_nonsense() {
        assert_eq!(parts(&variant(1, &["universal.apk"], 4)), None);
        assert_eq!(parts(&[0xff; 40]), None);
        let mut cut = variant(23, &["splits/base-master.apk"], 3);
        cut.pop();
        assert_eq!(parts(&cut), None);
    }
}
