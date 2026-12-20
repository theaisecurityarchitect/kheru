//! Fonts a program hands over, such as those of its computer.
//!
//! Without any, all text is set in Liberation Sans, which Iteru brings
//! along. With them, text is set in the font the file names, and letters
//! that font lacks are taken from the others.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::io::{Read, Seek, SeekFrom};
use std::rc::Rc;
use std::sync::Arc;

use iteru::font::{FontFile, FontSet, Fonts};
use kheru_ooxml::ns;

/// The most fonts of one file that are looked at.
const MAX_FACES: u32 = 128;
/// The largest table of names that is read.
const MAX_NAMES: u32 = 4 << 20;
/// The most names of typefaces a file is asked for.
const MAX_TYPEFACES: usize = 500;
/// The most different characters a file is asked for.
const MAX_LETTERS: usize = 20_000;

/// What a font says about itself.
#[derive(Debug, Clone, Default, PartialEq)]
struct About {
    /// The names of its family: the one for its weight alone, such as
    /// `Segoe UI Semibold`, and that of the whole family.
    names: Vec<String>,
    italic: bool,
    /// How high a line is and where in it the letters stand, in sizes.
    line: f64,
    ascent: f64,
}

/// Tables of a font file, read where they are needed.
struct Tables<'r, R> {
    from: &'r mut R,
    list: HashMap<[u8; 4], (u32, u32)>,
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*data.get(at)?, *data.get(at + 1)?]))
}

fn i16_at(data: &[u8], at: usize) -> Option<f64> {
    u16_at(data, at).map(|v| f64::from(v.cast_signed()))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from(u16_at(data, at)?) << 16 | u32::from(u16_at(data, at + 2)?))
}

fn read_at(from: &mut (impl Read + Seek), at: u64, length: usize) -> Option<Vec<u8>> {
    from.seek(SeekFrom::Start(at)).ok()?;
    let mut out = Vec::new();
    from.take(length as u64).read_to_end(&mut out).ok()?;
    (out.len() == length).then_some(out)
}

impl<'r, R: Read + Seek> Tables<'r, R> {
    fn open(from: &'r mut R, at: u32) -> Option<Self> {
        let head = read_at(from, at.into(), 12)?;
        let count = usize::from(u16_at(&head, 4)?).min(256);
        let records = read_at(from, u64::from(at) + 12, count * 16)?;
        let list = records
            .as_chunks::<16>()
            .0
            .iter()
            .filter_map(|r| {
                let name = [r[0], r[1], r[2], r[3]];
                Some((name, (u32_at(r, 8)?, u32_at(r, 12)?)))
            })
            .collect();
        Some(Self { from, list })
    }

    fn table(&mut self, name: &[u8; 4], most: u32) -> Option<Vec<u8>> {
        let (at, length) = *self.list.get(name)?;
        read_at(self.from, at.into(), length.min(most) as usize)
    }

    fn names(&mut self) -> Vec<String> {
        let Some(data) = self.table(b"name", MAX_NAMES) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let count = usize::from(u16_at(&data, 2).unwrap_or(0));
        let texts = usize::from(u16_at(&data, 4).unwrap_or(0));
        for i in 0..count {
            let at = 6 + i * 12;
            let field = |n: usize| u16_at(&data, at + n * 2);
            let (Some(platform), Some(id), Some(length), Some(start)) =
                (field(0), field(3), field(4), field(5))
            else {
                break;
            };
            if !matches!(id, 1 | 16) {
                continue;
            }
            let start = texts + usize::from(start);
            let Some(raw) = data.get(start..start + usize::from(length)) else {
                continue;
            };
            let name = match platform {
                0 | 3 => {
                    let units: Vec<u16> = raw
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|c| u16::from_be_bytes([c[0], c[1]]))
                        .collect();
                    String::from_utf16_lossy(&units)
                }
                1 if raw.is_ascii() => String::from_utf8_lossy(raw).into_owned(),
                _ => continue,
            };
            let name = plain_name(&name);
            if !name.is_empty() && !out.contains(&name) && out.len() < 40 {
                out.push(name);
            }
        }
        out
    }

    fn about(&mut self) -> Option<About> {
        let names = self.names();
        let head = self.table(b"head", 54)?;
        let per = f64::from(u16_at(&head, 18)?).max(1.0);
        let italic = u16_at(&head, 44)? & 2 != 0
            || self
                .table(b"OS/2", 64)
                .and_then(|t| u16_at(&t, 62))
                .is_some_and(|f| f & 1 != 0);
        let lines = self.table(b"hhea", 10)?;
        let of = |at: usize| i16_at(&lines, at).map(|v| (v / per).clamp(-4.0, 4.0));
        let (up, down, gap) = (of(4)?.max(0.1), -of(6)?, of(8)?.max(0.0));
        // PowerPoint makes no line lower than 1.2 sizes, and puts what is
        // added above the letters.
        let natural = up + down + gap;
        let line = natural.max(1.2);
        Some(About {
            names,
            italic,
            line,
            ascent: up + gap + (line - natural),
        })
    }
}

