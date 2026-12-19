//! Turns photos the right way up. Cameras store a photo as the sensor saw it
//! and only note how it was held; office programs do not heed that note. The
//! photo is read, turned and written again as a plain JPEG, as finely as it
//! was before.

/// The most pixels of a photo that is turned.
const MAX_TURNED: u64 = 64_000_000;

/// The order in which the 64 values of a block are written.
const ZIGZAG: [u8; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

/// How coarse brightness and colour are in a good photo, row by row: a tenth
/// to a fifth of what the standard gives as an example.
const FINE: [[u8; 64]; 2] = [
    [
        3, 2, 2, 3, 5, 8, 10, 12, 2, 2, 3, 4, 5, 12, 12, 11, 3, 3, 3, 5, 8, 11, 14, 11, 3, 3, 4, 6,
        10, 17, 16, 12, 4, 4, 7, 11, 14, 22, 21, 15, 5, 7, 11, 13, 16, 21, 23, 18, 10, 13, 16, 17,
        21, 24, 24, 20, 14, 18, 19, 20, 22, 20, 21, 20,
    ],
    [
        3, 4, 5, 9, 20, 20, 20, 20, 4, 4, 5, 13, 20, 20, 20, 20, 5, 5, 11, 20, 20, 20, 20, 20, 9,
        13, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20,
        20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20,
    ],
];

/// A code of the standard: how many signs have each length, and the signs.
struct Code {
    lengths: [u8; 16],
    signs: Vec<u8>,
}

/// The signs of the standard's codes end in long runs: for each number of
/// zeros the sizes from the first one named to ten.
fn with_runs(first: &[u8], runs: &[(u8, u8)]) -> Vec<u8> {
    let mut signs = first.to_vec();
    for (zeros, from) in runs {
        signs.extend((*from..=10).map(|size| zeros << 4 | size));
    }
    signs
}

/// The codes for the first value and for the others, of brightness and of
/// colour.
fn codes() -> [[Code; 2]; 2] {
    let steps = || (0..12).collect();
    [
        [
            Code {
                lengths: [0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0],
                signs: steps(),
            },
            Code {
                lengths: [0, 2, 1, 3, 3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 125],
                signs: with_runs(
                    &[
                        0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21, 0x31, 0x41, 0x06,
                        0x13, 0x51, 0x61, 0x07, 0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xA1, 0x08,
                        0x23, 0x42, 0xB1, 0xC1, 0x15, 0x52, 0xD1, 0xF0, 0x24, 0x33, 0x62, 0x72,
                        0x82, 0x09, 0x0A,
                    ],
                    &[
                        (1, 6),
                        (2, 5),
                        (3, 4),
                        (4, 3),
                        (5, 3),
                        (6, 3),
                        (7, 3),
                        (8, 3),
                        (9, 2),
                        (10, 2),
                        (11, 2),
                        (12, 2),
                        (13, 2),
                        (14, 1),
                        (15, 1),
                    ],
                ),
            },
        ],
        [
            Code {
                lengths: [0, 3, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0],
                signs: steps(),
            },
            Code {
                lengths: [0, 2, 1, 2, 4, 4, 3, 4, 7, 5, 4, 4, 0, 1, 2, 119],
                signs: with_runs(
                    &[
                        0x00, 0x01, 0x02, 0x03, 0x11, 0x04, 0x05, 0x21, 0x31, 0x06, 0x12, 0x41,
                        0x51, 0x07, 0x61, 0x71, 0x13, 0x22, 0x32, 0x81, 0x08, 0x14, 0x42, 0x91,
                        0xA1, 0xB1, 0xC1, 0x09, 0x23, 0x33, 0x52, 0xF0, 0x15, 0x62, 0x72, 0xD1,
                        0x0A, 0x16, 0x24, 0x34, 0xE1, 0x25, 0xF1,
                    ],
                    &[
                        (1, 7),
                        (2, 6),
                        (3, 5),
                        (4, 3),
                        (5, 3),
                        (6, 3),
                        (7, 3),
                        (8, 2),
                        (9, 2),
                        (10, 2),
                        (11, 2),
                        (12, 2),
                        (13, 2),
                        (14, 2),
                        (15, 2),
                    ],
                ),
            },
        ],
    ]
}

impl Code {
    /// The bits of each sign and how many they are.
    fn table(&self) -> [(u16, u8); 256] {
        let mut table = [(0, 0); 256];
        let mut signs = self.signs.iter();
        let mut next = 0u32;
        for (length, count) in (1u8..).zip(self.lengths) {
            for sign in signs.by_ref().take(usize::from(count)) {
                table[usize::from(*sign)] = (next as u16, length);
                next += 1;
            }
            next <<= 1;
        }
        table
    }
}

/// Bits one after the other, as the picture data of a JPEG has them.
struct Bits {
    out: Vec<u8>,
    held: u64,
    count: u32,
}

impl Bits {
    fn put(&mut self, bits: u16, count: u8) {
        self.held = self.held << count | u64::from(bits);
        self.count += u32::from(count);
        while self.count >= 8 {
            self.count -= 8;
            let byte = (self.held >> self.count) as u8;
            self.out.push(byte);
            // A full byte could be taken for a mark.
            if byte == 0xFF {
                self.out.push(0);
            }
        }
    }

    /// A number as its size, for which there is a sign, and its bits.
    fn number(v: i32) -> (u8, u16) {
        let size = (32 - v.unsigned_abs().leading_zeros()) as u8;
        let bits = if v < 0 { v + (1 << size) - 1 } else { v };
        (size, bits as u16)
    }
}

/// What a JPEG says before its pixels.
#[derive(Default)]
struct Head<'a> {
    /// The tables of coarseness, in the order of writing.
    tables: [Option<[u8; 64]>; 4],
    /// Of each colour: how finely it is stored across and down, and which
    /// table it uses.
    colors: Vec<(u8, u8)>,
    /// The parts of the colour profile.
    profile: Vec<&'a [u8]>,
}

