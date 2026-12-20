//! Finds the fonts a presentation is drawn with: those installed on the
//! computer or those of a directory.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use kheru_view::{FontBook, FontNeeds, font_names};

/// The most files that are looked at.
const MAX_FILES: usize = 20_000;
/// The largest font file that is used, and all of them together.
const MAX_FILE: u64 = 80 << 20;
const MAX_ALL: u64 = 256 << 20;
/// How deep directories are gone through.
const MAX_DEPTH: usize = 6;

/// Asked in this order for characters the fonts of the file lack.
const FALLBACKS: &[&str] = &[
    "arial",
    "segoe ui",
    "segoe ui symbol",
    "geeza pro",
    "noto sans arabic",
    "noto naskh arabic",
    "arial hebrew",
    "noto sans hebrew",
    "calibri",
    "dejavu sans",
    "hiragino sans",
    "yu gothic",
    "ms gothic",
    "pingfang sc",
    "microsoft yahei",
    "simsun",
    "pingfang tc",
    "microsoft jhenghei",
    "apple sd gothic neo",
    "malgun gothic",
    "noto sans cjk sc",
    "noto sans cjk jp",
    "noto sans sc",
    "noto sans jp",
    "noto sans kr",
    "hiragino sans gb",
    "kohinoor devanagari",
    "kohinoor bangla",
    "kohinoor telugu",
    "kohinoor gujarati",
    "nirmala ui",
    "leelawadee ui",
    "thonburi",
    "noto sans devanagari",
    "noto sans thai",
    "noto sans",
    "apple symbols",
    "noto sans symbols",
    "noto sans symbols2",
    "noto sans math",
    "stix two math",
    "cambria math",
    "arial unicode ms",
];

/// Where fonts come from.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Source {
    /// Those of the computer.
    #[default]
    Installed,
    /// Only Liberation Sans, which is part of the program. Pictures are then
    /// the same on every computer.
    None,
    /// The files of a directory.
    Directory(PathBuf),
}

impl Source {
    /// What was given after `--fonts`.
    pub fn of(text: &str) -> Self {
        match text {
            "none" => Self::None,
            "installed" => Self::Installed,
            dir => Self::Directory(dir.into()),
        }
    }
}

/// The directories in which the systems keep fonts.
fn places() -> Vec<PathBuf> {
    let home = |rest: &str| {
        ["HOME", "USERPROFILE"]
            .iter()
            .find_map(std::env::var_os)
            .map(|h| Path::new(&h).join(rest))
    };
    let mut out: Vec<PathBuf> = Vec::new();
    if cfg!(target_os = "macos") {
        out.extend(home("Library/Fonts"));
        out.extend(
            [
                "/Library/Fonts",
                // Office brings its own along.
                "/Applications/Microsoft PowerPoint.app/Contents/Resources/DFonts",
                "/System/Library/Fonts",
            ]
            .map(Into::into),
        );
    } else if cfg!(windows) {
        out.extend(home("AppData/Local/Microsoft/Windows/Fonts"));
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        out.push(Path::new(&root).join("Fonts"));
    } else {
        out.extend(home(".local/share/fonts"));
        out.extend(home(".fonts"));
        out.extend(["/usr/local/share/fonts", "/usr/share/fonts"].map(Into::into));
    }
    out
}

/// The font files below a directory, in a fixed order.
fn files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut all: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    all.sort();
    for path in all {
        if out.len() >= MAX_FILES {
            return;
        }
        let font = path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
            ["ttf", "otf", "ttc", "otc"]
                .iter()
                .any(|k| e.eq_ignore_ascii_case(k))
        });
        // Links to directories could lead in a circle.
        if font && path.is_file() {
            out.push(path);
        } else if depth < MAX_DEPTH && path.is_dir() && !path.is_symlink() {
            files(&path, depth + 1, out);
        }
    }
}

/// Reads the fonts that are needed.
struct Shelf {
    /// Each file with the names of its typefaces, until it is taken.
    files: Vec<(PathBuf, Vec<String>)>,
    left: u64,
}

