//! The timeline of a slide, written the way PowerPoint writes it.
//!
//! What plays is settled in [`crate::motion`]; here it is put in order,
//! clicks first, then moments within a click, then effects within a moment.

use kheru_ooxml::ns;
use kheru_ooxml::xml::XmlWriter;

use crate::media::Play;
use kheru_ooxml::color::Color;

use crate::motion::{
    Afterwards, By, Edge, Effect, EffectKind, NS_P14, Part, Sounds, Start, Unit, follow, parts,
    share,
};
use crate::rare::{Step, What, recipe};
use crate::scene::{Shape, ShapeKind};

/// What an effect acts on: a shape, or one paragraph of it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Target {
    shape: u32,
    part: Part,
    /// Whether the points of a chart come category by category.
    by_category: bool,
}

impl Target {
    fn all(shape: u32) -> Self {
        Self {
            shape,
            part: Part::All,
            by_category: false,
        }
    }
}

/// One entry of the timeline.
struct Item<'a> {
    target: Target,
    effect: &'a Effect,
    start: Start,
    /// The number that ties the entry to the build list, for shapes that
    /// have one.
    group: Option<u32>,
    /// How long it keeps the slide busy, in thousandths of a second.
    length: u64,
}

/// A start or end value of a property.
#[derive(Clone, Copy)]
enum Val<'a> {
    Text(&'a str),
    Number(f64),
    /// A value that follows a formula from here to the next one.
    Formula(f64, &'a str),
}

/// How a property runs.
#[derive(Clone, Copy, Default)]
struct Pace<'a> {
    /// How long it takes, in thousandths of a second.
    dur: u32,
    /// When it starts; `None` for at once.
    at: Option<u32>,
    /// Which share of the time it gathers speed, in thousandths of a percent.
    accel: u32,
    /// Which share of the time it slows down.
    decel: u32,
    /// Whether the last value stays.
    hold: bool,
    /// Whether it runs back.
    back: bool,
    /// The curve the time follows.
    curve: &'a str,
    /// Whether it adds to what else runs.
    sum: bool,
    /// Whether it counts as PowerPoint does.
    ppt: bool,
}

impl Pace<'_> {
    fn of(dur: u32) -> Self {
        Self {
            dur: dur.max(1),
            ..Self::default()
        }
    }
}

/// How a thing that bounces slows down on its way up and gathers speed on
/// its way down.
const BOUNCE: &str =
    "0, 0; 0.125,0.2665; 0.25,0.4; 0.375,0.465; 0.5,0.5;  0.625,0.535; 0.75,0.6; 0.875,0.7335; 1,1";

/// The width of a shape that turns about its standing axis once and a
/// quarter, from full width to none.
const TURN_AWAY: [(u32, &str); 21] = [
    (0, "ppt_w"),
    (5_000, "0.92*ppt_w"),
    (10_000, "0.71*ppt_w"),
    (15_000, "0.38*ppt_w"),
    (20_000, "0"),
    (25_000, "-0.38*ppt_w"),
    (30_000, "-0.71*ppt_w"),
    (35_000, "-0.92*ppt_w"),
    (40_000, "-ppt_w"),
    (45_000, "-0.92*ppt_w"),
    (50_000, "-0.71*ppt_w"),
    (55_000, "-0.38*ppt_w"),
    (60_000, "0"),
    (65_000, "0.38*ppt_w"),
    (70_000, "0.71*ppt_w"),
    (75_000, "0.92*ppt_w"),
    (80_000, "ppt_w"),
    (85_000, "0.92*ppt_w"),
    (90_000, "0.71*ppt_w"),
    (95_000, "0.38*ppt_w"),
    (100_000, "0"),
];

/// What starts effects of their own: a click on a shape, or a bookmark of a
/// sound or a film.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct On<'a>(u32, Option<&'a str>);

/// Writes the pieces of the timeline and numbers its nodes.
struct Timeline<'w> {
    w: &'w mut XmlWriter,
    next: u32,
    /// The relationships to the sounds that effects start.
    sounds: &'w Sounds,
}

