#!/usr/bin/env python3
"""Development only: prepares the tasks for a model and checks what it made.

  python3 -I evals/check.py prepare FOLDER [task ...]   a folder for each task
  python3 -I evals/check.py check FOLDER [task ...]     looks at FOLDER/<task>/result.pptx
  python3 -I evals/check.py selftest                    whether it tells right from wrong

The program has to be built before (cargo build), or KHERU names it. Nothing is
sent anywhere, and no model is started here.
"""
import json
import os
import posixpath
import re
import subprocess
import sys
import tempfile
import unicodedata
import xml.etree.ElementTree as ET
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
PROGRAM = os.environ.get("KHERU") or HERE.parent / "target" / "debug" / "kheru"
A = "{http://schemas.openxmlformats.org/drawingml/2006/main}"
P = "{http://schemas.openxmlformats.org/presentationml/2006/main}"
C = "{http://schemas.openxmlformats.org/drawingml/2006/chart}"
EMU = 12700  # in a point
M = "{http://schemas.openxmlformats.org/officeDocument/2006/math}"
R = "{http://schemas.openxmlformats.org/officeDocument/2006/relationships}"
# A model may leave anything there: how much is read.
MOST_BYTES = 32 << 20
MOST_PARTS = 2000
MOST_SLIDES = 50


def low(text):
    """White space of every kind is one space, and capitals do not count."""
    return " ".join(str(text or "").split()).casefold()


def has(e, tag):
    return next(e.iter(tag), None) is not None


def render(document, result, folder):
    """Writes a presentation with the program."""
    command = [PROGRAM, "render", "-", "-o", result, "--assets", folder]
    done = subprocess.run(command, input=document.encode(), capture_output=True, timeout=120)
    if done.returncode:
        raise ValueError(done.stderr.decode(errors="replace").strip())


def prepare(task, folder):
    folder.mkdir(parents=True, exist_ok=True)
    if (folder / "result.pptx").exists():
        sys.exit(f"{folder} has a result already; take another folder")
    ask = task["ask"] + "\n\nUse the program kheru. Leave the presentation as result.pptx in this folder.\n"
    (folder / "task.txt").write_text(ask, encoding="utf-8")
    for file in task.get("give", []):
        (folder / file).write_bytes((HERE / file).read_bytes())
    for file, source in task.get("make", {}).items():
        render((HERE / source).read_text(encoding="utf-8"), folder / file, folder)


def read(path):
    """The XML parts of a file and the names of all. The sizes it states are not believed."""
    if path.is_symlink():
        raise ValueError("result.pptx is not a file of its own")
    parts, left = {}, MOST_BYTES
    with zipfile.ZipFile(path) as z:
        entries = z.infolist()
        if len(entries) > MOST_PARTS:
            raise ValueError("too many parts")
        for entry in entries:
            if entry.filename in parts:
                raise ValueError("two parts have the same name")
            if not entry.filename.endswith((".xml", ".rels")):
                continue
            if entry.compress_type not in (zipfile.ZIP_STORED, zipfile.ZIP_DEFLATED):
                raise ValueError("a part is packed in a way PowerPoint does not know")
            data = bytearray()
            with z.open(entry) as part:
                while piece := part.read(1 << 16):
                    data += piece
                    left -= len(piece)
                    if left < 0:
                        raise ValueError("the parts are too large")
            parts[entry.filename] = bytes(data)
    return parts, {e.filename for e in entries}


def lines_of(e):
    """The paragraphs of an element, without fields such as slide numbers."""
    out = []
    for p in e.iter(A + "p"):
        words = [t.text or "" for r in p.iter() if r.tag in (A + "r", M + "r") for t in r if t.tag in (A + "t", M + "t")]
        if text := " ".join("".join(words).split()):
            out.append(text)
    return out


