#!/bin/sh
# Measures where PowerPoint for Mac attaches lines to its preset shapes,
# and writes the table `SITES` of crates/kheru/src/sites.rs anew.
#
# First: which point of a shape belongs to which side. For every preset a
# slide is made with the shape and four small boxes above, right of, below
# and left of it, each joined to the shape by a line. PowerPoint is told to
# lead every line the shortest way and says at which number it ends. This
# is done at three proportions; a number counts if it came out twice, and
# at one side only where another came out as well.
#
# Second: where these points lie. Every shape stands eight times on a
# slide, in three proportions and with its handles at random places, with
# lines attached to the numbers found before. Moving the shapes makes
# PowerPoint work out where the lines end. What fits all eight is looked
# for among the corners of the outline and the middles between two.
#
# What could not be placed is printed at the end.
#
# Needs PowerPoint, python3, a built target/debug/kheru and
# `cargo build -p kheru-view --example corners`.
# Usage: tools/connection-points.sh        (run from the top of the repository)
set -eu
dir=out/connection-points
mkdir -p "$dir"
box="$HOME/Library/Containers/com.microsoft.Powerpoint/Data/Documents"
mkdir -p "$box"

measure() {
  tag=$1
  python3 -I - "$dir" "$@" <<'EOF'
import json, re, sys
dir, tag = sys.argv[1], sys.argv[2]
x, y, w, h = map(int, sys.argv[3:7])
src = open('crates/kheru-ooxml/src/drawing.rs').read()
start = src.index('pub const PRESETS: &[&str] = &[')
names = re.findall(r'"(\w+)"', src[start:src.index('];', start)])
names = [n for n in names if not re.match(r'(line|straightConnector|bentConnector|curvedConnector)', n)]
json.dump(names, open(f'{dir}/names.json', 'w'))
slides = []
for n in names:
    els = [{"type": "shape", "shape": n, "name": "S", "x": x, "y": y, "width": w, "height": h}]
    for k, (ax, ay) in enumerate([(470, 0), (930, 260), (470, 520), (0, 260)]):
        els.append({"type": "shape", "name": f"T{k}", "x": ax, "y": ay, "width": 20, "height": 20})
    for k in range(4):
        els.append({"type": "line", "from": [10 + k * 5, 10], "to": [20 + k * 5, 15], "name": f"L{k}"})
    slides.append({"layout": "blank", "title": n, "elements": els})
json.dump({"kheru": 1, "slides": slides}, open(f'{dir}/{tag}.json', 'w'))
EOF
  target/debug/kheru render "$dir/$tag.json" -o "$dir/$tag.pptx" >/dev/null 2>&1
  # Every line is tied to its box and to the shape, at any point: where
  # exactly is what PowerPoint is asked to decide.
  python3 -I - "$dir" "$tag" <<'EOF'
import re, sys, zipfile
dir, tag = sys.argv[1], sys.argv[2]
src = zipfile.ZipFile(f'{dir}/{tag}.pptx')
dst = zipfile.ZipFile(f'{dir}/{tag}-tied.pptx', 'w', zipfile.ZIP_DEFLATED)
for item in src.infolist():
    data = src.read(item.filename)
    if re.match(r'ppt/slides/slide\d+\.xml$', item.filename):
        s = data.decode()
        shape = re.search(r'<p:cNvPr id="(\d+)" name="S"', s).group(1)
        boxes = [re.search(rf'<p:cNvPr id="(\d+)" name="T{k}"', s).group(1) for k in range(4)]
        count = [0]
        def tie(_):
            i = count[0]
            count[0] += 1
            return (f'<p:cNvCxnSpPr><a:stCxn id="{boxes[i]}" idx="0"/>'
                    f'<a:endCxn id="{shape}" idx="0"/></p:cNvCxnSpPr>')
        data = re.sub(r'<p:cNvCxnSpPr/>', tie, s).encode()
    dst.writestr(item, data)
dst.close()
EOF
  cp "$dir/$tag-tied.pptx" "$box/kheru-points.pptx"
  osascript <<EOF
with timeout of 900 seconds
  tell application "Microsoft PowerPoint"
    open POSIX file "$box/kheru-points.pptx"
    delay 3
    set p to active presentation
    repeat with i from 1 to (count of slides of p)
      repeat with k from 0 to 3
        reroute connections (shape ("L" & k) of slide i of p)
      end repeat
    end repeat
    save p in (POSIX file "$box/kheru-points-out.pptx") as save as Open XML presentation
    close p saving no
  end tell
end timeout
EOF
  mv "$box/kheru-points-out.pptx" "$dir/$tag-led.pptx"
  rm -f "$box/kheru-points.pptx"
}

