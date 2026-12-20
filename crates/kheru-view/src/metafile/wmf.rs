//! WMF: the metafiles of Windows before NT, with numbers of two bytes.

use super::dib;
use super::play::{Blit, Brush, Font, Object, Pen, Player, rgb, tile};
use super::{Bytes, Drawing, MAX_RECORDS, Point};

/// The number a WMF begins with that says its size.
const PLACEABLE: u32 = 0x9AC6_CDD7;

pub fn is_one(data: &[u8]) -> bool {
    let b = Bytes(data);
    b.u32(0) == Some(PLACEABLE)
        || (matches!(b.u16(0), Some(1 | 2))
            && b.u16(2) == Some(9)
            && matches!(b.u16(4), Some(0x100 | 0x300)))
}

/// Text in the code page of a font.
pub fn ansi(bytes: &[u8], charset: u8) -> String {
    /// What stands from 0x80 to 0x9F in Western Europe.
    const WEST: &str = "€\u{81}‚ƒ„…†‡ˆ‰Š‹Œ\u{8d}Ž\u{8f}\u{90}‘’“”•–—˜™š›œ\u{9d}žŸ";
    const CENTRAL: &str = "€\u{81}‚\u{83}„…†‡\u{88}‰Š‹ŚŤŽŹ\u{90}‘’“”•–—\u{98}™š›śťžź\u{a0}ˇ˘Ł¤Ą¦§¨©Ş«¬\u{ad}®Ż°±˛ł´µ¶·¸ąş»Ľ˝ľżŔÁÂĂÄĹĆÇČÉĘËĚÍÎĎĐŃŇÓÔŐÖ×ŘŮÚŰÜÝŢßŕáâăäĺćçčéęëěíîďđńňóôőö÷řůúűüýţ˙";
    const CYRILLIC: &str =
        "ЂЃ‚ѓ„…†‡€‰Љ‹ЊЌЋЏђ‘’“”•–—\u{98}™љ›њќћџ\u{a0}ЎўЈ¤Ґ¦§Ё©Є«¬\u{ad}®Ї°±Ііґµ¶·ё№є»јЅѕї";
    const GREEK: &str = "€\u{81}‚ƒ„…†‡\u{88}‰\u{8a}‹\u{8c}\u{8d}\u{8e}\u{8f}\u{90}‘’“”•–—\u{98}™\u{9a}›\u{9c}\u{9d}\u{9e}\u{9f}\u{a0}΅Ά£¤¥¦§¨©ͺ«¬\u{ad}®―°±²³΄µ¶·ΈΉΊ»Ό½ΎΏ";
    const TURKISH: &[(u8, char)] = &[
        (0xD0, 'Ğ'),
        (0xDD, 'İ'),
        (0xDE, 'Ş'),
        (0xF0, 'ğ'),
        (0xFD, 'ı'),
        (0xFE, 'ş'),
    ];
    let plain = |b: u8| char::from(b);
    let of = |list: &str, b: u8| list.chars().nth(usize::from(b) - 0x80);
    bytes
        .iter()
        .map(|b| match (charset, *b) {
            (_, b) if b < 0x80 => plain(b),
            (2, b) => plain(b),
            (238, b) => of(CENTRAL, b).unwrap_or(plain(b)),
            (204, b) if b >= 0xC0 => {
                char::from_u32(0x410 + u32::from(b) - 0xC0).unwrap_or(plain(b))
            }
            (204, b) => of(CYRILLIC, b).unwrap_or(plain(b)),
            (161, b) if b >= 0xC0 => {
                char::from_u32(0x390 + u32::from(b) - 0xC0).unwrap_or(plain(b))
            }
            (161, b) => of(GREEK, b).unwrap_or(plain(b)),
            (162, b) if TURKISH.iter().any(|t| t.0 == b) => {
                TURKISH.iter().find(|t| t.0 == b).map_or(plain(b), |t| t.1)
            }
            (_, b) => of(WEST, b).unwrap_or(plain(b)),
        })
        .collect()
}

/// The numbers of a record, which stand from the last to the first.
#[derive(Clone, Copy)]
struct Record<'a>(Bytes<'a>);

impl Record<'_> {
    fn n(self, i: usize) -> Option<f64> {
        self.0.i16(i * 2).map(f64::from)
    }
    /// Two numbers, of which the second comes first.
    fn pair(self, i: usize) -> Option<Point> {
        Some((self.n(i + 1)?, self.n(i)?))
    }
    /// Left, top, right and bottom.
    fn rect(self, i: usize) -> Option<[f64; 4]> {
        let ((r, b), (l, t)) = (self.pair(i)?, self.pair(i + 2)?);
        Some([l, t, r, b])
    }
    /// Points in their usual order.
    fn points(self, at: usize, count: usize) -> Vec<Point> {
        (at..)
            .step_by(2)
            .take(count)
            .map_while(|i| Some((self.n(i)?, self.n(i + 1)?)))
            .collect()
    }
}

