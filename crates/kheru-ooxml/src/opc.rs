//! Packages as the Open Packaging Conventions define them: named parts with
//! content types, and relationships between them, in a ZIP archive.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::OnceLock;

use crate::error::{Error, Limits, Result, limit};
use crate::ns;
use crate::xml::{self, Element, XmlWriter};
use crate::zip;

/// A part of a package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    /// The content type, for example `image/png`.
    pub content_type: String,
    /// The content.
    pub data: Vec<u8>,
}

/// A link from a part, or from the package, to a part or to something
/// outside the package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Relationship {
    /// The identifier, unique among the relationships of one source.
    pub id: String,
    /// The type, a URI.
    pub rel_type: String,
    /// The target as written: a path relative to the source, a path from the
    /// root of the package, or a URI if `external`.
    pub target: String,
    /// Whether the target lies outside the package.
    pub external: bool,
}

/// The relationships of one source.
#[derive(Debug, Clone, Default)]
pub struct Relationships {
    items: Vec<Relationship>,
    /// What is looked up when relationships are added, so that adding many
    /// stays quick. Built when needed and thrown away on other changes.
    index: Option<Index>,
    /// Where the relationship with each identifier stands, so that looking
    /// one up stays quick however many there are. Built when first asked.
    by_id: OnceLock<HashMap<String, usize>>,
}

/// The identifiers in use, and the identifier of each (type, target, external).
#[derive(Debug, Clone, Default)]
struct Index {
    ids: HashSet<String>,
    by_target: HashMap<(String, String, bool), String>,
    next: usize,
}

impl PartialEq for Relationships {
    fn eq(&self, other: &Self) -> bool {
        self.items == other.items
    }
}

impl Eq for Relationships {}

impl Relationships {
    /// All relationships in their order.
    pub fn iter(&self) -> impl Iterator<Item = &Relationship> {
        self.items.iter()
    }

    /// How many there are.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// The relationship with this identifier.
    pub fn get(&self, id: &str) -> Option<&Relationship> {
        let by_id = self.by_id.get_or_init(|| {
            let mut map = HashMap::with_capacity(self.items.len());
            for (at, r) in self.items.iter().enumerate() {
                // The first of several with the same identifier is the one found.
                map.entry(r.id.clone()).or_insert(at);
            }
            map
        });
        by_id.get(id).and_then(|at| self.items.get(*at))
    }

    /// The relationships of a type.
    pub fn by_type<'a>(&'a self, rel_type: &'a str) -> impl Iterator<Item = &'a Relationship> {
        self.items.iter().filter(move |r| r.rel_type == rel_type)
    }

    fn index(&mut self) -> &mut Index {
        let items = &self.items;
        self.index.get_or_insert_with(|| {
            let mut index = Index {
                next: items.len() + 1,
                ..Index::default()
            };
            for r in items {
                index.ids.insert(r.id.clone());
                // The first of several with the same target is the one found.
                index
                    .by_target
                    .entry((r.rel_type.clone(), r.target.clone(), r.external))
                    .or_insert_with(|| r.id.clone());
            }
            index
        })
    }

    /// Adds a relationship and returns its new identifier.
    pub fn add(&mut self, rel_type: &str, target: &str, external: bool) -> String {
        let index = self.index();
        let id = loop {
            let id = format!("rId{}", index.next);
            index.next += 1;
            if index.ids.insert(id.clone()) {
                break id;
            }
        };
        index
            .by_target
            .entry((rel_type.to_owned(), target.to_owned(), external))
            .or_insert_with(|| id.clone());
        if let Some(by_id) = self.by_id.get_mut() {
            by_id.insert(id.clone(), self.items.len());
        }
        self.items.push(Relationship {
            id: id.clone(),
            rel_type: rel_type.to_owned(),
            target: target.to_owned(),
            external,
        });
        id
    }

    /// Returns the identifier of the relationship with this type and target,
    /// adding it if it is not there.
    pub fn ensure(&mut self, rel_type: &str, target: &str, external: bool) -> String {
        let key = (rel_type.to_owned(), target.to_owned(), external);
        match self.index().by_target.get(&key) {
            Some(id) => id.clone(),
            None => self.add(rel_type, target, external),
        }
    }