impl Timeline<'_> {
    fn id(&mut self) -> u32 {
        self.next += 1;
        self.next
    }

    fn target(&mut self, t: Target) {
        self.w.start("p:tgtEl");
        self.w.start("p:spTgt").attr("spid", t.shape);
        match t.part {
            Part::All => {}
            Part::Back => {
                self.w.start("p:bg").end();
            }
            Part::Para(p) => {
                self.w.start("p:txEl");
                self.w.start("p:pRg").attr("st", p).attr("end", p).end();
                self.w.end();
            }
            Part::Axes => self.chart_part(-3, -3, "gridLegend"),
            Part::Series(s) => self.chart_part(s.into(), -3, "series"),
            Part::Category(c) => self.chart_part(-3, c.into(), "category"),
            // The same point is named another way by each of the two orders.
            Part::Point(s, c) => {
                let step = if t.by_category {
                    "ptInCategory"
                } else {
                    "ptInSeries"
                };
                self.chart_part(s.into(), c.into(), step);
            }
        }
        self.w.end();
        self.w.end();
    }

    fn chart_part(&mut self, series: i64, category: i64, step: &str) {
        self.w.start("p:graphicEl");
        self.w
            .start("a:chart")
            .attr("seriesIdx", series)
            .attr("categoryIdx", category)
            .attr("bldStep", step)
            .end();
        self.w.end();
    }

    fn attr_names(&mut self, names: &[&str]) {
        self.w.start("p:attrNameLst");
        for n in names {
            self.w.text_elem("p:attrName", n);
        }
        self.w.end();
    }

    fn delay(&mut self, ms: u32) {
        self.w.start("p:stCondLst");
        self.w.start("p:cond").attr("delay", ms).end();
        self.w.end();
    }

    /// Tells a sound or a film what to do.
    fn call(&mut self, shape: u32, what: &str, millis: u32) {
        let id = self.id();
        self.w.start("p:cmd").attr("type", "call").attr("cmd", what);
        self.w.start("p:cBhvr");
        self.w
            .start("p:cTn")
            .attr("id", id)
            .attr("dur", millis.max(1))
            .attr("fill", "hold")
            .end();
        self.target(Target::all(shape));
        self.w.end();
        self.w.end();
    }

    /// A moment at which a click on a shape counts, or a bookmark of it.
    fn on_click(&mut self, list: &str, on: On) {
        self.w.start(list);
        self.w.start("p:cond");
        match on {
            On(shape, None) => {
                self.w.attr("evt", "onClick").attr("delay", 0);
                self.target(Target::all(shape));
            }
            On(shape, Some(name)) => {
                self.w.attr("evt", "onMediaBookmark").attr("delay", 0);
                self.w.start("p:tgtEl");
                self.w
                    .start("p14:bmkTgt")
                    .attr("spid", shape)
                    .attr("bmkName", name)
                    .end();
                self.w.end();
            }
        }
        self.w.end();
        self.w.end();
    }

    /// Begins what plays by clicks on a shape. The list of the clicks
    /// follows, then [`Self::end_pressed`].
    fn start_pressed(&mut self, on: On) {
        let id = self.id();
        self.w
            .start("p:seq")
            .attr("concurrent", 1)
            .attr("nextAc", "seek");
        self.w
            .start("p:cTn")
            .attr("id", id)
            .attr("restart", "whenNotActive")
            .attr("fill", "hold")
            .attr("evtFilter", "cancelBubble")
            .attr("nodeType", "interactiveSeq");
        self.on_click("p:stCondLst", on);
        self.w
            .start("p:endSync")
            .attr("evt", "end")
            .attr("delay", 0);
        self.w.start("p:rtn").attr("val", "all").end();
        self.w.end();
        self.w.start("p:childTnLst");
    }

    fn end_pressed(&mut self, on: On) {
        self.w.end();
        self.w.end();
        self.on_click("p:nextCondLst", on);
        self.w.end();
    }

    /// Everything one click starts. `wait` is what the click waits for:
    /// nothing, or the next one. With `by_itself` it starts with the slide.
    fn click(&mut self, click: &[Vec<&Item>], wait: &str, by_itself: bool) {
        let id = self.id();
        self.w.start("p:par");
        self.w.start("p:cTn").attr("id", id).attr("fill", "hold");
        self.w.start("p:stCondLst");
        self.w.start("p:cond").attr("delay", wait).end();
        if by_itself {
            self.w
                .start("p:cond")
                .attr("evt", "onBegin")
                .attr("delay", 0);
            self.w.start("p:tn").attr("val", 2).end();
            self.w.end();
        }
        self.w.end();
        self.w.start("p:childTnLst");
        let mut at: u64 = 0;
        for moment in click {
            let id = self.id();
            self.w.start("p:par");
            self.w.start("p:cTn").attr("id", id).attr("fill", "hold");
            self.w.start("p:stCondLst");
            // A thousand effects of an hour each still fit the file's 32
            // bits of thousandths of a second.
            self.w
                .start("p:cond")
                .attr("delay", at.min(u64::from(u32::MAX)))
                .end();
            self.w.end();
            self.w.start("p:childTnLst");
            for (n, item) in moment.iter().enumerate() {
                self.item(item, n == 0);
            }
            self.w.end();
            self.w.end();
            self.w.end();
            at += moment.iter().map(|i| i.length).max().unwrap_or(0);
        }
        self.w.end();
        self.w.end();
        self.w.end();
    }

    /// One effect on one part of a shape.
    fn item(&mut self, item: &Item, first: bool) {
        let e = item.effect;
        let (preset_id, class, subtype) = preset(e);
        let id = self.id();
        self.w.start("p:par");
        self.w
            .start("p:cTn")
            .attr("id", id)
            .attr("presetID", preset_id)
            .attr("presetClass", class)
            .attr("presetSubtype", subtype);
        if e.repeat > 1 {
            self.w.attr("repeatCount", u64::from(e.repeat) * 1000);
        }
        let (accel, decel) = match e.kind {
            EffectKind::Move => (50_000, 50_000),
            EffectKind::Spinner | EffectKind::Compress => (0, 100_000),
            EffectKind::SpinnerOut | EffectKind::CompressOut => (100_000, 0),
            kind => recipe(kind).map_or((0, 0), |r| r.pace),
        };
        if accel > 0 {
            self.w.attr("accel", accel);
        }
        if decel > 0 {
            self.w.attr("decel", decel);
        }
        if e.reverse {
            self.w.attr("autoRev", "1");
        }
        match e.kind {
            EffectKind::Transparency
            | EffectKind::Bold
            | EffectKind::BoldReveal
            | EffectKind::Font
            | EffectKind::Italic
            | EffectKind::StyleEmphasis => {}
            EffectKind::ColorPulse | EffectKind::VerticalGrow => {
                self.w.attr("fill", "remove");
            }
            _ => {
                self.w.attr("fill", "hold");
            }
        }
        if let Some(g) = item.group {
            self.w.attr("grpId", g);
        }
        self.w.attr(
            "nodeType",
            match (first, item.start) {
                (true, Start::Click) => "clickEffect",
                (true, Start::After) => "afterEffect",
                _ => "withEffect",
            },
        );
        self.delay(e.delay);
        let text = matches!(item.target.part, Part::All | Part::Para(_));
        if e.unit != Unit::Whole && text && item.group.is_some() && e.chart.is_none() {
            self.w
                .start("p:iterate")
                .attr("type", if e.unit == Unit::Word { "wd" } else { "lt" });
            match e.gap {
                Some(g) => self.w.start("p:tmAbs").attr("val", g).end(),
                None => {
                    let gap = recipe(e.kind).map_or(0, |r| r.gap);
                    let gap = if gap == 0 { 10_000 } else { gap };
                    self.w.start("p:tmPct").attr("val", gap).end()
                }
            };
            self.w.end();
        }
        self.w.start("p:childTnLst");
        self.behaviours(item.target, e);
        self.w.end();
        let rel = e.sound.as_ref().and_then(|s| self.sounds.get(&s.clip));
        if e.afterwards.is_some() || rel.is_some() {
            self.w.start("p:subTnLst");
            if let Some(what) = &e.afterwards {
                self.afterwards(item.target, what);
            }
            if let (Some(rel), Some(sound)) = (rel, &e.sound) {
                self.heard(id, rel, &sound.name);
            }
            self.w.end();
        }
        self.w.end();
        self.w.end();
    }

    /// What a click on a sound or a film does: it plays, or it pauses.
    fn pressed(&mut self, shape: u32, play: &Play) {
        self.start_pressed(On(shape, None));
        for n in 0..2 {
            if n > 0 {
                self.w.start("p:childTnLst");
            }
            let id = self.id();
            self.w.start("p:par");
            self.w.start("p:cTn").attr("id", id).attr("fill", "hold");
            self.delay(0);
        }
        self.w.start("p:childTnLst");
        let id = self.id();
        self.w.start("p:par");
        self.w
            .start("p:cTn")
            .attr("id", id)
            .attr("presetID", if play.video { 2 } else { 1 })
            .attr("presetClass", "mediacall")
            .attr("presetSubtype", 0)
            .attr("fill", "hold")
            .attr("nodeType", "clickEffect");
        self.delay(0);
        self.w.start("p:childTnLst");
        if play.video {
            self.call(shape, "togglePause", 1);
        } else {
            self.call(shape, "playFrom(0.0)", play.millis.unwrap_or(1));
        }
        self.w.end();
        // The time node, what holds it, and the list it is in.
        for _ in 0..2 {
            self.w.end();
            self.w.end();
            self.w.end();
        }
        self.w.end();
        self.w.end();
        self.end_pressed(On(shape, None));
    }

    /// The player of a sound or a film.
    fn player(&mut self, shape: u32, play: &Play) {
        self.w.start(if play.video { "p:video" } else { "p:audio" });
        if play.full_screen {
            self.w.attr("fullScrn", 1);
        }
        self.w.start("p:cMediaNode").attr("vol", play.volume);
        if play.muted {
            self.w.attr("mute", 1);
        }
        if play.slides > 1 {
            self.w.attr("numSld", play.slides);
        }
        if play.hidden {
            self.w.attr("showWhenStopped", 0);
        }
        let id = self.id();
        self.w.start("p:cTn").attr("id", id);
        if play.looped {
            self.w.attr("repeatCount", "indefinite");
        }
        self.w
            .attr("fill", if play.rewind { "remove" } else { "hold" })
            .attr("display", 0);
        self.w.start("p:stCondLst");
        self.w.start("p:cond").attr("delay", "indefinite").end();
        self.w.end();
        if !play.video {
            self.w.start("p:endCondLst");
            self.w
                .start("p:cond")
                .attr("evt", "onStopAudio")
                .attr("delay", 0);
            self.w.start("p:tgtEl");
            self.w.start("p:sldTgt").end();
            self.w.end();
            self.w.end();
            self.w.end();
        }
        self.w.end();
        self.target(Target::all(shape));
        self.w.end();
        self.w.end();
    }

    /// Sets a property at a moment.
    fn set(&mut self, t: Target, name: &str, value: &str, at: u32) {
        let id = self.id();
        self.w.start("p:set");
        self.w.start("p:cBhvr");
        self.w
            .start("p:cTn")
            .attr("id", id)
            .attr("dur", 1)
            .attr("fill", "hold");
        self.delay(at);
        self.w.end();
        self.target(t);
        self.attr_names(&[name]);
        self.w.end();
        self.w.start("p:to");
        self.w.start("p:strVal").attr("val", value).end();
        self.w.end();
        self.w.end();
    }

    /// Sets a property for as long as the effect lasts.
    fn put(&mut self, t: Target, name: &str, value: &str, pace: Pace, child: bool) {
        self.w.start("p:set");
        self.begin(t, &[name], pace, child, false);
        self.w.start("p:to");
        self.w.start("p:strVal").attr("val", value).end();
        self.w.end();
        self.w.end();
    }

    /// The shared head of every behaviour: how it runs and what it changes.
    /// `child` lets it win over what letters say about themselves.
    fn begin(&mut self, t: Target, names: &[&str], pace: Pace, child: bool, additive: bool) {
        let id = self.id();
        self.w.start("p:cBhvr");
        if additive {
            self.w.attr("additive", "base");
        } else if pace.sum {
            self.w.attr("additive", "sum");
        }
        if pace.ppt {
            self.w.attr("rctx", "PPT");
        }
        if child {
            self.w.attr("override", "childStyle");
        }
        self.w.start("p:cTn").attr("id", id);
        match pace.dur {
            0 => self.w.attr("dur", "indefinite"),
            dur => self.w.attr("dur", dur),
        };
        if pace.accel > 0 {
            self.w.attr("accel", pace.accel);
        }
        if pace.decel > 0 {
            self.w.attr("decel", pace.decel);
        }
        if pace.back {
            self.w.attr("autoRev", "1");
        }
        if pace.hold {
            self.w.attr("fill", "hold");
        }
        if !pace.curve.is_empty() {
            self.w.attr("tmFilter", pace.curve);
        }
        if let Some(at) = pace.at {
            self.delay(at);
        }
        self.w.end();
        self.target(t);
        if !names.is_empty() {
            self.attr_names(names);
        }
        self.w.end();
    }

    /// Lets the shape come or go through a filter such as a fade.
    fn filter(&mut self, t: Target, coming: bool, filter: &str, dur: u32) {
        self.filter_at(t, coming, filter, Pace::of(dur));
    }

    fn filter_at(&mut self, t: Target, coming: bool, filter: &str, pace: Pace) {
        self.w
            .start("p:animEffect")
            .attr("transition", if coming { "in" } else { "out" })
            .attr("filter", filter);
        self.begin(t, &[], pace, false, false);
        self.w.end();
    }

    /// Runs a property from one value to another.
    #[allow(clippy::too_many_arguments)]
    fn run(
        &mut self,
        t: Target,
        name: &str,
        additive: bool,
        hold: bool,
        dur: u32,
        from: Val,
        to: Val,
    ) {
        let pace = Pace {
            hold,
            ..Pace::of(dur)
        };
        self.run_along(t, name, additive, pace, &[(0, from), (100_000, to)]);
    }

    /// Runs a property through several values, each at its thousandth of a
    /// percent of the time.
    fn run_along(
        &mut self,
        t: Target,
        name: &str,
        additive: bool,
        pace: Pace,
        values: &[(u32, Val)],
    ) {
        self.w
            .start("p:anim")
            .attr("calcmode", "lin")
            .attr("valueType", "num");
        self.begin(t, &[name], pace, false, additive);
        self.w.start("p:tavLst");
        for (tm, v) in values {
            self.w.start("p:tav").attr("tm", tm);
            if let Val::Formula(_, f) = v {
                self.w.attr("fmla", f);
            }
            self.w.start("p:val");
            match v {
                Val::Text(s) => self.w.start("p:strVal").attr("val", s).end(),
                Val::Number(n) | Val::Formula(n, _) => {
                    self.w.start("p:fltVal").attr("val", n).end()
                }
            };
            self.w.end();
            self.w.end();
        }
        self.w.end();
        self.w.end();
    }

    /// Changes a property from one value to the next, without what lies
    /// between. `values` writes them.
    fn change(
        &mut self,
        t: Target,
        (name, kind): (&str, &str),
        pace: Pace,
        child: bool,
        values: impl FnOnce(&mut XmlWriter),
    ) {
        self.w
            .start("p:anim")
            .attr("calcmode", "discrete")
            .attr("valueType", kind);
        self.begin(t, &[name], pace, child, false);
        self.w.start("p:tavLst");
        values(self.w);
        self.w.end();
        self.w.end();
    }

    /// Leads a property to a colour.
    fn color(&mut self, t: Target, name: &str, to: &Color, pace: Pace, child: bool) {
        self.w
            .start("p:animClr")
            .attr("clrSpc", "rgb")
            .attr("dir", "cw");
        self.begin(t, &[name], pace, child, false);
        self.w.start("p:to");
        to.write(self.w);
        self.w.end();
        self.w.end();
    }

    /// Changes hue, saturation and lightness of everything that has a
    /// colour: hue in sixty-thousandths of a degree, the others in
    /// thousandths of a percent.
    fn shade(&mut self, t: Target, (h, s, l): (i32, i32, i32), dur: u32) {
        let pace = Pace {
            hold: true,
            ..Pace::of(dur)
        };
        for (name, child) in [
            ("style.color", true),
            ("fillcolor", false),
            ("stroke.color", false),
        ] {
            self.w
                .start("p:animClr")
                .attr("clrSpc", "hsl")
                .attr("dir", "cw");
            self.begin(t, &[name], pace, child, false);
            self.w.start("p:by");
            self.w
                .start("p:hsl")
                .attr("h", h)
                .attr("s", s)
                .attr("l", l)
                .end();
            self.w.end();
            self.w.end();
        }
        self.put(t, "fill.type", "solid", pace, false);
    }

    /// Presses the shape flat as it lands, and lets it spring back.
    fn squash(&mut self, t: Target, height: u32, pace: Pace) {
        self.w.start("p:animScale");
        self.begin(t, &[], pace, false, false);
        self.w
            .start("p:to")
            .attr("x", 100_000)
            .attr("y", height)
            .end();
        self.w.end();
    }

    /// A sound that starts with an effect and plays to its end.
    fn heard(&mut self, effect: u32, rel: &str, name: &str) {
        self.w.start("p:audio").start("p:cMediaNode");
        self.w
            .start("p:cTn")
            .attr("display", 0)
            .attr("masterRel", "sameClick");
        self.w.start("p:stCondLst");
        self.w.start("p:cond").attr("evt", "begin").attr("delay", 0);
        self.w.start("p:tn").attr("val", effect).end();
        self.w.end().end();
        self.w.start("p:endCondLst");
        self.w
            .start("p:cond")
            .attr("evt", "onStopAudio")
            .attr("delay", 0);
        self.w.start("p:tgtEl").start("p:sldTgt").end().end();
        self.w.end().end();
        self.w.end();
        self.w.start("p:tgtEl");
        self.w
            .start("p:sndTgt")
            .attr("r:embed", rel)
            .attr("name", name)
            .end();
        self.w.end();
        self.w.end().end();
    }

    /// What becomes of the shape with the next click.
    fn afterwards(&mut self, t: Target, what: &Afterwards) {
        let (tag, name) = match what {
            Afterwards::Hide => ("p:set", "style.visibility"),
            Afterwards::Color(_) => ("p:animClr", "ppt_c"),
        };
        self.w.start(tag);
        if tag == "p:animClr" {
            self.w.attr("clrSpc", "rgb").attr("dir", "cw");
        }
        self.w.start("p:cBhvr").attr("override", "childStyle");
        self.w
            .start("p:cTn")
            .attr("dur", 1)
            .attr("fill", "hold")
            .attr("display", 0)
            .attr("masterRel", "nextClick")
            .attr("afterEffect", "1")
            .end();
        self.target(t);
        self.attr_names(&[name]);
        self.w.end();
        self.w.start("p:to");
        match what {
            Afterwards::Hide => {
                self.w.start("p:strVal").attr("val", "hidden").end();
            }
            Afterwards::Color(c) => c.write(self.w),
        }
        self.w.end();
        self.w.end();
    }

    /// Turns the shape by sixty-thousandths of a degree.
    fn turn(&mut self, t: Target, by: i64, dur: u32, at: Option<u32>) {
        let id = self.id();
        self.w.start("p:animRot").attr("by", by);
        self.w.start("p:cBhvr");
        self.w
            .start("p:cTn")
            .attr("id", id)
            .attr("dur", dur)
            .attr("fill", "hold");
        if let Some(at) = at {
            self.delay(at);
        }
        self.w.end();
        self.target(t);
        self.attr_names(&["r"]);
        self.w.end();
        self.w.end();
    }

    /// Makes the shape larger or smaller by thousandths of a percent.
    fn scale(&mut self, t: Target, by: u32, dur: u32, back: bool) {
        let id = self.id();
        self.w.start("p:animScale");
        self.w.start("p:cBhvr");
        self.w.start("p:cTn").attr("id", id).attr("dur", dur);
        if back {
            self.w.attr("autoRev", "1");
        }
        self.w.attr("fill", "hold").end();
        self.target(t);
        self.w.end();
        self.w.start("p:by").attr("x", by).attr("y", by).end();
        self.w.end();
    }

    /// Falls in from above the place of the shape and bounces, or bounces
    /// away and falls off the slide.
    fn bounce(&mut self, t: Target, coming: bool, d: u32) {
        let at = |ms: u32| part_of(d, ms / 2);
        let pace = |start: u32, long: u32, curve| Pace {
            at: Some(if start == 0 { 0 } else { at(start) }),
            curve,
            ..Pace::of(at(long))
        };
        const FALL: &str = "0.0,0.0; 0.25,0.07; 0.50,0.2; 0.75,0.467; 1.0,1.0";
        if coming {
            self.set(t, "style.visibility", "visible", 0);
            self.filter_at(t, true, "wipe(down)", pace(0, 580, ""));
            let side = pace(0, 1822, "0,0; 0.14,0.36; 0.43,0.73; 0.71,0.91; 1.0,1.0");
            let way = [
                (0, Val::Text("#ppt_x-0.25")),
                (100_000, Val::Text("#ppt_x")),
            ];
            self.run_along(t, "ppt_x", false, side, &way);
            for (start, long, from, curve, formula) in [
                (0, 664, 0.5, FALL, "#ppt_y-sin(pi*$)/3"),
                (664, 664, 0.0, BOUNCE, "#ppt_y-sin(pi*$)/9"),
                (1324, 332, 0.0, BOUNCE, "#ppt_y-sin(pi*$)/27"),
                (1656, 164, 0.0, BOUNCE, "#ppt_y-sin(pi*$)/81"),
            ] {
                let way = [
                    (0, Val::Formula(from, formula)),
                    (100_000, Val::Number(1.0)),
                ];
                self.run_along(t, "ppt_y", false, pace(start, long, curve), &way);
            }
        } else {
            let fall = Pace {
                accel: 50_000,
                ..pace(1820, 180, "")
            };
            self.filter_at(t, false, "wipe(down)", fall);
            let side = pace(0, 1822, "0,0; 0.14,0.31; 0.43,0.73; 0.71,0.91; 1.0,1.0");
            let here = (0, Val::Text("ppt_x"));
            let way = [here, (100_000, Val::Text("#ppt_x+0.25"))];
            self.run_along(t, "ppt_x", false, side, &way);
            let way = [here, (100_000, Val::Text("ppt_x"))];
            self.run_along(t, "ppt_x", false, pace(1822, 178, ""), &way);
            // The heights of the bounces, a third of the one before each time.
            const DOWN: [(u32, &str); 13] = [
                (0, "ppt_y"),
                (5_000, "ppt_y+0.026"),
                (10_000, "ppt_y+0.052"),
                (15_000, "ppt_y+0.078"),
                (20_000, "ppt_y+0.103"),
                (30_000, "ppt_y+0.151"),
                (40_000, "ppt_y+0.196"),
                (50_000, "ppt_y+0.236"),
                (60_000, "ppt_y+0.270"),
                (70_000, "ppt_y+0.297"),
                (80_000, "ppt_y+0.317"),
                (90_000, "ppt_y+0.329"),
                (100_000, "ppt_y+0.333"),
            ];
            const UP: [[&str; 5]; 3] = [
                [
                    "ppt_y-0.034",
                    "ppt_y-0.065",
                    "ppt_y-0.090",
                    "ppt_y-0.106",
                    "ppt_y-0.111",
                ],
                [
                    "ppt_y-0.011",
                    "ppt_y-0.022",
                    "ppt_y-0.030",
                    "ppt_y-0.035",
                    "ppt_y-0.037",
                ],
                [
                    "ppt_y-0.004",
                    "ppt_y-0.007",
                    "ppt_y-0.010",
                    "ppt_y-0.012",
                    "ppt_y-0.0123",
                ],
            ];
            let down = DOWN.map(|(tm, v)| (tm, Val::Text(v)));
            self.run_along(t, "ppt_y", false, pace(0, 664, FALL), &down);
            for (up, (start, long)) in UP.iter().zip([(664, 664), (1324, 332), (1656, 164)]) {
                let way: Vec<(u32, Val)> = (0..=10u32)
                    .map(|i| {
                        // Up five steps and down the same way.
                        let n = i.min(10 - i) as usize;
                        let v = if n == 0 { "ppt_y" } else { up[n - 1] };
                        (i * 10_000, Val::Text(v))
                    })
                    .collect();
                self.run_along(t, "ppt_y", false, pace(start, long, BOUNCE), &way);
            }
            let way = [(0, Val::Text("ppt_y")), (100_000, Val::Text("ppt_y+ppt_h"))];
            self.run_along(t, "ppt_y", false, fall, &way);
        }
        let first = if coming { 650 } else { 620 };
        for (start, height) in [
            (first, 60_000),
            (1312, 80_000),
            (1642, 90_000),
            (1808, 95_000),
        ] {
            self.squash(t, height, pace(start, 26, ""));
            let spring = Pace {
                decel: 50_000,
                ..pace(start + 26, 166, "")
            };
            self.squash(t, 100_000, spring);
        }
        if !coming {
            self.set(t, "style.visibility", "hidden", d - 1);
        }
    }

    /// Sets a property of the text until the slide is left.
    fn stay(&mut self, t: Target, name: &str, value: &str) {
        self.put(t, name, value, Pace::default(), true);
    }

    /// One step of a rarer effect, whose recipe is written for `total`
    /// thousandths of a second.
    fn step(&mut self, t: Target, e: &Effect, s: &Step, total: u32) {
        let d = e.duration.max(2);
        let time = |ms: u32| {
            let ms = u64::from(ms) * u64::from(d) / u64::from(total.max(1));
            ms as u32
        };
        let pace = Pace {
            dur: if s.dur == 0 { 0 } else { time(s.dur).max(1) },
            at: (s.at > 0).then(|| time(s.at)),
            accel: s.accel,
            decel: s.decel,
            hold: s.hold,
            back: s.back,
            curve: s.curve,
            sum: s.sum,
            ppt: s.ppt,
        };
        let color = e
            .color
            .unwrap_or_else(|| Color::scheme(kheru_ooxml::color::SchemeColor::Accent(2)));
        match s.what {
            What::Put(name, value) => self.put(t, name, value, pace, s.child),
            What::Run(name, values) | What::Jump(name, values) => {
                let values: Vec<(u32, Val)> = values
                    .iter()
                    .map(|&(tm, v)| {
                        let v = match v.strip_prefix('=') {
                            Some(formula) => Val::Formula(0.0, formula),
                            None => v.parse().map_or(Val::Text(v), Val::Number),
                        };
                        (tm, v)
                    })
                    .collect();
                if matches!(s.what, What::Jump(..)) {
                    self.change(t, (name, "str"), pace, s.child, |w| {
                        for (tm, v) in &values {
                            w.start("p:tav").attr("tm", tm);
                            w.start("p:val");
                            if let Val::Text(v) = v {
                                w.start("p:strVal").attr("val", v).end();
                            }
                            w.end();
                            w.end();
                        }
                    });
                } else {
                    self.run_along(t, name, false, pace, &values);
                }
            }
            What::Lead(name, from, to, by) => {
                self.w.start("p:anim");
                for (key, v) in [("by", by), ("from", from), ("to", to)] {
                    if !v.is_empty() {
                        self.w.attr(key, v);
                    }
                }
                self.w.attr("calcmode", "lin").attr("valueType", "num");
                self.begin(t, &[name], pace, s.child, false);
                self.w.end();
            }
            What::Veil(filter, more) => {
                self.w
                    .start("p:animEffect")
                    .attr("transition", if e.kind.leaves() { "out" } else { "in" })
                    .attr("filter", filter);
                if !more.is_empty() {
                    self.w.attr("prLst", more);
                }
                self.begin(t, &[], pace, false, false);
                self.w.end();
            }
            What::Size(from, to, by) => {
                self.w.start("p:animScale");
                self.begin(t, &[], pace, false, false);
                for (key, size) in [("p:by", by), ("p:from", from), ("p:to", to)] {
                    if let Some((x, y)) = size {
                        self.w.start(key).attr("x", x).attr("y", y).end();
                    }
                }
                self.w.end();
            }
            What::Turn(by) => {
                self.w.start("p:animRot").attr("by", by);
                self.begin(t, &["r"], pace, false, false);
                self.w.end();
            }
            What::Way(path) => {
                self.w
                    .start("p:animMotion")
                    .attr("origin", "layout")
                    .attr("path", path)
                    .attr("pathEditMode", "relative")
                    .attr("ptsTypes", "");
                self.begin(t, &["ppt_x", "ppt_y"], pace, false, false);
                self.w.end();
            }
            What::Paint(name, false) => self.color(t, name, &color, pace, s.child),
            What::Paint(name, true) => {
                self.w.start("p:set");
                self.begin(t, &[name], pace, s.child, false);
                self.w.start("p:to").start("p:clrVal");
                color.write(self.w);
                self.w.end().end();
                self.w.end();
            }
            What::Change(name) => {
                let link = Color::scheme(kheru_ooxml::color::SchemeColor::Hlink);
                let (first, second) = match e.kind.leaves() {
                    true => (&link, &color),
                    false => (&color, &link),
                };
                self.change(t, (name, "clr"), pace, s.child, |w| {
                    for (tm, c) in [(0, first), (50_000, second)] {
                        w.start("p:tav").attr("tm", tm);
                        w.start("p:val").start("p:clrVal");
                        c.write(w);
                        w.end().end();
                        w.end();
                    }
                });
            }
            What::Hue(name, h) => {
                self.w
                    .start("p:animClr")
                    .attr("clrSpc", "hsl")
                    .attr("dir", "cw");
                self.begin(t, &[name], pace, s.child, false);
                self.w.start("p:by");
                self.w
                    .start("p:hsl")
                    .attr("h", h)
                    .attr("s", 0)
                    .attr("l", 0)
                    .end();
                self.w.end();
                self.w.end();
            }
        }
    }

    /// What the effect does, as PowerPoint writes it.
    fn behaviours(&mut self, t: Target, e: &Effect) {
        use EffectKind as K;
        if e.play {
            return self.call(t.shape, "playFrom(0.0)", e.duration);
        }
        if e.kind == K::Pause {
            return self.call(t.shape, "togglePause", 1);
        }
        if e.kind == K::Stop {
            return self.call(t.shape, "stop", 1);
        }
        let d = e.duration.max(2);
        let last = d - 1;
        if let Some((_, _, veil)) = veil(e) {
            let coming = e.kind.enters();
            if coming {
                self.set(t, "style.visibility", "visible", 0);
            }
            self.filter(t, coming, veil, d);
            if !coming {
                self.set(t, "style.visibility", "hidden", last);
            }
            return;
        }
        if let Some(r) = recipe(e.kind) {
            if e.kind.enters() && e.kind != K::Flash {
                self.set(t, "style.visibility", "visible", 0);
            }
            for step in r.steps {
                self.step(t, e, step, r.total);
            }
            if e.kind.leaves() {
                self.set(t, "style.visibility", "hidden", last);
            }
            return;
        }
        match e.kind {
            K::Appear => self.set(t, "style.visibility", "visible", 0),
            K::FlyIn | K::CrawlIn => {
                self.set(t, "style.visibility", "visible", 0);
                let x = match e.edge {
                    Edge::Left => "0-#ppt_w/2",
                    Edge::Right => "1+#ppt_w/2",
                    _ => "#ppt_x",
                };
                let y = match e.edge {
                    Edge::Top => "0-#ppt_h/2",
                    Edge::Bottom => "1+#ppt_h/2",
                    _ => "#ppt_y",
                };
                self.run(t, "ppt_x", true, true, d, Val::Text(x), Val::Text("#ppt_x"));
                self.run(t, "ppt_y", true, true, d, Val::Text(y), Val::Text("#ppt_y"));
            }
            K::FloatIn => {
                self.set(t, "style.visibility", "visible", 0);
                self.filter(t, true, "fade", d);
                let y = if e.edge == Edge::Top {
                    "#ppt_y-.1"
                } else {
                    "#ppt_y+.1"
                };
                self.run(
                    t,
                    "ppt_x",
                    false,
                    true,
                    d,
                    Val::Text("#ppt_x"),
                    Val::Text("#ppt_x"),
                );
                self.run(
                    t,
                    "ppt_y",
                    false,
                    true,
                    d,
                    Val::Text(y),
                    Val::Text("#ppt_y"),
                );
            }
            K::Zoom => {
                self.set(t, "style.visibility", "visible", 0);
                self.run(
                    t,
                    "ppt_w",
                    false,
                    true,
                    d,
                    Val::Number(0.0),
                    Val::Text("#ppt_w"),
                );
                self.run(
                    t,
                    "ppt_h",
                    false,
                    true,
                    d,
                    Val::Number(0.0),
                    Val::Text("#ppt_h"),
                );
                self.filter(t, true, "fade", d);
            }
            K::Grow => {
                let by = (e.amount * 100_000.0).round() as u32;
                self.scale(t, by, d, false);
            }
            K::Spin => {
                let by = (e.amount * 60_000.0).round() as i64;
                self.turn(t, by, d, None);
            }
            K::Pulse => {
                let id = self.id();
                self.w
                    .start("p:animEffect")
                    .attr("transition", "out")
                    .attr("filter", "fade");
                self.w.start("p:cBhvr");
                self.w
                    .start("p:cTn")
                    .attr("id", id)
                    .attr("dur", d)
                    .attr("tmFilter", "0, 0; .2, .5; .8, .5; 1, 0")
                    .end();
                self.target(t);
                self.w.end();
                self.w.end();
                self.scale(t, 105_000, (d / 2).max(1), true);
            }
            K::Teeter => {
                let u = (d / 10).max(1);
                self.turn(t, 120_000, u, Some(0));
                self.turn(t, -240_000, 2 * u, Some(2 * u));
                self.turn(t, 240_000, 2 * u, Some(4 * u));
                self.turn(t, -240_000, 2 * u, Some(6 * u));
                self.turn(t, 120_000, 2 * u, Some(8 * u));
            }
            K::Transparency => {
                let opacity = share(1.0 - e.amount);
                let id = self.id();
                self.w.start("p:set");
                self.w.start("p:cBhvr");
                self.w
                    .start("p:cTn")
                    .attr("id", id)
                    .attr("dur", "indefinite")
                    .end();
                self.target(t);
                self.attr_names(&["style.opacity"]);
                self.w.end();
                self.w.start("p:to");
                self.w.start("p:strVal").attr("val", &opacity).end();
                self.w.end();
                self.w.end();
                let id = self.id();
                self.w
                    .start("p:animEffect")
                    .attr("filter", "image")
                    .attr("prLst", format!("opacity: {opacity}"));
                self.w.start("p:cBhvr").attr("rctx", "IE");
                self.w
                    .start("p:cTn")
                    .attr("id", id)
                    .attr("dur", "indefinite")
                    .end();
                self.target(t);
                self.w.end();
                self.w.end();
            }
            K::Move => {
                let id = self.id();
                self.w
                    .start("p:animMotion")
                    .attr("origin", "layout")
                    .attr("path", &e.path)
                    .attr("pathEditMode", "relative")
                    .attr("ptsTypes", "");
                self.w.start("p:cBhvr");
                self.w
                    .start("p:cTn")
                    .attr("id", id)
                    .attr("dur", d)
                    .attr("fill", "hold")
                    .end();
                self.target(t);
                self.attr_names(&["ppt_x", "ppt_y"]);
                self.w.end();
                self.w.end();
            }
            K::Peek | K::PeekOut => {
                let (name, away, veil) = match (e.edge, e.kind.enters()) {
                    (Edge::Left, c) => (
                        "ppt_x",
                        "#ppt_x-#ppt_w*1.125000",
                        if c { "wipe(right)" } else { "wipe(left)" },
                    ),
                    (Edge::Right, c) => (
                        "ppt_x",
                        "#ppt_x+#ppt_w*1.125000",
                        if c { "wipe(left)" } else { "wipe(right)" },
                    ),
                    (Edge::Top, c) => (
                        "ppt_y",
                        "#ppt_y-#ppt_h*1.125000",
                        if c { "wipe(down)" } else { "wipe(up)" },
                    ),
                    (Edge::Bottom, c) => (
                        "ppt_y",
                        "#ppt_y+#ppt_h*1.125000",
                        if c { "wipe(up)" } else { "wipe(down)" },
                    ),
                };
                let here = if name == "ppt_x" { "#ppt_x" } else { "#ppt_y" };
                if e.kind.enters() {
                    self.set(t, "style.visibility", "visible", 0);
                    self.run(t, name, true, true, d, Val::Text(away), Val::Text(here));
                    self.filter(t, true, veil, d);
                } else {
                    self.run(t, name, true, false, d, Val::Text(here), Val::Text(away));
                    self.filter(t, false, veil, d);
                    self.set(t, "style.visibility", "hidden", last);
                }
            }
            K::Stretch | K::Expand | K::Compress | K::GrowTurn | K::Spinner | K::Swivel => {
                self.set(t, "style.visibility", "visible", 0);
                let wide = match e.kind {
                    K::Expand => Val::Text("#ppt_w*0.70"),
                    K::Compress => Val::Text("#ppt_w+.3"),
                    K::Swivel => Val::Formula(0.0, "#ppt_w*sin(2.5*pi*$)"),
                    _ => Val::Number(0.0),
                };
                let end = if e.kind == K::Swivel {
                    Val::Number(1.0)
                } else {
                    Val::Text("#ppt_w")
                };
                self.run(t, "ppt_w", false, true, d, wide, end);
                let high = if matches!(e.kind, K::GrowTurn | K::Spinner) {
                    Val::Number(0.0)
                } else {
                    Val::Text("#ppt_h")
                };
                self.run(t, "ppt_h", false, true, d, high, Val::Text("#ppt_h"));
                let turn = match e.kind {
                    K::GrowTurn => 90.0,
                    K::Spinner => 360.0,
                    _ => 0.0,
                };
                if turn > 0.0 {
                    let (from, to) = (Val::Number(turn), Val::Number(0.0));
                    self.run(t, "style.rotation", false, true, d, from, to);
                }
                if e.kind != K::Stretch {
                    self.filter(t, true, "fade", d);
                }
            }
            K::StretchOut
            | K::ExpandOut
            | K::CompressOut
            | K::GrowTurnOut
            | K::SpinnerOut
            | K::SwivelOut => {
                if e.kind == K::SwivelOut {
                    let values = TURN_AWAY.map(|(tm, v)| (tm, Val::Text(v)));
                    self.run_along(t, "ppt_w", false, Pace::of(d), &values);
                } else {
                    let wide = match e.kind {
                        K::ExpandOut => Val::Text("ppt_w*0.70"),
                        K::CompressOut => Val::Text("ppt_w+.3"),
                        _ => Val::Number(0.0),
                    };
                    self.run(t, "ppt_w", false, false, d, Val::Text("ppt_w"), wide);
                }
                let high = if matches!(e.kind, K::GrowTurnOut | K::SpinnerOut) {
                    Val::Number(0.0)
                } else {
                    Val::Text("ppt_h")
                };
                self.run(t, "ppt_h", false, false, d, Val::Text("ppt_h"), high);
                let turn = match e.kind {
                    K::GrowTurnOut => 90.0,
                    K::SpinnerOut => 360.0,
                    _ => 0.0,
                };
                if turn > 0.0 {
                    let (from, to) = (Val::Number(0.0), Val::Number(turn));
                    self.run(t, "style.rotation", false, false, d, from, to);
                }
                if e.kind != K::StretchOut {
                    self.filter(t, false, "fade", d);
                }
                self.set(t, "style.visibility", "hidden", last);
            }
            K::Rise => {
                self.set(t, "style.visibility", "visible", 0);
                self.filter(t, true, "fade", d);
                let x = Val::Text("#ppt_x");
                self.run(t, "ppt_x", false, true, d, x, x);
                let up = part_of(d, 900);
                let above = Val::Text("#ppt_y-.03");
                let rise = Pace {
                    decel: 100_000,
                    hold: true,
                    ..Pace::of(up)
                };
                let below = (0, Val::Text("#ppt_y+1"));
                self.run_along(t, "ppt_y", false, rise, &[below, (100_000, above)]);
                let settle = Pace {
                    at: Some(up),
                    accel: 100_000,
                    hold: true,
                    ..Pace::of(d - up)
                };
                let home = (100_000, Val::Text("#ppt_y"));
                self.run_along(t, "ppt_y", false, settle, &[(0, above), home]);
            }
            K::RiseOut => {
                self.filter(t, false, "fade", d);
                let x = Val::Text("ppt_x");
                self.run(t, "ppt_x", false, false, d, x, x);
                let up = part_of(d, 100);
                let lift = Pace {
                    decel: 100_000,
                    ..Pace::of(up)
                };
                let here = (0, Val::Text("ppt_y"));
                let above = (100_000, Val::Text("ppt_y-.03"));
                self.run_along(t, "ppt_y", false, lift, &[here, above]);
                let sink = Pace {
                    at: Some(up),
                    accel: 100_000,
                    ..Pace::of(d - up)
                };
                let below = (100_000, Val::Text("ppt_y+1"));
                self.run_along(t, "ppt_y", false, sink, &[here, below]);
                self.set(t, "style.visibility", "hidden", last);
            }
            K::Bounce | K::BounceOut => self.bounce(t, e.kind == K::Bounce, d),
            K::FillColor | K::TextColor | K::LineColor => {
                let Some(to) = &e.color else { return };
                let pace = Pace {
                    hold: true,
                    ..Pace::of(d)
                };
                match e.kind {
                    K::FillColor => {
                        self.color(t, "fillcolor", to, pace, false);
                        self.put(t, "fill.type", "solid", pace, false);
                        self.put(t, "fill.on", "true", pace, false);
                    }
                    K::TextColor => self.color(t, "style.color", to, pace, true),
                    _ => {
                        self.color(t, "stroke.color", to, pace, false);
                        self.put(t, "stroke.on", "true", pace, false);
                    }
                }
            }
            K::ColorPulse => {
                let Some(to) = &e.color else { return };
                let pace = Pace {
                    back: true,
                    ..Pace::of(d / 2)
                };
                self.color(t, "style.color", to, pace, true);
                self.color(t, "fillcolor", to, pace, false);
                self.put(t, "fill.type", "solid", pace, false);
                self.put(t, "fill.on", "true", pace, false);
            }
            K::Darken => self.shade(t, (0, -12_549, -25_098), d),
            K::Lighten => self.shade(t, (0, 12_549, 25_098), d),
            K::Desaturate => self.shade(t, (0, -70_588, 0), d),
            K::Complementary => self.shade(t, (10_842_353, 0, 0), d),
            K::HueOn => self.shade(t, (7_200_000, 0, 0), d),
            K::Underline => {
                let pace = Pace {
                    hold: true,
                    ..Pace::of(d)
                };
                self.put(t, "style.textDecorationUnderline", "true", pace, true);
            }
            K::Bold | K::BoldReveal => self.stay(t, "style.fontWeight", "bold"),
            K::Italic => self.stay(t, "style.fontStyle", "italic"),
            K::Font => self.stay(t, "style.fontFamily", e.font.as_deref().unwrap_or_default()),
            K::FontSize => {
                self.w
                    .start("p:anim")
                    .attr("to", share(e.amount))
                    .attr("calcmode", "lin")
                    .attr("valueType", "num");
                let pace = Pace {
                    hold: true,
                    ..Pace::of(d)
                };
                self.begin(t, &["style.fontSize"], pace, true, false);
                self.w.end();
            }
            K::Wave => {
                let half = (d / 2).max(1);
                self.w
                    .start("p:animMotion")
                    .attr("origin", "layout")
                    .attr("path", "M 0.0 0.0 L 0.0 -0.07213")
                    .attr("pathEditMode", "relative")
                    .attr("ptsTypes", "");
                let pace = Pace {
                    at: Some(0),
                    accel: 50_000,
                    decel: 50_000,
                    back: true,
                    hold: true,
                    ..Pace::of(half)
                };
                self.begin(t, &["ppt_x", "ppt_y"], pace, false, false);
                self.w.end();
                let u = (d / 4).max(1);
                for (n, by) in [1_500_000, -1_500_000, -1_500_000, 1_500_000]
                    .into_iter()
                    .enumerate()
                {
                    self.turn(t, by, u, Some(n as u32 * u));
                }
            }
            K::Disappear => self.set(t, "style.visibility", "hidden", 0),
            K::FlyOut | K::CrawlOut => {
                let x = match e.edge {
                    Edge::Left => "0-ppt_w/2",
                    Edge::Right => "1+ppt_w/2",
                    _ => "ppt_x",
                };
                let y = match e.edge {
                    Edge::Top => "0-ppt_h/2",
                    Edge::Bottom => "1+ppt_h/2",
                    _ => "ppt_y",
                };
                self.run(t, "ppt_x", true, false, d, Val::Text("ppt_x"), Val::Text(x));
                self.run(t, "ppt_y", true, false, d, Val::Text("ppt_y"), Val::Text(y));
                self.set(t, "style.visibility", "hidden", last);
            }
            K::FloatOut => {
                self.filter(t, false, "fade", d);
                let y = if e.edge == Edge::Top {
                    "ppt_y-.1"
                } else {
                    "ppt_y+.1"
                };
                self.run(
                    t,
                    "ppt_x",
                    false,
                    false,
                    d,
                    Val::Text("ppt_x"),
                    Val::Text("ppt_x"),
                );
                self.run(
                    t,
                    "ppt_y",
                    false,
                    false,
                    d,
                    Val::Text("ppt_y"),
                    Val::Text(y),
                );
                self.set(t, "style.visibility", "hidden", last);
            }
            K::ZoomOut => {
                self.run(
                    t,
                    "ppt_w",
                    false,
                    false,
                    d,
                    Val::Text("ppt_w"),
                    Val::Number(0.0),
                );
                self.run(
                    t,
                    "ppt_h",
                    false,
                    false,
                    d,
                    Val::Text("ppt_h"),
                    Val::Number(0.0),
                );
                self.filter(t, false, "fade", d);
                self.set(t, "style.visibility", "hidden", last);
            }
            // The rest was written above: as a filter, a command or a recipe. A
            // test looks that none is left out.
            _ => {}
        }
    }
}