pub fn read(data: &[u8]) -> Result<Drawing, String> {
    let b = Bytes(data);
    let mut start = 0;
    let mut place = None;
    if b.u32(0) == Some(PLACEABLE) {
        start = 22;
        let side = |at: usize| b.i16(at).map(f64::from);
        if let (Some(l), Some(t), Some(r), Some(d)) = (side(6), side(8), side(10), side(12)) {
            let inch = b.u16(14).filter(|v| *v > 0).map_or(1440.0, f64::from);
            if l != r && t != d {
                place = Some(([l, t, r, d], inch));
            }
        }
    }
    let head = b.from(start);
    start += head.u16(2).map_or(9, usize::from) * 2;
    let records = || {
        let mut at = start;
        std::iter::from_fn(move || {
            let size = b.place(at)?.checked_mul(2)?;
            if size < 6 {
                return None;
            }
            let kind = b.u16(at + 4)?;
            let one = b.part(at, size)?;
            at += size;
            (kind != 0).then_some((kind, Record(Bytes(&one[6..]))))
        })
        .take(MAX_RECORDS)
    };
    // The first window is the paper, unless the head names it.
    let mut window = ((0.0, 0.0), None);
    for (kind, r) in records() {
        match kind {
            0x20B => window.0 = r.pair(0).unwrap_or_default(),
            0x20C => {
                window.1 = r.pair(0);
                break;
            }
            _ => {}
        }
    }
    let (paper, inch) = match (place, window) {
        (Some((p, inch)), _) => (Some(p), inch),
        (None, ((x, y), Some((w, h)))) if w != 0.0 && h != 0.0 => {
            (Some([x, y, x + w, y + h]), 1440.0)
        }
        _ => (None, 1440.0),
    };
    let mut p = Player::new(1.0, (inch / 25.4, inch / 25.4));
    if let Some([l, t, r, d]) = paper {
        let (w, h) = ((r - l).abs(), (d - t).abs());
        // Lines without a width are as thin as on a small screen.
        p.hair = (w.max(h) / 600.0).max(1.0e-3);
        p.state.mode = 8;
        p.state.window = ((l, t), (r - l, d - t));
        p.state.view = ((0.0, 0.0), (w, h));
    }
    for (kind, r) in records() {
        if p.sheet.is_full() {
            break;
        }
        let _ = step(&mut p, kind, r);
    }
    if p.sheet.is_full() {
        p.sheet.note("the end of a very large metafile");
    }
    let view = match paper {
        Some([l, t, r, d]) => [0.0, 0.0, (r - l).abs(), (d - t).abs()],
        None => p.sheet.reach.ok_or("it draws nothing")?,
    };
    let size = (
        (view[2] - view[0]) / inch * 72.0,
        (view[3] - view[1]) / inch * 72.0,
    );
    p.sheet.done(view, size)
}

