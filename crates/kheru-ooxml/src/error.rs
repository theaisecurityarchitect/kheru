//! Errors and limits.

use std::fmt;

/// What went wrong while reading or writing a package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// A limit was reached. Limits protect against hostile input.
    Limit {
        /// What was limited, for example "entries in the archive".
        what: &'static str,
        /// The limit that was reached.
        limit: u64,
    },
    /// The time given for reading is over.
    Late,
    /// The ZIP archive is damaged or uses something that is not supported.
    Zip(String),
    /// A part is not well-formed XML, or uses XML that is refused (a DTD).
    Xml {
        /// What is wrong.
        message: String,
        /// The byte offset in the part.
        offset: usize,
    },
    /// The package breaks the packaging rules.
    Package(String),
    /// A value handed to this crate cannot be written.
    Invalid(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Limit { what, limit } => {
                write!(f, "too many or too large: {what} (limit {limit})")
            }
            Self::Late => write!(f, "reading took too long"),
            Self::Zip(m) => write!(f, "ZIP archive: {m}"),
            Self::Xml { message, offset } => write!(f, "XML at byte {offset}: {message}"),
            Self::Package(m) => write!(f, "package: {m}"),
            Self::Invalid(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for Error {}

/// The result type of this crate.
pub type Result<T> = std::result::Result<T, Error>;

/// Limits applied while reading. Reaching one is an error, never a crash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limits {
    /// The largest archive accepted, in bytes.
    pub max_archive_bytes: u64,
    /// The most entries in an archive.
    pub max_entries: usize,
    /// The largest single part after decompression, in bytes.
    pub max_part_bytes: u64,
    /// The most bytes of all parts together after decompression.
    pub max_total_bytes: u64,
    /// The largest XML part that is parsed, in bytes.
    pub max_xml_bytes: u64,
    /// The deepest nesting of XML elements.
    pub max_xml_depth: usize,
    /// The most elements and text nodes in one XML part.
    pub max_xml_nodes: usize,
    /// The most attributes on one XML element.
    pub max_xml_attrs: usize,
    /// The most relationships of one part.
    pub max_relationships: usize,
    /// How many times larger a file of the archive may be than it is packed,
    /// if that is to be limited. Files up to 1 MiB are not asked. `None` by
    /// default: plain pictures pack a thousand to one, and the sizes above
    /// hold in any case.
    pub max_ratio: Option<u64>,
    /// When reading has to be over. It is asked between the files of an
    /// archive and every few thousand nodes of XML.
    pub deadline: Option<std::time::Instant>,
}

impl Limits {
    /// An error when the time is over.
    pub(crate) fn in_time(&self) -> Result<()> {
        match self.deadline {
            Some(end) if std::time::Instant::now() >= end => Err(Error::Late),
            _ => Ok(()),
        }
    }
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_archive_bytes: 256 << 20,
            max_entries: 20_000,
            max_part_bytes: 256 << 20,
            max_total_bytes: 1 << 30,
            max_xml_bytes: 64 << 20,
            max_xml_depth: 256,
            max_xml_nodes: 4_000_000,
            max_xml_attrs: 1024,
            max_relationships: 100_000,
            max_ratio: None,
            deadline: None,
        }
    }
}

pub(crate) fn limit(what: &'static str, limit: u64) -> Error {
    Error::Limit { what, limit }
}