    /// Removes a relationship.
    pub fn remove(&mut self, id: &str) -> Option<Relationship> {
        let at = self.items.iter().position(|r| r.id == id)?;
        self.index = None;
        self.by_id = OnceLock::new();
        Some(self.items.remove(at))
    }

    /// Keeps only the relationships for which `keep` says yes.
    pub fn retain(&mut self, keep: impl FnMut(&Relationship) -> bool) {
        self.index = None;
        self.by_id = OnceLock::new();
        self.items.retain(keep);
    }

    /// Changes the relationships in place.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut Relationship> {
        self.index = None;
        self.by_id = OnceLock::new();
        self.items.iter_mut()
    }

    fn to_xml(&self) -> String {
        let mut w = XmlWriter::document();
        w.start("Relationships").attr("xmlns", ns::RELATIONSHIPS);
        for r in &self.items {
            w.start("Relationship")
                .attr("Id", &r.id)
                .attr("Type", &r.rel_type)
                .attr("Target", &r.target);
            if r.external {
                w.attr("TargetMode", "External");
            }
            w.end();
        }
        w.finish()
    }

    fn parse(data: &[u8], limits: &Limits) -> Result<Self> {
        let root = xml::parse(data, limits)?;
        if !root.is(ns::RELATIONSHIPS, "Relationships") {
            return Err(Error::Package(
                "a relationship part has the wrong root element".into(),
            ));
        }
        let mut out = Self::default();
        let mut seen = HashSet::new();
        for el in root.children_named(ns::RELATIONSHIPS, "Relationship") {
            let (Some(id), Some(rel_type), Some(target)) =
                (el.attr("Id"), el.attr("Type"), el.attr("Target"))
            else {
                return Err(Error::Package(
                    "a relationship lacks Id, Type or Target".into(),
                ));
            };
            if out.items.len() >= limits.max_relationships {
                return Err(limit(
                    "relationships of one part",
                    limits.max_relationships as u64,
                ));
            }
            if !seen.insert(id) {
                return Err(Error::Package(format!(
                    "the relationship {id:?} appears twice"
                )));
            }
            out.items.push(Relationship {
                id: id.to_owned(),
                rel_type: rel_type.to_owned(),
                target: target.to_owned(),
                external: el.attr("TargetMode") == Some("External"),
            });
        }
        Ok(out)
    }
}

/// The name of the package itself as a source of relationships.
pub const ROOT: &str = "/";

const CONTENT_TYPES_NAME: &str = "[Content_Types].xml";

/// Content types that are declared once for a file extension.
const DEFAULTS: &[(&str, &str)] = &[
    ("rels", ns::ct::RELS),
    ("xml", ns::ct::XML),
    ("png", "image/png"),
    ("jpeg", "image/jpeg"),
    ("jpg", "image/jpeg"),
    ("gif", "image/gif"),
    ("bmp", "image/bmp"),
    ("tiff", "image/tiff"),
    ("tif", "image/tiff"),
    ("svg", "image/svg+xml"),
    ("emf", "image/x-emf"),
    ("wmf", "image/x-wmf"),
    ("xlsx", ns::ct::XLSX),
    ("mp4", "video/mp4"),
    ("m4v", "video/mp4"),
    ("mov", "video/quicktime"),
    ("mp3", "audio/mpeg"),
    ("m4a", "audio/mp4"),
    ("wav", "audio/wav"),
    ("vtt", ns::ct::SUBTITLES),
];

fn extension(name: &str) -> String {
    let file = name.rsplit('/').next().unwrap_or(name);
    file.rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default()
}

fn default_type(ext: &str) -> Option<&'static str> {
    DEFAULTS.iter().find(|(e, _)| *e == ext).map(|(_, t)| *t)
}

/// Whether `name` can name a part: `/`, then safe segments.
fn check_name(name: &str) -> Result<()> {
    let ok = name.len() <= 1024
        && name.strip_prefix('/').is_some_and(|rest| {
            !rest.is_empty()
                && !rest.contains('\\')
                && !rest.chars().any(|c| c.is_control() || c == '?' || c == '#')
                && rest
                    .split('/')
                    .all(|s| !s.is_empty() && s != "." && s != ".." && !s.ends_with('.'))
        });
    if ok {
        Ok(())
    } else {
        Err(Error::Invalid(format!(
            "{name:?} cannot be the name of a part"
        )))
    }
}

