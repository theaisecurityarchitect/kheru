//! Namespaces, relationship types and content types.

/// DrawingML main.
pub const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
/// Relationships as used in attributes such as `r:id`.
pub const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
/// DrawingML charts.
pub const C: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
/// DrawingML pictures.
pub const PIC: &str = "http://schemas.openxmlformats.org/drawingml/2006/picture";
/// PresentationML.
pub const P: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
/// WordprocessingML.
pub const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
/// SpreadsheetML.
pub const S: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
/// Markup compatibility.
pub const MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
/// Content types of a package.
pub const CONTENT_TYPES: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
/// Relationship parts of a package.
pub const RELATIONSHIPS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
/// Core properties.
pub const CP: &str = "http://schemas.openxmlformats.org/package/2006/metadata/core-properties";
/// Dublin Core elements.
pub const DC: &str = "http://purl.org/dc/elements/1.1/";
/// Dublin Core terms.
pub const DCTERMS: &str = "http://purl.org/dc/terms/";
/// XML Schema instance.
pub const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
/// Extended (application) properties.
pub const EP: &str = "http://schemas.openxmlformats.org/officeDocument/2006/extended-properties";
/// Office 2010 drawing extensions.
pub const A14: &str = "http://schemas.microsoft.com/office/drawing/2010/main";
/// SVG picture extension.
pub const ASVG: &str = "http://schemas.microsoft.com/office/drawing/2016/SVG/main";

/// Relationship types.
pub mod rel {
    const BASE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    macro_rules! rels {
        ($($(#[$doc:meta])* $name:ident = $tail:literal;)*) => {
            $($(#[$doc])* pub const $name: &str = concat!(
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships/", $tail);)*
        };
    }
    rels! {
        /// The main part of a package.
        OFFICE_DOCUMENT = "officeDocument";
        /// Application properties.
        EXTENDED_PROPERTIES = "extended-properties";
        /// A theme.
        THEME = "theme";
        /// A picture.
        IMAGE = "image";
        /// A chart.
        CHART = "chart";
        /// An embedded package, such as the workbook of a chart.
        PACKAGE = "package";
        /// A hyperlink.
        HYPERLINK = "hyperlink";
        /// A slide.
        SLIDE = "slide";
        /// A slide layout.
        SLIDE_LAYOUT = "slideLayout";
        /// A slide master.
        SLIDE_MASTER = "slideMaster";
        /// A notes slide.
        NOTES_SLIDE = "notesSlide";
        /// A notes master.
        NOTES_MASTER = "notesMaster";
        /// Presentation properties.
        PRES_PROPS = "presProps";
        /// View properties.
        VIEW_PROPS = "viewProps";
        /// Table styles.
        TABLE_STYLES = "tableStyles";
        /// A worksheet.
        WORKSHEET = "worksheet";
        /// Workbook styles.
        STYLES = "styles";
        /// Video.
        VIDEO = "video";
        /// Sound.
        AUDIO = "audio";
        /// Comments of a slide.
        COMMENTS = "comments";
        /// The authors of comments.
        COMMENT_AUTHORS = "commentAuthors";
        /// An embedded OLE object.
        OLE_OBJECT = "oleObject";
        /// What add-ins keep about a slide or a shape.
        TAGS = "tags";
    }
    /// A VBA project: macros.
    pub const VBA_PROJECT: &str =
        "http://schemas.microsoft.com/office/2006/relationships/vbaProject";
    /// Core properties.
    pub const CORE_PROPERTIES: &str =
        "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties";
    /// A thumbnail.
    pub const THUMBNAIL: &str =
        "http://schemas.openxmlformats.org/package/2006/relationships/metadata/thumbnail";
    /// Media embedded by Office 2010 and later.
    pub const MEDIA: &str = "http://schemas.microsoft.com/office/2007/relationships/media";
    /// Subtitles of a film.
    pub const TRACK: &str = "http://schemas.microsoft.com/office/2017/04/relationships/track";
    /// The style of a chart.
    pub const CHART_STYLE: &str =
        "http://schemas.microsoft.com/office/2011/relationships/chartStyle";
    /// The colours of a chart.
    pub const CHART_COLORS: &str =
        "http://schemas.microsoft.com/office/2011/relationships/chartColorStyle";
    #[allow(dead_code)]
    const _: &str = BASE;
}

/// Content types.
pub mod ct {
    /// Relationship parts.
    pub const RELS: &str = "application/vnd.openxmlformats-package.relationships+xml";
    /// XML without a more specific type.
    pub const XML: &str = "application/xml";
    /// Core properties.
    pub const CORE: &str = "application/vnd.openxmlformats-package.core-properties+xml";
    /// Application properties.
    pub const APP: &str = "application/vnd.openxmlformats-officedocument.extended-properties+xml";
    /// A theme.
    pub const THEME: &str = "application/vnd.openxmlformats-officedocument.theme+xml";
    /// A chart.
    pub const CHART: &str = "application/vnd.openxmlformats-officedocument.drawingml.chart+xml";
    /// Subtitles of a film, as WebVTT.
    pub const SUBTITLES: &str = "text/vtt";
    /// A workbook, also when embedded.
    pub const XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
    /// The main part of a workbook.
    pub const WORKBOOK: &str =
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml";
    /// A worksheet.
    pub const WORKSHEET: &str =
        "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml";
    /// Workbook styles.
    pub const SHEET_STYLES: &str =
        "application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml";
}