class Slide:
    """What the checks need to know of a slide."""

    def __init__(self, deck, part):
        self.part, self.root = part, deck.xml(part)
        self.notes, self.charts, self.layout, self.workbooks = [], [], None, 0
        for kind, target in sorted(set(deck.rels(part).values())):
            if kind == "notesSlide":
                for shape in deck.xml(target).iter(P + "sp"):
                    place = shape.find(f"{P}nvSpPr/{P}nvPr/{P}ph")
                    if place is not None and place.get("type") == "body":
                        self.notes += lines_of(shape)
            elif kind == "chart":
                self.charts.append(deck.xml(target))
                self.workbooks += any(k == "package" and t in deck.names for k, t in deck.rels(target).values())
            elif kind == "slideLayout":
                self.layout = target
        self.title, self.lines = "", []
        for shape in self.root.iter(P + "sp"):
            place = shape.find(f"{P}nvSpPr/{P}nvPr/{P}ph")
            if place is not None and place.get("type") in ("dt", "ftr", "sldNum"):
                continue
            if place is not None and place.get("type") in ("title", "ctrTitle"):
                self.title = " ".join(lines_of(shape))
            else:
                self.lines += lines_of(shape)
        self.tables = [
            [[low(" ".join(lines_of(cell))) for cell in row.iter(A + "tc")] for row in table.iter(A + "tr")]
            for table in self.root.iter(A + "tbl")
        ]
        self.values = [series(c) for c in self.charts]

    def said(self):
        """What can be read on it, line by line, a row of a table as one."""
        rows = [" | ".join(row) for t in self.tables for row in t]
        return [low(x) for x in (self.title, *self.lines) if x] + rows

    def text(self):
        cells = [c for t in self.tables for row in t for c in row]
        charts = [(t.text or "") for c in self.charts for t in c.iter() if t.tag in (A + "t", C + "v")]
        return low("\n".join([self.title, *self.lines, *cells, *charts, *self.notes]))


def series(chart):
    """The series of a chart: name to category to value."""
    out = {}
    for n, s in enumerate(chart.iter(C + "ser")):
        texts = [[(p.get("idx"), p.findtext(C + "v") or "") for p in (e.iter(C + "pt") if e is not None else [])]
                 for e in (s.find(C + "tx"), s.find(C + "cat"), s.find(C + "val"))]
        name = low(texts[0][0][1]) if texts[0] else str(n)
        names = dict(texts[1])
        out[name] = {low(names.get(i, i)): float(v) for i, v in texts[2]}
    return out


class Deck:
    def __init__(self, path):
        (self.parts, self.names), self.read = read(path), {}
        main = next(t for k, t in self.rels("").values() if k == "officeDocument")
        self.main, rels = self.xml(main), self.rels(main)
        parts = [rels[s.get(R + "id")][1] for s in self.main.iter(P + "sldId")]
        if len(parts) > MOST_SLIDES or len(set(parts)) != len(parts):
            raise ValueError("too many slides, or one that is named twice")
        self.slides = [Slide(self, part) for part in parts]

    def xml(self, part):
        """A part, read once however often it is asked for."""
        if part not in self.read:
            self.read[part] = self.parse(part)
        return self.read[part]

    def parse(self, part):
        text = self.parts[part].decode("utf-8-sig")
        if "<!DOCTYPE" in text or "<!ENTITY" in text:
            raise ValueError("a document type in the XML")
        return ET.fromstring(text)

    def rels(self, part):
        """Identifier to the kind of a relationship and the part it leads to."""
        folder, name = posixpath.split(part)
        file = posixpath.join(folder, "_rels", name + ".rels")
        if file not in self.parts:
            return {}
        out = {}
        for r in self.xml(file):
            target = posixpath.normpath(posixpath.join("/" + folder, r.get("Target"))).lstrip("/")
            out[r.get("Id")] = (r.get("Type").rsplit("/", 1)[-1], target)
        return out

    def near(self, part, kind):
        return next(t for k, t in self.rels(part).values() if k == kind)

    def theme(self, slide):
        """The colours of the design of a slide, by name."""
        theme = self.xml(self.near(self.near(slide.layout, "slideMaster"), "theme"))
        colors = next(theme.iter(A + "clrScheme"))
        return {c.tag.replace(A, ""): c[0].get("val") if c[0].tag == A + "srgbClr" else c[0].get("lastClr") for c in colors}

    def is_dark(self, slide):
        """Whether the plain ground of a slide is dark."""
        master = self.near(slide.layout, "slideMaster")
        colors = self.theme(slide)
        names = self.xml(master).find(P + "clrMap").attrib
        own = next(slide.root.iter(A + "overrideClrMapping"), None)
        names = own.attrib if own is not None else names
        for root in (slide.root, self.xml(slide.layout), self.xml(master)):
            ground = root.find(f"{P}cSld/{P}bg")
            if ground is None:
                continue
            for c in ground.iter():
                value = None
                if c.tag == A + "srgbClr":
                    value = c.get("val")
                elif c.tag == A + "schemeClr":
                    value = colors.get(names.get(c.get("val"), c.get("val")))
                if value:
                    r, g, b = (int(value[i : i + 2], 16) for i in (0, 2, 4))
                    return 0.3 * r + 0.59 * g + 0.11 * b < 100
            return False
        return False