/// The name of the part that holds the relationships of `source`.
pub fn rels_name(source: &str) -> String {
    match source.rsplit_once('/') {
        Some((dir, file)) if !file.is_empty() => format!("{dir}/_rels/{file}.rels"),
        _ => "/_rels/.rels".to_owned(),
    }
}

/// The source a relationship part belongs to, if `name` names one.
fn rels_source(name: &str) -> Option<String> {
    let (dir, file) = name.rsplit_once('/')?;
    let parent = dir.strip_suffix("/_rels")?;
    let file = file.strip_suffix(".rels")?;
    if file.is_empty() {
        return parent.is_empty().then(|| ROOT.to_owned());
    }
    Some(format!("{parent}/{file}"))
}

/// Turns the target of an internal relationship into the name of a part.
/// Returns `None` if the target leaves the package.
pub fn resolve(source: &str, target: &str) -> Option<String> {
    let target = target.split(['#', '?']).next().unwrap_or(target);
    let mut segs: Vec<&str> = Vec::new();
    if !target.starts_with('/') {
        let dir = source.rsplit_once('/').map_or("", |(d, _)| d);
        segs.extend(dir.split('/').filter(|s| !s.is_empty()));
    }
    for seg in target.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                segs.pop()?;
            }
            s => segs.push(s),
        }
    }
    if segs.is_empty() {
        return None;
    }
    Some(format!("/{}", segs.join("/")))
}

/// The path from the folder of `source` to the part `target`.
pub fn relative(source: &str, target: &str) -> String {
    let dir: Vec<&str> = source
        .rsplit_once('/')
        .map_or("", |(d, _)| d)
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();
    let to: Vec<&str> = target.split('/').filter(|s| !s.is_empty()).collect();
    let file_at = to.len().saturating_sub(1);
    let common = dir
        .iter()
        .zip(&to[..file_at])
        .take_while(|(a, b)| a == b)
        .count();
    let mut out: Vec<&str> = vec![".."; dir.len() - common];
    out.extend(&to[common..]);
    out.join("/")
}

/// A package: parts by name, and relationships by source.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Package {
    parts: BTreeMap<String, Part>,
    rels: BTreeMap<String, Relationships>,
    /// Lower-case names to the names as stored: part names compare without
    /// regard to case.
    folded: BTreeMap<String, String>,
}

impl Package {
    /// An empty package.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a part, or replaces the part of that name.
    pub fn put(&mut self, name: &str, content_type: &str, data: Vec<u8>) -> Result<()> {
        check_name(name)?;
        if rels_source(name).is_some() || name[1..].eq_ignore_ascii_case(CONTENT_TYPES_NAME) {
            return Err(Error::Invalid(format!(
                "{name:?} is reserved by the package"
            )));
        }
        let name = self.stored_name(name).unwrap_or(name).to_owned();
        self.folded.insert(name.to_ascii_lowercase(), name.clone());
        self.parts.insert(
            name,
            Part {
                content_type: content_type.to_owned(),
                data,
            },
        );
        Ok(())
    }

    /// Adds or replaces a part that holds XML.
    pub fn put_xml(&mut self, name: &str, content_type: &str, xml: String) -> Result<()> {
        self.put(name, content_type, xml.into_bytes())
    }

    /// The name under which a part is stored, whatever the case of `name`.
    pub fn stored_name(&self, name: &str) -> Option<&str> {
        if let Some((k, _)) = self.parts.get_key_value(name) {
            return Some(k);
        }
        self.folded
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }

    /// The part of this name.
    pub fn get(&self, name: &str) -> Option<&Part> {
        self.parts.get(self.stored_name(name)?)
    }

    /// The part of this name, to change it.
    pub fn get_mut(&mut self, name: &str) -> Option<&mut Part> {
        let name = self.stored_name(name)?.to_owned();
        self.parts.get_mut(&name)
    }

    /// Whether there is a part of this name.
    pub fn contains(&self, name: &str) -> bool {
        self.stored_name(name).is_some()
    }