/// So many thousandths of a length of time, but at least one.
fn part_of(dur: u32, share: u32) -> u32 {
    ((u64::from(dur) * u64::from(share) / 1000) as u32).clamp(1, dur.max(2) - 1)
}

/// The number, the variant and the filter of an effect that covers or
/// uncovers a shape.
fn veil(e: &Effect) -> Option<(u32, u32, &'static str)> {
    use EffectKind as K;
    let side = match e.edge {
        Edge::Top => 1,
        Edge::Right => 2,
        Edge::Bottom => 4,
        Edge::Left => 8,
    };
    let lies = if e.vertical { 5 } else { 10 };
    let opens = if e.inward { 16 } else { 32 };
    Some(match e.kind.coming() {
        K::Fade => (10, 0, "fade"),
        K::Wipe => (22, side, wipe(e.edge)),
        K::Split => (
            16,
            match (e.inward, e.vertical) {
                (true, true) => 21,
                (true, false) => 26,
                (false, true) => 37,
                (false, false) => 42,
            },
            barn(e),
        ),
        K::Dissolve => (9, 0, "dissolve"),
        K::Wheel => (21, 1, "wheel(1)"),
        K::Wedge => (20, 0, "wedge"),
        K::Blinds if e.vertical => (3, lies, "blinds(vertical)"),
        K::Blinds => (3, lies, "blinds(horizontal)"),
        K::Checkerboard if e.vertical => (5, lies, "checkerboard(down)"),
        K::Checkerboard => (5, lies, "checkerboard(across)"),
        K::RandomBars if e.vertical => (14, lies, "randombar(vertical)"),
        K::RandomBars => (14, lies, "randombar(horizontal)"),
        K::Box if e.inward => (4, opens, "box(in)"),
        K::Box => (4, opens, "box(out)"),
        K::Circle if e.inward => (6, opens, "circle(in)"),
        K::Circle => (6, opens, "circle(out)"),
        K::Diamond if e.inward => (8, opens, "diamond(in)"),
        K::Diamond => (8, opens, "diamond(out)"),
        K::Plus if e.inward => (13, opens, "plus(in)"),
        K::Plus => (13, opens, "plus(out)"),
        K::Strips if e.edge == Edge::Left => (18, 6, "strips(downRight)"),
        K::Strips => (18, 12, "strips(downLeft)"),
        _ => return None,
    })
}