measure wide 360 190 240 160
measure tall 405 120 150 300
measure square 380 170 200 200

python3 -I - "$dir" <<'EOF'
import collections, json, random, re, sys, zipfile
dir = sys.argv[1]
names = json.load(open(f'{dir}/names.json'))
seen = {n: [[] for _ in range(4)] for n in names}
for tag in ('wide', 'tall', 'square'):
    z = zipfile.ZipFile(f'{dir}/{tag}-led.pptx')
    for n, name in enumerate(names, start=1):
        s = z.read(f'ppt/slides/slide{n}.xml').decode()
        for line in re.findall(r'<p:cxnSp>.*?</p:cxnSp>', s, re.S):
            end = re.search(r'<a:endCxn id="\d+" idx="(\d+)"', line)
            if end:
                seen[name][int(re.search(r'name="L(\d)"', line).group(1))].append(int(end.group(1)))
sides = {}
for name, four in seen.items():
    best = [collections.Counter(v).most_common(1) for v in four]
    won = [b[0][0] if b and b[0][1] > 1 else None for b in best]
    # A point that won at two sides belongs to the one that had no other.
    for side, v in enumerate(four):
        other = [i for i in v if i not in won]
        if won.count(won[side]) > 1 and other:
            won[side] = other[0]
    sides[name] = won
json.dump(sides, open(f'{dir}/sides.json', 'w'))

