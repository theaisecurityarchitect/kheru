//! ZIP archives: a bounded reader and a writer whose output depends only on
//! its input.
//!
//! Only what Office files use is supported: stored and deflated entries in a
//! single archive without encryption. ZIP64 is refused; the limits are far
//! below the sizes that need it.

use std::collections::BTreeSet;

use miniz_oxide::deflate::compress_to_vec;
use miniz_oxide::inflate::decompress_to_vec_with_limit;

use crate::error::{Error, Limits, Result, limit};

const CRC_TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
            k += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
};

/// The CRC-32 checksum used by ZIP and PNG.
pub fn crc32(data: &[u8]) -> u32 {
    let mut c = !0u32;
    for &b in data {
        c = CRC_TABLE[((c ^ u32::from(b)) & 0xFF) as usize] ^ (c >> 8);
    }
    !c
}

/// A file in an archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The name, with `/` between folders and none at the start.
    pub name: String,
    /// The content, decompressed.
    pub data: Vec<u8>,
}

fn zip_err<T>(m: impl Into<String>) -> Result<T> {
    Err(Error::Zip(m.into()))
}

fn u16_at(b: &[u8], at: usize) -> Result<u16> {
    match b.get(at..at + 2) {
        Some(s) => Ok(u16::from_le_bytes([s[0], s[1]])),
        None => zip_err("the archive ends too early"),
    }
}

fn u32_at(b: &[u8], at: usize) -> Result<u32> {
    match b.get(at..at + 4) {
        Some(s) => Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]])),
        None => zip_err("the archive ends too early"),
    }
}

/// Whether an entry name is safe: relative, without `..`, backslashes or
/// control characters.
fn name_is_safe(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 1024
        && !name.starts_with('/')
        && !name.contains('\\')
        && !name.chars().any(char::is_control)
        && name
            .split('/')
            .all(|seg| !seg.is_empty() && seg != "." && seg != "..")
}