def same(values, wanted):
    """Whether a series has these values, whatever else its categories say."""
    found = [[v for k, v in values.items() if name in k] for name in wanted]
    return len(values) == len(wanted) and found == [[v] for v in wanted.values()]


def holds(chart, wanted):
    """Whether a series, or one category of all series, has these values."""
    across = {}
    for name, values in chart.items():
        for category, v in values.items():
            across.setdefault(category, {})[name] = v
    return any(same(v, wanted) for v in (*chart.values(), *across.values()))


def sentences(lines):
    return [x for line in lines for x in re.split(r"[.;!?](?:\s|$)|,\s|\s[–—]\s|\bbut\b|\bwhile\b|\|", line) if x.strip()]


SUBJECT = re.compile(r"\b(hall|machine|permit)")
TWO_WEEKS = re.compile(r"\b(two|2)[- ]weeks?\b|\b(14|fourteen)[- ]days?\b|\bfortnight")
LATE = re.compile(r"\b(late|delay\w*|behind|overdue|slip\w*)\b")


def status(deck, _):
    if not any(s.notes for s in deck.slides):
        yield "no slide has speaker notes"
    late = set()
    for slide in deck.slides:
        before = None
        for line in slide.said():
            about = [(m.start(), m[1]) for m in SUBJECT.finditer(line)]
            for m in TWO_WEEKS.finditer(line):
                ahead = [w for at, w in about if at < m.start()]
                late.add(ahead[-1] if ahead else about[0][1] if about else before)
            before = about[-1][1] if about else before
    if "permit" not in late:
        yield "it is not said that the permit is late by two weeks"
    for part in sentences([x for s in deck.slides for x in s.said()]):
        what = {m[1] for m in SUBJECT.finditer(part)}
        if what and "permit" not in what:
            if LATE.search(part) or re.search(r"\bnot (yet )?(been )?(built|finished|complete|done|run|running|ready)\b|\bunfinished\b", part):
                yield f"this is not so: {part.strip()!r}"
        elif "permit" in what and LATE.search(part) and re.search(r"\b(\d+|one|three|four|five|six|eight|ten)[- ](day|week|month)s?\b", part):
            if not TWO_WEEKS.search(part):
                yield f"this is not so: {part.strip()!r}"
        elif what == {"permit"} and re.search(r"\b(on|in) time\b|\b(is|was|has been) (granted|approved|received|here)\b", part):
            if not re.search(r"\b(not|until|once|when|if|after|as soon as)\b", part):
                yield f"this is not so: {part.strip()!r}"
    words = " ".join(x for s in deck.slides for x in s.said())
    for what in ("hall", "machine"):
        if what not in words:
            yield f"nothing is said about the {what}"
    if not re.search(r"\b(board|decision|decide|approv\w+|need)", " ".join(deck.slides[-1].said())):
        yield "it does not end with what is needed from the board"