random.seed(7)
src = open('crates/kheru-ooxml/src/handles.rs').read()
src = src[src.index('const HANDLES'):]
handles = {
    m.group(1): [(k, float(v)) for k, v in re.findall(r'(Share|Angle)\(([-\d.]+)\)', m.group(2))]
    for m in re.finditer(r'\(\s*"(\w+)",\s*&\[(.*?)\],?\s*\)', src, re.S)
}
slides = []
for name in sorted(names):
    els = [{"type": "shape", "name": "B", "x": 2, "y": 2, "width": 6, "height": 6}]
    for k in range(8):
        w, h = [(200, 130), (110, 220), (160, 160)][k % 3]
        e = {"type": "shape", "shape": name, "name": f"S{k}", "width": w, "height": h,
             "x": 15 + k % 4 * 235, "y": 20 + k // 4 * 260}
        if k > 2 and name in handles:
            e["adjust"] = [
                round(v + random.uniform(-.5, .5) * max(abs(v), .15), 4) if kind == 'Share'
                else round((v + random.uniform(-50, 50)) % 360, 2)
                for kind, v in handles[name]]
        els.append(e)
        els += [{"type": "line", "from": [5, 5 + s], "to": [12, 9 + s], "name": f"L{k}{s}"} for s in range(4)]
    slides.append({"layout": "blank", "title": name, "elements": els})
json.dump({"kheru": 1, "slides": slides}, open(f'{dir}/places.json', 'w'))
EOF
target/debug/kheru render "$dir/places.json" -o "$dir/places.pptx" >/dev/null 2>&1
python3 -I - "$dir" <<'EOF'
import json, re, sys, zipfile
dir = sys.argv[1]
sides = json.load(open(f'{dir}/sides.json'))
names = sorted(sides)
src = zipfile.ZipFile(f'{dir}/places.pptx')
dst = zipfile.ZipFile(f'{dir}/places-tied.pptx', 'w', zipfile.ZIP_DEFLATED)
for item in src.namelist():
    data = src.read(item)
    m = re.match(r'ppt/slides/slide(\d+)\.xml$', item)
    if m:
        name, s = names[int(m.group(1)) - 1], data.decode()
        ids = {q.group(2): q.group(1) for q in re.finditer(r'<p:cNvPr id="(\d+)" name="(S\d|B)"', s)}
        def tie(q):
            t = q.group(0)
            k, side = re.search(r'name="L(\d)(\d)"', t).groups()
            i = sides[name][int(side)]
            if i is None:
                return ''
            # Only a line of this kind, held at both ends, follows a script.
            return t.replace('prst="line"', 'prst="straightConnector1"').replace(
                '<p:cNvCxnSpPr/>',
                f'<p:cNvCxnSpPr><a:stCxn id="{ids["B"]}" idx="0"/>'
                f'<a:endCxn id="{ids["S" + k]}" idx="{i}"/></p:cNvCxnSpPr>')
        data = re.sub(r'<p:cxnSp>.*?</p:cxnSp>', tie, s, flags=re.S).encode()
    dst.writestr(item, data)
dst.close()
EOF
cp "$dir/places-tied.pptx" "$box/kheru-points.pptx"
osascript <<EOF
with timeout of 3000 seconds
  tell application "Microsoft PowerPoint"
    open POSIX file "$box/kheru-points.pptx"
    delay 3
    set p to active presentation
    repeat with i from 1 to (count of slides of p)
      tell slide i of p
        repeat with k from 0 to 7
          set top of shape ("S" & k) to (top of shape ("S" & k)) + 20
        end repeat
      end tell
    end repeat
    save p in (POSIX file "$box/kheru-points-out.pptx") as save as Open XML presentation
    close p saving no
  end tell
end timeout
EOF
mv "$box/kheru-points-out.pptx" "$dir/places-led.pptx"
rm -f "$box/kheru-points.pptx"
python3 -I - "$dir" <<'EOF'
import json, re, subprocess, sys, zipfile
dir = sys.argv[1]
sides = json.load(open(f'{dir}/sides.json'))
names = sorted(sides)
frame = r'<a:xfrm([^>]*)><a:off x="(-?\d+)" y="(-?\d+)"/><a:ext cx="(\d+)" cy="(\d+)"/>'
z = zipfile.ZipFile(f'{dir}/places-led.pptx')
asked, found = [], []
for n, name in enumerate(names, 1):
    s = z.read(f'ppt/slides/slide{n}.xml').decode()
    shapes, ends = {}, {}
    for t in re.findall(r'<p:sp>.*?</p:sp>', s, re.S):
        q = re.search(r'name="S(\d)"', t)
        if q:
            shapes[int(q.group(1))] = (
                *map(int, re.search(frame, t).groups()[1:]),
                re.findall(r'<a:gd name="(\w+)" fmla="val (-?\d+)"', t))
    for t in re.findall(r'<p:cxnSp>.*?</p:cxnSp>', s, re.S):
        k, side = map(int, re.search(r'name="L(\d)(\d)"', t).groups())
        attrs, *f = re.search(frame, t).groups()
        if '<a:endCxn' not in t or 'rot=' in attrs:
            continue
        x, y, w, h = map(int, f)
        ends[k, side] = (((x if 'flipH' in attrs else x + w) - shapes[k][0]) / 12700,
                         ((y if 'flipV' in attrs else y + h) - shapes[k][1]) / 12700)
    for k in range(8):
        x, y, w, h, adjust = shapes[k]
        asked.append(f'{name} {w / 12700} {h / 12700} ' + ' '.join(f'{a}={v}' for a, v in adjust))
        found.append((name, w / 12700, h / 12700, [ends.get((k, s)) for s in range(4)]))
out = subprocess.run(['target/debug/examples/corners'], input='\n'.join(asked) + '\n',
                     capture_output=True, text=True, check=True).stdout.splitlines()
assert len(out) == len(asked)
rows = {}
for (name, w, h, four), line in zip(found, out):
    corners = json.loads(line.replace('(', '[').replace(')', ']'))
    rows.setdefault(name, []).append(([(0, 0), (w, h), *corners], four))

def place(rows, axis, side):
    """The corner, or the two, that lie there in every row."""
    n = min(len(c) for c, _ in rows)
    at = [[p[axis] for p in c] for c, _ in rows]
    to = [four[side][axis] for _, four in rows]
    for pairs in ([(i, i) for i in range(n)], [(i, j) for i in range(n) for j in range(i + 1, n)]):
        best = None
        for i, j in pairs:
            off = max(abs((a[i] + a[j]) / 2 - t) for a, t in zip(at, to))
            if off < .4 and (best is None or off < best[0] - .05):
                best = (off, i, j)
        if best:
            return list(best[1:])

text, lost = '', []
for name in names:
    cells = []
    for side in range(4):
        number, cell = sides[name][side], 'None'
        if number is not None:
            whole = [r for r in rows[name] if r[1][side]]
            x, y = (place(whole, a, side) for a in (0, 1)) if len(whole) == 8 else (None, None)
            if x and y:
                cell = f'Some(({number}, {x}, {y}))'
            else:
                lost.append(f'{name} {("top", "right", "bottom", "left")[side]}')
        cells.append(cell)
    if any(c != 'None' for c in cells):
        text += f'    ("{name}", [{", ".join(cells)}]),\n'
path = 'crates/kheru/src/sites.rs'
src = open(path).read()
start = src.index('const SITES')
start = src.index('\n', start) + 1
end = src.index('];\n', start)
open(path, 'w').write(src[:start] + text + src[end:])
print('no place found:', ', '.join(lost))
EOF