/// A name of a typeface as it is compared: in small letters, without the
/// sign some programs put before one for vertical text.
fn plain_name(name: &str) -> String {
    name.trim()
        .trim_start_matches('@')
        .chars()
        .take(100)
        .flat_map(char::to_lowercase)
        .collect()
}

/// Where the fonts of a file begin.
fn starts(from: &mut (impl Read + Seek)) -> Vec<u32> {
    let Some(head) = read_at(from, 0, 12) else {
        return Vec::new();
    };
    if !head.starts_with(b"ttcf") {
        return vec![0];
    }
    let count = u32_at(&head, 8).unwrap_or(0).min(MAX_FACES) as usize;
    read_at(from, 12, count * 4)
        .unwrap_or_default()
        .as_chunks::<4>()
        .0
        .iter()
        .filter_map(|c| u32_at(c, 0))
        .collect()
}

/// The names of the typefaces in a font file, in small letters. Only the
/// part of the file with the names is read.
pub fn font_names(from: &mut (impl Read + Seek)) -> Vec<String> {
    let mut out = Vec::new();
    for at in starts(from) {
        let names = Tables::open(from, at).map(|mut t| t.names());
        for name in names.unwrap_or_default() {
            if !out.contains(&name) {
                out.push(name);
            }
        }
    }
    out
}

/// What a presentation needs fonts for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FontNeeds {
    /// The names of typefaces its slides may use.
    pub typefaces: Vec<String>,
    /// The characters in it that are not plain Latin ones.
    pub letters: Vec<char>,
}

/// Looks through a presentation for the typefaces it names and for the
/// characters it holds.
pub fn font_needs(pptx: &[u8], limits: &crate::Limits) -> Result<FontNeeds, String> {
    let package = crate::open(pptx, limits)?;
    let end = std::time::Instant::now().checked_add(limits.max_time);
    let mut faces = BTreeSet::new();
    let mut letters = BTreeSet::new();
    for (name, part) in package.parts() {
        if end.is_some_and(|e| std::time::Instant::now() >= e) {
            return Err("the file takes too long to read".into());
        }
        // Slides, layouts, masters, themes, charts and diagrams, but no
        // pictures and no notes.
        if crate::metafile::is_one(&part.data) {
            if let Ok(d) = crate::metafile::to_svg(&part.data, end)
                && faces.len() + d.families.len() < MAX_TYPEFACES
                && letters.len() + d.letters.len() < MAX_LETTERS
            {
                faces.extend(d.families);
                letters.extend(d.letters);
            }
            continue;
        }
        // Pictures in SVG name fonts as CSS does.
        if name.ends_with(".svg") {
            if let Ok(root) = kheru_ooxml::xml::parse(&part.data, &limits.package) {
                root.walk(&mut |e| {
                    let style = e.attr("style").and_then(|s| s.split_once("font-family:"));
                    for list in [e.attr("font-family"), style.map(|s| s.1)]
                        .into_iter()
                        .flatten()
                    {
                        let first = list.split([',', ';']).next().unwrap_or_default();
                        let first = first.trim().trim_matches(['"', '\'']);
                        if !first.is_empty() && faces.len() < MAX_TYPEFACES {
                            faces.insert(first.chars().take(100).collect());
                        }
                    }
                    if matches!(e.local(), "text" | "tspan" | "textPath")
                        && letters.len() < MAX_LETTERS
                    {
                        letters.extend(e.text().chars().filter(|c| *c > '\u{2BF}'));
                    }
                });
            }
            continue;
        }
        if !name.ends_with(".xml") || name.contains("/notes") || name.contains("/customXml") {
            continue;
        }
        let Ok(root) = kheru_ooxml::xml::parse(&part.data, &limits.package) else {
            continue;
        };
        let theme = name.contains("/theme");
        root.walk(&mut |e| {
            if &*e.ns == ns::A
                && matches!(e.local(), "latin" | "ea" | "cs" | "font" | "buFont")
                && faces.len() < MAX_TYPEFACES
                && let Some(face) = e.attr("typeface")
                && !face.is_empty()
                && !face.starts_with('+')
                // A theme names fonts for dozens of scripts; most are never
                // shown.
                && !(theme && e.local() == "font")
            {
                faces.insert(face.chars().take(100).collect::<String>());
            }
            if letters.len() >= MAX_LETTERS {
                return;
            }
            let far =
                |text: String| -> Vec<char> { text.chars().filter(|c| *c > '\u{2BF}').collect() };
            match e.local() {
                "t" | "v" | "pt" => letters.extend(far(e.text())),
                // The signs of sums, of brackets and of what stands above.
                "chr" | "begChr" | "endChr" | "sepChr" => {
                    let sign = e.attrs.iter().find(|a| a.name.ends_with("val"));
                    letters.extend(far(sign.map(|a| a.value.clone()).unwrap_or_default()));
                }
                "buAutoNum" if e.attr("type").is_some_and(|t| t.starts_with("circle")) => {
                    letters.extend('①'..='⑳');
                }
                _ => {}
            }
            // The sign of a list is one of its font.
            if let Some(sign) = e.child(ns::A, "buChar").and_then(|b| b.attr("char")) {
                let font = e.child(ns::A, "buFont").and_then(|f| f.attr("typeface"));
                letters.extend(far(crate::slide::symbol(sign, font.unwrap_or_default())));
            }
        });
    }
    Ok(FontNeeds {
        typefaces: faces.into_iter().collect(),
        letters: letters.into_iter().collect(),
    })
}