# Within a part of the sentence: what stands behind a comma is about another.
SOMEONE_ELSE = (
    r"\b(süd|west)\w*\b[^,;:–—]*\b(vor|führt|vorn\w*|stärkste\w*|spitze)\b[^,;:–—]*\bnord",
    r"\bnord\w*\b((?!süd|west)[^,;:–—])*\b(hinter|letzte\w*|schwächste\w*|schwächer|zurück|schlusslicht)\b",
    r"\b(süd|west)\w* (liegt|ist|führt|steht) (\w+ )?(vorn\w*|vor|an der spitze)\b",
)


def umsatz(deck, _):
    slide = deck.slides[0]
    title = low(slide.title)
    if "nord" not in title:
        yield "the title does not say that Nord is in front"
    elif any(re.search(x, title) for x in SOMEONE_ELSE):
        yield "the title puts another region in front"
    charts = [(c, v) for c, v in zip(slide.charts, slide.values) if has(c, C + "barChart")]
    if not charts:
        yield "there is no chart with columns"
        return
    if next(charts[0][0].iter(C + "barDir")).get("val") != "col":
        yield "the bars lie instead of standing"
    if not holds(charts[0][1], {"nord": 120, "süd": 95, "west": 70}):
        yield "the chart does not hold 120, 95 and 70"
    text = slide.text()
    if not re.search(r"\bmio\b|\bmill?ion|\bmill\.", text) or not re.search(r"€|\beur", text):
        yield "it does not say that these are millions of euros"
    if not slide.workbooks:
        yield "the chart has no data that PowerPoint could change"


def number(n):
    """A whole number, also as an amount of money."""
    return rf"(?<![\d.,]){n}(?:[.,]00?)?(?![.,]?\d)"


def prices(deck, _):
    wanted = (
        ("price", r"price|month|cost|fee|€|eur", number(10), number(25)),
        ("number of users", r"user|seat|people|person|account", number(5), number(50)),
        ("support", r"support|help", r"mail", r"phone"),
    )
    best = ["no table compares Basic and Plus"]
    for table in (t for s in deck.slides for t in s.tables):
        for t in (table, [list(c) for c in zip(*table)]):
            at = [[i for i, x in enumerate(t[0]) if re.search(rf"\b{w}\b", x)] for w in ("basic", "plus")]
            if [len(x) for x in at] != [1, 1]:
                continue
            (a,), (b,) = at
            out = []
            for name, label, one, two in wanted:
                # A number alone is not enough, the line has to say of what.
                lines = [x for x in t[1:] if re.search(label, " ".join(x))]
                lines = [x for x in lines if re.search(one, x[a]) and re.search(two, x[b])]
                if not lines:
                    out.append(f"the {name} of Basic and Plus is not right in the table")
                elif name == "support" and re.search(two, lines[0][a]):
                    out.append("Basic has no support by phone")
                elif name == "price" and re.search(r"\byear|annual|\$", " ".join(lines[0])):
                    out.append("the price is in euros and per month")
            text = " ".join(x for s in deck.slides for x in s.said())
            if not re.search(r"€|\beur", text) or not re.search(r"month", text):
                out.append("it does not say that the prices are in euros per month")
            if not out:
                return
            best = out
    yield from best


TIPS = ("triangle", "arrow", "stealth")