    /// Removes a part and its relationships. Relationships that point to it
    /// stay; removing those is up to the caller.
    pub fn remove(&mut self, name: &str) -> Option<Part> {
        let name = self.stored_name(name)?.to_owned();
        self.folded.remove(&name.to_ascii_lowercase());
        self.rels.remove(&name);
        self.parts.remove(&name)
    }

    /// The names of all parts, sorted.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.parts.keys().map(String::as_str)
    }

    /// All parts with their names, sorted by name.
    pub fn parts(&self) -> impl Iterator<Item = (&str, &Part)> {
        self.parts.iter().map(|(k, v)| (k.as_str(), v))
    }

    /// How many parts there are.
    pub fn len(&self) -> usize {
        self.parts.len()
    }

    /// Whether there are no parts.
    pub fn is_empty(&self) -> bool {
        self.parts.is_empty()
    }

    /// A name `{prefix}{n}{suffix}` that is free. It is the first free one,
    /// counting from 1, when the numbers in use have no gaps; with gaps it
    /// may be a later one. Looking for it takes few steps however many
    /// parts there are.
    pub fn free_name(&self, prefix: &str, suffix: &str) -> String {
        let taken = |n: usize| self.contains(&format!("{prefix}{n}{suffix}"));
        if !taken(1) {
            return format!("{prefix}1{suffix}");
        }
        // Find a free number by doubling, then the border between taken and
        // free by halving: `low` is always taken, `high` always free.
        let (mut low, mut high) = (1usize, 2usize);
        while taken(high) {
            if high > self.parts.len() {
                // Names with numbers far apart, as only a made-up file has
                // them. There are fewer parts than the numbers looked at
                // now, so one of them is free.
                let free = (high + 1..=high + self.parts.len() + 1)
                    .find(|n| !taken(*n))
                    .unwrap_or(high + self.parts.len() + 2);
                return format!("{prefix}{free}{suffix}");
            }
            low = high;
            high *= 2;
        }
        while high - low > 1 {
            let mid = low + (high - low) / 2;
            if taken(mid) {
                low = mid;
            } else {
                high = mid;
            }
        }
        format!("{prefix}{high}{suffix}")
    }

    fn source_key(&self, source: &str) -> String {
        if source == ROOT {
            ROOT.to_owned()
        } else {
            self.stored_name(source).unwrap_or(source).to_owned()
        }
    }

    /// The relationships of a part, or of the package for [`ROOT`].
    pub fn rels(&self, source: &str) -> Option<&Relationships> {
        self.rels.get(&self.source_key(source))
    }

    /// The relationships of a part or of the package, to change them.
    pub fn rels_mut(&mut self, source: &str) -> &mut Relationships {
        let key = self.source_key(source);
        self.rels.entry(key).or_default()
    }

    /// Relates `source` to the part `target` and returns the identifier.
    /// A relationship of the same type to the same part is reused.
    pub fn relate(&mut self, source: &str, rel_type: &str, target: &str) -> String {
        let path = relative(source, target);
        self.rels_mut(source).ensure(rel_type, &path, false)
    }

    /// Relates `source` to something outside the package, such as the
    /// address of a hyperlink, and returns the identifier.
    pub fn relate_external(&mut self, source: &str, rel_type: &str, uri: &str) -> String {
        self.rels_mut(source).ensure(rel_type, uri, true)
    }

    /// The name of the part a relationship of `source` points to. `None` for
    /// external targets, unknown identifiers and targets outside the package.
    pub fn target(&self, source: &str, id: &str) -> Option<String> {
        let r = self.rels(source)?.get(id)?;
        if r.external {
            return None;
        }
        let name = resolve(source, &r.target)?;
        Some(self.stored_name(&name).map_or(name.clone(), str::to_owned))
    }

    /// The parts `source` is related to by relationships of a type.
    pub fn targets_by_type(&self, source: &str, rel_type: &str) -> Vec<String> {
        let Some(rels) = self.rels(source) else {
            return Vec::new();
        };
        rels.by_type(rel_type)
            .filter(|r| !r.external)
            .filter_map(|r| resolve(source, &r.target))
            .map(|n| self.stored_name(&n).map_or(n.clone(), str::to_owned))
            .collect()
    }

    /// Parses a part as XML.
    pub fn xml(&self, name: &str, limits: &Limits) -> Result<Element> {
        match self.get(name) {
            Some(part) => xml::parse(&part.data, limits),
            None => Err(Error::Package(format!("the part {name} is missing"))),
        }
    }

    /// Reads a package from the bytes of a ZIP archive.
    pub fn read(bytes: &[u8], limits: &Limits) -> Result<Self> {
        let entries = zip::read(bytes, limits)?;
        let mut defaults: BTreeMap<String, String> = BTreeMap::new();
        let mut overrides: BTreeMap<String, String> = BTreeMap::new();
        let Some(types) = entries
            .iter()
            .find(|e| e.name.eq_ignore_ascii_case(CONTENT_TYPES_NAME))
        else {
            return Err(Error::Package("[Content_Types].xml is missing".into()));
        };
        let root = xml::parse(&types.data, limits)?;
        if !root.is(ns::CONTENT_TYPES, "Types") {
            return Err(Error::Package(
                "[Content_Types].xml has the wrong root element".into(),
            ));
        }
        for el in root.elements() {
            let Some(ct) = el.attr("ContentType") else {
                continue;
            };
            if el.is(ns::CONTENT_TYPES, "Default")
                && let Some(ext) = el.attr("Extension")
            {
                defaults.insert(ext.to_ascii_lowercase(), ct.to_owned());
            } else if el.is(ns::CONTENT_TYPES, "Override")
                && let Some(name) = el.attr("PartName")
            {
                overrides.insert(name.to_ascii_lowercase(), ct.to_owned());
            }
        }

        let mut pkg = Self::new();
        let mut rel_parts = Vec::new();
        for entry in entries {
            if entry.name.eq_ignore_ascii_case(CONTENT_TYPES_NAME) {
                continue;
            }
            let name = format!("/{}", entry.name);
            if let Some(source) = rels_source(&name) {
                rel_parts.push((source, entry.data));
                continue;
            }
            if check_name(&name).is_err() {
                return Err(Error::Package(format!(
                    "{name:?} cannot be the name of a part"
                )));
            }
            let ext = extension(&name);
            let content_type = overrides
                .get(&name.to_ascii_lowercase())
                .or_else(|| defaults.get(&ext))
                .map(String::as_str)
                .or_else(|| default_type(&ext))
                .unwrap_or("application/octet-stream")
                .to_owned();
            pkg.folded.insert(name.to_ascii_lowercase(), name.clone());
            pkg.parts.insert(
                name,
                Part {
                    content_type,
                    data: entry.data,
                },
            );
        }
        for (source, data) in rel_parts {
            // Relationships of a part that is not there are dropped.
            let key = if source == ROOT {
                ROOT.to_owned()
            } else {
                match pkg.stored_name(&source) {
                    Some(n) => n.to_owned(),
                    None => continue,
                }
            };
            pkg.rels.insert(key, Relationships::parse(&data, limits)?);
        }
        Ok(pkg)
    }

    /// Writes the package as a ZIP archive. The same package gives the same
    /// bytes.
    pub fn write(&self) -> Result<Vec<u8>> {
        let mut used_defaults: BTreeMap<&str, &str> = BTreeMap::new();
        used_defaults.insert("rels", ns::ct::RELS);
        used_defaults.insert("xml", ns::ct::XML);
        let mut overrides: Vec<(&str, &str)> = Vec::new();
        let exts: Vec<String> = self.parts.keys().map(|n| extension(n)).collect();
        for ((name, part), ext) in self.parts.iter().zip(&exts) {
            match DEFAULTS.iter().find(|(e, _)| e == ext) {
                Some((e, t)) if *t == part.content_type => {
                    used_defaults.insert(e, t);
                }
                _ => overrides.push((name, &part.content_type)),
            }
        }
        let mut w = XmlWriter::document();
        w.start("Types").attr("xmlns", ns::CONTENT_TYPES);
        for (ext, ct) in &used_defaults {
            w.start("Default")
                .attr("Extension", ext)
                .attr("ContentType", ct)
                .end();
        }
        for (name, ct) in &overrides {
            w.start("Override")
                .attr("PartName", name)
                .attr("ContentType", ct)
                .end();
        }
        let types = w.finish();

        let mut out = zip::Writer::new();
        out.add(CONTENT_TYPES_NAME, types.as_bytes())?;
        if let Some(rels) = self.rels.get(ROOT) {
            out.add("_rels/.rels", rels.to_xml().as_bytes())?;
        }
        for (name, part) in &self.parts {
            out.add(&name[1..], &part.data)?;
            if let Some(rels) = self.rels.get(name).filter(|r| !r.is_empty()) {
                out.add(&rels_name(name)[1..], rels.to_xml().as_bytes())?;
            }
        }
        out.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_relationship_parts() {
        assert_eq!(rels_name("/"), "/_rels/.rels");
        assert_eq!(
            rels_name("/ppt/slides/slide1.xml"),
            "/ppt/slides/_rels/slide1.xml.rels"
        );
        assert_eq!(rels_source("/_rels/.rels").as_deref(), Some("/"));
        assert_eq!(
            rels_source("/ppt/slides/_rels/slide1.xml.rels").as_deref(),
            Some("/ppt/slides/slide1.xml")
        );
        assert_eq!(rels_source("/_rels/a.xml.rels").as_deref(), Some("/a.xml"));
        assert_eq!(rels_source("/ppt/slides/slide1.xml"), None);
        assert_eq!(rels_source("/ppt/_rels/.rels"), None);
    }

    #[test]
    fn targets_resolve_and_stay_inside() {
        let s = "/ppt/slides/slide1.xml";
        assert_eq!(
            resolve(s, "../media/image1.png").as_deref(),
            Some("/ppt/media/image1.png")
        );
        assert_eq!(
            resolve(s, "/docProps/app.xml").as_deref(),
            Some("/docProps/app.xml")
        );
        assert_eq!(
            resolve("/", "ppt/presentation.xml").as_deref(),
            Some("/ppt/presentation.xml")
        );
        assert_eq!(resolve(s, "../../../etc/passwd"), None);
        assert_eq!(
            resolve(s, "slide2.xml#x").as_deref(),
            Some("/ppt/slides/slide2.xml")
        );
        assert_eq!(relative(s, "/ppt/media/image1.png"), "../media/image1.png");
        assert_eq!(relative(s, "/ppt/slides/slide2.xml"), "slide2.xml");
        assert_eq!(
            relative("/", "/ppt/presentation.xml"),
            "ppt/presentation.xml"
        );
        assert_eq!(relative("/a/b/c.xml", "/x/y.xml"), "../../x/y.xml");
    }

    #[test]
    fn a_package_survives_writing_and_reading() {
        let mut p = Package::new();
        p.put_xml("/doc/main.xml", "application/x-main+xml", "<a/>".into())
            .unwrap();
        p.put("/doc/media/image1.png", "image/png", vec![1, 2, 3])
            .unwrap();
        p.put("/doc/media/odd.png", "image/odd", vec![4]).unwrap();
        p.relate(ROOT, ns::rel::OFFICE_DOCUMENT, "/doc/main.xml");
        let id = p.relate("/doc/main.xml", ns::rel::IMAGE, "/doc/media/image1.png");
        assert_eq!(
            p.relate("/doc/main.xml", ns::rel::IMAGE, "/doc/media/image1.png"),
            id
        );
        let link = p.relate_external(
            "/doc/main.xml",
            ns::rel::HYPERLINK,
            "https://example.com/?a=1&b=2",
        );
        let bytes = p.write().unwrap();
        assert_eq!(bytes, p.write().unwrap());
        let q = Package::read(&bytes, &Limits::default()).unwrap();
        assert_eq!(p, q);
        assert_eq!(
            q.target("/doc/main.xml", &id).as_deref(),
            Some("/doc/media/image1.png")
        );
        assert_eq!(q.target("/doc/main.xml", &link), None);
        assert_eq!(
            q.get("/DOC/Main.xml").unwrap().content_type,
            "application/x-main+xml"
        );
        assert_eq!(
            q.get("/doc/media/odd.png").unwrap().content_type,
            "image/odd"
        );
        assert_eq!(
            q.targets_by_type(ROOT, ns::rel::OFFICE_DOCUMENT),
            ["/doc/main.xml"]
        );
    }

    #[test]
    fn reserved_and_unsafe_names_are_refused() {
        let mut p = Package::new();
        for bad in [
            "a.xml",
            "/",
            "/a/../b",
            "/_rels/.rels",
            "/x/_rels/y.rels",
            "/[Content_Types].xml",
            "/a?b",
            "/a.",
        ] {
            assert!(p.put(bad, "x/y", vec![]).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_package_without_content_types_is_refused() {
        let mut w = zip::Writer::new();
        w.add("a.xml", b"<a/>").unwrap();
        let bytes = w.finish().unwrap();
        assert!(matches!(
            Package::read(&bytes, &Limits::default()),
            Err(Error::Package(_))
        ));
    }

    #[test]
    fn a_free_name_is_found_among_numbers_far_apart() {
        // Powers of two up to the largest number there is: doubling alone
        // would never leave them.
        let mut pkg = Package::new();
        let mut n: usize = 1;
        loop {
            pkg.put(&format!("/s/slide{n}.xml"), "text/xml", Vec::new())
                .unwrap();
            match n.checked_mul(2) {
                Some(next) => n = next,
                None => break,
            }
        }
        pkg.put(
            &format!("/s/slide{}.xml", usize::MAX),
            "text/xml",
            Vec::new(),
        )
        .unwrap();
        let name = pkg.free_name("/s/slide", ".xml");
        assert!(!pkg.contains(&name), "{name}");
    }

    #[test]
    fn a_relationship_is_found_by_its_identifier_after_every_change() {
        let mut rels = Relationships::default();
        let a = rels.add("t", "a", false);
        assert_eq!(rels.get(&a).map(|r| r.target.as_str()), Some("a"));
        let b = rels.add("t", "b", false);
        assert_eq!(rels.get(&b).map(|r| r.target.as_str()), Some("b"));
        rels.remove(&a);
        assert!(rels.get(&a).is_none());
        assert_eq!(rels.get(&b).map(|r| r.target.as_str()), Some("b"));
        rels.retain(|r| r.target != "b");
        assert!(rels.get(&b).is_none());
        let c = rels.add("t", "c", false);
        for r in rels.iter_mut() {
            r.id = "other".into();
        }
        assert!(rels.get(&c).is_none());
        assert_eq!(rels.get("other").map(|r| r.target.as_str()), Some("c"));
    }

    #[test]
    fn free_names_and_ids_are_free_whatever_is_there() {
        let mut pkg = Package::new();
        assert_eq!(pkg.free_name("/a/part", ".xml"), "/a/part1.xml");
        for n in [1, 2, 3, 5, 9] {
            pkg.put(&format!("/a/part{n}.xml"), "text/xml", Vec::new())
                .unwrap();
        }
        let name = pkg.free_name("/a/part", ".xml");
        assert!(!pkg.contains(&name), "{name}");
        for _ in 0..40 {
            let name = pkg.free_name("/a/part", ".xml");
            assert!(!pkg.contains(&name), "{name}");
            pkg.put(&name, "text/xml", Vec::new()).unwrap();
        }

        // Identifiers stay unique when relationships are removed, changed
        // and added in turn, and the same target is found again.
        let mut rels = Relationships::default();
        let a = rels.add("t", "a", false);
        let b = rels.add("t", "b", false);
        assert_eq!(rels.ensure("t", "a", false), a);
        rels.remove(&a);
        let again = rels.ensure("t", "a", false);
        assert_ne!(again, b);
        if let Some(r) = rels.iter_mut().next() {
            r.id = "rId7".into();
        }
        for i in 0..20 {
            rels.add("t", &format!("x{i}"), true);
        }
        let mut ids: Vec<&str> = rels.iter().map(|r| r.id.as_str()).collect();
        let all = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), all);
        assert_eq!(
            rels.ensure("t", "x3", true),
            rels.iter().find(|r| r.target == "x3").unwrap().id
        );
    }

    #[test]
    fn too_many_relationships_are_refused() {
        let mut p = Package::new();
        p.put_xml("/a.xml", "x/y", "<a/>".into()).unwrap();
        for i in 0..5 {
            p.rels_mut("/a.xml")
                .add(ns::rel::IMAGE, &format!("i{i}.png"), false);
        }
        let bytes = p.write().unwrap();
        let limits = Limits {
            max_relationships: 4,
            ..Limits::default()
        };
        assert!(matches!(
            Package::read(&bytes, &limits),
            Err(Error::Limit { .. })
        ));
    }
}