fn wipe(edge: Edge) -> &'static str {
    match edge {
        Edge::Left => "wipe(left)",
        Edge::Right => "wipe(right)",
        Edge::Top => "wipe(up)",
        Edge::Bottom => "wipe(down)",
    }
}

fn barn(e: &Effect) -> &'static str {
    match (e.inward, e.vertical) {
        (true, true) => "barn(inVertical)",
        (true, false) => "barn(inHorizontal)",
        (false, true) => "barn(outVertical)",
        (false, false) => "barn(outHorizontal)",
    }
}

/// The numbers PowerPoint knows the effect by: its preset, its class and
/// the variant.
fn preset(e: &Effect) -> (u32, &'static str, u32) {
    use EffectKind as K;
    if e.play {
        return (1, "mediacall", 0);
    }
    if e.kind.commands() {
        return (if e.kind == K::Pause { 2 } else { 3 }, "mediacall", 0);
    }
    let class = if e.kind.enters() {
        "entr"
    } else if e.kind.leaves() {
        "exit"
    } else if e.kind == K::Move {
        "path"
    } else {
        "emph"
    };
    if let Some((id, subtype, _)) = veil(e) {
        return (id, class, subtype);
    }
    let side = match e.edge {
        Edge::Top => 1,
        Edge::Right => 2,
        Edge::Bottom => 4,
        Edge::Left => 8,
    };
    if let Some(r) = recipe(e.kind) {
        let subtype = if e.kind.coming() == K::Twirl { 10 } else { 0 };
        return (r.id, class, subtype);
    }
    let (id, subtype) = match e.kind.coming() {
        K::CrawlIn => (7, side),
        K::HueOn => (21, 0),
        K::Font => (2, 0),
        K::FontSize => (4, 2),
        K::Italic => (5, 2),
        K::BoldReveal => (15, 0),
        K::Move => (e.way, 0),
        K::Appear => (1, 0),
        K::FlyIn => (2, side),
        K::FloatIn => (if e.edge == Edge::Top { 47 } else { 42 }, 0),
        K::Zoom => (53, if class == "entr" { 16 } else { 32 }),
        K::Peek => (12, side),
        K::Stretch => (17, 10),
        K::Swivel => (45, 0),
        K::GrowTurn => (31, 0),
        K::Rise => (37, 0),
        K::Bounce => (26, 0),
        K::Spinner => (49, 0),
        K::Expand => (55, 0),
        K::Compress => (50, 0),
        K::Grow => (6, 0),
        K::Spin => (8, 0),
        K::Pulse => (26, 0),
        K::Teeter => (32, 0),
        K::Transparency => (9, 0),
        K::FillColor => (1, 2),
        K::TextColor => (3, 2),
        K::LineColor => (7, 2),
        K::ColorPulse => (27, 0),
        K::Darken => (24, 0),
        K::Lighten => (30, 0),
        K::Desaturate => (25, 0),
        K::Complementary => (23, 0),
        K::Bold => (15, 0),
        K::Underline => (18, 0),
        K::Wave => (34, 0),
        // A move has no number; everything else was looked up above.
        _ => (0, 0),
    };
    (id, class, subtype)
}