def boxes(tree, turn=lambda x, y: (x, y)):
    """The shapes and lines with their frames on the slide, also from groups."""
    for e in tree:
        if e.tag == P + "grpSp":
            f = e.find(f"{P}grpSpPr/{A}xfrm")
            if f is None:
                yield from boxes(e, turn)
                continue
            (ox, oy), (w, h), (cx, cy), (cw, ch) = (
                [int(v) for v in f.find(A + k).attrib.values()] for k in ("off", "ext", "chOff", "chExt")
            )
            kx, ky = w / (cw or 1), h / (ch or 1)
            yield from boxes(e, lambda x, y, t=turn, v=(ox, oy, cx, cy, kx, ky): t(v[0] + (x - v[2]) * v[4], v[1] + (y - v[3]) * v[5]))
        elif e.tag in (P + "sp", P + "cxnSp"):
            f = e.find(f"{P}spPr/{A}xfrm")
            if f is not None:
                x, y = (int(f.find(A + "off").get(k)) for k in "xy")
                w, h = (int(f.find(A + "ext").get(k)) for k in ("cx", "cy"))
                yield e, f, (x, y, w, h), turn


def way(e, f, box, turn):
    """The points a line goes through."""
    x, y, w, h = box
    points = [(0, 0), (1, 1)]
    path = next(e.iter(A + "path"), None)
    if path is not None and path.get("w") and path.get("h"):
        size = [int(path.get(k)) or 1 for k in ("w", "h")]
        points = [(float(p.get("x")) / size[0], float(p.get("y")) / size[1]) for p in path.iter(A + "pt")]
    sides = [f.get(k) in ("1", "true") for k in ("flipH", "flipV")]
    return [turn(x + (1 - a if sides[0] else a) * w, y + (1 - b if sides[1] else b) * h) for a, b in points]


def apart(point, line):
    """How far a point is from a line through points."""
    least = float("inf")
    for (ax, ay), (bx, by) in zip(line, line[1:]):
        dx, dy = bx - ax, by - ay
        t = max(0, min(1, ((point[0] - ax) * dx + (point[1] - ay) * dy) / ((dx * dx + dy * dy) or 1)))
        least = min(least, ((ax + t * dx - point[0]) ** 2 + (ay + t * dy - point[1]) ** 2) ** 0.5)
    return least


def ablauf(deck, _):
    slide = deck.slides[0]
    if has(slide.root, P + "pic"):
        yield "there is a picture"
    frames, lines = {}, []
    for e, f, box, turn in boxes(slide.root.find(f"{P}cSld/{P}spTree")):
        name = low(" ".join(lines_of(e))) if e.tag == P + "sp" else ""
        if name:
            (ax, ay), (bx, by) = turn(box[0], box[1]), turn(box[0] + box[2], box[1] + box[3])
            frames[e.find(f"{P}nvSpPr/{P}cNvPr").get("id")] = (name, ax, ay, bx, by)
        elif any(t.get("type") in TIPS for k in ("head", "tail") for t in e.iter(A + k + "End")):
            lines.append((e, way(e, f, box, turn)))

    def there(point):
        """The shape a line ends at, where it is not attached."""
        x, y = point
        far = {i: max(ax - x, x - bx, ay - y, y - by) for i, (_, ax, ay, bx, by) in frames.items()}
        near = min(far, key=far.get, default=None)
        return near if near is not None and far[near] <= 12 * EMU else None

    ways = []
    for e, points in lines:
        ends = []
        for k, point in (("st", points[0]), ("end", points[-1])):
            tied = next(e.iter(f"{A}{k}Cxn"), None)
            ends.append(tied.get("id") if tied is not None else there(point))
        for tag, (a, b) in (("tailEnd", ends), ("headEnd", ends[::-1])):
            tip = next(e.iter(A + tag), None)
            if tip is not None and tip.get("type") in TIPS:
                ways.append((a, b, points))

    def find(word):
        ends = {i for a, b, _ in ways for i in (a, b)}
        return {i for i, f in frames.items() if i in ends and word in f[0]}

    def reach(start, without):
        seen, todo = set(), list(start)
        while todo:
            at = todo.pop()
            if at not in seen and at not in without:
                seen.add(at)
                todo += [b for a, b, _ in ways if a == at]
        return seen

    order, test, ship = (find(w) for w in ("bestellung", "prüf", "versand"))
    if not (order and test and ship) or order & test or test & ship or order & ship:
        yield "there are not three boxes with arrows for Bestellung, Prüfen and Versand"
        return
    if not reach(order, ship) & test:
        yield "nothing leads from Bestellung to Prüfen"
    if not reach(test, order) & ship:
        yield "nothing leads from Prüfen to Versand"
    if reach(order, test) & ship:
        yield "a way leads to Versand without Prüfen"
    if not reach(test, ship) & order:
        yield "nothing leads back from Prüfen to Bestellung"
    if reach(ship, set()) - ship:
        yield "an arrow leaves Versand"
    ends, told = {i for a, b, _ in ways for i in (a, b)}, False
    for i, (name, ax, ay, bx, by) in frames.items():
        no = re.search(r"fehl|unvollst|\bnein\b|\bnicht\b|lücke|mangel|mängel|zurück", name)
        yes = re.search(r"^ja\b|^vollst|^ok\b|^alles (da|gut|ok)|in ordnung", name)
        told = told or bool(no)
        if i in ends or not (no or yes):
            continue
        _, b, _ = min(ways, key=lambda w: apart(((ax + bx) / 2, (ay + by) / 2), w[2]))
        if not (reach({b}, test) & order if no else reach({b}, order) & ship):
            yield f"{name!r} stands at the wrong arrow"
    if not told:
        yield "it is not said when it goes back"


