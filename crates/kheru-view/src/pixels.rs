//! Reads the pixels of picture files.

use std::cell::OnceCell;
use std::io::{Cursor, Write};
use std::rc::Rc;

use kheru_ooxml::image::{Format, Info};

/// The most pixels of a picture that are read.
pub const MAX_PIXELS: u64 = 64_000_000;

/// The pixels of a picture, row by row: red, green, blue and how opaque, the
/// colours multiplied by it.
#[derive(Debug, Clone, PartialEq)]
pub struct Pixels {
    pub width: usize,
    pub height: usize,
    pub data: Vec<[u8; 4]>,
    /// The size in points it has by itself.
    pub natural: (f64, f64),
    /// What in it is not as it should be, if it was drawn from an SVG.
    pub notes: Vec<&'static str>,
    /// The same at half the size, once it was asked for.
    half: OnceCell<Rc<Self>>,
}

type Decoded = Result<(usize, usize, Vec<[u8; 4]>), String>;

fn opaque(rgb: &[u8]) -> Vec<[u8; 4]> {
    let chunks = rgb.as_chunks::<3>().0;
    chunks.iter().map(|c| [c[0], c[1], c[2], 255]).collect()
}

fn png_pixels(data: &[u8]) -> Decoded {
    use png::{ColorType, Transformations};
    let mut decoder = png::Decoder::new(Cursor::new(data));
    decoder.set_transformations(Transformations::EXPAND | Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let size = reader.output_buffer_size().ok_or("it is too large")?;
    let mut buf = vec![0; size];
    let frame = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    buf.truncate(frame.buffer_size());
    let pixels = match frame.color_type {
        ColorType::Rgb => opaque(&buf),
        ColorType::Rgba => buf.as_chunks::<4>().0.to_vec(),
        ColorType::Grayscale => buf.iter().map(|v| [*v, *v, *v, 255]).collect(),
        ColorType::GrayscaleAlpha => {
            let chunks = buf.as_chunks::<2>().0;
            chunks.iter().map(|c| [c[0], c[0], c[0], c[1]]).collect()
        }
        ColorType::Indexed => return Err("its palette is missing".into()),
    };
    Ok((frame.width as usize, frame.height as usize, pixels))
}

/// The colours of a JPEG one after the other, its width and its height.
pub fn jpeg_rgb(data: &[u8]) -> Result<(Vec<u8>, usize, usize), String> {
    use zune_jpeg::JpegDecoder;
    use zune_jpeg::zune_core::colorspace::ColorSpace;
    use zune_jpeg::zune_core::options::DecoderOptions;
    let options = DecoderOptions::default()
        .jpeg_set_out_colorspace(ColorSpace::RGB)
        .set_max_width(usize::from(u16::MAX))
        .set_max_height(usize::from(u16::MAX));
    let mut decoder = JpegDecoder::new_with_options(Cursor::new(data), options);
    let pixels = decoder.decode().map_err(|e| e.to_string())?;
    let (w, h) = decoder.dimensions().ok_or("it has no size")?;
    Ok((pixels, w, h))
}

fn jpeg_pixels(data: &[u8]) -> Decoded {
    let (pixels, w, h) = jpeg_rgb(data)?;
    Ok((w, h, opaque(&pixels)))
}

fn gif_pixels(data: &[u8]) -> Decoded {
    let mut options = gif::DecodeOptions::new();
    options.set_color_output(gif::ColorOutput::RGBA);
    let mut decoder = options
        .read_info(Cursor::new(data))
        .map_err(|e| e.to_string())?;
    let (w, h) = (usize::from(decoder.width()), usize::from(decoder.height()));
    let frame = decoder
        .read_next_frame()
        .map_err(|e| e.to_string())?
        .ok_or("it has no frame")?;
    // The first frame may cover only a part of the picture.
    let mut out = vec![[0; 4]; w * h];
    let (fw, left, top) = (
        usize::from(frame.width),
        usize::from(frame.left),
        usize::from(frame.top),
    );
    if fw > 0 {
        for (y, row) in frame.buffer.chunks_exact(fw * 4).enumerate() {
            let at = (top + y) * w;
            let Some(target) = out.get_mut(at..at + w) else {
                break;
            };
            for (to, c) in target.iter_mut().skip(left).zip(row.as_chunks::<4>().0) {
                *to = *c;
            }
        }
    }
    Ok((w, h, out))
}

/// Plain BMP files: 24 or 32 bits for a pixel, not packed.
fn bmp_pixels(data: &[u8]) -> Decoded {
    let u32_at = |at: usize| -> Option<u32> {
        Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
    };
    let read = || -> Option<(usize, usize, Vec<[u8; 4]>)> {
        let start = u32_at(10)? as usize;
        let (w, h) = (u32_at(18)? as i32, u32_at(22)? as i32);
        let bits = usize::from(*data.get(28)?);
        if !matches!(bits, 24 | 32) || !matches!(u32_at(30)?, 0 | 3) {
            return None;
        }
        let (width, height) = (
            usize::try_from(w).ok()?,
            usize::try_from(h.unsigned_abs()).ok()?,
        );
        let step = bits / 8;
        let pitch = (width * step).next_multiple_of(4);
        let mut out = Vec::with_capacity(width * height);
        for y in 0..height {
            // The lowest row comes first, unless the height is below zero.
            let row = if h > 0 { height - 1 - y } else { y };
            let at = start.checked_add(row * pitch)?;
            let line = data.get(at..at.checked_add(width * step)?)?;
            out.extend(line.chunks_exact(step).map(|p| [p[2], p[1], p[0], 255]));
        }
        Some((width, height, out))
    };
    read().ok_or_else(|| "this kind of BMP is not read".to_owned())
}

impl Pixels {
    /// From dots whose colours are multiplied already.
    pub fn from_dots(width: usize, height: usize, data: Vec<[u8; 4]>, natural: (f64, f64)) -> Self {
        Self {
            width,
            height,
            data,
            natural,
            notes: Vec::new(),
            half: OnceCell::new(),
        }
    }

    /// The picture as a PNG file that lets through what it does not cover.
    pub fn png(&self) -> Result<Vec<u8>, String> {
        let bad = |e: png::EncodingError| format!("the picture cannot be written: {e}");
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, self.width as u32, self.height as u32);
        // Without anything that shines through it takes less room.
        let opaque = self.data.iter().all(|d| d[3] == 255);
        encoder.set_color(if opaque {
            png::ColorType::Rgb
        } else {
            png::ColorType::Rgba
        });
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(bad)?;
        let per = if opaque { 3 } else { 4 };
        let mut bytes = Vec::with_capacity(self.data.len() * per);
        for d in &self.data {
            let a = u32::from(d[3]);
            let full = |v: u8| {
                let v = (u32::from(v) * 255 + a / 2).checked_div(a);
                v.unwrap_or(0).min(255) as u8
            };
            let c = [full(d[0]), full(d[1]), full(d[2]), d[3]];
            bytes.extend_from_slice(&c[..per]);
        }
        writer.write_image_data(&bytes).map_err(bad)?;
        writer.finish().map_err(bad)?;
        Ok(out)
    }

    /// Reads a picture whose head was read before.
    pub fn read(data: &[u8], info: &Info) -> Result<Self, String> {
        if u64::from(info.width) * u64::from(info.height) > MAX_PIXELS {
            return Err("it has too many pixels".into());
        }
        let (width, height, data) = match info.format {
            Format::Png => png_pixels(data),
            Format::Jpeg => jpeg_pixels(data),
            Format::Gif => gif_pixels(data),
            Format::Bmp => bmp_pixels(data),
            Format::Svg => Err("it is a drawing".into()),
        }?;
        if width == 0 || height == 0 || data.len() != width * height {
            return Err("its pixels do not fit its size".into());
        }
        let data = data
            .into_iter()
            .map(|c| {
                let a = u32::from(c[3]);
                let f = |v: u8| ((u32::from(v) * a + 127) / 255) as u8;
                [f(c[0]), f(c[1]), f(c[2]), c[3]]
            })
            .collect();
        Ok(Self {
            width,
            height,
            data,
            natural: info.size_pt(),
            notes: Vec::new(),
            half: OnceCell::new(),
        })
    }

    /// The picture as it is to be shown if it is stored on its side; `how` as
    /// Exif counts.
    pub fn turned(self, how: u16) -> Self {
        if !(2..=8).contains(&how) {
            return self;
        }
        let (w, h) = (self.width, self.height);
        let (wide, high) = if how >= 5 { (h, w) } else { (w, h) };
        let mut data = Vec::with_capacity(self.data.len());
        for y in 0..high {
            for x in 0..wide {
                let (x, y) = match how {
                    2 => (w - 1 - x, y),
                    3 => (w - 1 - x, h - 1 - y),
                    4 => (x, h - 1 - y),
                    5 => (y, x),
                    6 => (y, h - 1 - x),
                    7 => (w - 1 - y, h - 1 - x),
                    _ => (w - 1 - y, x),
                };
                data.push(self.data[y * w + x]);
            }
        }
        let (a, b) = self.natural;
        Self {
            width: wide,
            height: high,
            data,
            natural: if how >= 5 { (b, a) } else { (a, b) },
            notes: self.notes,
            half: OnceCell::new(),
        }
    }

    /// The picture with other colours. They are handed over not multiplied
    /// with how much they cover.
    pub fn recolored(&self, change: impl Fn([u8; 4]) -> [u8; 4]) -> Self {
        // Neighbours are often alike.
        let mut last: Option<([u8; 4], [u8; 4])> = None;
        let data = self
            .data
            .iter()
            .map(|d| {
                if let Some((from, to)) = last
                    && from == *d
                {
                    return to;
                }
                let own = u32::from(d[3]).max(1);
                let full = |v: u8| ((u32::from(v) * 255 + own / 2) / own).min(255) as u8;
                let c = change([full(d[0]), full(d[1]), full(d[2]), d[3]]);
                let part = |v: u8| ((u32::from(v) * u32::from(c[3]) + 127) / 255) as u8;
                let c = [part(c[0]), part(c[1]), part(c[2]), c[3]];
                last = Some((*d, c));
                c
            })
            .collect();
        Self {
            width: self.width,
            height: self.height,
            data,
            natural: self.natural,
            notes: self.notes.clone(),
            half: OnceCell::new(),
        }
    }

    /// The picture at half the size, kept for the next time: many small
    /// ones may show the same picture.
    pub fn half(&self) -> Rc<Self> {
        Rc::clone(self.half.get_or_init(|| Rc::new(self.halved())))
    }

    /// The picture at half the size.
    pub fn halved(&self) -> Self {
        let (w, h) = (self.width.div_ceil(2), self.height.div_ceil(2));
        let mut data = Vec::with_capacity(w * h);
        for y in 0..h {
            let (y0, y1) = (y * 2, (y * 2 + 1).min(self.height - 1));
            for x in 0..w {
                let (x0, x1) = (x * 2, (x * 2 + 1).min(self.width - 1));
                let four = [(x0, y0), (x1, y0), (x0, y1), (x1, y1)]
                    .map(|(x, y)| self.data[y * self.width + x]);
                data.push(std::array::from_fn(|i| {
                    let sum: u32 = four.iter().map(|p| u32::from(p[i])).sum();
                    ((sum + 2) / 4) as u8
                }));
            }
        }
        Self {
            width: w,
            height: h,
            data,
            natural: self.natural,
            notes: self.notes.clone(),
            half: OnceCell::new(),
        }
    }

    /// The colours of so many parts across and down, on white: of each the
    /// mean of what is darker than its middle, and of what is lighter. A fine
    /// pattern would be a plain grey otherwise.
    pub fn parts(&self, across: usize, down: usize) -> Option<Vec<crate::Shade>> {
        if across == 0 || down == 0 || self.width == 0 || self.height == 0 {
            return None;
        }
        // From one pixel up to the next part, but at least one.
        let part = |i: usize, n: usize, size: usize| {
            let from = (i * size / n).min(size - 1);
            from..((i + 1) * size / n).clamp(from + 1, size)
        };
        let on_white =
            |p: &[u8; 4]| [p[0], p[1], p[2]].map(|v| u64::from(v) + u64::from(255 - p[3]));
        let light = |c: &[u64; 3]| 3 * c[0] + 6 * c[1] + c[2];
        let mut out = Vec::with_capacity(across * down);
        for j in 0..down {
            for i in 0..across {
                let columns = part(i, across, self.width);
                let pixels = || {
                    let columns = columns.clone();
                    part(j, down, self.height).flat_map(move |y| {
                        self.data[y * self.width + columns.start..y * self.width + columns.end]
                            .iter()
                            .map(on_white)
                    })
                };
                let (all, count) = pixels().fold((0, 0), |(sum, n), c| (sum + light(&c), n + 1));
                let middle = all / u64::max(count, 1);
                let mut sums = [([0u64; 3], 0u64); 2];
                for c in pixels() {
                    let half = &mut sums[usize::from(light(&c) > middle)];
                    for (s, v) in half.0.iter_mut().zip(c) {
                        *s += v;
                    }
                    half.1 += 1;
                }
                let [dark, bright] = sums
                    .map(|(sum, n)| (n > 0).then(|| sum.map(|s| (s / n.max(1)).min(255) as u8)));
                let one = dark.or(bright).unwrap_or([255; 3]);
                out.push(crate::Shade {
                    dark: dark.unwrap_or(one),
                    light: bright.unwrap_or(one),
                    lighter: (sums[1].1 * 100 / u64::max(count, 1)) as u8,
                });
            }
        }
        Some(out)
    }

    /// The mean colour of what can be seen.
    pub fn mean(&self) -> Option<[u8; 3]> {
        let sum = self.data.iter().fold([0u64; 4], |mut sum, p| {
            for (s, v) in sum.iter_mut().zip(p) {
                *s += u64::from(*v);
            }
            sum
        });
        // The colours are multiplied with how much they cover.
        (sum[3] > 0).then(|| [sum[0], sum[1], sum[2]].map(|s| (s * 255 / sum[3]).min(255) as u8))
    }

    /// The colour at a place between the pixels, the colours no longer
    /// multiplied. Outside of the picture there is nothing.
    pub fn sample(&self, u: f64, v: f64) -> [u8; 4] {
        let (w, h) = (self.width as f64, self.height as f64);
        if !(u >= -0.5 && v >= -0.5 && u <= w + 0.5 && v <= h + 0.5) {
            return [0; 4];
        }
        let (x, y) = ((u - 0.5).clamp(0.0, w - 1.0), (v - 0.5).clamp(0.0, h - 1.0));
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(self.width - 1), (y0 + 1).min(self.height - 1));
        let (fx, fy) = (x - x0 as f64, y - y0 as f64);
        let at = |x: usize, y: usize| self.data[y * self.width + x];
        let (a, b, c, d) = (at(x0, y0), at(x1, y0), at(x0, y1), at(x1, y1));
        let mixed: [f64; 4] = std::array::from_fn(|i| {
            let top = f64::from(a[i]) * (1.0 - fx) + f64::from(b[i]) * fx;
            let low = f64::from(c[i]) * (1.0 - fx) + f64::from(d[i]) * fx;
            top * (1.0 - fy) + low * fy
        });
        if mixed[3] <= 0.0 {
            return [0; 4];
        }
        let f = |v: f64| (v * 255.0 / mixed[3]).round().min(255.0) as u8;
        [
            f(mixed[0]),
            f(mixed[1]),
            f(mixed[2]),
            mixed[3].round() as u8,
        ]
    }
}

/// Writes a picture as a PNG file.
pub fn to_png(width: usize, height: usize, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let bad = |e: png::EncodingError| format!("the picture cannot be written: {e}");
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(bad)?;
    // Row by row: the picture never lies in memory twice.
    let mut rows = writer.stream_writer().map_err(bad)?;
    let mut line = Vec::with_capacity(width * 3);
    for row in rgba.chunks_exact((width * 4).max(1)) {
        line.clear();
        line.extend(
            row.as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[0], p[1], p[2]]),
        );
        rows.write_all(&line)
            .map_err(|e| format!("the picture cannot be written: {e}"))?;
    }
    rows.finish().map_err(bad)?;
    writer.finish().map_err(bad)?;
    Ok(out)
}
