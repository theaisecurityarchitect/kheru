//! EMF: the metafiles of Windows since NT.

use std::borrow::Cow;
use std::time::Instant;

use super::dib::{self, Content};
use super::play::{Blit, Brush, Font, Object, Pen, Player, rgb, stock, tile};
use super::{Bytes, Drawing, Ink, MAX_RECORDS, Point, Sheet, Trace, num, plus};
use crate::canvas::Matrix;

pub fn is_one(data: &[u8]) -> bool {
    let b = Bytes(data);
    b.u32(0) == Some(1) && b.part(40, 4) == Some(b" EMF")
}

/// The records: their kind and their bytes, from the kind on.
fn records(data: &[u8]) -> impl Iterator<Item = (u32, Bytes<'_>)> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let b = Bytes(data);
        let (kind, size) = (b.u32(at)?, b.place(at + 4)?);
        if size < 8 {
            return None;
        }
        // The last one of a cut file is left out.
        let one = b.part(at, size)?;
        at += size;
        Some((kind, Bytes(one)))
    })
    .take(MAX_RECORDS)
}

fn pair(b: Bytes, at: usize) -> Option<Point> {
    Some((b.i32(at)?.into(), b.i32(at + 4)?.into()))
}

fn rect(b: Bytes, at: usize) -> Option<[f64; 4]> {
    let ((l, t), (r, d)) = (pair(b, at)?, pair(b, at + 8)?);
    Some([l, t, r, d])
}

fn matrix(b: Bytes, at: usize) -> Option<Matrix> {
    let mut m = [0.0; 6];
    for (i, v) in m.iter_mut().enumerate() {
        *v = b.f32(at + i * 4)?;
    }
    Some(Matrix(m))
}

/// Points of two or four bytes for each number.
fn points(b: Bytes, at: usize, count: usize, short: bool) -> Vec<Point> {
    (0..count)
        .map_while(|i| {
            if short {
                let p = at + i * 4;
                Some((b.i16(p)?.into(), b.i16(p + 2)?.into()))
            } else {
                pair(b, at + i * 8)
            }
        })
        .collect()
}

/// The rectangles of a region.
fn region(b: Bytes) -> Vec<[f64; 4]> {
    let count = b.place(8).unwrap_or(0);
    (0..count).map_while(|i| rect(b, 32 + i * 16)).collect()
}

/// A bitmap named by four numbers: where its head and its pixels are and how
/// long they are.
fn bitmap<'a>(
    sheet: &mut Sheet,
    b: Bytes<'a>,
    at: usize,
    usage: usize,
) -> Option<(Content, &'a [u8], &'a [u8])> {
    let head = b.part(b.place(at)?, b.place(at + 4)?)?;
    let bits = b.from(b.place(at + 8)?).0;
    let bits = &bits[..bits.len().min(b.place(at + 12)?)];
    let content = sheet.bitmap(head, Some(bits), b.u32(usage)? == 1)?;
    Some((content, head, bits))
}

fn wide(b: Bytes, at: usize, count: usize) -> Vec<u16> {
    (0..count).map_while(|i| b.u16(at + i * 2)).collect()
}

pub fn read(data: &[u8], end: Option<Instant>) -> Result<Drawing, String> {
    let b = Bytes(data);
    let bad = || "its head is damaged".to_owned();
    let frame = rect(b, 24).ok_or_else(bad)?;
    let bounds = rect(b, 8).ok_or_else(bad)?;
    let dots = pair(b, 72).ok_or_else(bad)?;
    let mut mm = pair(b, 80).ok_or_else(bad)?;
    if let Some(fine) = (b.u32(4) >= Some(108)).then(|| pair(b, 100)).flatten()
        // In older files something else stands there.
        && (fine.0 / 1000.0 - mm.0).abs() < mm.0 * 0.1
        && (fine.1 / 1000.0 - mm.1).abs() < mm.1 * 0.1
    {
        mm = (fine.0 / 1000.0, fine.1 / 1000.0);
    }
    let known = dots.0 > 0.0 && dots.1 > 0.0 && mm.0 > 0.0 && mm.1 > 0.0;
    let per = if known {
        (dots.0 / mm.0, dots.1 / mm.1)
    } else {
        (96.0 / 25.4, 96.0 / 25.4)
    };
    let mut view = [
        frame[0] / 100.0 * per.0,
        frame[1] / 100.0 * per.1,
        frame[2] / 100.0 * per.0,
        frame[3] / 100.0 * per.1,
    ];
    if view[2] - view[0] < 0.01 || view[3] - view[1] < 0.01 {
        view = [bounds[0], bounds[1], bounds[2] + 1.0, bounds[3] + 1.0];
    }
    let size = (
        (view[2] - view[0]) / per.0 / 25.4 * 72.0,
        (view[3] - view[1]) / per.1 / 25.4 * 72.0,
    );
    // A file may hold its drawing in the writing of GDI+ alone.
    if let Some(sheet) = plus::read(records(data), per, end) {
        return sheet.done(view, size);
    }
    let mut p = Player::new(1.0, per, end);
    for (kind, r) in records(data) {
        if kind == 14 || p.sheet.is_full() {
            break;
        }
        // A record that is too short does nothing.
        let _ = step(&mut p, kind, r);
    }
    p.sheet.done(view, size)
}

