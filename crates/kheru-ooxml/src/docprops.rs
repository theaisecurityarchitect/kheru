//! Document properties: title, author and the like.

use crate::ns;
use crate::xml::XmlWriter;

/// The core properties of a package.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CoreProps {
    /// The title.
    pub title: Option<String>,
    /// What the document is about.
    pub subject: Option<String>,
    /// The author or authors.
    pub creator: Option<String>,
    /// Keywords.
    pub keywords: Option<String>,
    /// A description.
    pub description: Option<String>,
    /// A category.
    pub category: Option<String>,
    /// The language as a tag such as `en-US`.
    pub language: Option<String>,
    /// When the document was created, as `2026-01-31T12:00:00Z`. Left out
    /// unless given, so that the same input gives the same file.
    pub created: Option<String>,
    /// When the document was last changed, in the same form.
    pub modified: Option<String>,
}

/// Whether `s` is a date and time as core properties store it:
/// `YYYY-MM-DDThh:mm:ssZ`.
pub fn is_w3c_datetime(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 20
        && b.iter().enumerate().all(|(i, c)| match i {
            4 | 7 => *c == b'-',
            10 => *c == b'T',
            13 | 16 => *c == b':',
            19 => *c == b'Z',
            _ => c.is_ascii_digit(),
        })
        && (1..=12).contains(&s[5..7].parse::<u8>().unwrap_or(0))
        && (1..=31).contains(&s[8..10].parse::<u8>().unwrap_or(0))
        && s[11..13].parse::<u8>().unwrap_or(99) < 24
        && s[14..16].parse::<u8>().unwrap_or(99) < 60
        && s[17..19].parse::<u8>().unwrap_or(99) < 60
}

impl CoreProps {
    /// The XML of the core properties part. Dates that are not in the
    /// required form are left out.
    pub fn to_xml(&self) -> String {
        let mut w = XmlWriter::document();
        w.start("cp:coreProperties")
            .attr("xmlns:cp", ns::CP)
            .attr("xmlns:dc", ns::DC)
            .attr("xmlns:dcterms", ns::DCTERMS)
            .attr("xmlns:xsi", ns::XSI);
        for (name, v) in [
            ("dc:title", &self.title),
            ("dc:subject", &self.subject),
            ("dc:creator", &self.creator),
            ("cp:keywords", &self.keywords),
            ("dc:description", &self.description),
            ("cp:category", &self.category),
            ("dc:language", &self.language),
        ] {
            if let Some(v) = v {
                w.text_elem(name, v);
            }
        }
        for (name, v) in [
            ("dcterms:created", &self.created),
            ("dcterms:modified", &self.modified),
        ] {
            if let Some(v) = v.as_deref().filter(|v| is_w3c_datetime(v)) {
                w.start(name)
                    .attr("xsi:type", "dcterms:W3CDTF")
                    .text(v)
                    .end();
            }
        }
        w.finish()
    }
}

/// The XML of a minimal application properties part.
pub fn app_xml(application: &str) -> String {
    let mut w = XmlWriter::document();
    w.start("Properties").attr("xmlns", ns::EP);
    w.text_elem("Application", application);
    w.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Limits;
    use crate::xml::parse;

    #[test]
    fn properties_are_written_and_bad_dates_left_out() {
        let p = CoreProps {
            title: Some("A <b> & c".into()),
            created: Some("2026-01-31T12:00:00Z".into()),
            modified: Some("yesterday".into()),
            ..CoreProps::default()
        };
        let root = parse(p.to_xml().as_bytes(), &Limits::default()).unwrap();
        assert_eq!(root.child(ns::DC, "title").unwrap().text(), "A <b> & c");
        assert_eq!(
            root.child(ns::DCTERMS, "created").unwrap().text(),
            "2026-01-31T12:00:00Z"
        );
        assert!(root.child(ns::DCTERMS, "modified").is_none());
        assert!(!is_w3c_datetime("2026-13-31T12:00:00Z"));
        assert!(!is_w3c_datetime("2026-01-31T12:00:00+"));
    }
}