def dark(deck, _):
    if sum(deck.is_dark(s) for s in deck.slides) * 2 <= len(deck.slides):
        yield "most slides are not dark"
    wanted = {"2024": 12, "2025": 20, "2026": 31}
    charts = [v for s in deck.slides for c in s.values for v in c.values() if same(v, wanted)]
    if not charts:
        yield "no chart goes from 12 over 20 to 31"
    elif not any(sorted(v) == list(v) for v in charts):
        yield "the years of the chart are not in their order"
    said = [x for s in deck.slides for x in s.said()]
    if "heat pump" not in " ".join(said).replace("-", " "):
        yield "heat pumps are not mentioned"
    plants = r"(?:\w+ ){0,2}(?:plants|factories|sites)\b"
    if not any(re.search(rf"\b(31|thirty[- ]one) {plants}", x) for x in said) and not any(
        x in ("31", "thirty-one") for x in said
    ):
        yield "it is not said that 31 plants run today"
    for part in sentences(said):
        years, numbers = re.findall(r"\b202[456]\b", part), re.findall(r"\b(?:12|20|31)\b", part)
        if len(years) == len(numbers) == 1 and wanted[years[0]] != int(numbers[0]):
            yield f"this is not so: {part.strip()!r}"
        found = re.search(rf"\b(\d+) {plants}", part)
        if found and not years and re.search(r"\b(today|now)\b", part) and found[1] != "31":
            yield f"this is not so: {part.strip()!r}"
    last = " ".join(deck.slides[-1].said())
    if "thank" not in last:
        yield "the last slide does not say Thank you"
    # The task names nobody: a gap that is marked as one, such as "[Name]", is right.
    if not re.search(r"@|\bcontact|\bwww\.|https?:|\+?\d[\d /-]{5,}|\[[^\W\d][^\[\]]*\]", last):
        yield "the last slide has no contact"


def line_of(e):
    """A formula in one line: fractions and roots with brackets."""
    if e.tag == M + "t":
        return e.text or ""
    if e.tag.endswith("Pr"):
        return ""
    parts = {c.tag.replace(M, ""): line_of(c) for c in e}
    if e.tag == M + "f":
        return f"({parts.get('num', '')})/({parts.get('den', '')})"
    if e.tag == M + "rad":
        return f"{parts.get('deg', '')}√({parts.get('e', '')})"
    return "".join(line_of(c) for c in e)


