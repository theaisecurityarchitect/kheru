//! Effects that work on each other (`a:effectDag`): a shadow of something
//! blurred, two shadows with the shape on top. Programs rarely write them,
//! but files that were made of old ones hold them, for words and shapes that
//! stand out like a stamp.
//!
//! Each step takes what is there and makes something else of it. In a chain
//! (`tree`) the next step goes on with that; among neighbours (`sib`) each
//! step begins anew, and the results lie on top of each other. How PowerPoint
//! does each step was looked at there.

use kheru_ooxml::{Element, ns};

use super::{Page, Place, pixels};
use crate::canvas::{Change, Layer, Rgba};
use crate::style::{Blend, Effects, Fill, Lean, Look, fill_of, length, share};

/// The most steps of one net, and how deep they may lie in each other.
const MAX_STEPS: usize = 60;
const MAX_DEEP: usize = 5;
/// The most results that are kept for a later step.
const MAX_NAMES: usize = 4;
/// How far beyond the picture something is kept, in pixels.
const ROOM: i64 = 100;

/// What of a shape a step begins with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Own {
    All,
    Fill,
    Line,
    /// What lies in a group.
    Children,
}

#[derive(Debug, Clone, PartialEq)]
enum Step {
    Own(Own),
    /// The result of a chain that has a name.
    Named(String),
    Many {
        name: String,
        chain: bool,
        steps: Vec<Step>,
    },
    /// One of the usual effects.
    Usual(Box<Effects>),
    Colors(Change),
    /// So much of it is left.
    Weaker(f64),
    /// Moved by shares of its box.
    Moved(f64, f64),
    Placed(Lean, (f64, f64)),
    /// Larger or smaller on every side.
    Grown(f64),
    Blend(Blend, Box<Step>),
    /// Only where the other one is.
    Within(Box<Step>),
    Filled(Rgba),
}

/// The steps, the first of which begin with the shape itself.
#[derive(Debug, Clone, PartialEq)]
pub struct Net(Step);

impl Net {
    /// Reads a net. One without any step is none.
    pub fn read(e: &Element, look: &Look, ph: Option<Rgba>) -> Option<Self> {
        let mut left = MAX_STEPS;
        let all = many(e, look, ph, &mut left, 0)?;
        matches!(&all, Step::Many { steps, .. } if !steps.is_empty()).then_some(Self(all))
    }

    /// Whether it begins with a shadow. Around letters PowerPoint draws
    /// nothing then, and a small grey shadow for any other net.
    pub fn starts_with_shadow(&self) -> bool {
        let Step::Many { steps, .. } = &self.0 else {
            return false;
        };
        matches!(steps.first(), Some(Step::Usual(e)) if !e.soft.is_empty())
    }

    /// Whether a step asks for this part alone.
    pub fn needs(&self, own: Own) -> bool {
        fn within(step: &Step, own: Own) -> bool {
            match step {
                Step::Own(o) => *o == own,
                Step::Many { steps, .. } => steps.iter().any(|s| within(s, own)),
                Step::Blend(_, s) | Step::Within(s) => within(s, own),
                _ => false,
            }
        }
        within(&self.0, own)
    }
}

fn many(e: &Element, look: &Look, ph: Option<Rgba>, left: &mut usize, deep: usize) -> Option<Step> {
    if deep >= MAX_DEEP {
        look.note("effects that lie very deep in each other are missing");
        return None;
    }
    let mut steps = Vec::new();
    for e in e.elements() {
        if *left == 0 {
            look.note("the last of very many effects are missing");
            break;
        }
        *left -= 1;
        steps.extend(step(e, look, ph, left, deep));
    }
    Some(Step::Many {
        name: e.attr("name").unwrap_or_default().to_owned(),
        chain: e.attr("type") == Some("tree"),
        steps,
    })
}

fn step(e: &Element, look: &Look, ph: Option<Rgba>, left: &mut usize, deep: usize) -> Option<Step> {
    let amount = |n: &str, usual: f64| share(e, n).unwrap_or(usual).clamp(-100.0, 100.0);
    let mut inner = || {
        let cont = e.child(ns::A, "cont")?;
        many(cont, look, ph, left, deep + 1).map(Box::new)
    };
    Some(match e.local() {
        "cont" => many(e, look, ph, left, deep + 1)?,
        "effect" => match e.attr("ref").unwrap_or_default() {
            "fillLine" => Step::Own(Own::All),
            "fill" => Step::Own(Own::Fill),
            "line" => Step::Own(Own::Line),
            "children" => Step::Own(Own::Children),
            name => Step::Named(name.to_owned()),
        },
        "alphaModFix" => Step::Weaker(amount("amt", 1.0)),
        "relOff" => Step::Moved(amount("tx", 0.0), amount("ty", 0.0)),
        "xfrm" => {
            let by = |n| length(e, n).unwrap_or(0.0);
            let lean = Lean {
                at: (0.0, 0.0),
                turns: true,
                ..Lean::read(e)
            };
            Step::Placed(lean, (by("tx"), by("ty")))
        }
        "alphaOutset" => Step::Grown(length(e, "rad").unwrap_or(0.0)),
        "blend" => Step::Blend(Blend::of(e), inner()?),
        "alphaMod" => Step::Within(inner()?),
        "fill" => match look.fill(fill_of(e)?, ph) {
            Fill::Solid(c) => Step::Filled(c),
            _ => {
                look.note("an effect that fills a shape with more than a colour");
                return None;
            }
        },
        _ => {
            let mut one = Effects::default();
            if look.effect(e, ph, &mut one) {
                Step::Usual(Box::new(one))
            } else if let Some(c) = look.change(e, ph) {
                Step::Colors(c)
            } else {
                look.note("effects of a rare kind are missing");
                return None;
            }
        }
    })
}