/// What a comment holds for GDI+.
pub fn comment(kind: u32, r: Bytes<'_>) -> Option<&[u8]> {
    if kind != 70 || r.part(12, 4)? != b"EMF+" {
        return None;
    }
    let length = r.place(8)?.checked_sub(4)?;
    let data = r.from(16).0;
    Some(&data[..data.len().min(length)])
}

pub fn step(p: &mut Player, kind: u32, r: Bytes) -> Option<()> {
    p.sheet.spend(r.0.len() + 20);
    match kind {
        // Lines and curves: with long numbers, with short ones.
        2..=6 | 85..=89 => {
            let short = kind >= 85;
            let list = points(r, 28, r.place(24)?, short);
            match if short { kind - 83 } else { kind } {
                2 => p.curves(&list, false),
                3 => p.lines(&list, false, true),
                4 => p.lines(&list, false, false),
                5 => p.curves(&list, true),
                _ => p.lines(&list, true, false),
            }
        }
        7 | 8 | 90 | 91 => {
            let short = kind >= 90;
            let figures = r.place(24)?;
            let counts: Vec<usize> = (0..figures).map_while(|i| r.place(32 + i * 4)).collect();
            let mut at = 32 + figures.checked_mul(4)?;
            let mut list = Vec::new();
            for n in counts {
                let one = points(r, at, n, short);
                if one.len() < n {
                    break;
                }
                at += n * if short { 4 } else { 8 };
                list.push(one);
            }
            p.figures(&list, matches!(kind, 8 | 91));
        }
        9 => p.state.window.1 = pair(r, 8)?,
        10 => p.state.window.0 = pair(r, 8)?,
        11 => p.state.view.1 = pair(r, 8)?,
        12 => p.state.view.0 = pair(r, 8)?,
        15 => {
            let (x, y) = pair(r, 8)?;
            let color = Brush::Plain(rgb(r.u32(16)?));
            p.fill([x, y, x + 1.0, y + 1.0], &color, None);
        }
        17 => p.state.mode = r.u32(8)?,
        18 => p.state.opaque = r.u32(8)? == 2,
        19 => p.state.even = r.u32(8)? != 2,
        20 => p.state.rop = r.u32(8)?,
        22 => p.state.align = r.u32(8)?,
        24 => p.state.text_color = rgb(r.u32(8)?),
        25 => p.state.ground = rgb(r.u32(8)?),
        27 => p.state.at = pair(r, 8)?,
        29 | 30 => {
            let t = p.boxed(rect(r, 8)?);
            p.clip(&t, false, if kind == 29 { 4 } else { 1 });
        }
        31 | 32 => {
            let ((a, b), (c, d)) = (pair(r, 8)?, pair(r, 16)?);
            if b != 0.0 && d != 0.0 {
                let of = if kind == 31 {
                    &mut p.state.view.1
                } else {
                    &mut p.state.window.1
                };
                *of = (of.0 * a / b, of.1 * c / d);
            }
        }
        33 => p.save(),
        34 => p.restore(r.i32(8)?),
        35 => p.state.world = matrix(r, 8)?,
        36 => {
            let m = matrix(r, 8)?;
            p.state.world = match r.u32(32)? {
                1 => Matrix::ONE,
                2 => p.state.world.then_inner(m),
                3 => m.then_inner(p.state.world),
                _ => m,
            };
        }
        37 => {
            let which = r.u32(8)?;
            let object = if which >> 31 == 1 {
                stock(which & 0xFFFF)
            } else {
                p.object(which as usize).cloned()
            };
            p.select(object);
        }
        38 => {
            let width = f64::from(r.i32(16)?).abs();
            let pen = Pen {
                style: r.u32(12)?,
                width,
                color: rgb(r.u32(24)?),
                dash: Vec::new(),
                wide: width > 1.0,
            };
            p.keep(r.place(8)?, Object::Pen(pen));
        }
        39 => {
            let color = rgb(r.u32(16)?);
            let brush = match r.u32(12)? {
                0 => Brush::Plain(color),
                2 => Brush::Hatch(r.u32(20)?, color),
                _ => Brush::None,
            };
            p.keep(r.place(8)?, Object::Brush(brush));
        }
        40 => p.delete(r.place(8)?),
        41 => {
            let (middle, radius) = (pair(r, 8)?, f64::from(r.u32(16)?));
            let (from, sweep) = (r.f32(20)?, r.f32(24)?);
            p.sweep(middle, (radius, radius), -from, -sweep, 3);
            let end = -(from + sweep).to_radians();
            p.state.at = (middle.0 + radius * end.cos(), middle.1 + radius * end.sin());
        }
        42 => p.ellipse(rect(r, 8)?),
        43 => p.rectangle(rect(r, 8)?),
        44 => p.rounded(rect(r, 8)?, pair(r, 24)?),
        45..=47 | 55 => {
            let how = match kind {
                45 => 0,
                46 => 1,
                47 => 2,
                _ => 3,
            };
            p.part(rect(r, 8)?, pair(r, 24)?, pair(r, 32)?, how);
        }
        49 | 99 | 100 | 122 => p.keep(r.place(8)?, Object::Other),
        54 => p.lines(&[pair(r, 8)?], true, false),
        56 | 92 => poly_draw(p, r, kind == 92)?,
        57 => p.state.clockwise = r.u32(8)? == 2,
        58 => p.state.miter = r.u32(8)?.into(),
        59 => p.path = Some(Trace::default()),
        60 => p.ready = p.path.take().unwrap_or_default(),
        61 => {
            if let Some(t) = &mut p.path {
                t.close();
            }
        }
        62..=64 => {
            let t = std::mem::take(&mut p.ready);
            p.paint(&t, kind != 64, kind != 62);
        }
        66 => p.sheet.note("an outline made of a wide line"),
        67 => {
            let t = std::mem::take(&mut p.ready);
            let even = p.state.even;
            p.clip(&t, even, r.u32(8)?);
        }
        68 => {
            p.path = None;
            p.ready = Trace::default();
        }
        71 | 74 => {
            let (brush, at) = if kind == 71 {
                match p.object(r.place(28)?) {
                    Some(Object::Brush(b)) => (b.clone(), 32),
                    _ => return None,
                }
            } else {
                (p.state.brush.clone(), 28)
            };
            p.fill_all(&region(r.from(at)), &brush, None);
        }
        72 => {
            let brush = match p.object(r.place(28)?) {
                Some(Object::Brush(b)) => b.clone(),
                _ => return None,
            };
            let (w, h) = pair(r, 32)?;
            for [l, t, right, b] in region(r.from(40)) {
                let sides = [
                    [l, t, right, t + h],
                    [l, b - h, right, b],
                    [l, t, l + w, b],
                    [right - w, t, right, b],
                ];
                p.fill_all(&sides, &brush, None);
            }
        }
        73 => {
            let white = Brush::Plain([255; 3]);
            p.fill_all(&region(r.from(28)), &white, Some("x-xor"));
        }
        75 => {
            let how = r.u32(12)?;
            if r.u32(8)? == 0 {
                if how == 5 {
                    p.unclip();
                }
                return Some(());
            }
            // These are places of the sheet already.
            let mut t = Trace::default();
            for [l, top, right, b] in region(r.from(16)) {
                t.polygon(&[(l, top), (right, top), (right, b), (l, b)]);
            }
            if t.is_empty() {
                // Nothing is left to draw on.
                t = Trace::nothing();
            }
            p.clip(&t, false, how);
        }
        76 | 77 | 78 | 114 | 116 => bit_blit(p, kind, r)?,
        79 => {
            let (content, ..) = bitmap(&mut p.sheet, r, 96, 92)?;
            let (a, b, c) = (pair(r, 24)?, pair(r, 32)?, pair(r, 40)?);
            let m = Matrix([b.0 - a.0, b.1 - a.1, c.0 - a.0, c.1 - a.1, a.0, a.1]);
            let ((x, y), (w, h)) = (pair(r, 48)?, pair(r, 56)?);
            let m = p.matrix().then_inner(m);
            p.lay(Cow::Owned(content), Some([x, y, w, h]), 0xCC_0020, &m, 1.0);
        }
        80 | 81 => {
            let (content, head, _) = bitmap(&mut p.sheet, r, 48, 64)?;
            let ((x, y), (sx, sy), (sw, sh)) = (pair(r, 24)?, pair(r, 32)?, pair(r, 40)?);
            let (rop, (w, h)) = if kind == 81 {
                (r.u32(68)?, pair(r, 72)?)
            } else {
                (0xCC_0020, (sw, sh))
            };
            // Rows are counted from the lower edge if it comes first.
            let high = f64::from(Bytes(head).i32(8)?);
            let sy = if high > 0.0 { high - sy - sh } else { sy };
            p.blit(
                Some(content),
                &Blit {
                    to: [x, y, w, h],
                    from: Some([sx, sy, sw, sh]),
                    rop,
                },
            );
        }
        82 => {
            let name = wide(r, 40, 32);
            let end = name.iter().position(|c| *c == 0).unwrap_or(name.len());
            let font = Font {
                height: r.i32(12)?.into(),
                turn: r.i32(20)?.into(),
                bold: r.i32(28)? >= 600,
                italic: *r.0.get(32)? != 0,
                underline: *r.0.get(33)? != 0,
                strike: *r.0.get(34)? != 0,
                charset: *r.0.get(35)?,
                family: String::from_utf16_lossy(&name[..end]),
            };
            p.keep(r.place(8)?, Object::Font(font));
        }
        83 | 84 => text_out(p, r, 36, kind == 84)?,
        96 | 97 => {
            for i in 0..r.place(36)?.min(100_000) {
                if p.sheet.is_full() {
                    break;
                }
                text_out(p, r, 40 + i * 40, kind == 97)?;
            }
        }
        108 => {
            let options = r.u32(20)?;
            let count = r.place(16)?;
            let at = if options & 0x100 != 0 { 36 } else { 52 };
            let text = if options & 0x200 != 0 {
                r.from(at)
                    .0
                    .iter()
                    .take(count)
                    .map(|b| char::from(*b))
                    .collect()
            } else {
                String::from_utf16_lossy(&wide(r, at, count))
            };
            p.text(&text, pair(r, 8)?, &[]);
        }
        93 | 94 => {
            let head = r.part(r.place(16)?, r.place(20)?)?;
            let bits = r.from(r.place(24)?).0;
            let brush = tile(&mut p.sheet, head, Some(bits), r.u32(12)? != 0, kind == 93);
            p.keep(r.place(8)?, Object::Brush(brush));
        }
        95 => {
            let count = r.place(48)?.min(64);
            let style = r.u32(28)?;
            let hollow = r.u32(36)? == 1;
            let pen = Pen {
                style: if hollow { 5 } else { style },
                width: r.u32(32)?.into(),
                color: rgb(r.u32(40)?),
                dash: (0..count)
                    .filter_map(|i| r.u32(52 + i * 4).map(f64::from))
                    .collect(),
                wide: style & 0xF_0000 != 0,
            };
            p.keep(r.place(8)?, Object::Pen(pen));
        }
        118 => gradient(p, r)?,
        _ => {}
    }
    Some(())
}

