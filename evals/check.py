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
import xml.etree.ElementTree as ET
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
PROGRAM = os.environ.get("KHERU") or HERE.parent / "target" / "debug" / "kheru"
A = "{http://schemas.openxmlformats.org/drawingml/2006/main}"
P = "{http://schemas.openxmlformats.org/presentationml/2006/main}"
C = "{http://schemas.openxmlformats.org/drawingml/2006/chart}"
M = "{http://schemas.openxmlformats.org/officeDocument/2006/math}"
R = "{http://schemas.openxmlformats.org/officeDocument/2006/relationships}"
# A model may leave anything there: how much is read.
MOST_BYTES = 32 << 20
MOST_PARTS = 2000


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
    """The XML parts of a file. The sizes it states are not believed."""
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
    return parts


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
        self.notes, self.charts, self.layout = [], [], None
        for kind, target in deck.rels(part).values():
            if kind == "notesSlide":
                for shape in deck.xml(target).iter(P + "sp"):
                    place = shape.find(f"{P}nvSpPr/{P}nvPr/{P}ph")
                    if place is not None and place.get("type") == "body":
                        self.notes += lines_of(shape)
            elif kind == "chart":
                self.charts.append(deck.xml(target))
            elif kind == "slideLayout":
                self.layout = target
        self.title, self.lines = "", []
        for shape in self.root.iter(P + "sp"):
            place = shape.find(f"{P}nvSpPr/{P}nvPr/{P}ph")
            if place is not None and place.get("type") in ("title", "ctrTitle"):
                self.title = " ".join(lines_of(shape))
            else:
                self.lines += lines_of(shape)
        self.tables = [
            [[low(" ".join(lines_of(cell))) for cell in row.iter(A + "tc")] for row in table.iter(A + "tr")]
            for table in self.root.iter(A + "tbl")
        ]
        self.values = [series(c) for c in self.charts]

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
        self.parts = read(path)
        main = next(t for k, t in self.rels("").values() if k == "officeDocument")
        self.main, rels = self.xml(main), self.rels(main)
        self.slides = [Slide(self, rels[s.get(R + "id")][1]) for s in self.main.iter(P + "sldId")]

    def xml(self, part):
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


def status(deck, _):
    if not any(s.notes for s in deck.slides):
        yield "no slide has speaker notes"


def umsatz(deck, _):
    slide = deck.slides[0]
    if "nord" not in low(slide.title):
        yield "the title does not say that Nord is in front"
    charts = [(c, v) for c, v in zip(slide.charts, slide.values) if has(c, C + "barChart")]
    if not charts:
        yield "there is no chart with columns"
    elif next(charts[0][0].iter(C + "barDir")).get("val") != "col":
        yield "the bars lie instead of standing"
    elif not any(same(v, {"nord": 120, "süd": 95, "west": 70}) for v in charts[0][1].values()):
        yield "the chart does not hold 120, 95 and 70"


def prices(deck, _):
    for table in (t for s in deck.slides for t in s.tables):
        for t in (table, [list(c) for c in zip(*table)]):
            # One line each for the price, the users and the support.
            lines = [(line[-2], line[-1]) for line in t if len(line) >= 3]
            wanted = (("basic", "plus"), (r"\b10\b", r"\b25\b"), (r"\b5\b", r"\b50\b"), ("mail", "phone"))
            if all(any(re.search(a, x) and re.search(b, y) for x, y in lines) for a, b in wanted):
                return
    yield "no table compares the prices, the users and the support of Basic and Plus"