/// The parts of a shape, each drawn by itself.
pub struct Parts {
    pub all: Option<Layer>,
    pub fill: Option<Layer>,
    pub line: Option<Layer>,
    pub children: Option<Layer>,
}

/// What the steps of a net work with.
struct Work<'a> {
    parts: &'a Parts,
    place: Place,
    named: Vec<(&'a str, Option<Layer>)>,
}

impl Page<'_, '_> {
    /// What a net of effects makes of a shape.
    pub(super) fn woven(&self, net: &Net, parts: &Parts, place: &Place) -> Option<Layer> {
        let mut work = Work {
            parts,
            place: parts.all.as_ref().map_or(*place, |l| place.or_that_of(l)),
            named: Vec::new(),
        };
        self.step(&net.0, parts.all.as_ref(), &mut work)
    }

    /// The result of a step, as far as the picture shows it.
    fn step<'a>(&self, step: &'a Step, from: Option<&Layer>, work: &mut Work<'a>) -> Option<Layer> {
        if self.canvas.late() {
            return None;
        }
        let (w, h) = (self.canvas.width as i64, self.canvas.height as i64);
        self.stepped(step, from, work)?
            .cropped([-ROOM, -ROOM, w + ROOM, h + ROOM])
    }

    fn stepped<'a>(
        &self,
        step: &'a Step,
        from: Option<&Layer>,
        work: &mut Work<'a>,
    ) -> Option<Layer> {
        let size = self.zoom.size();
        let place = work.place;
        match step {
            Step::Own(own) => match own {
                Own::All => work.parts.all.clone(),
                Own::Fill => work.parts.fill.clone(),
                Own::Line => work.parts.line.clone(),
                Own::Children => work.parts.children.clone(),
            },
            Step::Named(name) => {
                let found = work.named.iter().rev().find(|(n, _)| n == name)?;
                found.1.clone()
            }
            Step::Many { name, chain, steps } => {
                let mut out: Option<Layer> = None;
                if *chain {
                    out = from.cloned();
                    for s in steps {
                        out = self.step(s, out.as_ref(), work);
                    }
                } else {
                    for s in steps {
                        let one = self.step(s, from, work);
                        out = match (out, one) {
                            (Some(a), Some(b)) => Some(a.below(&b, Blend::Over)),
                            (a, b) => a.or(b),
                        };
                    }
                }
                if !name.is_empty() && work.named.len() < MAX_NAMES {
                    work.named.push((name, out.clone()));
                }
                out
            }
            Step::Usual(effects) => self.usual(effects, from?, &place),
            Step::Colors(change) => Some(from?.clone().recolored(|c| change.of(c))),
            Step::Weaker(by) => Some(from?.clone().faded(|_, _| *by)),
            Step::Moved(x, y) => {
                let [l, t, r, b] = place.bounds();
                let (x, y) = (pixels(x * (r - l)), pixels(y * (b - t)));
                Some(from?.clone().moved(x, y))
            }
            Step::Placed(lean, by) => {
                let to = self.landing(lean, *by, &place);
                let sheet = (self.canvas.width, self.canvas.height);
                from?.put(&to, sheet, ROOM as f64)
            }
            Step::Grown(by) => Some(from?.grown(by * size)),
            Step::Blend(how, other) => {
                let other = self.step(other, from, work);
                match (from.cloned(), other) {
                    (Some(a), Some(b)) => Some(a.below(&b, *how)),
                    (a, b) => a.or(b),
                }
            }
            Step::Within(other) => {
                let other = self.step(other, from, work)?;
                Some(from?.clone().faded(|x, y| other.at(x, y).1))
            }
            Step::Filled(c) => Some(Layer::plain(from?.cover().clone(), *c)),
        }
    }

    /// One of the usual effects. A shadow, a glow and a mirror image come
    /// without what they belong to.
    fn usual(&self, effects: &Effects, from: &Layer, place: &Place) -> Option<Layer> {
        if let Some(soft) = effects.soft.first() {
            let one = |soft| Some(Layer::plain(self.shadow(from, soft, place)?, soft.color));
            // Some shadows of old are two.
            return match effects.soft.get(1).and_then(one) {
                Some(two) => Some(one(soft).map_or(two.clone(), |a| a.below(&two, Blend::Over))),
                None => one(soft),
            };
        }
        if let Some(soft) = effects.inner.first() {
            let hole = self.hole(from, soft, place);
            return Some(Layer::plain(from.cover().without(&hole), soft.color));
        }
        if let Some(mirror) = &effects.mirror {
            let image = self.mirrored(from, mirror, place)?;
            return Some(image.blurred(mirror.blur * self.zoom.size()));
        }
        Some(self.worn(from.clone(), effects, place))
    }
}