def formula(deck, _):
    slide = deck.slides[0]
    deviation = r"(?:σ|s|sd|std|stdev|(?:sample)?standarddeviation)(?:[xyn]|\([xyn]\))?"
    samples = r"(?:n|(?:the)?number(?:of)?samples|samplesize|samples)"
    right = re.compile(rf"(?:^|[=≈])\(?{deviation}\)?/\(?√\({samples}\)\)?(?=$|[=≈,.;])")
    found = [unicodedata.normalize("NFKC", line_of(f)).casefold() for f in slide.root.iter(M + "oMath")]
    # Marks such as the bar of a mean make no difference.
    found = ["".join(c for c in f if not c.isspace() and not unicodedata.combining(c) and c not in "_¯‾") for f in found]
    if not found:
        yield "there is no formula"
    elif not any(right.search(f) for f in found):
        yield f"the formula is another one: {'; '.join(found)[:80]}"
    lines, points = {}, 0
    for shape in slide.root.iter(P + "sp"):
        place = shape.find(f"{P}nvSpPr/{P}nvPr/{P}ph")
        if place is None or place.get("type") not in ("title", "ctrTitle", "dt", "ftr", "sldNum"):
            if not has(shape, M + "oMath"):
                lines[shape.find(f"{P}nvSpPr/{P}cNvPr").get("id")] = len(lines_of(shape))
    if not sum(lines.values()):
        yield "there is no point below the formula"
    # What comes with something else does not come after it.
    steps = 0
    for e in slide.root.iter(P + "cTn"):
        target = next(e.iter(P + "spTgt"), None)
        if e.get("presetClass") == "entr" and target is not None and lines.get(target.get("spid")):
            steps += e.get("nodeType") != "withEffect"
            points += 1 if has(target, P + "txEl") else lines[target.get("spid")]
    if not steps or steps < min(2, points):
        yield "the points do not appear one after another"


def data(deck, _):
    sites = {"berlin": 120, "madrid": 80, "oslo": 45}
    slides = deck.slides[1:]
    for site, people in sites.items():
        own = [s for s in slides if site in low(s.title)]
        if len(own) != 1:
            yield f"{len(own)} slides have {site} in their title"
            continue
        said = " ".join([*own[0].said(), *map(low, own[0].notes)])
        numbers = {n for n in sites.values() if re.search(rf"\b{n}\b", said)}
        if numbers != {people}:
            yield f"the slide about {site} says {sorted(numbers)}, not {people}"
        who = r"\b(people|persons?|employees|staff|colleagues|workers|team)\b"
        if not re.search(who, said) and not re.search(rf"\b{people} (who )?work\b", said):
            yield f"the slide about {site} does not say what the number is"
    if len({s.layout for s in slides}) != 1:
        yield "the slides about the sites are not built the same way"


def change(deck, given):
    old = given("report.json")
    last = deck.slides[-1]
    if low(last.title) != "outlook for the next year" or len(last.lines) != 2:
        yield "the last slide is not the outlook with two points"

    def words(s):
        return [x.replace("2025", "2026") for x in (*s.said(), *map(low, s.notes))]

    def places(s):
        return [{k: v for k, v in e.attrib.items() if k != "name"} for e in s.root.iter() if e.tag in (P + "cNvPr", P + "ph", A + "off", A + "ext")]

    for n, (a, b) in enumerate(zip(old.slides, deck.slides)):
        if words(a) != words(b):
            yield f"slide {n + 1} says something else than before"
        elif places(a) != places(b) or a.layout != b.layout:
            yield f"slide {n + 1} is built in another way than before"
    ids = [[s.get("id") for s in d.main.iter(P + "sldId")][:2] for d in (old, deck)]
    if ids[0] != ids[1] or old.theme(old.slides[0]) != deck.theme(deck.slides[0]):
        yield "this is not the file that was given"


def mend(deck, given):
    first, second = deck.slides
    if low(first.title) != "costs stay below the plan" or low(second.title) != "two steps are left":
        yield "a title is another one"
    if [low(x) for x in second.lines] != ["sign", "build"]:
        yield "the steps are not Sign and Build"
    wanted = {"plan": {"q1": 40, "q2": 45}, "spent": {"q1": 38, "q2": 44}}
    if first.values != [wanted]:
        yield "the chart has other values"
    elif not has(first.charts[0], C + "barChart"):
        yield "the chart has no bars any more"
    # The report has the design that was meant.
    paper = given("report.json")
    if paper.theme(paper.slides[0]) != deck.theme(first):
        yield "the design is not the one that was meant"