/// A typeface with its upright and its slanting letters.
pub(crate) struct Family {
    upright: Option<Arc<Fonts>>,
    italic: Option<Arc<Fonts>>,
    pub line: f64,
    pub ascent: f64,
}

impl Family {
    /// The fonts to set text with, and whether they have to be slanted.
    pub fn set(&self, italic: bool) -> Option<(&Arc<Fonts>, bool)> {
        match (&self.upright, &self.italic) {
            (_, Some(i)) if italic => Some((i, false)),
            (Some(u), _) => Some((u, italic)),
            (None, Some(i)) => Some((i, false)),
            (None, None) => None,
        }
    }
}

struct Inner {
    files: Vec<(FontFile, About)>,
    /// What comes after the named font: every other one.
    others: Vec<FontFile>,
    /// Liberation Sans with the others behind it.
    plain: Arc<Fonts>,
}

/// Fonts for drawing slides.
#[derive(Clone)]
pub struct FontBook(Arc<Inner>);

impl fmt::Debug for FontBook {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "FontBook({} fonts)", self.0.files.len())
    }
}

thread_local! {
    static CURRENT: RefCell<Option<Open>> = const { RefCell::new(None) };
}

/// A book at work, with the families that were looked up.
struct Open {
    book: FontBook,
    made: BTreeMap<String, Option<Rc<Family>>>,
}

/// Puts back what was there before, even after a panic.
struct Back(Option<Open>);

impl Drop for Back {
    fn drop(&mut self) {
        let before = self.0.take();
        CURRENT.with(|c| *c.borrow_mut() = before);
    }
}

fn fonts_of(main: &[FontFile], others: &[FontFile]) -> Arc<Fonts> {
    FontSet::new(main, others).with(Fonts::get)
}

impl FontBook {
    /// Reads font files (.ttf, .otf, .ttc). What cannot be read is left
    /// out; how many files that were is said as well. Where a letter is
    /// missing in a font, the files are asked in the order given.
    pub fn new(files: Vec<Vec<u8>>) -> (Self, usize) {
        Self::after(Vec::new(), files)
    }

    /// The same book with more files behind those it has.
    pub fn with_more(&self, files: Vec<Vec<u8>>) -> Self {
        Self::after(self.0.files.clone(), files).0
    }

    fn after(mut all: Vec<(FontFile, About)>, files: Vec<Vec<u8>>) -> (Self, usize) {
        let mut bad = 0;
        for data in files {
            let mut from = std::io::Cursor::new(data.as_slice());
            let about: Vec<About> = starts(&mut from)
                .into_iter()
                .filter_map(|at| Tables::open(&mut from, at)?.about())
                .collect();
            let Ok(fonts) = FontFile::read(data) else {
                bad += 1;
                continue;
            };
            let same = fonts.len() == about.len();
            let single = about.len() == 1;
            let before = all.len();
            for (i, font) in fonts.into_iter().enumerate() {
                // A font whose weight can be varied comes as two.
                let found = if same {
                    about.get(i)
                } else if single {
                    about.first()
                } else {
                    let name = plain_name(font.family());
                    about.iter().find(|a| a.names.contains(&name))
                };
                if let Some(a) = found {
                    all.push((font, a.clone()));
                }
            }
            bad += usize::from(all.len() == before);
        }
        let others: Vec<FontFile> = all
            .iter()
            .filter(|(_, a)| !a.italic)
            .map(|(f, _)| f.clone())
            .collect();
        let plain = fonts_of(&[], &others);
        (
            Self(Arc::new(Inner {
                files: all,
                others,
                plain,
            })),
            bad,
        )
    }