fn poly_draw(p: &mut Player, r: Bytes, short: bool) -> Option<()> {
    let count = r.place(24)?;
    let list = points(r, 28, count, short);
    let kinds = r.from(28 + count.checked_mul(if short { 4 } else { 8 })?).0;
    let m = p.matrix();
    let mut t = Trace::default();
    let mut pulls = Vec::new();
    for (at, kind) in list.iter().zip(kinds) {
        let q = m.apply(at.0, at.1);
        match kind & 6 {
            6 => t.move_to(q),
            4 => {
                pulls.push(q);
                if let [a, b, c] = pulls[..] {
                    t.cubic_to(a, b, c);
                    pulls.clear();
                }
            }
            _ => t.line_to(q),
        }
        if kind & 1 != 0 && pulls.is_empty() {
            t.close();
        }
        p.state.at = *at;
    }
    p.draw(t, false, true);
    Some(())
}

fn bit_blit(p: &mut Player, kind: u32, r: Bytes) -> Option<()> {
    let ((x, y), (w, h)) = (pair(r, 24)?, pair(r, 32)?);
    let mut rop = r.u32(40)?;
    let from = pair(r, 44)?;
    let long = if matches!(kind, 77 | 114 | 116) {
        pair(r, 100)?
    } else {
        (w, h)
    };
    let found = if r.u32(88)? > 0 {
        bitmap(&mut p.sheet, r, 84, 80)
    } else {
        None
    };
    let mut opacity = 1.0;
    let map = match found {
        Some((mut content, head, bits)) => {
            if let Content::Pixels(map) = &mut content {
                if kind == 114 {
                    let [_, _, all, alpha] = rop.to_le_bytes();
                    opacity = f64::from(all) / 255.0;
                    if alpha & 1 != 0 {
                        dib::with_alpha(head, bits, map);
                        // The colours are multiplied already.
                        for c in &mut map.data {
                            let a = u32::from(c[3]).max(1);
                            for v in &mut c[..3] {
                                *v = (u32::from(*v) * 255 / a).min(255) as u8;
                            }
                        }
                    }
                } else if kind == 116 {
                    let clear = rgb(rop);
                    for c in &mut map.data {
                        if c[..3] == clear {
                            c[3] = 0;
                        }
                    }
                } else if kind == 78 {
                    mask(&mut p.sheet, r, map);
                }
            }
            if kind != 76 && kind != 77 {
                rop = 0xCC_0020;
            }
            Some(content)
        }
        None if matches!(kind, 114 | 116) => return None,
        None if r.u32(88)? > 0 => return None,
        None => None,
    };
    let Some(map) = map else {
        p.blit(
            None,
            &Blit {
                to: [x, y, w, h],
                from: None,
                rop,
            },
        );
        return Some(());
    };
    let m = p.matrix().then_inner(Matrix([w, 0.0, 0.0, h, x, y]));
    p.lay(
        Cow::Owned(map),
        Some([from.0, from.1, long.0, long.1]),
        rop,
        &m,
        opacity,
    );
    Some(())
}