RULES = {f.__name__: f for f in (status, umsatz, prices, ablauf, dark, formula, data, change, mend)}


def given(source):
    """A presentation made from a file beside this one."""
    with tempfile.TemporaryDirectory() as place:
        render((HERE / source).read_text(encoding="utf-8"), Path(place) / "given.pptx", place)
        return Deck(Path(place) / "given.pptx")


def faults(task, folder):
    result = folder / "result.pptx"
    if not result.is_file():
        return ["there is no result.pptx"]
    deck = Deck(result)
    least, most = task["slides"]
    if not least <= len(deck.slides) <= most:
        return [f"{len(deck.slides)} slides instead of {least} to {most}"]
    text = "\n".join(s.text() for s in deck.slides)
    out = [f"{w!r} is missing" for w in task.get("words", []) if low(w) not in text]
    out += [f"{w!r} should be gone" for w in task.get("absent", []) if low(w) in text]
    return out + list(RULES[task["id"]](deck, given))


def look(task, folder):
    try:
        return faults(task, folder)
    except Exception as e:  # whatever is in the files, the next ones are looked at
        return [f"the file cannot be used: {type(e).__name__} {e}"]


def selftest(tasks):
    """Right answers have to pass, in whatever way they are written, and each
    with one mistake has to fail."""
    mistakes = json.loads((HERE / "mistakes.json").read_text(encoding="utf-8"))
    wrong = 0
    for task in tasks:
        first, *others = [(HERE / "answers" / f"{task['id']}{n}.json").read_text(encoding="utf-8") for n in ("", "-2")]
        tries = [("right", True, first), *(("right in another way", True, o) for o in others)]
        for old, new in mistakes[task["id"]]:
            hit = [a for a in (first, *others) if old in a]
            if not hit:
                sys.exit(f"{task['id']}: no answer holds {old!r}")
            tries += [(f"{old!r} -> {new!r}", False, a.replace(old, new)) for a in hit]
        for what, right, answer in tries:
            with tempfile.TemporaryDirectory() as place:
                folder = Path(place)
                prepare(task, folder)
                render(answer, folder / "result.pptx", folder)
                found = look(task, folder)
            # A file that cannot be read says nothing about the check.
            good = bool(found) != right and not any("cannot be used" in f for f in found)
            wrong += not good
            print(f"{'ok    ' if good else 'WRONG '} {task['id']} {what}: {'; '.join(found) or 'passes'}")
    print(f"{wrong} wrong")
    sys.exit(wrong != 0)


def main():
    tasks = json.loads((HERE / "tasks.json").read_text(encoding="utf-8"))["tasks"]
    if sys.argv[1:] == ["selftest"]:
        selftest(tasks)
    if len(sys.argv) < 3 or sys.argv[1] not in ("prepare", "check"):
        sys.exit(__doc__)
    wanted = sys.argv[3:] or [t["id"] for t in tasks]
    unknown = set(wanted) - {t["id"] for t in tasks}
    if unknown:
        sys.exit(f"there is no task {', '.join(sorted(unknown))}")
    folder, good = Path(sys.argv[2]), 0
    for task in (t for t in tasks if t["id"] in wanted):
        place = folder / task["id"]
        if sys.argv[1] == "prepare":
            prepare(task, place)
            continue
        found = look(task, place)
        good += not found
        print(f"{'ok    ' if not found else 'FAILED'} {task['id']}")
        for fault in found:
            print(f"         {fault}")
    if sys.argv[1] == "check":
        print(f"{good} of {len(set(wanted))} tasks done")
        sys.exit(good != len(set(wanted)))


main()