/// Reads all files of an archive.
///
/// Folder entries are skipped. Names that differ only in case, names that
/// leave the archive, encrypted entries and wrong checksums are errors.
pub fn read(bytes: &[u8], limits: &Limits) -> Result<Vec<Entry>> {
    const EOCD: usize = 22;
    if bytes.len() as u64 > limits.max_archive_bytes {
        return Err(limit("bytes in the archive", limits.max_archive_bytes));
    }
    if bytes.len() < EOCD {
        return zip_err("this is not a ZIP archive");
    }
    // The end record sits at the very end, before a comment of at most 64 KiB.
    let lowest = bytes.len().saturating_sub(EOCD + 0xFFFF);
    let mut eocd = None;
    let mut at = bytes.len() - EOCD;
    loop {
        if bytes[at..at + 4] == [0x50, 0x4B, 0x05, 0x06]
            && usize::from(u16_at(bytes, at + 20)?) == bytes.len() - at - EOCD
        {
            eocd = Some(at);
            break;
        }
        if at == lowest {
            break;
        }
        at -= 1;
    }
    let Some(eocd) = eocd else {
        return zip_err("this is not a ZIP archive");
    };
    if u16_at(bytes, eocd + 4)? != 0 || u16_at(bytes, eocd + 6)? != 0 {
        return zip_err("archives in several pieces are not supported");
    }
    let count = u16_at(bytes, eocd + 10)?;
    let cd_size = u32_at(bytes, eocd + 12)?;
    let cd_offset = u32_at(bytes, eocd + 16)?;
    if count == 0xFFFF || cd_size == u32::MAX || cd_offset == u32::MAX {
        return zip_err("ZIP64 archives are not supported");
    }
    let count = usize::from(count);
    if count != usize::from(u16_at(bytes, eocd + 8)?) {
        return zip_err("archives in several pieces are not supported");
    }
    if count > limits.max_entries {
        return Err(limit("entries in the archive", limits.max_entries as u64));
    }
    let cd_end = (cd_offset as usize).saturating_add(cd_size as usize);
    if cd_end > eocd {
        return zip_err("the directory lies outside the archive");
    }

    let mut entries = Vec::with_capacity(count);
    let mut seen = BTreeSet::new();
    let mut total: u64 = 0;
    let mut at = cd_offset as usize;
    for _ in 0..count {
        limits.in_time()?;
        if at + 46 > cd_end || u32_at(bytes, at)? != 0x0201_4B50 {
            return zip_err("the directory is damaged");
        }
        let flags = u16_at(bytes, at + 8)?;
        let method = u16_at(bytes, at + 10)?;
        let crc = u32_at(bytes, at + 16)?;
        let packed = u32_at(bytes, at + 20)?;
        let size = u32_at(bytes, at + 24)?;
        let name_len = usize::from(u16_at(bytes, at + 28)?);
        let extra_len = usize::from(u16_at(bytes, at + 30)?);
        let comment_len = usize::from(u16_at(bytes, at + 32)?);
        let local = u32_at(bytes, at + 42)?;
        let name_end = at + 46 + name_len;
        if name_end + extra_len + comment_len > cd_end {
            return zip_err("the directory is damaged");
        }
        let raw_name = &bytes[at + 46..name_end];
        at = name_end + extra_len + comment_len;

        let Ok(name) = std::str::from_utf8(raw_name) else {
            return zip_err("a file name is not UTF-8");
        };
        if name.ends_with('/') && size == 0 {
            continue;
        }
        if !name_is_safe(name) {
            return zip_err(format!("the file name {name:?} is not allowed"));
        }
        if !seen.insert(name.to_ascii_lowercase()) {
            return zip_err(format!("the file name {name:?} appears twice"));
        }
        if flags & 0x0001 != 0 {
            return zip_err(format!("{name:?} is encrypted"));
        }
        if packed == u32::MAX || size == u32::MAX || local == u32::MAX {
            return zip_err("ZIP64 archives are not supported");
        }
        if u64::from(size) > limits.max_part_bytes {
            return Err(limit(
                "bytes in one file of the archive",
                limits.max_part_bytes,
            ));
        }
        if let Some(most) = limits.max_ratio
            && size > 1 << 20
            && u64::from(size) > u64::from(packed).saturating_mul(most)
        {
            return Err(limit("times a file of the archive grows", most));
        }
        total += u64::from(size);
        if total > limits.max_total_bytes {
            return Err(limit(
                "bytes in all files of the archive",
                limits.max_total_bytes,
            ));
        }

        let local = local as usize;
        if local + 30 > cd_offset as usize || u32_at(bytes, local)? != 0x0403_4B50 {
            return zip_err(format!("the entry of {name:?} is damaged"));
        }
        let start = local
            + 30
            + usize::from(u16_at(bytes, local + 26)?)
            + usize::from(u16_at(bytes, local + 28)?);
        let end = start.saturating_add(packed as usize);
        if end > cd_offset as usize {
            return zip_err(format!("the data of {name:?} lies outside the archive"));
        }
        let packed_data = &bytes[start..end];
        let data = match method {
            0 => {
                if packed != size {
                    return zip_err(format!("the sizes of {name:?} disagree"));
                }
                packed_data.to_vec()
            }
            8 => match decompress_to_vec_with_limit(packed_data, size as usize) {
                Ok(d) if d.len() == size as usize => d,
                _ => {
                    return zip_err(format!(
                        "{name:?} cannot be decompressed to its stated size"
                    ));
                }
            },
            m => {
                return zip_err(format!(
                    "{name:?} uses the unsupported compression method {m}"
                ));
            }
        };
        if crc32(&data) != crc {
            return zip_err(format!("the checksum of {name:?} is wrong"));
        }
        entries.push(Entry {
            name: name.to_owned(),
            data,
        });
    }
    Ok(entries)
}

struct Written {
    name: String,
    crc: u32,
    packed: u32,
    size: u32,
    method: u16,
    offset: u32,
}

/// Writes an archive. The same files in the same order give the same bytes:
/// there are no timestamps and no platform details.
#[derive(Default)]
pub struct Writer {
    buf: Vec<u8>,
    entries: Vec<Written>,
    /// The names so far in lower case: no two may differ only in case.
    names: std::collections::HashSet<String>,
}

/// The date every entry carries: 1 January 1980, the earliest ZIP can store.
const DOS_DATE: u16 = (1 << 5) | 1;