fn step(p: &mut Player, kind: u16, r: Record) -> Option<()> {
    match kind {
        0x201 => p.state.ground = rgb(r.0.u32(0)?),
        0x209 => p.state.text_color = rgb(r.0.u32(0)?),
        0x102 => p.state.opaque = r.n(0)? == 2.0,
        // The whole is stretched to its place, so that the others, which
        // speak of millimetres, mean nothing here.
        0x103 => {}
        0x104 => p.state.rop = r.0.u16(0)?.into(),
        0x106 => p.state.even = r.n(0)? != 2.0,
        0x108 => p.state.extra = r.n(0)?,
        0x12E => p.state.align = r.0.u16(0)?.into(),
        0x20B => p.state.window.0 = r.pair(0)?,
        0x20C => {
            let (w, h) = r.pair(0)?;
            if w != 0.0 && h != 0.0 {
                p.state.window.1 = (w, h);
            }
        }
        0x20F => {
            let (x, y) = r.pair(0)?;
            p.state.window.0.0 += x;
            p.state.window.0.1 += y;
        }
        0x410 => {
            // Down by the second over the first, across by the fourth over
            // the third.
            let (c, d, a, b) = (r.n(0)?, r.n(1)?, r.n(2)?, r.n(3)?);
            if [a, b, c, d].iter().all(|v| *v != 0.0) {
                let of = &mut p.state.window.1;
                *of = (of.0 * b / a, of.1 * d / c);
            }
        }
        0x213 => p.lines(&[r.pair(0)?], true, false),
        0x214 => p.state.at = r.pair(0)?,
        0x415 | 0x416 => {
            let t = p.boxed(r.rect(0)?);
            p.clip(&t, false, if kind == 0x415 { 4 } else { 1 });
        }
        0x817 | 0x81A | 0x830 => {
            let how = match kind {
                0x817 => 0,
                0x830 => 1,
                _ => 2,
            };
            p.part(r.rect(4)?, r.pair(2)?, r.pair(0)?, how);
        }
        0x418 => p.ellipse(r.rect(0)?),
        0x41B => p.rectangle(r.rect(0)?),
        0x61C => p.rounded(r.rect(2)?, r.pair(0)?),
        0x61D => {
            let ((w, h), (x, y)) = (r.pair(2)?, r.pair(4)?);
            p.blit(
                None,
                &Blit {
                    to: [x, y, w, h],
                    from: None,
                    rop: r.0.u32(0)?,
                },
            );
        }
        0x1E => p.save(),
        0x127 => p.restore(r.n(0)? as i32),
        0x41F => {
            let (x, y) = r.pair(2)?;
            let (w, h) = (
                p.hair / p.matrix().0[0].abs(),
                p.hair / p.matrix().0[3].abs(),
            );
            p.fill([x, y, x + w, y + h], &Brush::Plain(rgb(r.0.u32(0)?)), None);
        }
        0x521 => {
            let count = r.0.u16(0)?.into();
            let text = ansi(r.0.part(2, count)?, p.state.font.charset);
            let at = r.pair((2 + count.next_multiple_of(2)) / 2)?;
            p.text(&text, at, &[]);
        }
        0xA32 => {
            let count = usize::from(r.0.u16(4)?);
            let options = r.0.u16(6)?;
            let boxed = options & 6 != 0;
            let from = if boxed { 16 } else { 8 };
            let area = [r.n(4), r.n(5), r.n(6), r.n(7)];
            if options & 2 != 0 {
                let ground = Brush::Plain(p.state.ground);
                p.fill([area[0]?, area[1]?, area[2]?, area[3]?], &ground, None);
            }
            let text = ansi(r.0.part(from, count)?, p.state.font.charset);
            let steps = from + count.next_multiple_of(2);
            let steps: Vec<f64> = (0..count)
                .map_while(|i| r.0.i16(steps + i * 2).map(f64::from))
                .collect();
            let clipped = options & 4 != 0;
            if clipped {
                p.save();
                let t = p.boxed([area[0]?, area[1]?, area[2]?, area[3]?]);
                p.clip(&t, false, 1);
            }
            p.text(&text, r.pair(0)?, &steps);
            if clipped {
                let now = p.state.at;
                p.restore(-1);
                p.state.at = now;
            }
        }
        0x922 | 0xB23 | 0x940 | 0xB41 | 0xF43 | 0xD33 => bitmap(p, kind, r)?,
        0x324 | 0x325 => {
            let list = r.points(1, r.0.u16(0)?.into());
            p.lines(&list, false, kind == 0x324);
        }
        0x538 => {
            let figures = usize::from(r.0.u16(0)?);
            let mut at = 1 + figures;
            let mut list = Vec::new();
            for i in 0..figures {
                let n = usize::from(r.0.u16(2 + i * 2)?);
                list.push(r.points(at, n));
                at += n * 2;
            }
            p.figures(&list, true);
        }
        0x228 | 0x12B | 0x429 | 0x12A => {
            // Of a frame or a filling the brush is named after the region.
            let two = matches!(kind, 0x228 | 0x429);
            let (brush, region) = if two {
                (r.0.u16(2)?, r.0.u16(0)?)
            } else {
                (0, r.0.u16(0)?)
            };
            let brush = match (kind, p.object(brush.into())) {
                (0x12A, _) => Brush::Plain([255; 3]),
                (0x12B, _) => p.state.brush.clone(),
                (_, Some(Object::Brush(b))) => b.clone(),
                _ => return None,
            };
            let Some(Object::Region(list)) = p.object(region.into()).cloned() else {
                return None;
            };
            if kind == 0x429 {
                p.sheet.note("the frame of a region");
                return None;
            }
            let blend = (kind == 0x12A).then_some("x-xor");
            for one in list {
                p.fill(one, &brush, blend);
            }
        }
        0x12C => {
            // Places of the sheet, which a WMF does not know; of use is only
            // to take the bounds away.
            match p.object(r.0.u16(0)?.into()) {
                Some(Object::Region(list)) => {
                    let mut t = super::Trace::default();
                    for [l, top, right, b] in list.clone() {
                        t.polygon(&[(l, top), (right, top), (right, b), (l, b)]);
                    }
                    p.clip(&t, false, 5);
                }
                _ => p.unclip(),
            }
        }
        0x12D => {
            let o = p.object(r.0.u16(0)?.into()).cloned();
            p.select(o);
        }
        0x1F0 => p.delete(r.0.u16(0)?.into()),
        0x2FA => {
            let width = r.n(1)?.abs();
            p.add(Object::Pen(Pen {
                style: r.0.u16(0)?.into(),
                width,
                color: rgb(r.0.u32(6)?),
                dash: Vec::new(),
                wide: width > 1.0,
            }));
        }
        0x2FB => {
            let name = r.0.from(18).0;
            let name = &name[..name.len().min(32)];
            let end = name.iter().position(|b| *b == 0).unwrap_or(name.len());
            let charset = *r.0.0.get(13)?;
            p.add(Object::Font(Font {
                height: r.n(0)?,
                turn: r.n(2)?,
                bold: r.n(4)? >= 600.0,
                italic: *r.0.0.get(10)? != 0,
                underline: *r.0.0.get(11)? != 0,
                strike: *r.0.0.get(12)? != 0,
                charset,
                family: ansi(&name[..end], 0),
            }));
        }
        0x2FC => {
            let color = rgb(r.0.u32(2)?);
            p.add(Object::Brush(match r.0.u16(0)? {
                0 => Brush::Plain(color),
                2 => Brush::Hatch(r.0.u16(6)?.into(), color),
                _ => Brush::None,
            }));
        }
        0x142 => {
            let two = r.0.u16(0)? == 3;
            p.add(Object::Brush(tile(
                r.0.from(4).0,
                None,
                r.0.u16(2)? == 1,
                two,
            )));
        }
        0x1F9 => {
            p.sheet.note("a pattern of a very old kind");
            p.add(Object::Brush(Brush::Plain([128; 3])));
        }
        0xF7 => p.add(Object::Other),
        0x6FF => {
            // Lines of the region with the pieces of it on each.
            let scans = usize::from(r.0.u16(10)?);
            let mut at = 22;
            let mut list = Vec::new();
            for _ in 0..scans {
                let Some(n) = r.0.u16(at).map(usize::from) else {
                    break;
                };
                let side = |o: usize| r.0.i16(at + o).map(f64::from);
                let (top, bottom) = (side(2)?, side(4)?);
                for i in 0..n / 2 {
                    list.push([side(6 + i * 4)?, top, side(8 + i * 4)?, bottom]);
                }
                at += 8 + n * 2;
            }
            p.add(Object::Region(list));
        }
        0x220 => p.sheet.note("a part that is cut out in a rare way"),
        _ => {}
    }
    Some(())
}