/// Takes out what the mask of a picture leaves free.
fn mask(sheet: &mut Sheet, r: Bytes, map: &mut dib::Bitmap) {
    if let Some((Content::Pixels(mask), ..)) = bitmap(sheet, r, 112, 108)
        && (mask.width, mask.height) == (map.width, map.height)
    {
        for (c, m) in map.data.iter_mut().zip(&mask.data) {
            if m[0] < 128 {
                c[3] = 0;
            }
        }
    }
}

/// Text as `EMRTEXT` describes it at a place.
fn text_out(p: &mut Player, r: Bytes, at: usize, unicode: bool) -> Option<()> {
    let count = r.place(at + 8)?.min(1 << 20);
    p.sheet.spend(count + 100);
    let options = r.u32(at + 16)?;
    if options & 2 != 0 {
        let ground = Brush::Plain(p.state.ground);
        p.fill(rect(r, at + 20)?, &ground, None);
    }
    if count == 0 {
        return Some(());
    }
    if options & 0x10 != 0 {
        p.sheet
            .note("text that is given by the numbers of its glyphs");
        return Some(());
    }
    let from = r.place(at + 12)?;
    let (text, units) = if unicode {
        let units = wide(r, from, count);
        (String::from_utf16_lossy(&units), units)
    } else {
        let text = super::wmf::ansi(r.part(from, count)?, p.state.font.charset);
        (text, Vec::new())
    };
    // Between two numbers for a character there may be one for its height.
    let each = if options & 0x2000 != 0 { 8 } else { 4 };
    let steps = r.place(at + 36)?;
    let mut list: Vec<f64> = Vec::new();
    if steps > 0 {
        for i in 0..count {
            let Some(step) = r.i32(steps + i * each) else {
                break;
            };
            match units.get(i) {
                // The second half of a character.
                Some(0xDC00..=0xDFFF) if !list.is_empty() => {
                    if let Some(last) = list.last_mut() {
                        *last += f64::from(step);
                    }
                }
                _ => list.push(step.into()),
            }
        }
    }
    let clipped = options & 4 != 0;
    if clipped {
        p.save();
        let t = p.boxed(rect(r, at + 20)?);
        p.clip(&t, false, 1);
    }
    p.text(&text, pair(r, at)?, &list);
    if clipped {
        let now = p.state.at;
        p.restore(-1);
        p.state.at = now;
    }
    Some(())
}

