//! The rarer effects of PowerPoint, and its ready-made ways of a move, as
//! data: which property runs from where to where, and when. The numbers were
//! read from files PowerPoint wrote.

use crate::motion::EffectKind;

/// What one step of an effect changes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum What {
    /// A property is set to a value.
    Put(&'static str, &'static str),
    /// A property runs through values, each at its thousandth of a percent of
    /// the time. A value that begins with `=` is a formula.
    Run(&'static str, &'static [(u32, &'static str)]),
    /// The same, from value to value without what lies between.
    Jump(&'static str, &'static [(u32, &'static str)]),
    /// A property runs from a value, to one, or by one; what is empty is
    /// left open.
    Lead(&'static str, &'static str, &'static str, &'static str),
    /// The shape comes or goes through a filter, with what the filter takes.
    Veil(&'static str, &'static str),
    /// Width and height, in thousandths of a percent: from, to and by.
    Size(Option<(u32, u32)>, Option<(u32, u32)>, Option<(u32, u32)>),
    /// It turns by sixty-thousandths of a degree.
    Turn(i64),
    /// It moves along a way, in shares of the slide.
    Way(&'static str),
    /// A property takes the colour of the effect, at once or little by
    /// little.
    Paint(&'static str, bool),
    /// A property shows the colour of the effect, and then that of a link.
    Change(&'static str),
    /// The hue of a property moves by sixty-thousandths of a degree.
    Hue(&'static str, i32),
}

/// One step of an effect. Times are thousandths of a second of an effect
/// that takes as long as its recipe says.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Step {
    pub what: What,
    pub at: u32,
    /// How long it takes; 0 stays until the slide is left.
    pub dur: u32,
    pub accel: u32,
    pub decel: u32,
    /// Runs back to where it began.
    pub back: bool,
    /// The last value stays.
    pub hold: bool,
    /// Wins over what letters say about themselves.
    pub child: bool,
    /// Adds to what else runs.
    pub sum: bool,
    /// Counts as PowerPoint does.
    pub ppt: bool,
    pub curve: &'static str,
}

const fn step(what: What, at: u32, dur: u32) -> Step {
    Step {
        what,
        at,
        dur,
        accel: 0,
        decel: 0,
        back: false,
        hold: false,
        child: false,
        sum: false,
        ppt: false,
        curve: "",
    }
}

impl Step {
    const fn accel(mut self, share: u32) -> Self {
        self.accel = share;
        self
    }
    const fn decel(mut self, share: u32) -> Self {
        self.decel = share;
        self
    }
    const fn back(mut self) -> Self {
        self.back = true;
        self
    }
    const fn hold(mut self) -> Self {
        self.hold = true;
        self
    }
    const fn child(mut self) -> Self {
        self.child = true;
        self
    }
    const fn sum(mut self) -> Self {
        self.sum = true;
        self
    }
    const fn ppt(mut self) -> Self {
        self.ppt = true;
        self
    }
    const fn curve(mut self, curve: &'static str) -> Self {
        self.curve = curve;
        self
    }
}

/// How an effect is written.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Recipe {
    /// The number PowerPoint knows it by.
    pub id: u32,
    /// How long it takes when nothing is said.
    pub total: u32,
    /// The shares of the time in which all of it gathers speed and slows
    /// down, in thousandths of a percent.
    pub pace: (u32, u32),
    /// How much later each letter follows, as a share of the time in
    /// thousandths of a percent; 0 for an effect of the whole shape.
    pub gap: u32,
    pub steps: &'static [Step],
}

macro_rules! recipe {
    ($id:literal, $sub:literal, $total:literal, ($accel:literal, $decel:literal), $gap:literal, [$($step:expr),* $(,)?]) => {{
        const STEPS: &[Step] = &[$($step),*];
        Recipe {
            id: $id,
            total: $total,
            pace: ($accel, $decel),
            gap: $gap,
            steps: STEPS,
        }
    }};
}

/// The recipe of an effect, if it is one of the rarer ones. Coming into
/// sight at the beginning and being gone at the end go without saying.
#[rustfmt::skip]
pub(crate) fn recipe(kind: EffectKind) -> Option<Recipe> {
    use EffectKind as K;
    use What::{Change, Hue, Jump, Lead, Paint, Put, Run, Size, Turn, Veil, Way};
    Some(match kind {
        K::Flash => recipe!(11, 0, 1_000, (0, 0), 0, [
            step(Put("style.visibility", "visible"), 0, 1_000),
        ]),
        K::Spiral => recipe!(15, 0, 1_000, (0, 0), 0, [
            step(Run("ppt_w", &[(0, "0"), (100_000, "#ppt_w")]), 0, 1_000).hold(),
            step(Run("ppt_h", &[(0, "0"), (100_000, "#ppt_h")]), 0, 1_000).hold(),
            step(Run("ppt_x", &[(0, "=#ppt_x+(cos(-2*pi*(1-$))*-#ppt_x-sin(-2*pi*(1-$))*(1-#ppt_y))*(1-$)"), (100_000, "1")]), 0, 1_000).hold(),
            step(Run("ppt_y", &[(0, "=#ppt_y+(sin(-2*pi*(1-$))*-#ppt_x+cos(-2*pi*(1-$))*(1-#ppt_y))*(1-$)"), (100_000, "1")]), 0, 1_000).hold(),
        ]),
        K::Boomerang => recipe!(25, 0, 1_000, (0, 0), 0, [
            step(Run("style.rotation", &[(0, "-90"), (100_000, "0")]), 0, 500).decel(50_000).hold(),
            step(Run("ppt_w", &[(0, "#ppt_w"), (100_000, "#ppt_w*.05")]), 0, 500).decel(50_000).hold(),
            step(Run("ppt_w", &[(0, "#ppt_w*.05"), (100_000, "#ppt_w")]), 500, 500).accel(50_000).hold(),
            step(Run("ppt_h", &[(0, "#ppt_h"), (100_000, "#ppt_h")]), 0, 1_000).hold(),
            step(Run("ppt_x", &[(0, "#ppt_x+.4"), (100_000, "#ppt_x")]), 0, 500).decel(50_000).hold(),
            step(Run("ppt_y", &[(0, "#ppt_y-.2"), (100_000, "#ppt_y+.1")]), 0, 500).decel(50_000).hold(),
            step(Run("ppt_y", &[(0, "#ppt_y+.1"), (100_000, "#ppt_y")]), 500, 500).accel(50_000).hold(),
            step(Veil("fade", ""), 0, 1_000).decel(50_000),
        ]),
        K::ColorReveal => recipe!(27, 0, 80, (0, 0), 50_000, [
            step(Change("style.color"), 0, 80).child(),
            step(Change("fillcolor"), 0, 80),
            step(Put("fill.type", "solid"), 0, 80),
        ]),
        K::Credits => recipe!(28, 0, 15_000, (0, 0), 0, [
            step(Run("ppt_x", &[(0, "#ppt_x"), (100_000, "#ppt_x")]), 0, 15_000).hold(),
            step(Run("ppt_y", &[(0, "#ppt_y+1"), (100_000, "#ppt_y-1")]), 0, 15_000).hold(),
        ]),
        K::Ease => recipe!(29, 0, 1_000, (0, 0), 0, [
            step(Run("ppt_x", &[(0, "#ppt_x-.2"), (100_000, "#ppt_x")]), 0, 1_000).hold(),
            step(Run("ppt_y", &[(0, "#ppt_y"), (100_000, "#ppt_y")]), 0, 1_000).hold(),
            step(Veil("wipe(right)", "gradientSize: 0.1"), 0, 1_000),
        ]),
        K::Drift => recipe!(30, 0, 1_000, (0, 0), 0, [
            step(Veil("fade", ""), 0, 800).decel(100_000),
            step(Run("style.rotation", &[(0, "-90"), (100_000, "0")]), 0, 800).decel(100_000).hold(),
            step(Run("ppt_x", &[(0, "#ppt_x+0.4"), (100_000, "#ppt_x-0.05")]), 0, 800).decel(100_000).hold(),
            step(Run("ppt_y", &[(0, "#ppt_y-0.4"), (100_000, "#ppt_y+0.1")]), 0, 800).decel(100_000).hold(),
            step(Run("ppt_x", &[(0, "#ppt_x-0.05"), (100_000, "#ppt_x")]), 800, 200).accel(100_000).hold(),
            step(Run("ppt_y", &[(0, "#ppt_y+0.1"), (100_000, "#ppt_y")]), 800, 200).accel(100_000).hold(),
        ]),
        K::LightSpeed => recipe!(34, 0, 1_000, (0, 0), 0, [
            step(Lead("ppt_x", "(-#ppt_w/2)", "(#ppt_x)", ""), 0, 600).hold(),
            step(Lead("xshear", "0", "-1.0", ""), 600, 200).decel(50_000).back().hold(),
            step(Size(Some((100_000, 100_000)), Some((80_000, 100_000)), None), 600, 200).decel(100_000).back().hold(),
            step(Lead("ppt_x", "", "", "(#ppt_h/3+#ppt_w*0.1)"), 600, 200).decel(100_000).back().hold().sum(),
        ]),
        K::Pinwheel => recipe!(35, 0, 2_000, (0, 0), 0, [
            step(Veil("fade", ""), 0, 2_000),
            step(Run("style.rotation", &[(0, "720"), (100_000, "0")]), 0, 2_000).hold(),
            step(Run("ppt_h", &[(0, "0"), (100_000, "#ppt_h")]), 0, 2_000).hold(),
            step(Run("ppt_w", &[(0, "0"), (100_000, "#ppt_w")]), 0, 2_000).hold(),
        ]),
        K::Swish => recipe!(38, 0, 1_000, (50_000, 0), 50_000, [
            step(Put("style.rotation", "-45.0"), 0, 455).hold(),
            step(Run("style.rotation", &[(0, "-45"), (69_900, "45"), (100_000, "0")]), 455, 455).hold(),
            step(Run("ppt_y", &[(0, "#ppt_y-1"), (100_000, "#ppt_y-(0.354*#ppt_w-0.172*#ppt_h)")]), 0, 455).hold(),
            step(Run("ppt_y", &[(0, "#ppt_y-(0.354*#ppt_w-0.172*#ppt_h)"), (100_000, "#ppt_y-(0.354*#ppt_w-0.172*#ppt_h)-#ppt_h/2")]), 455, 156).decel(50_000).back().hold(),
            step(Run("ppt_y", &[(0, "#ppt_y-(0.354*#ppt_w-0.172*#ppt_h)"), (100_000, "#ppt_y")]), 864, 136).hold(),
        ]),
        K::ThinLine => recipe!(39, 0, 500, (100_000, 0), 0, [
            step(Run("ppt_h", &[(0, "#ppt_h/20"), (50_000, "#ppt_h/20"), (100_000, "#ppt_h")]), 0, 500).hold(),
            step(Run("ppt_w", &[(0, "#ppt_w+.3"), (50_000, "#ppt_w+.3"), (100_000, "#ppt_w")]), 0, 500).hold(),
            step(Run("ppt_x", &[(0, "#ppt_x-.3"), (50_000, "#ppt_x"), (100_000, "#ppt_x")]), 0, 500).hold(),
            step(Run("ppt_y", &[(0, "#ppt_y"), (100_000, "#ppt_y")]), 0, 500).hold(),
        ]),
        K::Unfold => recipe!(40, 0, 1_000, (0, 0), 10_000, [
            step(Veil("fade", ""), 0, 1_000),
            step(Run("ppt_x", &[(0, "#ppt_x-.1"), (100_000, "#ppt_x")]), 0, 1_000).hold(),
            step(Run("ppt_y", &[(0, "#ppt_y"), (100_000, "#ppt_y")]), 0, 1_000).hold(),
        ]),
        K::Whip => recipe!(41, 0, 500, (0, 0), 10_000, [
            step(Run("ppt_x", &[(0, "#ppt_x"), (50_000, "#ppt_x+.1"), (100_000, "#ppt_x")]), 0, 500).hold(),
            step(Run("ppt_y", &[(0, "#ppt_y"), (100_000, "#ppt_y")]), 0, 500).hold(),
            step(Run("ppt_h", &[(0, "#ppt_h/10"), (50_000, "#ppt_h+.01"), (100_000, "#ppt_h")]), 0, 500).hold(),
            step(Run("ppt_w", &[(0, "#ppt_w/10"), (50_000, "#ppt_w+.01"), (100_000, "#ppt_w")]), 0, 500).hold(),
            step(Veil("fade", ""), 0, 500).curve("0,0; .5, 1; 1, 1"),
        ]),
        K::Revolve => recipe!(43, 0, 1_000, (0, 0), 0, [
            step(Veil("fade", ""), 0, 100),
            step(Run("ppt_x", &[(0, "#ppt_x"), (100_000, "#ppt_x")]), 0, 400).hold(),
            step(Run("ppt_y", &[(0, "#ppt_y+0.31"), (100_000, "#ppt_y+0.31")]), 0, 400).hold(),
            step(Run("ppt_x", &[(0, "#ppt_x"), (5_000, "#ppt_x+0.0242"), (10_000, "#ppt_x+0.0479"), (15_000, "#ppt_x+0.0704"), (20_000, "#ppt_x+0.0911"), (25_000, "#ppt_x+0.1096"), (30_000, "#ppt_x+0.1254"), (35_000, "#ppt_x+0.1381"), (40_000, "#ppt_x+0.1474"), (45_000, "#ppt_x+0.1531"), (50_000, "#ppt_x+0.1550"), (55_000, "#ppt_x+0.1531"), (60_000, "#ppt_x+0.1474"), (65_000, "#ppt_x+0.1381"), (70_000, "#ppt_x+0.1254"), (75_000, "#ppt_x+0.1096"), (80_000, "#ppt_x+0.0911"), (85_000, "#ppt_x+0.0704"), (90_000, "#ppt_x+0.0479"), (95_000, "#ppt_x+0.0242"), (100_000, "#ppt_x")]), 400, 600).decel(50_000).hold(),
            step(Run("ppt_y", &[(0, "#ppt_y+0.31"), (5_000, "#ppt_y+0.308"), (10_000, "#ppt_y+0.3024"), (15_000, "#ppt_y+0.2931"), (20_000, "#ppt_y+0.2804"), (25_000, "#ppt_y+0.2646"), (30_000, "#ppt_y+0.2461"), (35_000, "#ppt_y+0.2253"), (40_000, "#ppt_y+0.2029"), (45_000, "#ppt_y+0.1792"), (50_000, "#ppt_y+0.155"), (55_000, "#ppt_y+0.1307"), (60_000, "#ppt_y+0.1071"), (65_000, "#ppt_y+0.0846"), (70_000, "#ppt_y+0.0639"), (75_000, "#ppt_y+0.0454"), (80_000, "#ppt_y+0.0296"), (85_000, "#ppt_y+0.0169"), (90_000, "#ppt_y+0.0076"), (95_000, "#ppt_y+0.0019"), (100_000, "#ppt_y")]), 400, 600).decel(50_000).hold(),
        ]),
        K::Sling => recipe!(48, 0, 1_000, (50_000, 0), 0, [
            step(Run("style.rotation", &[(0, "90"), (80_000, "90"), (80_000, "90"), (100_000, "0")]), 0, 1_000).hold(),
            step(Run("ppt_x", &[(0, "-1"), (50_000, "0.95"), (100_000, "#ppt_x")]), 0, 1_000).hold(),
            step(Run("ppt_y", &[(0, "#ppt_y"), (100_000, "#ppt_y")]), 0, 1_000).hold(),
            step(Veil("fade", ""), 0, 1_000),
        ]),
        K::Zip => recipe!(51, 0, 2_000, (0, 0), 0, [
            step(Veil("fade", ""), 0, 770).decel(100_000),
            step(Size(Some((10_000, 10_000)), Some((200_000, 450_000)), None), 0, 770).decel(100_000),
            step(Size(Some((200_000, 450_000)), Some((100_000, 100_000)), None), 770, 1_230).accel(100_000).hold(),
            step(Put("ppt_x", "(0.5)"), 0, 770).hold(),
            step(Lead("ppt_x", "(0.5)", "(#ppt_x)", ""), 770, 1_230).accel(100_000).hold(),
            step(Put("ppt_y", "(#ppt_y+0.4)"), 0, 770).hold(),
            step(Lead("ppt_y", "(#ppt_y+0.4)", "(#ppt_y)", ""), 770, 1_230).accel(100_000).hold(),
        ]),
        K::Arc => recipe!(52, 0, 1_000, (0, 0), 0, [
            step(Size(Some((250_000, 250_000)), Some((100_000, 100_000)), None), 0, 1_000).decel(50_000).hold(),
            step(Way("M -0.46736 0.92887 C -0.37517 0.88508 -0.02552 0.75279 0.0908 0.66613 C 0.20747 0.57948 0.21649 0.50394 0.23177 0.40825 C 0.24705 0.31256 0.22118 0.15964 0.18264 0.09152 C 0.1441 0.02341 0.03802 0.0 0.0 0.0"), 0, 1_000).decel(50_000).hold(),
            step(Veil("fade", ""), 0, 1_000),
        ]),
        K::Glide => recipe!(54, 0, 500, (100_000, 0), 0, [
            step(Run("ppt_w", &[(0, "#ppt_w*0.05"), (100_000, "#ppt_w")]), 0, 500).hold(),
            step(Run("ppt_h", &[(0, "#ppt_h"), (100_000, "#ppt_h")]), 0, 500).hold(),
            step(Run("ppt_x", &[(0, "#ppt_x-.2"), (100_000, "#ppt_x")]), 0, 500).hold(),
            step(Run("ppt_y", &[(0, "#ppt_y"), (100_000, "#ppt_y")]), 0, 500).hold(),
            step(Veil("fade", ""), 0, 500),
        ]),
        K::Flip => recipe!(56, 0, 1_000, (0, 0), 10_000, [
            step(Lead("ppt_w", "", "", "(-#ppt_w*2)"), 0, 500).back().hold().ppt(),
            step(Lead("ppt_x", "", "", "(#ppt_w*0.50)"), 0, 500).decel(50_000).back().hold(),
            step(Lead("ppt_y", "(-#ppt_h/2)", "(#ppt_y)", ""), 0, 1_000).hold(),
            step(Turn(21_600_000), 0, 1_000).hold(),
        ]),
        K::Shimmer => recipe!(36, 0, 500, (0, 0), 10_000, [
            step(Size(None, Some((80_000, 100_000)), None), 0, 250).back().hold(),
            step(Lead("ppt_x", "", "", "(#ppt_w*0.10)"), 0, 250).back().hold(),
            step(Lead("ppt_y", "", "", "(-#ppt_w*0.10)"), 0, 250).back().hold(),
            step(Turn(-480_000), 0, 250).back().hold(),
        ]),
        K::Fold => recipe!(58, 0, 500, (100_000, 0), 0, [
            step(Run("ppt_w", &[(0, "#ppt_w*2.5"), (100_000, "#ppt_w")]), 0, 500).hold(),
            step(Run("ppt_h", &[(0, "#ppt_h*0.01"), (100_000, "#ppt_h")]), 0, 500).hold(),
            step(Run("ppt_x", &[(0, "#ppt_x"), (100_000, "#ppt_x")]), 0, 500).hold(),
            step(Run("ppt_y", &[(0, "#ppt_h+1"), (100_000, "#ppt_y")]), 0, 500).hold(),
            step(Veil("fade", ""), 0, 500),
        ]),
        K::Twirl => recipe!(19, 10, 5_000, (0, 0), 0, [
            step(Run("ppt_w", &[(0, "=#ppt_w*sin(2.5*pi*$)"), (100_000, "1")]), 0, 5_000).hold(),
            step(Run("ppt_h", &[(0, "#ppt_h"), (100_000, "#ppt_h")]), 0, 5_000).hold(),
        ]),
        K::FlashOut => recipe!(11, 0, 1_000, (0, 0), 0, [
            step(Jump("style.visibility", &[(0, "hidden"), (50_000, "visible")]), 0, 1_000),
        ]),
        K::SpiralOut => recipe!(15, 0, 1_000, (0, 0), 0, [
            step(Run("ppt_w", &[(0, "ppt_w"), (100_000, "0")]), 0, 1_000),
            step(Run("ppt_h", &[(0, "ppt_h"), (100_000, "0")]), 0, 1_000),
            step(Run("ppt_x", &[(0, "ppt_x"), (5_000, "ppt_x+-0.0500*(ppt_x*0.9511+(1-ppt_y)*0.3090)"), (10_000, "ppt_x+-0.1000*(ppt_x*0.8090+(1-ppt_y)*0.5878)"), (15_000, "ppt_x+-0.1500*(ppt_x*0.5878+(1-ppt_y)*0.8090)"), (20_000, "ppt_x+-0.2000*(ppt_x*0.3090+(1-ppt_y)*0.9511)"), (25_000, "ppt_x+-0.2500*(ppt_x*-0.0000+(1-ppt_y)*1.0000)"), (30_000, "ppt_x+-0.3000*(ppt_x*-0.3090+(1-ppt_y)*0.9511)"), (35_000, "ppt_x+-0.3500*(ppt_x*-0.5878+(1-ppt_y)*0.8090)"), (40_000, "ppt_x+-0.4000*(ppt_x*-0.8090+(1-ppt_y)*0.5878)"), (45_000, "ppt_x+-0.4500*(ppt_x*-0.9511+(1-ppt_y)*0.3090)"), (50_000, "ppt_x+-0.5000*(ppt_x*-1.0000+(1-ppt_y)*-0.0000)"), (55_000, "ppt_x+-0.5500*(ppt_x*-0.9511+(1-ppt_y)*-0.3090)"), (60_000, "ppt_x+-0.6000*(ppt_x*-0.8090+(1-ppt_y)*-0.5878)"), (65_000, "ppt_x+-0.6500*(ppt_x*-0.5878+(1-ppt_y)*-0.8090)"), (70_000, "ppt_x+-0.7000*(ppt_x*-0.3090+(1-ppt_y)*-0.9511)"), (75_000, "ppt_x+-0.7500*(ppt_x*0.0000+(1-ppt_y)*-1.0000)"), (80_000, "ppt_x+-0.8000*(ppt_x*0.3090+(1-ppt_y)*-0.9511)"), (85_000, "ppt_x+-0.8500*(ppt_x*0.5878+(1-ppt_y)*-0.8090)"), (90_000, "ppt_x+-0.9000*(ppt_x*0.8090+(1-ppt_y)*-0.5878)"), (95_000, "ppt_x+-0.9500*(ppt_x*0.9511+(1-ppt_y)*-0.3090)"), (100_000, "ppt_x+-1.0000*(ppt_x*1.0000+(1-ppt_y)*0.0000)")]), 0, 1_000),
            step(Run("ppt_y", &[(0, "ppt_y"), (5_000, "ppt_y+-0.0500*(ppt_x*0.3090-(1-ppt_y)*0.9511)"), (10_000, "ppt_y+-0.1000*(ppt_x*0.5878-(1-ppt_y)*0.8090)"), (15_000, "ppt_y+-0.1500*(ppt_x*0.8090-(1-ppt_y)*0.5878)"), (20_000, "ppt_y+-0.2000*(ppt_x*0.9511-(1-ppt_y)*0.3090)"), (25_000, "ppt_y+-0.2500*(ppt_x*1.0000-(1-ppt_y)*-0.0000)"), (30_000, "ppt_y+-0.3000*(ppt_x*0.9511-(1-ppt_y)*-0.3090)"), (35_000, "ppt_y+-0.3500*(ppt_x*0.8090-(1-ppt_y)*-0.5878)"), (40_000, "ppt_y+-0.4000*(ppt_x*0.5878-(1-ppt_y)*-0.8090)"), (45_000, "ppt_y+-0.4500*(ppt_x*0.3090-(1-ppt_y)*-0.9511)"), (50_000, "ppt_y+-0.5000*(ppt_x*-0.0000-(1-ppt_y)*-1.0000)"), (55_000, "ppt_y+-0.5500*(ppt_x*-0.3090-(1-ppt_y)*-0.9511)"), (60_000, "ppt_y+-0.6000*(ppt_x*-0.5878-(1-ppt_y)*-0.8090)"), (65_000, "ppt_y+-0.6500*(ppt_x*-0.8090-(1-ppt_y)*-0.5878)"), (70_000, "ppt_y+-0.7000*(ppt_x*-0.9511-(1-ppt_y)*-0.3090)"), (75_000, "ppt_y+-0.7500*(ppt_x*-1.0000-(1-ppt_y)*0.0000)"), (80_000, "ppt_y+-0.8000*(ppt_x*-0.9511-(1-ppt_y)*0.3090)"), (85_000, "ppt_y+-0.8500*(ppt_x*-0.8090-(1-ppt_y)*0.5878)"), (90_000, "ppt_y+-0.9000*(ppt_x*-0.5878-(1-ppt_y)*0.8090)"), (95_000, "ppt_y+-0.9500*(ppt_x*-0.3090-(1-ppt_y)*0.9511)"), (100_000, "ppt_y+-1.0000*(ppt_x*0.0000-(1-ppt_y)*1.0000)")]), 0, 1_000),
        ]),
        K::BoomerangOut => recipe!(25, 0, 1_000, (0, 0), 0, [
            step(Veil("fade", ""), 0, 1_000).accel(50_000),
            step(Run("ppt_y", &[(0, "ppt_y"), (100_000, "ppt_y+.1")]), 0, 500).accel(50_000),
            step(Run("ppt_y", &[(0, "ppt_y"), (100_000, "ppt_y-.1")]), 500, 500).decel(50_000),
            step(Run("ppt_x", &[(0, "ppt_x"), (100_000, "ppt_x+.4")]), 500, 500).accel(50_000),
            step(Run("ppt_h", &[(0, "ppt_h"), (100_000, "ppt_h")]), 0, 1_000),
            step(Run("ppt_w", &[(0, "ppt_w"), (100_000, "ppt_w*.05")]), 0, 500).accel(50_000),
            step(Run("ppt_w", &[(0, "ppt_w"), (100_000, "ppt_w/.05")]), 500, 500).decel(50_000),
            step(Run("style.rotation", &[(0, "0"), (100_000, "-90")]), 500, 500).accel(50_000),
        ]),
        K::ColorRevealOut => recipe!(27, 0, 80, (0, 0), 50_000, [
            step(Change("style.color"), 0, 80).child(),
            step(Change("fillcolor"), 0, 80),
            step(Put("fill.type", "solid"), 0, 80),
        ]),
        K::CreditsOut => recipe!(28, 0, 15_000, (0, 0), 0, [
            step(Run("ppt_x", &[(0, "ppt_x"), (100_000, "ppt_x")]), 0, 15_000),
            step(Run("ppt_y", &[(0, "ppt_y-1"), (100_000, "ppt_y+1")]), 0, 15_000),
        ]),
        K::EaseOut => recipe!(29, 0, 1_000, (0, 0), 0, [
            step(Run("ppt_x", &[(0, "ppt_x"), (100_000, "ppt_x-.2")]), 0, 1_000),
            step(Run("ppt_y", &[(0, "ppt_y"), (100_000, "ppt_y")]), 0, 1_000),
            step(Veil("fade", ""), 0, 1_000),
        ]),
        K::DriftOut => recipe!(30, 0, 1_000, (0, 0), 0, [
            step(Veil("fade", ""), 200, 800).accel(100_000),
            step(Run("style.rotation", &[(0, "0"), (100_000, "-90")]), 200, 800).accel(100_000),
            step(Run("ppt_x", &[(0, "ppt_x"), (100_000, "ppt_x-0.05")]), 0, 200).decel(100_000),
            step(Run("ppt_y", &[(0, "ppt_y"), (100_000, "ppt_y+0.1")]), 0, 200).decel(100_000),
            step(Run("ppt_x", &[(0, "ppt_x"), (100_000, "ppt_x+0.4+0.05")]), 200, 800).accel(100_000),
            step(Run("ppt_y", &[(0, "ppt_y"), (100_000, "ppt_y-0.4-0.1")]), 200, 800).accel(100_000),
        ]),
        K::LightSpeedOut => recipe!(34, 0, 1_000, (0, 0), 0, [
            step(Lead("ppt_x", "(ppt_x)", "(ppt_x+1)", ""), 0, 1_000),
            step(Lead("xshear", "0", "-1.0", ""), 0, 200).accel(50_000),
            step(Put("xshear", "-1.0"), 200, 800),
        ]),
        K::PinwheelOut => recipe!(35, 0, 2_000, (0, 0), 0, [
            step(Veil("fade", ""), 0, 2_000),
            step(Run("style.rotation", &[(0, "0"), (100_000, "720")]), 0, 2_000),
            step(Run("ppt_h", &[(0, "ppt_h"), (100_000, "0")]), 0, 2_000),
            step(Run("ppt_w", &[(0, "ppt_w"), (100_000, "0")]), 0, 2_000),
        ]),
        K::SwishOut => recipe!(38, 0, 1_000, (50_000, 0), 50_000, [
            step(Run("style.rotation", &[(0, "0"), (100_000, "45")]), 0, 1_000),
            step(Run("ppt_y", &[(0, "ppt_y"), (100_000, "ppt_y+1")]), 0, 1_000),
        ]),
        K::ThinLineOut => recipe!(39, 0, 500, (0, 100_000), 0, [
            step(Run("ppt_h", &[(0, "ppt_h"), (50_000, "ppt_h/20"), (100_000, "ppt_h/20")]), 0, 500),
            step(Run("ppt_w", &[(0, "ppt_w"), (50_000, "ppt_w+.3"), (100_000, "ppt_w+.3")]), 0, 500),
            step(Run("ppt_x", &[(0, "ppt_x"), (50_000, "ppt_x"), (100_000, "ppt_x-.3")]), 0, 500),
            step(Run("ppt_y", &[(0, "ppt_y"), (100_000, "ppt_y")]), 0, 500),
        ]),
        K::UnfoldOut => recipe!(40, 0, 1_000, (0, 0), 10_000, [
            step(Veil("fade", ""), 0, 1_000),
            step(Run("ppt_x", &[(0, "ppt_x"), (100_000, "ppt_x-.1")]), 0, 1_000),
            step(Run("ppt_y", &[(0, "ppt_y"), (100_000, "ppt_y")]), 0, 1_000),
        ]),
        K::WhipOut => recipe!(41, 0, 500, (0, 0), 10_000, [
            step(Run("ppt_x", &[(0, "ppt_x"), (50_000, "ppt_x+.1"), (100_000, "ppt_x")]), 0, 500),
            step(Run("ppt_y", &[(0, "ppt_y"), (100_000, "ppt_y")]), 0, 500),
            step(Run("ppt_h", &[(0, "ppt_h"), (50_000, "ppt_h+.01"), (100_000, "ppt_h/10")]), 0, 500),
            step(Run("ppt_w", &[(0, "ppt_w"), (50_000, "ppt_w+.01"), (100_000, "ppt_w/10")]), 0, 500),
            step(Veil("fade", ""), 0, 500).curve("0,0; .5, 0; 1, 1"),
        ]),
        K::RevolveOut => recipe!(43, 0, 1_000, (0, 0), 0, [
            step(Run("ppt_x", &[(0, "ppt_x"), (5_000, "ppt_x+0.0242"), (10_000, "ppt_x+0.0479"), (15_000, "ppt_x+0.0704"), (20_000, "ppt_x+0.0911"), (25_000, "ppt_x+0.1096"), (30_000, "ppt_x+0.1254"), (35_000, "ppt_x+0.1381"), (40_000, "ppt_x+0.1474"), (45_000, "ppt_x+0.1531"), (50_000, "ppt_x+0.155"), (55_000, "ppt_x+0.1531"), (60_000, "ppt_x+0.1474"), (65_000, "ppt_x+0.1381"), (70_000, "ppt_x+0.1254"), (75_000, "ppt_x+0.1096"), (80_000, "ppt_x+0.0911"), (85_000, "ppt_x+0.0704"), (90_000, "ppt_x+0.0479"), (95_000, "ppt_x+0.0242"), (100_000, "ppt_x")]), 0, 600).decel(50_000),
            step(Run("ppt_x", &[(0, "ppt_x"), (100_000, "ppt_x")]), 600, 400),
            step(Run("ppt_y", &[(0, "ppt_y"), (5_000, "ppt_y+0.0019"), (10_000, "ppt_y+0.0076"), (15_000, "ppt_y+0.0169"), (20_000, "ppt_y+0.0296"), (25_000, "ppt_y+0.0454"), (30_000, "ppt_y+0.0639"), (35_000, "ppt_y+0.0846"), (40_000, "ppt_y+0.1071"), (45_000, "ppt_y+0.1307"), (50_000, "ppt_y+0.155"), (55_000, "ppt_y+0.1792"), (60_000, "ppt_y+0.2029"), (65_000, "ppt_y+0.2253"), (70_000, "ppt_y+0.2461"), (75_000, "ppt_y+0.2646"), (80_000, "ppt_y+0.2804"), (85_000, "ppt_y+0.2931"), (90_000, "ppt_y+0.3024"), (95_000, "ppt_y+0.308"), (100_000, "ppt_y+0.31")]), 0, 600).decel(50_000),
            step(Run("ppt_y", &[(0, "ppt_y"), (100_000, "ppt_y")]), 600, 400),
            step(Veil("fade", ""), 900, 100),
        ]),
        K::SlingOut => recipe!(48, 0, 1_000, (0, 50_000), 0, [
            step(Run("style.rotation", &[(0, "0"), (20_000, "90"), (20_000, "90"), (100_000, "90")]), 0, 1_000),
            step(Run("ppt_x", &[(0, "ppt_x"), (50_000, "0.95"), (100_000, "-1")]), 0, 1_000),
            step(Run("ppt_y", &[(0, "ppt_y"), (100_000, "ppt_y")]), 0, 1_000),
            step(Veil("fade", ""), 0, 1_000),
        ]),
        K::ZipOut => recipe!(51, 0, 2_000, (0, 0), 0, [
            step(Veil("fade", ""), 1_230, 770).accel(100_000),
            step(Size(Some((200_000, 450_000)), Some((10_000, 10_000)), None), 1_230, 770).accel(100_000),
            step(Size(Some((100_000, 100_000)), Some((200_000, 450_000)), None), 0, 1_230).decel(100_000),
            step(Lead("ppt_x", "(ppt_x)", "(0.5)", ""), 0, 1_230).decel(100_000),
            step(Lead("ppt_x", "(0.5)", "(0.5)", ""), 1_230, 770),
            step(Lead("ppt_y", "(ppt_y)", "(ppt_y+0.4)", ""), 0, 1_230).decel(100_000),
            step(Lead("ppt_y", "(ppt_y)", "(ppt_y)", ""), 1_230, 770),
        ]),
        K::ArcOut => recipe!(52, 0, 1_000, (0, 0), 0, [
            step(Size(Some((100_000, 100_000)), Some((250_000, 250_000)), None), 0, 1_000).accel(50_000),
            step(Way("M 0.0000 0.0000 C 0.03802 0.0 0.1441 0.02341 0.1826 0.0915 C 0.22118 0.15964 0.24705 0.31256 0.2318 0.4083 C 0.21649 0.50394 0.20747 0.57948 0.0908 0.6661 C -0.02552 0.75279 -0.37517 0.88508 -0.4674 0.9289"), 0, 1_000).accel(50_000),
            step(Veil("fade", ""), 0, 1_000),
        ]),
        K::GlideOut => recipe!(54, 0, 500, (0, 100_000), 0, [
            step(Run("ppt_w", &[(0, "ppt_w"), (100_000, "ppt_w*0.05")]), 0, 500),
            step(Run("ppt_h", &[(0, "ppt_h"), (100_000, "ppt_h")]), 0, 500),
            step(Run("ppt_x", &[(0, "ppt_x"), (100_000, "ppt_x-.2")]), 0, 500),
            step(Run("ppt_y", &[(0, "ppt_y"), (100_000, "ppt_y")]), 0, 500),
            step(Veil("fade", ""), 0, 500),
        ]),
        K::FlipOut => recipe!(56, 0, 1_000, (0, 0), 10_000, [
            step(Lead("ppt_w", "(ppt_w)", "(-ppt_w*2)", ""), 0, 500).back().ppt(),
            step(Lead("ppt_x", "", "", "(ppt_w*0.50)"), 0, 500).decel(50_000).back(),
            step(Lead("ppt_y", "(ppt_y)", "(1+ppt_h/2)", ""), 0, 1_000),
            step(Turn(21_600_000), 0, 1_000),
        ]),
        K::FoldOut => recipe!(58, 0, 500, (0, 100_000), 0, [
            step(Run("ppt_w", &[(0, "ppt_w"), (100_000, "ppt_w*2.5")]), 0, 500),
            step(Run("ppt_h", &[(0, "ppt_h"), (100_000, "ppt_h*0.01")]), 0, 500),
            step(Run("ppt_x", &[(0, "ppt_x"), (100_000, "ppt_x")]), 0, 500),
            step(Run("ppt_y", &[(0, "ppt_y"), (100_000, "ppt_h+1")]), 0, 500),
            step(Veil("fade", ""), 0, 500),
        ]),
        K::TwirlOut => recipe!(19, 10, 5_000, (0, 0), 0, [
            step(Run("ppt_h", &[(0, "ppt_h"), (100_000, "ppt_h")]), 0, 5_000),
            step(Run("ppt_w", &[(0, "ppt_w"), (5_000, "0.92*ppt_w"), (10_000, "0.71*ppt_w"), (15_000, "0.38*ppt_w"), (20_000, "0"), (25_000, "-0.38*ppt_w"), (30_000, "-0.71*ppt_w"), (35_000, "-0.92*ppt_w"), (40_000, "-ppt_w"), (45_000, "-0.92*ppt_w"), (50_000, "-0.71*ppt_w"), (55_000, "-0.38*ppt_w"), (60_000, "0"), (65_000, "0.38*ppt_w"), (70_000, "0.71*ppt_w"), (75_000, "0.92*ppt_w"), (80_000, "ppt_w"), (85_000, "0.92*ppt_w"), (90_000, "0.71*ppt_w"), (95_000, "0.38*ppt_w"), (100_000, "0")]), 0, 5_000),
        ]),
        K::BoldFlash => recipe!(10, 0, 2_000, (0, 0), 0, [
            step(Jump("style.fontWeight", &[(0, "normal"), (50_000, "bold"), (60_000, "normal"), (100_000, "normal")]), 0, 2_000).hold().child(),
        ]),
        K::Blast => recipe!(14, 0, 2_000, (0, 0), 0, [
            step(Paint("style.color", false), 100, 1_900).hold().child(),
            step(Paint("fillColor", false), 100, 1_900).hold(),
            step(Put("fill.type", "solid"), 100, 1_900).hold(),
            step(Put("fill.on", "true"), 100, 1_900).hold(),
            step(Size(Some((100_000, 100_000)), Some((100_000, 5_000)), None), 0, 200).hold(),
            step(Size(Some((100_000, 5_000)), Some((120_000, 150_000)), None), 200, 200).hold(),
            step(Size(None, Some((120_000, 150_000)), None), 1_400, 600).hold(),
        ]),
        K::BrushColor => recipe!(16, 0, 500, (0, 0), 4_000, [
            step(Paint("style.color", true), 0, 500).hold().child(),
            step(Paint("fillcolor", true), 0, 500).hold(),
            step(Put("fill.type", "solid"), 0, 500).hold(),
        ]),
        K::ColorBlend => recipe!(19, 0, 500, (0, 0), 0, [
            step(Paint("style.color", false), 0, 500).hold().child(),
            step(Paint("fillcolor", false), 0, 500).hold(),
            step(Put("fill.type", "solid"), 0, 500).hold(),
            step(Put("fill.on", "true"), 0, 500).hold(),
        ]),
        K::ColorWave => recipe!(20, 0, 1_000, (0, 0), 10_000, [
            step(Paint("style.color", true), 0, 500).back().hold().child(),
            step(Paint("fillcolor", true), 0, 500).back().hold(),
            step(Put("fill.type", "solid"), 0, 500).back().hold(),
        ]),
        K::HueBack => recipe!(22, 0, 500, (0, 0), 0, [
            step(Hue("style.color", -7_200_000), 0, 500).hold().child(),
            step(Hue("fillcolor", -7_200_000), 0, 500).hold(),
            step(Hue("stroke.color", -7_200_000), 0, 500).hold(),
            step(Put("fill.type", "solid"), 0, 500).hold(),
        ]),
        K::GrowWithColor => recipe!(28, 0, 500, (0, 0), 10_000, [
            step(Paint("style.color", false), 0, 500).hold().child(),
            step(Paint("fillcolor", false), 0, 500).hold(),
            step(Put("fill.type", "solid"), 0, 500).hold(),
            step(Lead("style.fontSize", "", "1.5", ""), 0, 500).hold().child(),
        ]),
        K::StyleEmphasis => recipe!(31, 0, 500, (0, 0), 0, [
            step(Paint("style.color", true), 0, 500).hold().child(),
            step(Put("style.fontStyle", "italic"), 0, 500).hold().child(),
            step(Put("style.fontWeight", "bold"), 0, 500).hold(),
            step(Put("style.textDecorationUnderline", "true"), 0, 500).hold(),
        ]),
        K::VerticalGrow => recipe!(33, 0, 3_000, (0, 0), 0, [
            step(Paint("style.color", false), 0, 1_500).accel(50_000).back().hold().child().curve("0, 0; .33333, 1; 1, 1"),
            step(Paint("fillcolor", false), 0, 1_500).accel(50_000).back().hold().curve("0, 0; .33333, 1; 1, 1"),
            step(Put("fill.type", "solid"), 0, 3_000).hold(),
            step(Put("fill.on", "true"), 0, 3_000).hold(),
            step(Size(Some((100_000, 100_000)), Some((100_000, 140_000)), None), 0, 1_500).accel(50_000).back().hold().curve("0, 0; .33333, 1; 1, 1"),
        ]),
        _ => return None,
    })
}

/// The ready-made ways of a move: the name, the number PowerPoint knows it
/// by, and the way in shares of the slide.
#[rustfmt::skip]
pub(crate) const WAYS: &[(&str, u32, &str)] = &[
    ("circle", 1, "M 0 0 C 0.069 0 0.125 0.056 0.125 0.125 C 0.125 0.194 0.069 0.25 0 0.25 C -0.069 0.25 -0.125 0.194 -0.125 0.125 C -0.125 0.056 -0.069 0 0 0 Z"),
    ("right_triangle", 2, "M 0 0 L 0 -0.147 L 0.25 0 L 0 0 Z"),
    ("diamond", 3, "M 0 0 L 0.125 -0.084 L 0.25 0 L 0.125 0.084 L 0 0 Z"),
    ("hexagon", 4, "M 0 0 L 0.125 0 L 0.188 0.109 L 0.125 0.217 L 0 0.217 L -0.063 0.109 L 0 0 Z"),
    ("star_5", 5, "M 0 0 L 0.029 0.091 L 0.125 0.091 L 0.048 0.147 L 0.077 0.238 L 0 0.182 L -0.077 0.238 L -0.048 0.147 L -0.125 0.091 L -0.029 0.091 L 0 0 Z"),
    ("moon", 6, "M 0 0 C -0.014 -0.005 -0.029 -0.009 -0.044 -0.009 C -0.114 -0.009 -0.169 0.048 -0.169 0.117 C -0.169 0.185 -0.114 0.241 -0.044 0.241 C -0.029 0.241 -0.014 0.238 0 0.233 C -0.047 0.215 -0.08 0.17 -0.08 0.117 C -0.08 0.063 -0.047 0.018 0 0 Z"),
    ("square", 7, "M 0 0 L 0.25 0 L 0.25 0.25 L 0 0.25 L 0 0 Z"),
    ("trapezoid", 8, "M 0 0 L 0.167 0 L 0.21 0.167 L -0.04 0.167 L 0 0 Z"),
    ("heart", 9, "M 0 0 C 0.012 -0.018 0.033 -0.044 0.058 -0.044 C 0.095 -0.044 0.125 -0.017 0.125 0.017 C 0.125 0.028 0.122 0.038 0.116 0.047 C 0.117 0.047 0 0.182 0 0.183 C 0 0.182 -0.117 0.047 -0.116 0.047 C -0.122 0.038 -0.125 0.028 -0.125 0.017 C -0.125 -0.017 -0.095 -0.044 -0.057 -0.044 C -0.033 -0.044 -0.012 -0.018 0 0 Z"),
    ("octagon", 10, "M 0 0 L 0.073 -0.073 L 0.177 -0.073 L 0.25 0 L 0.25 0.104 L 0.177 0.177 L 0.073 0.177 L 0 0.104 L 0 0 Z"),
    ("star_6", 11, "M 0 0 L 0.036 0.062 L 0.108 0.062 L 0.072 0.125 L 0.108 0.187 L 0.036 0.187 L 0 0.25 L -0.036 0.187 L -0.108 0.187 L -0.072 0.125 L -0.108 0.062 L -0.036 0.062 L 0 0 Z"),
    ("football", 12, "M 0 0 C 0.03 -0.038 0.075 -0.062 0.125 -0.062 C 0.175 -0.062 0.22 -0.038 0.25 0 C 0.22 0.038 0.175 0.062 0.125 0.062 C 0.075 0.062 0.03 0.038 0 0 Z"),
    ("triangle", 13, "M 0 0 L 0.125 0.216 L -0.125 0.216 L 0 0 Z"),
    ("parallelogram", 14, "M 0 0 L 0.178 0 L 0.25 0.121 L 0.072 0.121 L 0 0 Z"),
    ("pentagon", 15, "M 0 0 L 0.125 0.091 L 0.077 0.238 L -0.077 0.238 L -0.125 0.091 L 0 0 Z"),
    ("star_4", 16, "M 0 0 L 0.091 -0.034 L 0.125 -0.125 L 0.158 -0.034 L 0.249 0 L 0.158 0.034 L 0.125 0.125 L 0.091 0.034 L 0 0 Z"),
    ("star_8", 17, "M 0 0 L 0.052 0 L 0.089 -0.037 L 0.125 0 L 0.177 0 L 0.177 0.052 L 0.213 0.089 L 0.177 0.125 L 0.177 0.177 L 0.125 0.177 L 0.089 0.213 L 0.052 0.177 L 0 0.177 L 0 0.125 L -0.037 0.089 L 0 0.052 L 0 0 Z"),
    ("teardrop", 18, "M 0 0 C 0.001 0.034 0.011 0.065 0.028 0.085 C 0.028 0.086 0.055 0.113 0.055 0.112 C 0.07 0.127 0.079 0.148 0.079 0.17 C 0.079 0.214 0.044 0.249 0 0.25 C -0.044 0.249 -0.079 0.214 -0.079 0.17 C -0.079 0.148 -0.07 0.127 -0.055 0.112 C -0.055 0.113 -0.028 0.086 -0.028 0.085 C -0.011 0.065 -0.001 0.034 0 0 Z"),
    ("pointy_star", 19, "M 0 0 C 0.069 0 0.124 -0.056 0.124 -0.125 C 0.124 -0.056 0.179 -0.001 0.248 -0.001 C 0.179 -0.001 0.125 0.056 0.125 0.125 C 0.125 0.056 0.069 0 0 0 Z"),
    ("curved_square", 20, "M 0 0 C 0 -0.032 0.026 -0.058 0.058 -0.058 L 0.192 -0.058 C 0.224 -0.058 0.25 -0.032 0.25 0 L 0.25 0.132 C 0.25 0.164 0.224 0.191 0.192 0.191 L 0.058 0.191 C 0.026 0.191 0 0.164 0 0.132 Z"),
    ("curved_x", 21, "M 0 0 C 0.006 0.006 0.011 0.011 0.015 0.017 C 0.02 0.011 0.024 0.006 0.03 0 C 0.065 -0.035 0.107 -0.05 0.124 -0.034 C 0.14 -0.017 0.125 0.025 0.09 0.06 C 0.084 0.065 0.079 0.07 0.073 0.075 C 0.079 0.079 0.084 0.084 0.09 0.09 C 0.125 0.125 0.14 0.167 0.124 0.183 C 0.107 0.2 0.065 0.185 0.03 0.15 C 0.024 0.144 0.02 0.139 0.015 0.133 C 0.011 0.139 0.006 0.144 0 0.15 C -0.035 0.185 -0.077 0.2 -0.094 0.183 C -0.11 0.167 -0.095 0.125 -0.06 0.09 C -0.054 0.084 -0.049 0.079 -0.043 0.075 C -0.049 0.07 -0.054 0.065 -0.06 0.06 C -0.095 0.025 -0.11 -0.017 -0.094 -0.034 C -0.077 -0.05 -0.035 -0.035 0 0 Z"),
    ("eight", 22, "M 0 0 C 0.033 0 0.06 0.027 0.06 0.06 C 0.06 0.099 0.03 0.113 0.012 0.119 L -0.012 0.125 C -0.03 0.131 -0.06 0.146 -0.06 0.19 C -0.06 0.218 -0.033 0.25 0 0.25 C 0.033 0.25 0.06 0.218 0.06 0.19 C 0.06 0.146 0.03 0.131 0.012 0.125 L -0.012 0.119 C -0.03 0.113 -0.06 0.099 -0.06 0.06 C -0.06 0.027 -0.033 0 0 0 Z"),
    ("curvy_star", 23, "M 0 0 C 0.072 0.058 0.1 0.152 0.077 0.238 C -0.015 0.233 -0.093 0.173 -0.125 0.091 C -0.047 0.04 0.051 0.043 0.125 0.091 C 0.092 0.178 0.011 0.233 -0.077 0.238 C -0.101 0.148 -0.068 0.056 0 0 Z"),
    ("loops", 24, "M 0 0 C 0.023 0.001 0.042 0.009 0.052 0.021 L 0.075 0.049 C 0.08 0.055 0.088 0.058 0.098 0.058 C 0.112 0.058 0.124 0.05 0.125 0.038 C 0.124 0.028 0.112 0.019 0.098 0.019 C 0.088 0.019 0.08 0.023 0.075 0.028 L 0.052 0.056 C 0.042 0.068 0.023 0.076 0 0.077 C -0.023 0.076 -0.042 0.068 -0.052 0.056 L -0.075 0.028 C -0.08 0.023 -0.088 0.019 -0.098 0.019 C -0.112 0.019 -0.124 0.028 -0.125 0.038 C -0.124 0.05 -0.112 0.058 -0.098 0.058 C -0.088 0.058 -0.08 0.055 -0.075 0.049 L -0.052 0.021 C -0.042 0.009 -0.023 0.001 0 0 Z"),
    ("buzzsaw", 25, "M 0 0 C -0.022 -0.017 -0.033 -0.046 -0.027 -0.075 C -0.024 -0.085 -0.02 -0.095 -0.014 -0.103 C -0.01 -0.08 0.004 -0.059 0.025 -0.046 C 0.025 -0.074 0.041 -0.101 0.068 -0.113 C 0.077 -0.118 0.087 -0.12 0.097 -0.121 C 0.082 -0.104 0.074 -0.08 0.077 -0.055 C 0.099 -0.073 0.13 -0.077 0.157 -0.064 C 0.166 -0.06 0.175 -0.053 0.181 -0.046 C 0.158 -0.048 0.134 -0.039 0.117 -0.021 C 0.144 -0.015 0.167 0.006 0.174 0.035 C 0.176 0.045 0.176 0.055 0.174 0.065 C 0.161 0.046 0.139 0.033 0.115 0.031 C 0.127 0.056 0.124 0.087 0.106 0.11 C 0.099 0.118 0.091 0.125 0.082 0.129 C 0.089 0.107 0.085 0.082 0.072 0.062 C 0.06 0.087 0.034 0.104 0.004 0.104 C -0.007 0.104 -0.017 0.102 -0.026 0.098 C -0.004 0.09 0.013 0.071 0.021 0.048 C -0.007 0.054 -0.036 0.045 -0.055 0.022 C -0.062 0.013 -0.066 0.004 -0.069 -0.006 C -0.049 0.007 -0.023 0.009 0 0 Z"),
    ("eight_lying", 26, "M 0 0 C 0 0.033 0.027 0.06 0.06 0.06 C 0.099 0.06 0.113 0.03 0.119 0.012 L 0.125 -0.012 C 0.131 -0.03 0.146 -0.06 0.19 -0.06 C 0.218 -0.06 0.25 -0.033 0.25 0 C 0.25 0.033 0.218 0.06 0.19 0.06 C 0.146 0.06 0.131 0.03 0.125 0.012 L 0.119 -0.012 C 0.113 -0.03 0.099 -0.06 0.06 -0.06 C 0.027 -0.06 0 -0.033 0 0 Z"),
    ("peanut", 27, "M 0 0 C 0.038 0 0.069 0.031 0.069 0.069 C 0.069 0.094 0.056 0.116 0.037 0.129 C 0.037 0.129 0.036 0.129 0.036 0.129 C 0.029 0.134 0.025 0.142 0.025 0.151 C 0.025 0.159 0.029 0.166 0.034 0.171 C 0.042 0.179 0.047 0.191 0.047 0.203 C 0.047 0.229 0.026 0.25 0 0.25 C -0.026 0.25 -0.047 0.229 -0.047 0.203 C -0.047 0.191 -0.042 0.179 -0.034 0.171 C -0.029 0.166 -0.026 0.159 -0.026 0.151 C -0.026 0.142 -0.03 0.134 -0.036 0.129 C -0.036 0.129 -0.037 0.129 -0.037 0.129 C -0.057 0.116 -0.07 0.094 -0.07 0.069 C -0.07 0.031 -0.039 0 0 0 C 0 0 0 0 0 0 Z"),
    ("four_loops", 28, "M 0 0 C 0.017 0 0.031 0.014 0.031 0.031 C 0.031 0.049 0.017 0.063 0 0.063 C -0.017 0.063 -0.031 0.077 -0.031 0.094 C -0.031 0.111 -0.017 0.125 0 0.125 C 0.017 0.125 0.031 0.139 0.031 0.156 C 0.031 0.173 0.017 0.187 0 0.187 C -0.017 0.187 -0.031 0.201 -0.031 0.219 C -0.031 0.236 -0.017 0.25 0 0.25 C 0.017 0.25 0.031 0.236 0.031 0.219 C 0.031 0.201 0.017 0.187 0 0.187 C -0.017 0.187 -0.031 0.173 -0.031 0.156 C -0.031 0.139 -0.017 0.125 0 0.125 C 0.017 0.125 0.031 0.111 0.031 0.094 C 0.031 0.077 0.017 0.063 0 0.063 C -0.017 0.063 -0.031 0.049 -0.031 0.031 C -0.031 0.014 -0.017 0 0 0 Z"),
    ("neutron", 29, "M 0 0 C 0.007 -0.01 0.014 -0.021 0.021 -0.035 C 0.04 -0.075 0.045 -0.114 0.031 -0.12 C 0.017 -0.127 -0.01 -0.099 -0.029 -0.059 C -0.039 -0.038 -0.045 -0.018 -0.047 -0.003 C -0.05 0.009 -0.051 0.021 -0.051 0.035 C -0.051 0.08 -0.038 0.117 -0.023 0.117 C -0.008 0.117 0.005 0.08 0.005 0.035 C 0.005 0.014 0.002 -0.006 -0.003 -0.02 C -0.005 -0.032 -0.01 -0.045 -0.016 -0.058 C -0.036 -0.099 -0.063 -0.127 -0.077 -0.12 C -0.091 -0.113 -0.086 -0.075 -0.066 -0.034 C -0.058 -0.015 -0.047 0.001 -0.036 0.012 C -0.028 0.022 -0.019 0.031 -0.007 0.04 C 0.029 0.069 0.065 0.082 0.075 0.07 C 0.084 0.058 0.064 0.025 0.028 -0.003 C 0.013 -0.015 -0.003 -0.024 -0.016 -0.03 C -0.028 -0.036 -0.043 -0.041 -0.059 -0.044 C -0.103 -0.054 -0.141 -0.051 -0.144 -0.035 C -0.148 -0.02 -0.115 0 -0.071 0.01 C -0.051 0.014 -0.032 0.016 -0.017 0.015 C -0.004 0.015 0.01 0.013 0.025 0.01 C 0.069 0 0.102 -0.021 0.098 -0.036 C 0.095 -0.051 0.057 -0.055 0.013 -0.045 C -0.008 -0.04 -0.027 -0.033 -0.04 -0.025 C -0.051 -0.019 -0.062 -0.012 -0.074 -0.003 C -0.109 0.026 -0.13 0.058 -0.12 0.07 C -0.111 0.082 -0.074 0.069 -0.039 0.041 C -0.022 0.027 -0.008 0.013 0 0 Z"),
    ("swoosh", 30, "M 0 0 C 0 0 0.017 -0.065 0.017 -0.065 C 0.034 -0.118 0.061 -0.139 0.1 -0.139 C 0.12 -0.139 0.138 -0.131 0.152 -0.118 C 0.162 -0.109 0.174 -0.104 0.187 -0.104 C 0.212 -0.104 0.233 -0.122 0.241 -0.148 C 0.241 -0.148 0.25 -0.179 0.25 -0.179 C 0.25 -0.179 0.232 -0.113 0.232 -0.113 C 0.215 -0.061 0.188 -0.04 0.15 -0.04 C 0.13 -0.04 0.111 -0.048 0.096 -0.062 C 0.087 -0.07 0.075 -0.075 0.063 -0.075 C 0.038 -0.075 0.017 -0.057 0.009 -0.031 C 0.009 -0.031 0 0 0 0 Z"),
    ("bean", 31, "M 0 0 C 0.002 -0.003 0.012 -0.034 0.037 -0.032 C 0.075 -0.029 0.09 -0.007 0.125 -0.029 C 0.147 -0.042 0.173 -0.075 0.192 -0.074 C 0.235 -0.073 0.244 -0.039 0.244 -0.008 C 0.245 0.036 0.189 0.073 0.121 0.077 C 0.052 0.08 -0.005 0.033 0 0 Z"),
    ("plus", 32, "M 0 0 C -0.118 -0.118 0.132 -0.118 0.011 0 C 0.132 -0.118 0.132 0.132 0.011 0.011 C 0.132 0.132 -0.118 0.132 0 0.011 C -0.118 0.132 -0.118 -0.118 0 0 Z"),
    ("triangle_down", 33, "M 0 0 C 0.015 0.024 0.037 0.049 0.055 0.059 C 0.082 0.075 0.108 0.081 0.113 0.073 C 0.117 0.065 0.099 0.045 0.072 0.029 C 0.054 0.019 0.021 0.012 -0.008 0.011 C -0.036 0.012 -0.07 0.019 -0.088 0.029 C -0.115 0.045 -0.133 0.065 -0.128 0.073 C -0.123 0.081 -0.097 0.075 -0.071 0.059 C -0.053 0.049 -0.03 0.024 -0.016 0 C -0.001 -0.025 0.009 -0.058 0.009 -0.079 C 0.009 -0.111 0.002 -0.136 -0.008 -0.136 C -0.017 -0.136 -0.025 -0.111 -0.025 -0.079 C -0.025 -0.058 -0.014 -0.025 0 0 Z"),
    ("square_in", 34, "M 0 0 C 0.004 -0.004 0.01 -0.006 0.015 -0.006 C 0.022 -0.006 0.029 -0.003 0.033 0.002 C 0.05 0.022 0.063 0.066 0.063 0.118 C 0.063 0.118 0.063 0.119 0.063 0.119 C 0.063 0.119 0.063 0.12 0.063 0.12 C 0.063 0.172 0.05 0.217 0.033 0.237 C 0.029 0.241 0.022 0.244 0.015 0.244 C 0.01 0.244 0.004 0.242 0 0.238 C -0.004 0.234 -0.006 0.229 -0.006 0.223 C -0.006 0.216 -0.003 0.21 0.002 0.206 C 0.022 0.188 0.066 0.175 0.118 0.175 C 0.118 0.175 0.119 0.175 0.119 0.175 C 0.119 0.175 0.12 0.175 0.12 0.175 C 0.172 0.175 0.217 0.188 0.237 0.206 C 0.241 0.21 0.244 0.216 0.244 0.223 C 0.244 0.229 0.242 0.234 0.238 0.238 C 0.234 0.242 0.229 0.244 0.223 0.244 C 0.216 0.244 0.21 0.241 0.206 0.237 C 0.188 0.217 0.175 0.172 0.175 0.12 C 0.175 0.12 0.175 0.119 0.175 0.119 C 0.175 0.119 0.175 0.118 0.175 0.118 C 0.175 0.066 0.188 0.022 0.206 0.001 C 0.21 -0.003 0.216 -0.006 0.223 -0.006 C 0.229 -0.006 0.234 -0.004 0.238 0 C 0.242 0.004 0.244 0.01 0.244 0.015 C 0.244 0.022 0.241 0.028 0.237 0.033 C 0.217 0.05 0.172 0.063 0.12 0.063 C 0.12 0.063 0.12 0.063 0.119 0.063 C 0.119 0.063 0.118 0.063 0.118 0.063 C 0.066 0.063 0.022 0.05 0.002 0.033 C -0.003 0.028 -0.006 0.022 -0.006 0.015 C -0.006 0.01 -0.004 0.004 0 0 Z"),
    ("left", 35, "M 0 0 L -0.25 0 E"),
    ("turn_right", 36, "M 0 0 L 0 0.125 C 0 0.181 0.069 0.25 0.125 0.25 L 0.25 0.25 E"),
    ("arc_down", 37, "M 0 0 L 0.067 0.04 C 0.081 0.049 0.102 0.054 0.124 0.054 C 0.149 0.054 0.169 0.049 0.183 0.04 L 0.25 0 E"),
    ("zigzag", 38, "M 0 0 L 0.016 0.099 L 0.031 0 L 0.047 0.099 L 0.063 0 L 0.078 0.099 L 0.094 0 L 0.109 0.099 L 0.125 0 L 0.141 0.099 L 0.156 0 L 0.172 0.099 L 0.187 0 L 0.203 0.099 L 0.219 0 L 0.234 0.099 L 0.25 0 E"),
    ("s_curve_back", 39, "M 0 0 C 0 0.035 0.028 0.062 0.062 0.062 C 0.097 0.062 0.125 0.035 0.125 0 C 0.125 -0.035 0.153 -0.062 0.188 -0.062 C 0.222 -0.062 0.25 -0.035 0.25 0 E"),
    ("sine_wave", 40, "M 0 0 C 0.003 -0.019 0.007 -0.037 0.015 -0.037 C 0.024 -0.037 0.027 -0.019 0.03 0 C 0.034 0.021 0.037 0.042 0.047 0.042 C 0.056 0.042 0.059 0.021 0.063 0 C 0.065 -0.019 0.069 -0.037 0.078 -0.037 C 0.086 -0.037 0.09 -0.019 0.093 0 C 0.096 0.021 0.1 0.042 0.109 0.042 C 0.118 0.042 0.125 0 0.125 0 C 0.128 -0.019 0.131 -0.037 0.14 -0.037 C 0.149 -0.037 0.152 -0.019 0.155 0 C 0.159 0.021 0.162 0.042 0.172 0.042 C 0.181 0.042 0.184 0.021 0.187 0 C 0.191 -0.019 0.194 -0.037 0.203 -0.037 C 0.211 -0.037 0.215 -0.019 0.218 0 C 0.221 0.021 0.225 0.042 0.234 0.042 C 0.243 0.042 0.246 0.021 0.25 0 E"),
    ("bounce_left", 41, "M 0 0 c -0.004 -0.008 -0.018 -0.016 -0.023 -0.016 c -0.031 0 -0.063 0.125 -0.063 0.25 c 0 -0.063 -0.016 -0.125 -0.031 -0.125 c -0.016 0 -0.031 0.063 -0.031 0.125 c 0 -0.031 -0.008 -0.063 -0.016 -0.063 c -0.008 0 -0.016 0.031 -0.016 0.063 c 0 -0.016 -0.004 -0.031 -0.008 -0.031 c -0.004 0 -0.008 0.016 -0.008 0.031 c 0 -0.008 -0.002 -0.016 -0.004 -0.016 c -0.001 0 -0.004 0.008 -0.004 0.016 c 0 -0.004 -0.001 -0.008 -0.002 -0.008 c 0 -0.001 -0.002 0.004 -0.002 0.008 c 0 -0.002 0 -0.004 -0.001 -0.004 c 0 0.001 -0.001 0.002 -0.001 0.004 c 0 -0.001 0 -0.002 0 -0.003 c -0.001 0 -0.001 0.001 -0.001 0.002 c -0.001 0 -0.001 -0.001 -0.001 -0.002 c -0.001 0 -0.001 0.001 -0.001 0.002 E"),
    ("down", 42, "M 0 0 L 0 0.25 E"),
    ("turn_up", 43, "M 0 0 L 0.125 0 C 0.181 0 0.25 -0.069 0.25 -0.125 L 0.25 -0.25 E"),
    ("arc_up", 44, "M 0 0 L 0.067 -0.04 C 0.081 -0.049 0.102 -0.054 0.124 -0.054 C 0.149 -0.054 0.169 -0.049 0.183 -0.04 L 0.25 0 E"),
    ("heartbeat", 45, "M 0 0 L 0.017 0 C 0.025 0 0.034 -0.014 0.042 -0.016 C 0.048 -0.016 0.059 -0.003 0.064 -0.003 C 0.071 -0.003 0.078 -0.007 0.091 -0.007 L 0.1 -0.162 L 0.11 0.025 L 0.122 0 L 0.132 -0.007 L 0.156 -0.001 C 0.167 -0.004 0.176 -0.017 0.187 -0.022 C 0.191 -0.023 0.2 -0.024 0.206 -0.022 C 0.212 -0.02 0.217 -0.006 0.219 -0.005 C 0.222 -0.001 0.229 -0.005 0.233 -0.003 L 0.239 0 L 0.25 0 E"),
    ("spiral_right", 46, "M 0 0 C -0.004 -0.067 0.046 -0.125 0.113 -0.129 C 0.177 -0.134 0.237 -0.089 0.241 -0.024 C 0.246 0.036 0.204 0.092 0.144 0.096 C 0.089 0.099 0.037 0.062 0.033 0.006 C 0.029 -0.045 0.064 -0.093 0.115 -0.097 C 0.162 -0.1 0.206 -0.069 0.209 -0.022 C 0.212 0.02 0.184 0.061 0.142 0.063 C 0.104 0.066 0.068 0.042 0.065 0.004 C 0.063 -0.03 0.084 -0.063 0.117 -0.065 C 0.146 -0.067 0.175 -0.049 0.177 -0.02 C 0.179 0.005 0.164 0.029 0.14 0.031 C 0.12 0.033 0.099 0.022 0.098 0.002 C 0.096 -0.014 0.104 -0.031 0.119 -0.033 C 0.131 -0.033 0.143 -0.029 0.145 -0.018 C 0.146 -0.011 0.144 -0.004 0.138 -0.001 C 0.135 0 0.133 0 0.13 -0.001 E"),
    ("wave", 47, "M 0 0 C 0.002 0.063 0.009 0.108 0.016 0.108 C 0.023 0.108 0.029 0.063 0.031 0 C 0.034 0.063 0.04 0.108 0.047 0.108 C 0.054 0.108 0.06 0.063 0.062 0 C 0.065 0.063 0.071 0.108 0.078 0.108 C 0.085 0.108 0.092 0.063 0.094 0 C 0.096 0.063 0.102 0.108 0.11 0.108 C 0.116 0.108 0.123 0.063 0.125 0 C 0.127 0.063 0.134 0.108 0.141 0.108 C 0.148 0.108 0.154 0.063 0.156 0 C 0.159 0.063 0.165 0.108 0.172 0.108 C 0.179 0.108 0.185 0.063 0.188 0 C 0.19 0.063 0.196 0.108 0.203 0.108 C 0.21 0.108 0.217 0.063 0.219 0 C 0.221 0.063 0.227 0.108 0.235 0.108 C 0.242 0.108 0.248 0.063 0.25 0 E"),
    ("curvy_left", 48, "M 0 0 C 0.008 0.008 0.017 0.016 0.021 0.026 C 0.025 0.037 0.027 0.05 0.029 0.063 C 0.031 0.076 0.029 0.087 0.027 0.099 C 0.025 0.11 0.022 0.122 0.015 0.132 C 0.009 0.142 -0.001 0.15 -0.012 0.156 C -0.022 0.162 -0.034 0.166 -0.046 0.168 C -0.058 0.17 -0.07 0.17 -0.081 0.168 C -0.093 0.166 -0.104 0.161 -0.113 0.153 C -0.122 0.146 -0.13 0.137 -0.134 0.126 C -0.139 0.116 -0.141 0.102 -0.141 0.091 C -0.142 0.08 -0.141 0.067 -0.136 0.056 C -0.131 0.046 -0.122 0.038 -0.11 0.034 C -0.098 0.031 -0.086 0.035 -0.078 0.042 C -0.071 0.049 -0.066 0.06 -0.065 0.073 C -0.065 0.086 -0.066 0.098 -0.071 0.108 C -0.076 0.118 -0.075 0.12 -0.095 0.133 C -0.113 0.147 -0.131 0.143 -0.142 0.144 C -0.153 0.144 -0.162 0.14 -0.173 0.136 C -0.185 0.131 -0.195 0.122 -0.202 0.114 C -0.209 0.106 -0.212 0.096 -0.216 0.08 C -0.219 0.064 -0.219 0.056 -0.219 0.044 C -0.219 0.032 -0.219 0.02 -0.219 0.008 E"),
    ("down_right", 49, "M 0 0 L 0.25 0.25 E"),
    ("turn_down", 50, "M 0 0 L 0.125 0 C 0.181 0 0.25 0.069 0.25 0.125 L 0.25 0.25 E"),
    ("arc_left", 51, "M 0 0 L -0.04 0.067 C -0.049 0.081 -0.054 0.102 -0.054 0.124 C -0.054 0.149 -0.049 0.169 -0.04 0.183 L 0 0.25 E"),
    ("funnel", 52, "M 0 0 C -0.001 0.025 0.06 0.047 0.137 0.048 C 0.198 0.05 0.248 0.038 0.249 0.023 C 0.249 0.008 0.2 -0.006 0.138 -0.007 C 0.107 -0.007 0.079 -0.005 0.059 0 C 0.03 0.007 0.013 0.018 0.013 0.031 C 0.013 0.038 0.018 0.045 0.027 0.051 C 0.048 0.064 0.089 0.073 0.136 0.074 C 0.191 0.076 0.236 0.065 0.236 0.052 C 0.237 0.038 0.192 0.026 0.137 0.024 C 0.109 0.024 0.084 0.026 0.065 0.03 C 0.04 0.037 0.024 0.048 0.024 0.059 C 0.024 0.065 0.029 0.071 0.037 0.077 C 0.056 0.088 0.092 0.097 0.135 0.098 C 0.185 0.099 0.225 0.089 0.225 0.077 C 0.226 0.065 0.186 0.054 0.136 0.053 C 0.111 0.052 0.088 0.054 0.071 0.058 C 0.048 0.064 0.035 0.073 0.035 0.084 C 0.035 0.089 0.039 0.095 0.046 0.1 C 0.063 0.11 0.096 0.118 0.134 0.119 C 0.179 0.119 0.215 0.111 0.215 0.1 C 0.215 0.089 0.18 0.079 0.135 0.078 C 0.113 0.078 0.092 0.08 0.077 0.083 C 0.056 0.088 0.044 0.097 0.043 0.106 C 0.043 0.111 0.048 0.116 0.054 0.12 C 0.069 0.13 0.099 0.137 0.133 0.137 C 0.173 0.138 0.206 0.131 0.206 0.121 C 0.207 0.111 0.174 0.102 0.134 0.101 C 0.114 0.101 0.095 0.102 0.082 0.106 C 0.063 0.11 0.052 0.118 0.052 0.126 C 0.052 0.131 0.055 0.135 0.061 0.139 C 0.075 0.148 0.101 0.154 0.132 0.155 C 0.169 0.155 0.198 0.149 0.198 0.14 C 0.199 0.131 0.17 0.123 0.133 0.122 C 0.115 0.122 0.099 0.123 0.087 0.126 C 0.07 0.13 0.06 0.137 0.06 0.145 C 0.06 0.149 0.063 0.152 0.068 0.156 C 0.08 0.164 0.104 0.169 0.132 0.17 C 0.165 0.171 0.191 0.165 0.191 0.156 C 0.191 0.149 0.166 0.141 0.133 0.141 C 0.116 0.14 0.101 0.142 0.09 0.144 C 0.075 0.148 0.066 0.154 0.066 0.161 C 0.066 0.165 0.069 0.168 0.074 0.171 C 0.085 0.178 0.107 0.183 0.131 0.184 C 0.161 0.185 0.185 0.179 0.185 0.172 C 0.185 0.164 0.161 0.158 0.132 0.157 C 0.118 0.157 0.104 0.158 0.094 0.161 C 0.08 0.164 0.072 0.169 0.072 0.176 C 0.072 0.179 0.075 0.182 0.079 0.185 C 0.089 0.191 0.108 0.196 0.131 0.196 C 0.157 0.197 0.179 0.192 0.179 0.185 C 0.179 0.179 0.158 0.173 0.131 0.173 C 0.119 0.172 0.106 0.173 0.097 0.175 C 0.085 0.179 0.078 0.184 0.078 0.189 C 0.078 0.192 0.08 0.195 0.084 0.197 C 0.093 0.203 0.11 0.207 0.131 0.208 C 0.155 0.208 0.174 0.203 0.174 0.198 C 0.174 0.192 0.155 0.186 0.131 0.186 C 0.119 0.186 0.108 0.187 0.101 0.189 C 0.089 0.191 0.083 0.196 0.083 0.201 C 0.083 0.203 0.085 0.206 0.088 0.208 C 0.096 0.214 0.112 0.217 0.13 0.218 C 0.152 0.218 0.169 0.214 0.169 0.209 C 0.169 0.203 0.152 0.199 0.131 0.198 C 0.12 0.198 0.11 0.199 0.103 0.201 C 0.093 0.203 0.087 0.207 0.087 0.212 C 0.087 0.214 0.089 0.216 0.092 0.218 E"),
    ("spring", 53, "M 0 0 C -0.066 0.006 -0.115 0.021 -0.115 0.033 C -0.115 0.044 -0.067 0.052 -0.003 0.052 C 0.061 0.052 0.115 0.044 0.115 0.033 C 0.115 0.021 0.059 0.018 -0.005 0.026 C -0.068 0.035 -0.115 0.05 -0.115 0.061 C -0.115 0.072 -0.066 0.081 -0.003 0.081 C 0.061 0.081 0.115 0.072 0.115 0.061 C 0.115 0.05 0.059 0.047 -0.004 0.055 C -0.068 0.063 -0.115 0.078 -0.115 0.089 C -0.115 0.101 -0.066 0.11 -0.002 0.11 C 0.061 0.11 0.115 0.101 0.115 0.089 C 0.115 0.079 0.059 0.076 -0.004 0.083 C -0.067 0.091 -0.115 0.107 -0.115 0.118 C -0.115 0.129 -0.065 0.138 -0.002 0.138 C 0.063 0.138 0.115 0.129 0.115 0.118 C 0.115 0.107 0.06 0.104 -0.003 0.112 C -0.066 0.12 -0.115 0.135 -0.115 0.146 C -0.115 0.158 -0.065 0.166 -0.001 0.166 C 0.063 0.166 0.115 0.157 0.115 0.146 C 0.115 0.135 0.06 0.132 -0.003 0.14 C -0.066 0.148 -0.115 0.164 -0.115 0.174 C -0.115 0.185 -0.064 0.194 -0.001 0.194 C 0.063 0.194 0.115 0.185 0.115 0.174 C 0.115 0.164 0.061 0.161 -0.003 0.168 C -0.066 0.176 -0.115 0.192 -0.115 0.203 C -0.115 0.213 -0.064 0.223 0 0.223 C 0.064 0.223 0.115 0.214 0.115 0.203 C 0.115 0.192 0.061 0.189 -0.002 0.197 C -0.065 0.205 -0.116 0.22 -0.115 0.231 C -0.114 0.242 -0.064 0.25 0 0.25 C 0.064 0.25 0.115 0.241 0.115 0.23 C 0.115 0.22 0.063 0.217 0 0.226 E"),
    ("bounce_right", 54, "M 0 0 c 0.004 -0.008 0.018 -0.016 0.023 -0.016 c 0.031 0 0.063 0.125 0.063 0.25 c 0 -0.063 0.016 -0.125 0.031 -0.125 c 0.016 0 0.031 0.063 0.031 0.125 c 0 -0.031 0.008 -0.063 0.016 -0.063 c 0.008 0 0.016 0.031 0.016 0.063 c 0 -0.016 0.004 -0.031 0.008 -0.031 c 0.004 0 0.008 0.016 0.008 0.031 c 0 -0.008 0.002 -0.016 0.004 -0.016 c 0.001 0 0.004 0.008 0.004 0.016 c 0 -0.004 0.001 -0.008 0.002 -0.008 c 0 0.001 0.002 0.004 0.002 0.008 c 0 -0.002 0 -0.004 0.001 -0.004 c 0 0.001 0.001 0.002 0.001 0.004 c 0 -0.001 0 -0.002 0 -0.003 c 0.001 0 0.001 0.001 0.001 0.002 c 0.001 0 0.001 -0.001 0.001 -0.002 c 0.001 0 0.001 0.001 0.001 0.002 E"),
    ("spiral_left", 55, "M 0 0 C 0.004 -0.067 -0.046 -0.125 -0.113 -0.129 C -0.177 -0.134 -0.237 -0.089 -0.241 -0.024 C -0.246 0.036 -0.204 0.092 -0.144 0.096 C -0.089 0.099 -0.037 0.062 -0.033 0.006 C -0.029 -0.045 -0.064 -0.093 -0.115 -0.097 C -0.162 -0.1 -0.206 -0.069 -0.209 -0.022 C -0.212 0.02 -0.184 0.061 -0.142 0.063 C -0.104 0.066 -0.068 0.042 -0.065 0.004 C -0.063 -0.03 -0.084 -0.063 -0.117 -0.065 C -0.146 -0.067 -0.175 -0.049 -0.177 -0.02 C -0.179 0.005 -0.164 0.029 -0.14 0.031 C -0.12 0.033 -0.099 0.022 -0.098 0.002 C -0.096 -0.014 -0.104 -0.031 -0.119 -0.033 C -0.131 -0.033 -0.143 -0.029 -0.145 -0.018 C -0.146 -0.011 -0.144 -0.004 -0.138 -0.001 C -0.135 0 -0.133 0 -0.13 -0.001 E"),
    ("up_right", 56, "M 0 0 L 0.25 -0.25 E"),
    ("turn_up_right", 57, "M 0 0 L 0 -0.125 C 0 -0.181 0.069 -0.25 0.125 -0.25 L 0.25 -0.25 E"),
    ("arc_right", 58, "M 0 0 L 0.04 0.067 C 0.049 0.081 0.054 0.102 0.054 0.124 C 0.054 0.149 0.049 0.169 0.04 0.183 L 0 0.25 E"),
    ("s_curve", 59, "M 0 0 C 0 -0.035 0.028 -0.062 0.062 -0.062 C 0.097 -0.062 0.125 -0.035 0.125 0 C 0.125 0.035 0.153 0.062 0.188 0.062 C 0.222 0.062 0.25 0.035 0.25 0 E"),
    ("decaying_wave", 60, "M 0 0 C 0.002 0.053 0.007 0.127 0.025 0.126 C 0.051 0.126 0.053 -0.122 0.084 -0.123 C 0.112 -0.123 0.097 0.094 0.124 0.093 C 0.152 0.093 0.137 -0.064 0.167 -0.064 C 0.194 -0.064 0.179 0.042 0.203 0.042 C 0.226 0.042 0.214 -0.039 0.235 -0.039 C 0.247 -0.039 0.248 -0.017 0.249 0 E"),
    ("curvy_right", 61, "M 0 0 C -0.008 0.008 -0.017 0.016 -0.021 0.026 C -0.025 0.037 -0.027 0.05 -0.029 0.063 C -0.031 0.076 -0.029 0.087 -0.027 0.099 C -0.025 0.11 -0.022 0.122 -0.015 0.132 C -0.009 0.142 0.001 0.15 0.012 0.156 C 0.022 0.162 0.034 0.166 0.046 0.168 C 0.058 0.17 0.07 0.17 0.081 0.168 C 0.093 0.166 0.104 0.161 0.113 0.153 C 0.122 0.146 0.13 0.137 0.134 0.126 C 0.139 0.116 0.141 0.102 0.141 0.091 C 0.142 0.08 0.141 0.067 0.136 0.056 C 0.131 0.046 0.122 0.038 0.11 0.034 C 0.098 0.031 0.086 0.035 0.078 0.042 C 0.071 0.049 0.066 0.06 0.065 0.073 C 0.065 0.086 0.066 0.098 0.071 0.108 C 0.076 0.118 0.075 0.12 0.095 0.133 C 0.113 0.147 0.131 0.143 0.142 0.144 C 0.153 0.144 0.162 0.14 0.173 0.136 C 0.185 0.131 0.195 0.122 0.202 0.114 C 0.209 0.106 0.212 0.096 0.216 0.08 C 0.219 0.064 0.219 0.056 0.219 0.044 C 0.219 0.032 0.219 0.02 0.219 0.008 E"),
    ("stairs_down", 62, "M 0 0 l 0.036 0 l 0 0.036 l 0.036 0 l 0 0.036 l 0.036 0 l 0 0.036 l 0.036 0 l 0 0.036 l 0.036 0 l 0 0.036 l 0.036 0 l 0 0.036 l 0.036 0 l 0 0.036 E"),
    ("up", 64, "M 0 0 L 0 -0.25 E"),
    ("right", 63, "M 0 0 L 0.25 0 E"),
];

/// A ready-made way by its name.
pub(crate) fn way(name: &str) -> Option<&'static (&'static str, u32, &'static str)> {
    WAYS.iter().find(|(n, _, _)| *n == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_steps_of_a_recipe_fit_its_time() {
        let mut seen = 0;
        for kind in EffectKind::WORDS {
            let Some(r) = EffectKind::parse(kind).and_then(recipe) else {
                continue;
            };
            seen += 1;
            for s in r.steps {
                let long = s.dur * if s.back { 2 } else { 1 };
                assert!(s.at + long <= r.total, "{kind:?}: {s:?}");
            }
        }
        assert!(seen > 50, "{seen}");
    }

    #[test]
    fn ready_made_ways_are_paths() {
        assert_eq!(WAYS.len(), 64);
        for (name, _, path) in WAYS {
            // PowerPoint ends an open way with an E, which SVG does not know.
            let outline = path.trim_end_matches(" E");
            assert!(crate::curve::parse_svg_path(outline).is_ok(), "{name}");
            assert!(path.starts_with("M 0 0 "), "{name}: {path}");
        }
    }
}