fn head(data: &[u8]) -> Option<Head<'_>> {
    let mut head = Head::default();
    let mut at = 2usize;
    loop {
        while *data.get(at)? == 0xFF && *data.get(at + 1)? == 0xFF {
            at += 1;
        }
        let marker = *data.get(at + 1)?;
        if *data.get(at)? != 0xFF || marker == 0xDA {
            break;
        }
        let long = usize::from(u16::from_be_bytes([*data.get(at + 2)?, *data.get(at + 3)?]));
        let body = data.get(at + 4..at + 2 + long)?;
        match marker {
            0xDB => {
                let mut rest = body;
                while let Some((kind, values)) = rest.split_first() {
                    // Large numbers stand only in pictures of twelve bits.
                    let (Some(values), 0..=3) = (values.first_chunk::<64>(), *kind) else {
                        break;
                    };
                    head.tables[usize::from(*kind)] = Some(*values);
                    rest = &rest[65..];
                }
            }
            0xC0..=0xCF if !matches!(marker, 0xC4 | 0xC8 | 0xCC) => {
                let parts = body.get(6..)?.as_chunks::<3>().0;
                head.colors = parts.iter().map(|c| (c[1], c[2])).collect();
            }
            0xE2 if body.starts_with(b"ICC_PROFILE\0") => head.profile.push(body),
            _ => {}
        }
        at += 2 + long;
    }
    Some(head)
}

/// A photo to be written, seen the right way up.
struct Photo<'a> {
    pixels: &'a [[u8; 3]],
    stored: (usize, usize),
    turn: u8,
}

impl Photo<'_> {
    fn size(&self) -> (usize, usize) {
        let (w, h) = self.stored;
        if self.turn >= 5 { (h, w) } else { (w, h) }
    }

    /// Brightness and the two colours of a pixel. Beyond the edge the last
    /// one goes on.
    fn at(&self, x: usize, y: usize) -> [f32; 3] {
        let ((w, h), (wide, high)) = (self.stored, self.size());
        let (x, y) = (x.min(wide - 1), y.min(high - 1));
        let (x, y) = match self.turn {
            2 => (w - 1 - x, y),
            3 => (w - 1 - x, h - 1 - y),
            4 => (x, h - 1 - y),
            5 => (y, x),
            6 => (y, h - 1 - x),
            7 => (w - 1 - y, h - 1 - x),
            8 => (w - 1 - y, x),
            _ => (x, y),
        };
        let [r, g, b] = self.pixels[y * w + x].map(f32::from);
        [
            0.299 * r + 0.587 * g + 0.114 * b - 128.0,
            -0.168_736 * r - 0.331_264 * g + 0.5 * b,
            0.5 * r - 0.418_688 * g - 0.081_312 * b,
        ]
    }
}

