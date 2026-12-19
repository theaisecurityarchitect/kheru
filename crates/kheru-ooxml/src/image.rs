//! Recognising pictures: the format and the size, read from the first bytes
//! without decoding the picture.

use crate::error::{Error, Limits, Result};
use crate::svg;

/// A picture format that Office applications show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// PNG.
    Png,
    /// JPEG.
    Jpeg,
    /// GIF.
    Gif,
    /// BMP.
    Bmp,
    /// SVG. Older applications need a bitmap next to it.
    Svg,
}

impl Format {
    /// The file extension, without the dot.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpeg",
            Self::Gif => "gif",
            Self::Bmp => "bmp",
            Self::Svg => "svg",
        }
    }

    /// The content type.
    pub fn content_type(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::Bmp => "image/bmp",
            Self::Svg => "image/svg+xml",
        }
    }
}

/// What is known about a picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Info {
    /// The format.
    pub format: Format,
    /// The width in pixels; for SVG in CSS pixels (96 to the inch).
    pub width: u32,
    /// The height in pixels.
    pub height: u32,
    /// Pixels per inch across and down, if the file says.
    pub dpi: Option<(f64, f64)>,
}

impl Info {
    /// The natural size in points: by the resolution in the file, else at 96
    /// pixels to the inch.
    pub fn size_pt(&self) -> (f64, f64) {
        let (dx, dy) = self
            .dpi
            .filter(|(x, y)| (10.0..=10_000.0).contains(x) && (10.0..=10_000.0).contains(y))
            .unwrap_or((96.0, 96.0));
        (
            f64::from(self.width) * 72.0 / dx,
            f64::from(self.height) * 72.0 / dy,
        )
    }
}

fn be16(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 2)
        .map(|s| u32::from(u16::from_be_bytes([s[0], s[1]])))
}

fn be32(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4)
        .map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

fn le16(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 2)
        .map(|s| u32::from(u16::from_le_bytes([s[0], s[1]])))
}

fn le32(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn png(b: &[u8]) -> Option<Info> {
    if be32(b, 8)? != 13 || b.get(12..16)? != b"IHDR" {
        return None;
    }
    let (width, height) = (be32(b, 16)?, be32(b, 20)?);
    // Look for the resolution among the chunks before the picture data.
    let mut dpi = None;
    let mut at = 8usize;
    for _ in 0..64 {
        let (Some(len), Some(kind)) = (be32(b, at), b.get(at + 4..at + 8)) else {
            break;
        };
        if kind == b"IDAT" || kind == b"IEND" {
            break;
        }
        if kind == b"pHYs"
            && len == 9
            && let (Some(x), Some(y), Some(1)) = (be32(b, at + 8), be32(b, at + 12), b.get(at + 16))
        {
            dpi = Some((f64::from(x) * 0.0254, f64::from(y) * 0.0254));
        }
        at = at.checked_add(12)?.checked_add(len as usize)?;
    }
    Some(Info {
        format: Format::Png,
        width,
        height,
        dpi,
    })
}

fn jpeg(b: &[u8]) -> Option<Info> {
    let mut at = 2usize;
    let mut dpi = None;
    // Walk the segments up to the frame header.
    for _ in 0..4096 {
        while *b.get(at)? == 0xFF && *b.get(at + 1)? == 0xFF {
            at += 1;
        }
        if *b.get(at)? != 0xFF {
            return None;
        }
        let marker = *b.get(at + 1)?;
        if (0xD0..=0xD9).contains(&marker) || marker == 0x01 {
            at += 2;
            continue;
        }
        let len = be16(b, at + 2)? as usize;
        if len < 2 {
            return None;
        }
        match marker {
            0xE0 if b.get(at + 4..at + 9) == Some(b"JFIF\0") => {
                let (x, y) = (be16(b, at + 12)?, be16(b, at + 14)?);
                dpi = match b.get(at + 11)? {
                    1 => Some((f64::from(x), f64::from(y))),
                    2 => Some((f64::from(x) * 2.54, f64::from(y) * 2.54)),
                    _ => None,
                };
            }
            0xC0..=0xCF if !matches!(marker, 0xC4 | 0xC8 | 0xCC) => {
                return Some(Info {
                    format: Format::Jpeg,
                    width: be16(b, at + 7)?,
                    height: be16(b, at + 5)?,
                    dpi,
                });
            }
            0xDA => return None,
            _ => {}
        }
        at = at.checked_add(2 + len)?;
    }
    None
}

/// Whether a photo says that it is to be turned or mirrored when it is shown,
/// as cameras and telephones do. Office programs show it as it is stored.
pub fn lies_wrong(data: &[u8]) -> bool {
    orientation(data).is_some_and(|o| (2..=8).contains(&o))
}

/// How a JPEG or a PNG is to be turned or mirrored when it is shown, as Exif
/// counts: 1 is as it is stored. The Exif part is a small TIFF.
pub fn orientation(b: &[u8]) -> Option<u16> {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        let mut at = 8usize;
        for _ in 0..64 {
            let long = be32(b, at)? as usize;
            let body = at + 8;
            let kind = b.get(at + 4..body)?;
            if kind == b"eXIf" {
                return turned(b.get(body..body.checked_add(long)?)?);
            }
            if kind == b"IDAT" {
                return None;
            }
            at = body.checked_add(long)?.checked_add(4)?;
        }
        return None;
    }
    if !b.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let mut at = 2usize;
    for _ in 0..64 {
        while *b.get(at)? == 0xFF && *b.get(at + 1)? == 0xFF {
            at += 1;
        }
        let marker = *b.get(at + 1)?;
        if *b.get(at)? != 0xFF || !(0xC0..=0xFE).contains(&marker) || marker == 0xDA {
            return None;
        }
        let len = be16(b, at + 2)? as usize;
        let part = b.get(at + 4..at.checked_add(2 + len)?)?;
        if marker == 0xE1
            && let Some(tiff) = part.strip_prefix(b"Exif\0\0")
        {
            return turned(tiff);
        }
        at = at.checked_add(2 + len)?;
    }
    None
}