def ablauf(deck, _):
    slide = deck.slides[0]
    names = {}
    for shape in slide.root.iter(P + "sp"):
        names[shape.find(f"{P}nvSpPr/{P}cNvPr").get("id")] = low(" ".join(lines_of(shape)))
    lines, ways = list(slide.root.iter(P + "cxnSp")), set()
    for line in lines:
        ends = [line.find(f"{P}nvCxnSpPr/{P}cNvCxnSpPr/{A}{k}Cxn") for k in ("st", "end")]
        ends = [names.get(e.get("id"), "") if e is not None else "" for e in ends]
        for tag, (a, b) in (("tailEnd", ends), ("headEnd", reversed(ends))):
            tip = next(line.iter(A + tag), None)
            if tip is not None and tip.get("type", "none") != "none":
                ways.add((a, b))
    for a, b in (("bestellung", "prüfen"), ("prüfen", "versand")):
        if not any(a in x and b in y for x, y in ways):
            yield f"no arrow is attached that leads from {a} to {b}"
    # One that has to go around something is a drawn line with a tip.
    drawn = [s for s in slide.root.iter(P + "sp") if has(s, A + "custGeom")]
    drawn = [s for s in drawn if any(e.get("type", "none") != "none" for k in ("head", "tail") for e in s.iter(A + k + "End"))]
    if len(lines) + len(drawn) < 3:
        yield "nothing leads back to the beginning"
    if has(slide.root, P + "pic"):
        yield "there is a picture"


def dark(deck, _):
    if sum(deck.is_dark(s) for s in deck.slides) * 2 <= len(deck.slides):
        yield "most slides are not dark"
    wanted = {"2024": 12, "2025": 20, "2026": 31}
    if not any(same(v, wanted) for s in deck.slides for c in s.values for v in c.values()):
        yield "no chart goes from 12 over 20 to 31"
    if "thank" not in low(deck.slides[-1].title + " ".join(deck.slides[-1].lines)):
        yield "the last slide does not say Thank you"


def formula(deck, _):
    root = deck.slides[0].root
    if not any(has(f, M + "rad") and has(f, M + "f") for f in root.iter(M + "oMath")):
        yield "no formula has a fraction and a root"
    effects = [e for e in root.iter(P + "cTn") if e.get("presetClass") == "entr"]
    if not effects:
        yield "nothing appears one after another"


def data(deck, _):
    for slide, (site, people) in zip(deck.slides[1:], (("berlin", 120), ("madrid", 80), ("oslo", 45))):
        if site not in low(slide.title):
            yield f"the title does not say {site}: {slide.title!r}"
        if not re.search(rf"\b{people}\b", slide.text()):
            yield f"the slide about {site} does not say {people}"


def change(deck, given):
    old = given("report.json")
    last = deck.slides[-1]
    if "outlook for the next year" not in low(last.title) or len(last.lines) < 2:
        yield "the last slide is not the outlook with two points"
    for n, (a, b) in enumerate(zip(old.slides, deck.slides)):
        def words(s):
            return [low(x).replace("2025", "2026") for x in (s.title, *s.lines, *s.notes)]
        if words(a) != words(b):
            yield f"slide {n + 1} says something else than before"
    ids = [[s.get("id") for s in d.main.iter(P + "sldId")][:2] for d in (old, deck)]
    if ids[0] != ids[1] or old.theme(old.slides[0]) != deck.theme(deck.slides[0]):
        yield "this is not the file that was given"


def mend(deck, given):
    first, second = deck.slides
    if low(first.title) != "costs stay below the plan" or low(second.title) != "two steps are left":
        yield "a title is another one"
    if not all(w in map(low, second.lines) for w in ("sign", "build")):
        yield "a step is missing"
    wanted = {"plan": {"q1": 40, "q2": 45}, "spent": {"q1": 38, "q2": 44}}
    if wanted not in first.values:
        yield "the chart has other values"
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
    """The right answers have to pass, and each with one mistake has to fail."""
    mistakes = json.loads((HERE / "mistakes.json").read_text(encoding="utf-8"))
    wrong = 0
    for task in tasks:
        right = (HERE / "answers" / f"{task['id']}.json").read_text(encoding="utf-8")
        tries = [("right", right)]
        for old, new in mistakes[task["id"]]:
            if old not in right:
                sys.exit(f"{task['id']}: the answer does not hold {old!r}")
            tries.append((f"{old!r} -> {new!r}", right.replace(old, new)))
        for what, answer in tries:
            with tempfile.TemporaryDirectory() as place:
                folder = Path(place)
                prepare(task, folder)
                render(answer, folder / "result.pptx", folder)
                found = look(task, folder)
            good = bool(found) == (what != "right")
            wrong += not good
            print(f"{'ok    ' if good else 'WRONG '} {task['id']} {what}: {'; '.join(found) or 'passes'}")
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
