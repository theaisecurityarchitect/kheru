//! Bitmaps as Windows keeps them in memory, and within its metafiles.

use super::Bytes;

/// The most pixels of one bitmap.
const MAX_PIXELS: usize = 64_000_000;

/// Red, green, blue and how opaque, row by row from the top.
#[derive(Debug, Clone, PartialEq)]
pub struct Bitmap {
    pub width: usize,
    pub height: usize,
    pub data: Vec<[u8; 4]>,
}

/// What a bitmap with its head holds: pixels, or a whole file.
#[derive(Debug, Clone, PartialEq)]
pub enum Content {
    Pixels(Bitmap),
    Png(Vec<u8>),
    Jpeg(Vec<u8>),
}

/// The bits of a channel, as a mask says it, as a number from 0 to 255.
fn channel(value: u32, mask: u32) -> u8 {
    if mask == 0 {
        return 0;
    }
    let shift = mask.trailing_zeros();
    let most = u64::from(mask >> shift);
    ((u64::from((value & mask) >> shift) * 255 + most / 2) / most) as u8
}

/// The pixels of a bitmap packed by runs of 4 or 8 bits, one byte each.
fn unpacked(data: &[u8], width: usize, height: usize, four: bool) -> Vec<u8> {
    let mut out = vec![0; width * height];
    let (mut x, mut y) = (0, 0);
    let mut put = |x: &mut usize, y: usize, v: u8| {
        if *x < width && y < height {
            out[y * width + *x] = v;
        }
        *x += 1;
    };
    let mut it = data.iter().copied();
    while y < height {
        let (Some(count), Some(value)) = (it.next(), it.next()) else {
            break;
        };
        let half = |v: u8, i: u8| match (four, i % 2) {
            (false, _) => v,
            (true, 0) => v >> 4,
            (true, _) => v & 15,
        };
        match (count, value) {
            (0, 0) => (x, y) = (0, y + 1),
            (0, 1) => break,
            (0, 2) => {
                x += usize::from(it.next().unwrap_or(0));
                y += usize::from(it.next().unwrap_or(0));
            }
            (0, n) => {
                let bytes = if four { n.div_ceil(2) } else { n };
                let mut v = 0;
                for i in 0..n {
                    if !four || i % 2 == 0 {
                        v = it.next().unwrap_or(0);
                    }
                    put(&mut x, y, half(v, i));
                }
                if bytes % 2 == 1 {
                    it.next();
                }
            }
            (n, v) => {
                for i in 0..n {
                    put(&mut x, y, half(v, i));
                }
            }
        }
    }
    out
}

/// Reads a bitmap whose head, with the colours behind it, is `head` and
/// whose pixels are `bits`. Without `bits` they follow the head. `indexed`
/// says that the colours are numbers into the palette of the device, `room`
/// how many pixels may still be read.
pub fn read(head: &[u8], bits: Option<&[u8]>, indexed: bool, room: &mut usize) -> Option<Content> {
    let h = Bytes(head);
    let size = h.u32(0)? as usize;
    let old = size == 12;
    if !old && size < 40 {
        return None;
    }
    let (w, high, depth, packed, used) = if old {
        (i32::from(h.u16(4)?), i32::from(h.i16(6)?), h.u16(10)?, 0, 0)
    } else {
        (
            h.i32(4)?,
            h.i32(8)?,
            h.u16(14)?,
            h.u32(16)?,
            h.u32(32)? as usize,
        )
    };
    let width = usize::try_from(w).ok()?;
    let height = high.unsigned_abs() as usize;
    if matches!(packed, 4 | 5) {
        let data = bits.or_else(|| head.get(size..))?.to_vec();
        return Some(if packed == 4 {
            Content::Jpeg(data)
        } else {
            Content::Png(data)
        });
    }
    let pixels = width.checked_mul(height)?;
    if pixels == 0 || pixels > MAX_PIXELS || pixels > *room {
        return None;
    }
    // Masks for the colours, within the head or behind it.
    let mut at = size;
    let mut masks = match depth {
        16 => [0x7C00, 0x3E0, 0x1F, 0],
        _ => [0xFF_0000, 0xFF00, 0xFF, 0],
    };
    if matches!(packed, 3 | 6) {
        masks = [h.u32(40)?, h.u32(44)?, h.u32(48)?, 0];
        if size >= 56 {
            masks[3] = h.u32(52)?;
        } else if size == 40 {
            at += 12;
            if packed == 6 {
                masks[3] = h.u32(52)?;
                at += 4;
            }
        }
    }
    let colors = match (used, depth) {
        (0, 1 | 4 | 8) => 1 << depth,
        (n, _) => n.min(256),
    };
    let step = if indexed {
        2
    } else if old {
        3
    } else {
        4
    };
    let palette: Vec<[u8; 4]> = (0..colors)
        .map(|i| {
            let p = at + i * step;
            match (indexed, head.get(p..p + 3)) {
                (false, Some(c)) => [c[2], c[1], c[0], 255],
                _ => {
                    let grey = (i * 255 / (colors - 1).max(1)) as u8;
                    [grey, grey, grey, 255]
                }
            }
        })
        .collect();
    let bits = match bits {
        Some(b) => b,
        None => head.get(at + colors * step..)?,
    };
    // A large one of which next to nothing is there would take room for
    // nothing. Two bytes stand for 255 pixels at most if it is packed.
    let least = match packed {
        1 | 2 => pixels / 1024,
        _ => pixels.checked_mul(usize::from(depth))? / 64,
    };
    if pixels > 1 << 20 && bits.len() < least {
        return None;
    }
    *room -= pixels;
    let of = |i: u8| {
        palette
            .get(usize::from(i))
            .copied()
            .unwrap_or([0, 0, 0, 255])
    };
    let mut rows: Vec<[u8; 4]> = Vec::with_capacity(width * height);
    if matches!((packed, depth), (1, 8) | (2, 4)) {
        rows.extend(
            unpacked(bits, width, height, depth == 4)
                .into_iter()
                .map(of),
        );
    } else if matches!(packed, 0 | 3 | 6) {
        let depth = usize::from(depth);
        let pitch = (width * depth).div_ceil(32) * 4;
        for y in 0..height {
            // What a cut file lacks stays white.
            let line = bits.get(y * pitch..).unwrap_or_default();
            let line = &line[..line.len().min(pitch)];
            for x in 0..width {
                let one = match depth {
                    1 => line.get(x / 8).map(|b| of(b >> (7 - x % 8) & 1)),
                    4 => line.get(x / 2).map(|b| of(b >> (4 - x % 2 * 4) & 15)),
                    8 => line.get(x).map(|b| of(*b)),
                    24 => line.get(x * 3..x * 3 + 3).map(|p| [p[2], p[1], p[0], 255]),
                    16 | 32 => {
                        let b = Bytes(line);
                        let v = if depth == 16 {
                            b.u16(x * 2).map(u32::from)
                        } else {
                            b.u32(x * 4)
                        };
                        v.map(|v| {
                            let a = if masks[3] == 0 {
                                255
                            } else {
                                channel(v, masks[3])
                            };
                            let c = |i: usize| channel(v, masks[i]);
                            [c(0), c(1), c(2), a]
                        })
                    }
                    _ => return None,
                };
                rows.push(one.unwrap_or([255; 4]));
            }
        }
    } else {
        return None;
    }
    if high > 0 {
        // The lowest row comes first.
        let data = rows.chunks_exact(width).rev().flatten().copied().collect();
        rows = data;
    }
    Some(Content::Pixels(Bitmap {
        width,
        height,
        data: rows,
    }))
}