/// What an Exif part, which is a small TIFF, says about the same.
pub(crate) fn turned(tiff: &[u8]) -> Option<u16> {
    let little = tiff.starts_with(b"II*\0");
    if !little && !tiff.starts_with(b"MM\0*") {
        return None;
    }
    let short = |at: usize| {
        let two: [u8; 2] = tiff.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(if little {
            u16::from_le_bytes(two)
        } else {
            u16::from_be_bytes(two)
        })
    };
    let four: [u8; 4] = tiff.get(4..8)?.try_into().ok()?;
    let list = if little {
        u32::from_le_bytes(four)
    } else {
        u32::from_be_bytes(four)
    } as usize;
    for i in 0..usize::from(short(list)?) {
        let entry = list.checked_add(2 + i * 12)?;
        if short(entry)? == 0x0112 {
            return short(entry.checked_add(8)?);
        }
    }
    None
}

/// Recognises a picture by its content, never by a file name.
///
/// Returns an error if the bytes are none of the supported formats, if the
/// header is damaged, or if a side is zero or longer than `max_side` pixels.
///
/// An SVG has no pixels: what counts are its proportions, which are told by
/// sides of at least 1000.
pub fn sniff(data: &[u8], max_side: u32, limits: &Limits) -> Result<Info> {
    let start = data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(data);
    if !start.trim_ascii_start().starts_with(b"<") {
        return bitmap(data, max_side);
    }
    let (w, h) = svg::check(data, max_side, limits)?;
    let least = w.min(h);
    if !(1.0e-5..=1.0e5).contains(&(w / h)) || !(1.0e-6..=1.0e9).contains(&least) {
        return Err(Error::Invalid(
            "the SVG is far longer than wide or the other way round, or has no size to speak of"
                .into(),
        ));
    }
    let more = (1000.0 / least).max(1.0);
    let more = more.min(f64::from(i32::MAX) / w.max(h));
    Ok(Info {
        format: Format::Svg,
        width: (w * more).round().max(1.0) as u32,
        height: (h * more).round().max(1.0) as u32,
        dpi: Some((96.0 * more, 96.0 * more)),
    })
}