fn gradient(p: &mut Player, r: Bytes) -> Option<()> {
    let (corners, count) = (r.place(24)?, r.place(28)?);
    let mode = r.u32(32)?;
    let base = 36 + corners.checked_mul(16)?;
    let corner = |i: usize| {
        let at = 36 + i.checked_mul(16)?;
        let color = [8, 10, 12].map(|o| r.u16(at + o).map(|v| f64::from(v >> 8)));
        Some((pair(r, at)?, [color[0]?, color[1]?, color[2]?]))
    };
    let of = |i: usize| corner(r.place(base + i * 4)?);
    let m = p.matrix();
    let clip = p.clip_id();
    let plain = |c: [f64; 3]| Ink::Plain(c.map(|v| v.round().clamp(0.0, 255.0) as u8), 1.0);
    for i in 0..count.min(100_000) {
        if p.sheet.is_full() {
            break;
        }
        if mode < 2 {
            let ((a, ca), (b, cb)) = (of(i * 2)?, of(i * 2 + 1)?);
            let id = p.sheet.next();
            let end = if mode == 0 { (b.0, a.1) } else { (a.0, b.1) };
            let (from, to) = (m.apply(a.0, a.1), m.apply(end.0, end.1));
            let out = &mut p.sheet.defs;
            use std::fmt::Write;
            let _ = write!(
                out,
                "<linearGradient id=\"i{id}\" gradientUnits=\"userSpaceOnUse\""
            );
            for (name, v) in [("x1", from.0), ("y1", from.1), ("x2", to.0), ("y2", to.1)] {
                let _ = write!(out, " {name}=\"");
                num(out, v);
                out.push('"');
            }
            out.push('>');
            for (at, c) in [(0, ca), (1, cb)] {
                let [r, g, b] = c.map(|v| v as u8);
                let _ = write!(
                    out,
                    "<stop offset=\"{at}\" stop-color=\"#{r:02x}{g:02x}{b:02x}\"/>"
                );
            }
            out.push_str("</linearGradient>");
            let t = p.boxed([a.0, a.1, b.0, b.1]);
            p.sheet
                .shape(&t, (&Ink::Named(id), false), None, clip, None);
        } else {
            let three = [of(i * 3)?, of(i * 3 + 1)?, of(i * 3 + 2)?];
            // Small triangles of one colour each; a thin line closes the
            // gaps between them.
            let parts = if count > 200 { 1 } else { 12 };
            let at = |u: f64, v: f64| {
                let w = 1.0 - u - v;
                let mix = |f: &dyn Fn(usize) -> f64| f(0) * w + f(1) * u + f(2) * v;
                let p = (mix(&|i| three[i].0.0), mix(&|i| three[i].0.1));
                (
                    m.apply(p.0, p.1),
                    [0, 1, 2].map(|k| mix(&|i| three[i].1[k])),
                )
            };
            let n = f64::from(parts);
            for j in 0..parts {
                for k in 0..parts - j {
                    let (u, v) = (f64::from(j) / n, f64::from(k) / n);
                    let s = 1.0 / n;
                    let mut small = vec![[at(u, v), at(u + s, v), at(u, v + s)]];
                    if j + k + 1 < parts {
                        small.push([at(u + s, v), at(u + s, v + s), at(u, v + s)]);
                    }
                    for t in small {
                        let color = [0, 1, 2].map(|c| t.iter().map(|p| p.1[c]).sum::<f64>() / 3.0);
                        let ink = plain(color);
                        let stroke = super::Stroke {
                            ink: ink.clone(),
                            width: p.hair * 0.5,
                            dash: Vec::new(),
                            cap: "butt",
                            join: "round",
                            miter: 4.0,
                        };
                        let mut trace = Trace::default();
                        trace.polygon(&t.map(|p| p.0));
                        p.sheet
                            .shape(&trace, (&ink, false), Some(&stroke), clip, None);
                    }
                }
            }
        }
    }
    Some(())
}