impl Writer {
    /// An empty archive.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a file. It is deflated unless that does not make it smaller.
    pub fn add(&mut self, name: &str, data: &[u8]) -> Result<()> {
        if !name_is_safe(name) {
            return Err(Error::Invalid(format!(
                "the file name {name:?} is not allowed"
            )));
        }
        if self.entries.len() >= 0xFFFE {
            return Err(limit("entries in the archive", 0xFFFE));
        }
        if !self.names.insert(name.to_ascii_lowercase()) {
            return Err(Error::Invalid(format!(
                "the file name {name:?} appears twice"
            )));
        }
        let too_big = || limit("bytes in the archive", u64::from(u32::MAX));
        let size = u32::try_from(data.len()).map_err(|_| too_big())?;
        // Pictures and films are packed already: where the beginning does not
        // get smaller the rest is not tried.
        const TRIED: usize = 1 << 16;
        let packed_already = data.len() > 4 * TRIED
            && compress_to_vec(&data[..TRIED], 6).len() > TRIED / 100 * 98
            && compress_to_vec(&data[data.len() / 2..][..TRIED], 6).len() > TRIED / 100 * 98;
        let packed = if data.is_empty() || packed_already {
            Vec::new()
        } else {
            compress_to_vec(data, 6)
        };
        let (method, body): (u16, &[u8]) = if !packed.is_empty() && packed.len() < data.len() {
            (8, &packed)
        } else {
            (0, data)
        };
        let offset = u32::try_from(self.buf.len()).map_err(|_| too_big())?;
        let entry = Written {
            name: name.to_owned(),
            crc: crc32(data),
            packed: body.len() as u32,
            size,
            method,
            offset,
        };
        if self.buf.len() as u64 + body.len() as u64 + name.len() as u64 + 30 >= u64::from(u32::MAX)
        {
            return Err(too_big());
        }
        self.buf.extend_from_slice(&0x0403_4B50u32.to_le_bytes());
        Self::header_fields(&mut self.buf, &entry);
        self.buf.extend_from_slice(&[0, 0]);
        self.buf.extend_from_slice(name.as_bytes());
        self.buf.extend_from_slice(body);
        self.entries.push(entry);
        Ok(())
    }

    /// The fields the local and the central header share.
    fn header_fields(buf: &mut Vec<u8>, e: &Written) {
        let utf8: u16 = if e.name.is_ascii() { 0 } else { 0x0800 };
        buf.extend_from_slice(&20u16.to_le_bytes());
        buf.extend_from_slice(&utf8.to_le_bytes());
        buf.extend_from_slice(&e.method.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&DOS_DATE.to_le_bytes());
        buf.extend_from_slice(&e.crc.to_le_bytes());
        buf.extend_from_slice(&e.packed.to_le_bytes());
        buf.extend_from_slice(&e.size.to_le_bytes());
        buf.extend_from_slice(&(e.name.len() as u16).to_le_bytes());
    }