/// The waves a block is taken apart into.
fn waves() -> [[f32; 8]; 8] {
    std::array::from_fn(|u| {
        let scale = if u == 0 { 0.125f32.sqrt() } else { 0.5 };
        std::array::from_fn(|x| {
            scale * ((2 * x + 1) as f32 * u as f32 * std::f32::consts::PI / 16.0).cos()
        })
    })
}

/// How much of each wave is in a block.
fn apart(block: &[f32; 64], waves: &[[f32; 8]; 8]) -> [f32; 64] {
    let mut rows = [0.0f32; 64];
    for (to, from) in rows
        .as_chunks_mut::<8>()
        .0
        .iter_mut()
        .zip(block.as_chunks::<8>().0)
    {
        for (t, wave) in to.iter_mut().zip(waves) {
            *t = wave.iter().zip(from).map(|(a, b)| a * b).sum();
        }
    }
    let mut out = [0.0f32; 64];
    for (to, wave) in out.as_chunks_mut::<8>().0.iter_mut().zip(waves) {
        for (k, row) in wave.iter().zip(rows.as_chunks::<8>().0) {
            for (t, v) in to.iter_mut().zip(row) {
                *t += k * v;
            }
        }
    }
    out
}

fn part(out: &mut Vec<u8>, marker: u8, body: &[u8]) {
    out.extend([0xFF, marker]);
    out.extend(((body.len() + 2) as u16).to_be_bytes());
    out.extend(body);
}

/// The photo as a file. `tables` are in the order of writing, `coarse` says
/// whether the colours are stored at half the size.
fn write(
    photo: &Photo,
    tables: &[[u8; 64]; 2],
    coarse: bool,
    head: &Head,
    dpi: (u16, u16),
) -> Vec<u8> {
    let (wide, high) = photo.size();
    let mut out = vec![0xFF, 0xD8];
    let mut jfif = b"JFIF\0\x01\x01\x01".to_vec();
    jfif.extend(dpi.0.to_be_bytes());
    jfif.extend(dpi.1.to_be_bytes());
    jfif.extend([0, 0]);
    part(&mut out, 0xE0, &jfif);
    for profile in &head.profile {
        part(&mut out, 0xE2, profile);
    }
    for (i, table) in (0u8..).zip(tables) {
        let mut body = vec![i];
        body.extend(table);
        part(&mut out, 0xDB, &body);
    }
    let fine = if coarse { 0x22 } else { 0x11 };
    let mut frame = vec![8];
    frame.extend((high as u16).to_be_bytes());
    frame.extend((wide as u16).to_be_bytes());
    frame.extend([3, 1, fine, 0, 2, 0x11, 1, 3, 0x11, 1]);
    part(&mut out, 0xC0, &frame);
    let codes = codes();
    for (i, pair) in (0u8..).zip(&codes) {
        for (kind, code) in (0u8..).zip(pair) {
            let mut body = vec![kind << 4 | i];
            body.extend(code.lengths);
            body.extend(&code.signs);
            part(&mut out, 0xC4, &body);
        }
    }
    part(&mut out, 0xDA, &[3, 1, 0x00, 2, 0x11, 3, 0x11, 0, 63, 0]);

    let signs = codes.map(|pair| pair.map(|c| c.table()));
    let waves = waves();
    let mut bits = Bits {
        out,
        held: 0,
        count: 0,
    };
    let mut last = [0i32; 3];
    let mut block = |values: &[f32; 64], color: usize| {
        let kind = usize::from(color > 0);
        let parts = apart(values, &waves);
        let value = |i: usize| {
            (parts[usize::from(ZIGZAG[i])] / f32::from(tables[kind][i].max(1))).round() as i32
        };
        let first = value(0).clamp(-1024, 1023);
        let (size, rest) = Bits::number(first - last[color]);
        last[color] = first;
        let (sign, long) = signs[kind][0][usize::from(size)];
        bits.put(sign, long);
        bits.put(rest, size);
        let mut zeros = 0u8;
        for i in 1..64 {
            let v = value(i).clamp(-1023, 1023);
            if v == 0 {
                zeros += 1;
                continue;
            }
            while zeros >= 16 {
                let (sign, long) = signs[kind][1][0xF0];
                bits.put(sign, long);
                zeros -= 16;
            }
            let (size, rest) = Bits::number(v);
            let (sign, long) = signs[kind][1][usize::from(zeros << 4 | size)];
            bits.put(sign, long);
            bits.put(rest, size);
            zeros = 0;
        }
        if zeros > 0 {
            let (sign, long) = signs[kind][1][0];
            bits.put(sign, long);
        }
    };
    let step = if coarse { 16 } else { 8 };
    let mut seen = vec![[0.0f32; 3]; step * step];
    for top in (0..high).step_by(step) {
        for left in (0..wide).step_by(step) {
            for (i, to) in seen.iter_mut().enumerate() {
                *to = photo.at(left + i % step, top + i / step);
            }
            for (down, across) in [(0, 0), (0, 8), (8, 0), (8, 8)] {
                if down.max(across) < step {
                    block(
                        &std::array::from_fn(|i| seen[(down + i / 8) * step + across + i % 8][0]),
                        0,
                    );
                }
            }
            for color in [1, 2] {
                block(
                    &std::array::from_fn(|i| {
                        let at = |x: usize, y: usize| seen[y * step + x][color];
                        let (x, y) = (i % 8, i / 8);
                        if coarse {
                            let (x, y) = (x * 2, y * 2);
                            (at(x, y) + at(x + 1, y) + at(x, y + 1) + at(x + 1, y + 1)) / 4.0
                        } else {
                            at(x, y)
                        }
                    }),
                    color,
                );
            }
        }
    }
    // The last byte is filled up with ones.
    let open = (8 - bits.count % 8) % 8;
    bits.put((1 << open) - 1, open as u8);
    bits.out.extend([0xFF, 0xD9]);
    bits.out
}