/// Like [`sniff`], for pictures made of pixels alone.
pub(crate) fn bitmap(data: &[u8], max_side: u32) -> Result<Info> {
    let info = if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        png(data)
    } else if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        jpeg(data)
    } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        le16(data, 6)
            .zip(le16(data, 8))
            .map(|(width, height)| Info {
                format: Format::Gif,
                width,
                height,
                dpi: None,
            })
    } else if data.starts_with(b"BM") && le32(data, 14).is_some_and(|n| n >= 40) {
        // Heights may be negative: the rows then run top to bottom.
        le32(data, 18).zip(le32(data, 22)).map(|(w, h)| Info {
            format: Format::Bmp,
            width: (w as i32).unsigned_abs(),
            height: (h as i32).unsigned_abs(),
            dpi: None,
        })
    } else {
        return Err(Error::Invalid(
            "the picture is not PNG, JPEG, GIF, BMP or SVG".into(),
        ));
    };
    let Some(info) = info else {
        return Err(Error::Invalid(
            "the picture is damaged or not a supported format".into(),
        ));
    };
    if info.width == 0 || info.height == 0 {
        return Err(Error::Invalid("the picture has no size".into()));
    }
    if info.width > max_side || info.height > max_side {
        return Err(Error::Limit {
            what: "pixels along one side of a picture",
            limit: u64::from(max_side),
        });
    }
    Ok(info)
}

/// Decodes base64, ignoring white space. Returns `None` for anything else
/// that is not base64.
pub fn base64(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0u32);
    for b in s.bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' | b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return None,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// Writes base64, with the signs at the end.
pub fn to_base64(data: &[u8]) -> String {
    const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for three in data.chunks(3) {
        let at = |i: usize| u32::from(three.get(i).copied().unwrap_or(0));
        let all = at(0) << 16 | at(1) << 8 | at(2);
        for i in 0..4 {
            out.push(if i <= three.len() {
                SIGNS[(all >> (18 - 6 * i) & 63) as usize] as char
            } else {
                '='
            });
        }
    }
    out
}

/// Writes a PNG of one colour, for tests and placeholders.
pub fn solid_png(width: u32, height: u32, rgba: [u8; 4]) -> Vec<u8> {
    let (width, height) = (width.clamp(1, 4096), height.clamp(1, 4096));
    draw_png(width, height, |_, _| rgba)
}