    /// Writes the directory and hands out the archive.
    pub fn finish(mut self) -> Result<Vec<u8>> {
        let too_big = || limit("bytes in the archive", u64::from(u32::MAX));
        let cd_offset = u32::try_from(self.buf.len()).map_err(|_| too_big())?;
        for e in &self.entries {
            self.buf.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
            self.buf.extend_from_slice(&20u16.to_le_bytes());
            Self::header_fields(&mut self.buf, e);
            // Extra length, comment length, disk, internal and external
            // attributes: all zero.
            self.buf.extend_from_slice(&[0; 12]);
            self.buf.extend_from_slice(&e.offset.to_le_bytes());
            self.buf.extend_from_slice(e.name.as_bytes());
        }
        let cd_size = u32::try_from(self.buf.len() - cd_offset as usize).map_err(|_| too_big())?;
        if u64::from(cd_offset) + u64::from(cd_size) >= u64::from(u32::MAX) {
            return Err(too_big());
        }
        let count = self.entries.len() as u16;
        self.buf.extend_from_slice(&0x0605_4B50u32.to_le_bytes());
        self.buf.extend_from_slice(&[0; 4]);
        self.buf.extend_from_slice(&count.to_le_bytes());
        self.buf.extend_from_slice(&count.to_le_bytes());
        self.buf.extend_from_slice(&cd_size.to_le_bytes());
        self.buf.extend_from_slice(&cd_offset.to_le_bytes());
        self.buf.extend_from_slice(&[0, 0]);
        Ok(self.buf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        let mut w = Writer::new();
        w.add("a.txt", b"hello hello hello hello hello hello")
            .unwrap();
        w.add("dir/b.bin", &[1, 2, 3]).unwrap();
        w.add("empty", b"").unwrap();
        w.finish().unwrap()
    }

    #[test]
    fn crc_matches_the_known_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn what_is_written_is_read_back() {
        let bytes = sample();
        let entries = read(&bytes, &Limits::default()).unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].name, "a.txt");
        assert_eq!(entries[0].data, b"hello hello hello hello hello hello");
        assert_eq!(entries[1].data, [1, 2, 3]);
        assert!(entries[2].data.is_empty());
        assert_eq!(bytes, sample(), "the same input gives the same bytes");
    }

    #[test]
    fn bad_names_are_refused() {
        let mut w = Writer::new();
        for bad in ["", "/a", "a/../b", "a\\b", "a//b", "a\nb", "."] {
            assert!(w.add(bad, b"x").is_err(), "{bad:?}");
        }
        w.add("A.txt", b"x").unwrap();
        assert!(w.add("a.TXT", b"x").is_err());
    }

    #[test]
    fn limits_are_reached_not_crossed() {
        let bytes = sample();
        let few = Limits {
            max_entries: 2,
            ..Limits::default()
        };
        assert!(matches!(read(&bytes, &few), Err(Error::Limit { .. })));
        let small = Limits {
            max_part_bytes: 10,
            ..Limits::default()
        };
        assert!(matches!(read(&bytes, &small), Err(Error::Limit { .. })));
        let total = Limits {
            max_total_bytes: 36,
            ..Limits::default()
        };
        assert!(matches!(read(&bytes, &total), Err(Error::Limit { .. })));
        let archive = Limits {
            max_archive_bytes: 10,
            ..Limits::default()
        };
        assert!(matches!(read(&bytes, &archive), Err(Error::Limit { .. })));
    }

    #[test]
    fn growth_and_time_can_be_limited() {
        let mut w = Writer::new();
        w.add("a", &vec![0; 2 << 20]).unwrap();
        w.add("small", &[0; 4096]).unwrap();
        let bytes = w.finish().unwrap();
        assert!(read(&bytes, &Limits::default()).is_ok());
        let tight = |max_ratio| Limits {
            max_ratio: Some(max_ratio),
            ..Limits::default()
        };
        assert!(matches!(
            read(&bytes, &tight(100)),
            Err(crate::Error::Limit { limit: 100, .. })
        ));
        assert!(read(&bytes, &tight(2000)).is_ok());
        let over = Limits {
            deadline: Some(std::time::Instant::now()),
            ..Limits::default()
        };
        assert_eq!(read(&bytes, &over).unwrap_err(), crate::Error::Late);
        assert_eq!(
            crate::xml::parse(b"<a/>", &over).unwrap_err(),
            crate::Error::Late
        );
    }

    #[test]
    fn damage_is_an_error_never_a_panic() {
        let bytes = sample();
        // Every single-byte change and every truncation must end in Ok or Err.
        for i in 0..bytes.len() {
            let mut bad = bytes.clone();
            bad[i] ^= 0xFF;
            let _ = read(&bad, &Limits::default());
            let _ = read(&bytes[..i], &Limits::default());
        }
        // A wrong checksum is noticed.
        let mut bad = bytes.clone();
        let at = bad.windows(3).position(|w| w == [1, 2, 3]).unwrap();
        bad[at] = 9;
        assert!(read(&bad, &Limits::default()).is_err());
    }

    #[test]
    fn a_lying_size_does_not_inflate_past_it() {
        // An entry that claims 10 bytes but inflates to far more.
        let mut w = Writer::new();
        w.add("big", &vec![0u8; 100_000]).unwrap();
        let mut bytes = w.finish().unwrap();
        let cd = bytes
            .windows(4)
            .rposition(|w| w == [0x50, 0x4B, 0x01, 0x02])
            .unwrap();
        bytes[cd + 24..cd + 28].copy_from_slice(&10u32.to_le_bytes());
        assert!(read(&bytes, &Limits::default()).is_err());
    }
}