/// The photo as it is meant to be seen, if it is a JPEG that is stored turned
/// or mirrored and can be read. Its colours stay as fine as they are; where
/// and with what it was taken is left out.
pub fn upright(data: &[u8], info: &kheru_ooxml::image::Info) -> Option<Vec<u8>> {
    let turn = kheru_ooxml::image::orientation(data).filter(|o| (2..=8).contains(o))? as u8;
    if u64::from(info.width) * u64::from(info.height) > MAX_TURNED {
        return None;
    }
    let mut head = head(data)?;
    let (pixels, width, height) = crate::pixels::jpeg_rgb(data).ok()?;
    let pixels = pixels.as_chunks::<3>().0;
    if width == 0 || height == 0 || pixels.len() != width * height {
        return None;
    }
    // A profile for four printing colours does not fit the three of a screen,
    // and one for grey not either.
    if head.colors.len() != 3 {
        head.profile.clear();
    }
    // As fine as before: a block that is turned has its rows as columns.
    let table = |color: usize| {
        let found = head
            .colors
            .get(color)
            .filter(|_| head.colors.len() == 3)
            .and_then(|c| *head.tables.get(usize::from(c.1))?);
        let row_by_row: [u8; 64] = match found {
            Some(t) => {
                let mut rows = [0; 64];
                for (v, at) in t.iter().zip(ZIGZAG) {
                    rows[usize::from(at)] = *v;
                }
                rows
            }
            None => FINE[color],
        };
        std::array::from_fn(|i| {
            let at = usize::from(ZIGZAG[i]);
            let at = if turn >= 5 { at % 8 * 8 + at / 8 } else { at };
            row_by_row[at].max(1)
        })
    };
    let tables = [table(0), table(1)];
    let coarse = head.colors.len() == 3 && head.colors[0].0 == 0x22 && head.colors[1].0 == 0x11;
    let dpi = info.dpi.map_or((72, 72), |(x, y)| {
        let whole = |v: f64| v.round().clamp(1.0, 65535.0) as u16;
        if turn >= 5 {
            (whole(y), whole(x))
        } else {
            (whole(x), whole(y))
        }
    });
    let photo = Photo {
        pixels,
        stored: (width, height),
        turn,
    };
    Some(write(&photo, &tables, coarse, &head, dpi))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_codes_are_complete() {
        for code in codes().iter().flatten() {
            let count: usize = code.lengths.iter().map(|n| usize::from(*n)).sum();
            assert_eq!(count, code.signs.len());
            let mut signs = code.signs.clone();
            signs.sort_unstable();
            signs.dedup();
            assert_eq!(signs.len(), count);
        }
        let mut order = ZIGZAG;
        order.sort_unstable();
        assert!((0..64).eq(order));
    }

    /// A picture with another colour in each corner and a fine pattern.
    fn pixels(w: usize, h: usize) -> Vec<[u8; 3]> {
        (0..w * h)
            .map(|i| {
                let (x, y) = (i % w, i / w);
                [
                    (x * 255 / w) as u8,
                    (y * 255 / h) as u8,
                    (x * y % 64) as u8 + 90,
                ]
            })
            .collect()
    }

    /// The note of a camera, put into a JPEG.
    fn held(jpeg: &[u8], turn: u8) -> Vec<u8> {
        let mut out = jpeg[..2].to_vec();
        let mut exif = b"Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0".to_vec();
        exif.extend([turn, 0, 0, 0, 0, 0, 0, 0]);
        part(&mut out, 0xE1, &exif);
        out.extend(&jpeg[2..]);
        out
    }

    #[test]
    fn photos_are_turned_the_right_way_up() {
        let (w, h) = (83, 41);
        let pixels = pixels(w, h);
        let tables = [[2u8; 64], [2u8; 64]];
        let profile = b"ICC_PROFILE\0\x01\x01colours".to_vec();
        for coarse in [false, true] {
            let head = Head {
                profile: vec![&profile],
                ..Head::default()
            };
            let as_stored = Photo {
                pixels: &pixels,
                stored: (w, h),
                turn: 1,
            };
            let jpeg = write(&as_stored, &tables, coarse, &head, (72, 144));
            for turn in 2..=8u8 {
                let data = held(&jpeg, turn);
                let limits = kheru_ooxml::Limits::default();
                let info = kheru_ooxml::image::sniff(&data, 4000, &limits).unwrap();
                let out = upright(&data, &info).unwrap();
                assert!(upright(&out, &info).is_none(), "it is upright now");
                assert!(out.windows(7).any(|w| w == b"colours"));
                assert!(!out.windows(4).any(|w| w == b"Exif"));
                let (got, gw, gh) = crate::pixels::jpeg_rgb(&out).unwrap();
                let wanted = Photo {
                    pixels: &pixels,
                    stored: (w, h),
                    turn,
                };
                assert_eq!((gw, gh), wanted.size());
                let info = kheru_ooxml::image::sniff(&out, 4000, &limits).unwrap();
                let dpi = if turn >= 5 {
                    (144.0, 72.0)
                } else {
                    (72.0, 144.0)
                };
                assert_eq!(info.dpi, Some(dpi));
                // Brightness, which is never stored more coarsely.
                let light = |c: &[u8; 3]| {
                    let [r, g, b] = c.map(f32::from);
                    0.299 * r + 0.587 * g + 0.114 * b - 128.0
                };
                let off: f32 = got
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .enumerate()
                    .map(|(i, c)| (light(c) - wanted.at(i % gw, i / gw)[0]).abs())
                    .sum();
                assert!(off / ((gw * gh) as f32) < 2.0, "{turn} {coarse}: {off}");
            }
        }
    }

    #[test]
    fn what_is_broken_is_left_alone() {
        let pixels = pixels(40, 24);
        let photo = Photo {
            pixels: &pixels,
            stored: (40, 24),
            turn: 1,
        };
        let jpeg = write(
            &photo,
            &[[0; 64], [255; 64]],
            true,
            &Head::default(),
            (1, 1),
        );
        let data = held(&jpeg, 6);
        let info = kheru_ooxml::image::sniff(&data, 4000, &kheru_ooxml::Limits::default()).unwrap();
        for at in 0..data.len() {
            let _ = upright(&data[..at], &info);
            for v in [0, 0xFF, data[at] ^ 0x15] {
                let mut other = data.clone();
                other[at] = v;
                let _ = upright(&other, &info);
            }
        }
    }
}