fn bitmap(p: &mut Player, kind: u16, r: Record) -> Option<()> {
    let (mut rop, mut usage) = (r.0.u32(0)?, 0);
    // How the numbers stand after the first, and where the bitmap begins.
    let (source, long, to, size, at) = match kind {
        0x922 | 0x940 => {
            // Without a bitmap there is a number that says nothing.
            let bare = r.0.0.len() <= 18;
            let o = usize::from(bare);
            (r.pair(2)?, None, r.pair(6 + o)?, r.pair(4 + o)?, 16)
        }
        0xB23 | 0xB41 => {
            let bare = r.0.0.len() <= 22;
            let o = usize::from(bare);
            (
                r.pair(4)?,
                Some(r.pair(2)?),
                r.pair(8 + o)?,
                r.pair(6 + o)?,
                20,
            )
        }
        0xF43 => {
            usage = r.0.u16(4)?;
            (r.pair(5)?, Some(r.pair(3)?), r.pair(9)?, r.pair(7)?, 22)
        }
        _ => {
            usage = r.0.u16(0)?;
            rop = 0xCC_0020;
            (r.pair(3)?, None, r.pair(7)?, r.pair(5)?, 18)
        }
    };
    let to = [to.0, to.1, size.0, size.1];
    let data = r.0.from(at).0;
    if data.len() < 12 || matches!(kind, 0x922 | 0xB23) && Bytes(data).u32(0)? < 12 {
        p.blit(
            None,
            &Blit {
                to,
                from: None,
                rop,
            },
        );
        return Some(());
    }
    let Some(content) = dib::read(data, None, usage == 1) else {
        p.sheet.note("a bitmap of a kind that is not read");
        return None;
    };
    let long = long.unwrap_or(size);
    let mut from = [source.0, source.1, long.0, long.1];
    if matches!(kind, 0xF43 | 0xD33) {
        let high = f64::from(Bytes(data).i32(8)?);
        if high > 0.0 {
            from[1] = high - source.1 - long.1;
        }
    }
    p.blit(
        Some(content),
        &Blit {
            to,
            from: Some(from),
            rop,
        },
    );
    Some(())
}