    /// Whether some font has the character.
    pub fn has(&self, letter: char) -> bool {
        self.0.plain.has(letter)
    }

    /// Runs `work`, which draws with these fonts.
    pub fn with<R>(&self, work: impl FnOnce() -> R) -> R {
        let open = Open {
            book: self.clone(),
            made: BTreeMap::new(),
        };
        let before = CURRENT.with(|c| c.borrow_mut().replace(open));
        let _back = Back(before);
        work()
    }

    fn family(&self, name: &str) -> Option<Rc<Family>> {
        // That of its weight alone before the whole family.
        let place = |a: &About| a.names.iter().position(|n| n == name);
        let first = self.0.files.iter().filter_map(|(_, a)| place(a)).min()?;
        let own: Vec<&(FontFile, About)> = self
            .0
            .files
            .iter()
            .filter(|(_, a)| place(a) == Some(first))
            .collect();
        let of = |italic: bool| {
            let main: Vec<FontFile> = own
                .iter()
                .filter(|(_, a)| a.italic == italic)
                .map(|(f, _)| f.clone())
                .collect();
            // Its other fonts would go before it, as Iteru takes upright ones
            // first.
            let family = main.first()?.family();
            let others: Vec<FontFile> = self
                .0
                .others
                .iter()
                .filter(|f| f.family() != family)
                .cloned()
                .collect();
            Some(fonts_of(&main, &others))
        };
        let (_, about) = own.iter().find(|(_, a)| !a.italic).or(own.first())?;
        Some(Rc::new(Family {
            upright: of(false),
            italic: of(true),
            line: about.line,
            ascent: about.ascent,
        }))
    }
}

/// The typeface of a name, if there is a book at work that has it.
pub(crate) fn family(name: &str) -> Option<Rc<Family>> {
    CURRENT.with(|c| {
        let mut open = c.borrow_mut();
        let open = open.as_mut()?;
        let name = plain_name(name);
        // What stands in these under a letter is something else, and is
        // looked up by a table.
        if matches!(
            name.as_str(),
            "wingdings" | "wingdings 2" | "wingdings 3" | "webdings" | "symbol"
        ) {
            return None;
        }
        if let Some(known) = open.made.get(&name) {
            return known.clone();
        }
        let found = open.book.family(&name);
        if open.made.len() < MAX_TYPEFACES {
            open.made.insert(name, found.clone());
        }
        found
    })
}

/// Whether there is a book at work that lacks a typeface.
pub(crate) fn is_missing(name: &str) -> bool {
    let at_work = CURRENT.with(|c| c.borrow().is_some());
    let own = ["", "arial", "helvetica", "liberation sans"];
    at_work && !own.contains(&plain_name(name).as_str()) && family(name).is_none()
}

/// Liberation Sans, with the fonts of the book behind it.
pub(crate) fn plain() -> Arc<Fonts> {
    CURRENT
        .with(|c| c.borrow().as_ref().map(|o| Arc::clone(&o.book.0.plain)))
        .unwrap_or_else(Fonts::get)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_font_says_what_it_is() {
        let [normal, bold] = iteru::font::bundled_files();
        let names = font_names(&mut std::io::Cursor::new(normal));
        assert_eq!(names, ["liberation sans"]);
        let (book, bad) = FontBook::new(vec![normal.to_vec(), bold.to_vec(), vec![1; 40]]);
        assert_eq!(bad, 1);
        assert!(family("Liberation Sans").is_none());
        book.with(|| {
            let f = family("LIBERATION sans").unwrap();
            assert!((f.line - 1.2).abs() < 1.0e-9 && (f.ascent - 0.99).abs() < 0.01);
            assert!(f.set(true).unwrap().1, "it has to be slanted");
            assert!(family("Calibri").is_none());
        });
        assert!(family("Liberation Sans").is_none());
    }

    #[test]
    fn damaged_fonts_do_no_harm() {
        let [normal, _] = iteru::font::bundled_files();
        for at in 0..400 {
            let mut data = normal[..20_000].to_vec();
            data[at] ^= 0xFF;
            font_names(&mut std::io::Cursor::new(&data));
            let mut data = normal.to_vec();
            data[at] = 0xFF;
            FontBook::new(vec![data]);
        }
        let mut many = b"ttcf\0\x01\0\0\xFF\xFF\xFF\xFF".to_vec();
        many.extend([0; 600]);
        assert!(font_names(&mut std::io::Cursor::new(&many)).is_empty());
    }
}