/// The clicks of a slide or of an element, the moments within each, and
/// what starts at each moment.
type Clicks<'i, 'a> = Vec<Vec<Vec<&'i Item<'a>>>>;

fn clicks<'i, 'a>(items: &[&'i Item<'a>]) -> Clicks<'i, 'a> {
    let mut clicks: Clicks = Vec::new();
    for &item in items {
        match item.start {
            Start::Click => clicks.push(vec![vec![item]]),
            Start::After => match clicks.last_mut() {
                Some(click) => click.push(vec![item]),
                None => clicks.push(vec![vec![item]]),
            },
            Start::With => match clicks.last_mut().and_then(|c| c.last_mut()) {
                Some(moment) => moment.push(item),
                None => clicks.push(vec![vec![item]]),
            },
        }
    }
    clicks
}

/// How one entry of the build list is written.
enum Build {
    /// Text: whether it comes by paragraphs, and whether its box takes part.
    Text(bool, bool),
    /// A chart: the steps it comes in, and whether its axes are one.
    Chart(Option<(By, bool)>),
}

/// Writes the timeline of a slide. `shapes` are the shapes that lie
/// directly on the slide, each with the number it has in the file. One that
/// waits for bookmarks is written twice, the second time without what starts
/// at them, for programs that know none.
pub fn write_timing(w: &mut XmlWriter, shapes: &[(u32, &Shape)], sounds: &Sounds) {
    let mut effects = shapes.iter().flat_map(|(_, s)| &s.effects);
    if !effects.any(|e| e.bookmark.is_some()) {
        return write_one(w, shapes, sounds, true);
    }
    w.start("mc:AlternateContent").attr("xmlns:mc", ns::MC);
    w.start("mc:Choice")
        .attr("xmlns:p14", NS_P14)
        .attr("Requires", "p14");
    write_one(w, shapes, sounds, true);
    w.end();
    w.start("mc:Fallback");
    write_one(w, shapes, sounds, false);
    w.end();
    w.end();
}