impl Shelf {
    /// The files that hold a typeface. Its bold or slanting letters may be in
    /// another directory than the rest.
    fn take(&mut self, name: &str) -> Vec<Vec<u8>> {
        let mut out: Vec<Vec<u8>> = Vec::new();
        self.files.retain(|(path, names)| {
            if !names.iter().any(|n| n == name) {
                return true;
            }
            let size = fs::metadata(path).map_or(u64::MAX, |m| m.len());
            if size > MAX_FILE.min(self.left) {
                return true;
            }
            if let Ok(data) = fs::read(path) {
                self.left = self.left.saturating_sub(data.len() as u64);
                if !out.contains(&data) {
                    out.push(data);
                }
            }
            false
        });
        out
    }
}

/// Gathers the fonts for a presentation. `None` if there are none.
pub fn gather(source: &Source, needs: &FontNeeds) -> Result<Option<FontBook>, String> {
    let dirs = match source {
        Source::None => return Ok(None),
        Source::Installed => places(),
        Source::Directory(d) => {
            fs::read_dir(d).map_err(|e| format!("{}: {e}", d.display()))?;
            vec![d.clone()]
        }
    };
    let mut found = Vec::new();
    for dir in dirs {
        files(&dir, 0, &mut found);
    }
    let files: Vec<(PathBuf, Vec<String>)> = found
        .into_iter()
        .filter_map(|path| {
            let names = font_names(&mut std::io::BufReader::new(fs::File::open(&path).ok()?));
            (!names.is_empty()).then_some((path, names))
        })
        .collect();
    let mut shelf = Shelf {
        files,
        left: MAX_ALL,
    };
    let mut data = Vec::new();
    for name in &needs.typefaces {
        data.extend(shelf.take(&name.trim().to_lowercase()));
    }
    let (mut book, _) = FontBook::new(data);
    let mut missing: BTreeSet<char> = needs.letters.iter().copied().collect();
    missing.retain(|c| !book.has(*c));
    let own: Vec<String> = match source {
        // All that is there, as it was given for this.
        Source::Directory(_) => {
            let all: BTreeSet<String> = shelf.files.iter().flat_map(|f| f.1.clone()).collect();
            all.into_iter().collect()
        }
        _ => Vec::new(),
    };
    for name in FALLBACKS
        .iter()
        .copied()
        .chain(own.iter().map(String::as_str))
    {
        if missing.is_empty() {
            break;
        }
        let more = shelf.take(name);
        if more.is_empty() {
            continue;
        }
        let left = shelf.left;
        let sizes: u64 = more.iter().map(|d| d.len() as u64).sum();
        let bigger = book.with_more(more);
        if missing.iter().any(|c| bigger.has(*c)) {
            book = bigger;
            missing.retain(|c| !book.has(*c));
        } else {
            // It did not help, so it need not stay.
            shelf.left = left + sizes;
        }
    }
    Ok(Some(book))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fonts_of_a_directory_are_found_by_name() {
        let dir = std::env::temp_dir().join(format!("kheru-fonts-{}", std::process::id()));
        fs::create_dir_all(dir.join("deep")).unwrap();
        let [normal, _] = iteru::font::bundled_files();
        fs::write(dir.join("deep/a.TTF"), normal).unwrap();
        fs::write(dir.join("b.ttf"), b"no font").unwrap();
        let needs = FontNeeds {
            typefaces: vec!["Liberation Sans".into()],
            letters: vec!['Ω', '\u{E123}'],
        };
        let book = gather(&Source::of(dir.to_str().unwrap()), &needs);
        assert_eq!(format!("{:?}", book.unwrap().unwrap()), "FontBook(1 fonts)");
        assert!(gather(&Source::None, &needs).unwrap().is_none());
        fs::remove_dir_all(&dir).unwrap();
        assert!(gather(&Source::Directory(dir), &needs).is_err());
    }
}
