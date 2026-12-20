//! The parts of Office Open XML that presentations, documents and workbooks
//! share: the ZIP container, the packaging rules with content types and
//! relationships, themes, DrawingML shapes and text, pictures and charts.
//!
//! The crate knows nothing of slides, pages or sheets. It reads hostile
//! input within [`Limits`], never executes anything, and writes the same
//! bytes for the same input.

pub mod chart;
pub mod chartex;
pub mod clip;
pub mod color;
pub mod docprops;
pub mod drawing;
pub mod error;
pub mod handles;
pub mod image;
pub mod notes;
pub mod ns;
pub mod opc;
pub mod rooms;
pub mod space;
pub mod subtitles;
pub mod svg;
pub mod table;
pub mod text;
pub mod theme;
pub mod units;
pub mod workbook;
pub mod xml;
pub mod zip;

pub use error::{Error, Limits, Result};
pub use opc::{Package, Part, Relationship, Relationships};
pub use units::Emu;
pub use xml::{Element, XmlWriter};