/// Writes a timeline in one form, with or without what bookmarks start.
pub(crate) fn write_one(
    w: &mut XmlWriter,
    shapes: &[(u32, &Shape)],
    sounds: &Sounds,
    bookmarks: bool,
) {
    // What plays, in the order it plays.
    let mut items: Vec<Item> = Vec::new();
    // The build list: shape, group and how it is built.
    let mut builds: Vec<(u32, u32, Build)> = Vec::new();
    // What the icons in a text do with it.
    let lent: Vec<Vec<Effect>> = shapes
        .iter()
        .enumerate()
        .map(|(i, (_, shape))| {
            let rides = shapes.get(i + 1).is_some_and(|(_, s)| s.rides.is_some());
            let same = |e: &Effect| Effect {
                paragraphs: false,
                unit: Unit::Whole,
                sound: None,
                ..e.clone()
            };
            let all = shape.effects.iter().filter(|_| rides);
            all.map(same).collect()
        })
        .collect();
    for (i, &(id, shape)) in shapes.iter().enumerate() {
        let riders = shapes[i + 1..]
            .iter()
            .map_while(|(id, s)| s.rides.map(|para| (*id, para, *s)));
        let own = matches!(shape.kind, ShapeKind::Text(_) | ShapeKind::Chart(..));
        for (g, effect) in shape.effects.iter().enumerate() {
            if effect.bookmark.is_some() && !bookmarks {
                continue;
            }
            let group = own.then_some(g as u32);
            let parts = parts(shape, effect);
            let top = parts
                .iter()
                .filter(|p| matches!(p.0, Part::Para(_)))
                .map(|p| p.1)
                .min()
                .unwrap_or(0);
            // The box comes together with its first paragraph.
            let first_text = usize::from(parts.first().is_some_and(|p| p.0 == Part::Back));
            for (n, (part, depth)) in parts.iter().enumerate() {
                let start = follow(
                    effect.start,
                    n == 0,
                    n == 0 || (n > first_text && *depth <= top),
                );
                items.push(Item {
                    target: Target {
                        shape: id,
                        part: *part,
                        by_category: effect.chart.is_some_and(|c| c.0 == By::CategoryPoint),
                    },
                    effect,
                    start,
                    group,
                    length: effect.length(shape, *part),
                });
                let Some(effect) = lent[i].get(g) else {
                    continue;
                };
                for (id, para, icon) in riders.clone() {
                    let now = match part {
                        Part::All => true,
                        Part::Para(p) => *p == para,
                        _ => false,
                    };
                    if !now || !effect.kind.suits(icon) {
                        continue;
                    }
                    items.push(Item {
                        target: Target {
                            shape: id,
                            part: Part::All,
                            by_category: false,
                        },
                        effect,
                        start: Start::With,
                        group: Some(g as u32),
                        length: effect.length(icon, Part::All),
                    });
                    builds.push((id, g as u32, Build::Text(false, true)));
                }
            }
            if let Some(g) = group {
                let build = if matches!(shape.kind, ShapeKind::Chart(..)) {
                    Build::Chart(effect.chart)
                } else {
                    Build::Text(effect.paragraphs, !effect.paragraphs || first_text == 1)
                };
                builds.push((id, g, build));
            }
        }
    }
    let players: Vec<(u32, &Play)> = shapes
        .iter()
        .filter_map(|(id, s)| s.play().map(|p| (*id, p)))
        .collect();
    if items.is_empty() && players.is_empty() {
        return;
    }
    items.sort_by_key(|i| (i.effect.order, i.effect.seq));

    // What the slide plays, and what clicks on elements start.
    let main: Vec<&Item> = items
        .iter()
        .filter(|i| i.effect.trigger.is_none())
        .collect();
    let mut pressed: std::collections::BTreeMap<On, Vec<&Item>> = Default::default();
    for item in &items {
        if let Some(mark) = item.effect.trigger
            && let Some((id, _)) = shapes.iter().find(|(_, s)| s.mark == Some(mark))
        {
            let on = On(*id, item.effect.bookmark.as_deref());
            pressed.entry(on).or_default().push(item);
        }
    }
    let by_itself = main.first().is_some_and(|i| i.start != Start::Click);
    let main = clicks(&main);

    let mut t = Timeline { w, next: 2, sounds };
    t.w.start("p:timing");
    t.w.start("p:tnLst");
    t.w.start("p:par");
    t.w.start("p:cTn")
        .attr("id", 1)
        .attr("dur", "indefinite")
        .attr("restart", "never")
        .attr("nodeType", "tmRoot");
    t.w.start("p:childTnLst");
    if main.is_empty() {
        // Only what is clicked on plays.
        t.next = 1;
    } else {
        t.w.start("p:seq")
            .attr("concurrent", 1)
            .attr("nextAc", "seek");
        t.w.start("p:cTn")
            .attr("id", 2)
            .attr("dur", "indefinite")
            .attr("nodeType", "mainSeq");
        t.w.start("p:childTnLst");
        for (c, click) in main.iter().enumerate() {
            t.click(click, "indefinite", c == 0 && by_itself);
        }
        t.w.end(); // p:childTnLst
        t.w.end(); // p:cTn
        for (list, evt) in [("p:prevCondLst", "onPrev"), ("p:nextCondLst", "onNext")] {
            t.w.start(list);
            t.w.start("p:cond").attr("evt", evt).attr("delay", 0);
            t.w.start("p:tgtEl");
            t.w.start("p:sldTgt").end();
            t.w.end();
            t.w.end();
            t.w.end();
        }
        t.w.end(); // p:seq
    }
    for (on, list) in &pressed {
        t.start_pressed(*on);
        for (n, click) in clicks(list).iter().enumerate() {
            // The first click is the one that starts the sequence.
            t.click(click, if n == 0 { "0" } else { "indefinite" }, false);
        }
        t.end_pressed(*on);
    }
    for (shape, play) in players {
        if play.video || !play.started {
            t.pressed(shape, play);
        }
        t.player(shape, play);
    }
    t.w.end(); // p:childTnLst
    t.w.end(); // p:cTn
    t.w.end(); // p:par
    t.w.end(); // p:tnLst
    if !builds.is_empty() {
        t.w.start("p:bldLst");
        for (shape, group, build) in builds {
            match build {
                Build::Text(by_paragraph, back) => {
                    t.w.start("p:bldP").attr("spid", shape).attr("grpId", group);
                    if by_paragraph {
                        t.w.attr("build", "p");
                    }
                    if back {
                        t.w.attr("animBg", "1");
                    }
                }
                Build::Chart(steps) => {
                    t.w.start("p:bldGraphic")
                        .attr("spid", shape)
                        .attr("grpId", group);
                    if let Some((by, axes)) = steps {
                        t.w.start("p:bldSub");
                        t.w.start("a:bldChart").attr(
                            "bld",
                            match by {
                                By::Category => "category",
                                By::SeriesPoint => "seriesEl",
                                By::CategoryPoint => "categoryEl",
                                _ => "series",
                            },
                        );
                        if !axes {
                            t.w.attr("animBg", "0");
                        }
                        t.w.end();
                        t.w.end();
                    } else {
                        t.w.start("p:bldAsOne").end();
                    }
                }
            }
            t.w.end();
        }
        t.w.end();
    }
    t.w.end();
}