/// How opaque each pixel of a bitmap with 32 bits is, which its head does
/// not say; for pictures that are laid over others.
pub fn with_alpha(head: &[u8], bits: &[u8], map: &mut Bitmap) {
    let h = Bytes(head);
    if h.u16(14) != Some(32) || h.u32(16) != Some(0) {
        return;
    }
    let up = h.i32(8).is_some_and(|v| v > 0);
    for y in 0..map.height {
        let from = if up { map.height - 1 - y } else { y };
        for x in 0..map.width {
            if let Some(a) = bits.get((from * map.width + x) * 4 + 3) {
                map.data[y * map.width + x][3] = *a;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn head(w: i32, h: i32, depth: u16, packed: u32, colors: &[[u8; 4]]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend(40u32.to_le_bytes());
        out.extend(w.to_le_bytes());
        out.extend(h.to_le_bytes());
        out.extend(1u16.to_le_bytes());
        out.extend(depth.to_le_bytes());
        out.extend(packed.to_le_bytes());
        out.extend([0; 12]);
        out.extend((colors.len() as u32).to_le_bytes());
        out.extend([0; 4]);
        out.extend(colors.iter().flatten());
        out
    }

    fn pixels(head: &[u8], bits: &[u8]) -> Vec<[u8; 4]> {
        match read(head, Some(bits), false, &mut usize::MAX.clone()) {
            Some(Content::Pixels(b)) => b.data,
            other => panic!("{other:?}"),
        }
    }

    const RED: [u8; 4] = [255, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];
    /// The same as they stand in a palette.
    const COLORS: &[[u8; 4]] = &[[0, 0, 255, 0], [255, 0, 0, 0]];

    #[test]
    fn bitmaps_of_every_depth_are_read() {
        let want = [RED, BLUE, BLUE, RED];
        // The lower row stands first.
        let one = pixels(&head(2, 2, 1, 0, COLORS), &[0x80, 0, 0, 0, 0x40, 0, 0, 0]);
        assert_eq!(one, want);
        let four = pixels(&head(2, 2, 4, 0, COLORS), &[0x10, 0, 0, 0, 0x01, 0, 0, 0]);
        assert_eq!(four, want);
        let eight = pixels(&head(2, -2, 8, 0, COLORS), &[0, 1, 0, 0, 1, 0, 0, 0]);
        assert_eq!(eight, want);
        let runs = pixels(
            &head(2, 2, 8, 1, COLORS),
            &[1, 1, 1, 0, 0, 0, 0, 2, 0, 1, 0, 1],
        );
        assert_eq!(runs[2..], want[2..]);
        let runs = pixels(&head(2, 2, 4, 2, COLORS), &[2, 0x10, 0, 0, 2, 0x01, 0, 1]);
        assert_eq!(runs, want);
        let sixteen = pixels(&head(1, 1, 16, 0, &[]), &[0x00, 0x7C]);
        assert_eq!(sixteen, [RED]);
        let long = pixels(&head(1, 1, 24, 0, &[]), &[0, 0, 255, 0]);
        assert_eq!(long, [RED]);
        assert!(
            read(
                &head(1, 1, 5, 0, &[]),
                Some(&[0; 8]),
                false,
                &mut usize::MAX.clone()
            )
            .is_none()
        );
        assert!(
            read(
                &head(i32::MAX, i32::MIN, 1, 0, &[]),
                Some(&[0; 8]),
                false,
                &mut usize::MAX.clone()
            )
            .is_none()
        );
    }
}