/// Writes a PNG whose pixels a function gives, up to 4096 by 4096.
pub fn draw_png(width: u32, height: u32, pixel: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
    use crate::zip::crc32;
    let (width, height) = (width.clamp(1, 4096), height.clamp(1, 4096));
    let mut raw = Vec::with_capacity((width as usize * 4 + 1) * height as usize);
    for y in 0..height {
        raw.push(0);
        for x in 0..width {
            raw.extend(pixel(x, y));
        }
    }
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |kind: &[u8; 4], body: &[u8]| {
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        let mut tagged = kind.to_vec();
        tagged.extend_from_slice(body);
        out.extend_from_slice(&tagged);
        out.extend_from_slice(&crc32(&tagged).to_be_bytes());
    };
    let mut head = Vec::new();
    head.extend_from_slice(&width.to_be_bytes());
    head.extend_from_slice(&height.to_be_bytes());
    head.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(b"IHDR", &head);
    chunk(
        b"IDAT",
        &miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6),
    );
    chunk(b"IEND", &[]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_decodes_and_refuses() {
        assert_eq!(base64("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(base64("aGVs\nbG8").unwrap(), b"hello");
        assert_eq!(base64("").unwrap(), b"");
        assert!(base64("a!b").is_none());
    }

    const MAX: u32 = 20_000;

    #[test]
    fn png_is_recognised() {
        let data = solid_png(40, 30, [1, 2, 3, 255]);
        let info = sniff(&data, MAX, &Limits::default()).unwrap();
        assert_eq!(
            (info.format, info.width, info.height),
            (Format::Png, 40, 30)
        );
        assert_eq!(info.size_pt(), (30.0, 22.5));
    }

    #[test]
    fn jpeg_is_recognised() {
        let mut data = vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 16];
        data.extend_from_slice(b"JFIF\0\x01\x01\x01\x00\x48\x00\x48\x00\x00");
        data.extend_from_slice(&[0xFF, 0xC0, 0, 11, 8, 0, 100, 0, 200, 1, 1, 0x11, 0]);
        let info = sniff(&data, MAX, &Limits::default()).unwrap();
        assert_eq!(
            (info.format, info.width, info.height),
            (Format::Jpeg, 200, 100)
        );
        assert_eq!(info.dpi, Some((72.0, 72.0)));
        assert_eq!(info.size_pt(), (200.0, 100.0));
    }

    #[test]
    fn a_photo_that_is_to_be_turned_is_recognised() {
        let photo = |big: bool, value: u8| {
            let mut tiff: Vec<u8> = if big {
                b"MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0".to_vec()
            } else {
                b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0".to_vec()
            };
            tiff.extend_from_slice(&[value, 0, 0, 0, 0, 0, 0]);
            let mut data = vec![0xFF, 0xD8, 0xFF, 0xE1, 0, tiff.len() as u8 + 8];
            data.extend_from_slice(b"Exif\0\0");
            data.extend_from_slice(&tiff);
            data
        };
        for big in [true, false] {
            assert!(lies_wrong(&photo(big, 6)), "{big}");
            assert!(!lies_wrong(&photo(big, 1)), "{big}");
            assert!(!lies_wrong(&photo(big, 200)), "{big}");
            // Cut off anywhere, it is no reason to fall over.
            let whole = photo(big, 6);
            for end in 0..whole.len() {
                let _ = lies_wrong(&whole[..end]);
            }
        }
        // No length that leads nowhere does either.
        assert!(!lies_wrong(&[0xFF, 0xD8, 0xFF, 0xE1, 0, 0, 1, 2]));
        assert!(!lies_wrong(&solid_png(2, 2, [0, 0, 0, 255])));
    }

    #[test]
    fn gif_bmp_and_svg_are_recognised() {
        let gif = b"GIF89a\x0A\x00\x14\x00rest";
        let info = sniff(gif, MAX, &Limits::default()).unwrap();
        assert_eq!(
            (info.format, info.width, info.height),
            (Format::Gif, 10, 20)
        );

        let mut bmp = b"BM".to_vec();
        bmp.extend_from_slice(&[0; 12]);
        bmp.extend_from_slice(&40u32.to_le_bytes());
        bmp.extend_from_slice(&7i32.to_le_bytes());
        bmp.extend_from_slice(&(-9i32).to_le_bytes());
        let info = sniff(&bmp, MAX, &Limits::default()).unwrap();
        assert_eq!((info.format, info.width, info.height), (Format::Bmp, 7, 9));

        let svg = br#"<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg" width="2in" viewBox="0 0 10 5"/>"#;
        let info = sniff(svg, MAX, &Limits::default()).unwrap();
        assert_eq!(
            (info.format, info.width, info.height),
            (Format::Svg, 2000, 1000)
        );
    }

    #[test]
    fn what_is_no_picture_is_refused() {
        let l = Limits::default();
        assert!(sniff(b"", MAX, &l).is_err());
        assert!(sniff(b"hello", MAX, &l).is_err());
        assert!(sniff(b"<html/>", MAX, &l).is_err());
        assert!(sniff(b"\x89PNG\r\n\x1a\n", MAX, &l).is_err());
        assert!(sniff(&[0xFF, 0xD8, 0xFF, 0xDA], MAX, &l).is_err());
        assert!(
            sniff(
                b"<!DOCTYPE svg><svg xmlns='http://www.w3.org/2000/svg'/>",
                MAX,
                &l
            )
            .is_err()
        );
        let big = solid_png(40, 30, [0; 4]);
        assert!(matches!(sniff(&big, 39, &l), Err(Error::Limit { .. })));
        // Every truncation ends in Ok or Err, never a panic.
        for data in [solid_png(3, 3, [0; 4]), b"GIF89a\x0A\x00\x14\x00".to_vec()] {
            for i in 0..data.len() {
                let _ = sniff(&data[..i], MAX, &l);
            }
        }
    }

    #[test]
    fn an_svg_keeps_its_proportions() {
        for (size, ratio) in [
            ("0 0 1 0.4", 2.5),
            ("0 0 0.02 0.01", 2.0),
            ("0 0 40000 3", 13_333.333),
        ] {
            let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{size}"/>"#);
            // However large: it has no pixels.
            let info = sniff(svg.as_bytes(), 100, &Limits::default()).unwrap();
            let found = f64::from(info.width) / f64::from(info.height);
            assert!((found / ratio - 1.0).abs() < 1e-3, "{size}: {found}");
        }
    }
}
