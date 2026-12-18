#!/bin/sh
# Measures where PowerPoint for Mac attaches lines to its preset shapes,
# and prints the table `SITES` of crates/kheru/src/draw.rs.
#
# For every preset a slide is made with the shape and four small boxes
# above, right of, below and left of it, each joined to the shape by a
# line. PowerPoint is told to lead every line the shortest way; the point
# of the shape it then ends at is the one that faces that direction. This
# is done at three proportions of the shape. A point is listed where it
# lay in the middle of the side every time.
#
# Needs PowerPoint, python3 and a built target/debug/kheru.
# Usage: tools/connection-points.sh        (run from the top of the repository)
set -eu
dir=out/connection-points
mkdir -p "$dir"
box="$HOME/Library/Containers/com.microsoft.Powerpoint/Data/Documents"
mkdir -p "$box"

measure() {
  tag=$1
  python3 - "$dir" "$@" <<'EOF'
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
  python3 - "$dir" "$tag" <<'EOF'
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
  python3 - "$dir" "$tag" <<'EOF'
import json, re, sys, zipfile
dir, tag = sys.argv[1], sys.argv[2]
names = json.load(open(f'{dir}/names.json'))
z = zipfile.ZipFile(f'{dir}/{tag}-led.pptx')
middle = [(.5, 0), (1, .5), (.5, 1), (0, .5)]
frame = r'<a:xfrm([^>]*)><a:off x="(-?\d+)" y="(-?\d+)"/><a:ext cx="(\d+)" cy="(\d+)"/>'
table = {}
for n, name in enumerate(names, start=1):
    s = z.read(f'ppt/slides/slide{n}.xml').decode()
    m = re.search(r'<p:sp>(?:(?!</p:sp>).)*?name="S"(?:(?!</p:sp>).)*?' + frame, s, re.S)
    x, y, w, h = map(int, m.groups()[1:])
    four = [None] * 4
    for line in re.finditer(r'<p:cxnSp>.*?</p:cxnSp>', s, re.S):
        t = line.group(0)
        k = int(re.search(r'name="L(\d)"', t).group(1))
        end = re.search(r'<a:endCxn id="\d+" idx="(\d+)"', t)
        f = re.search(frame, t)
        attrs = f.group(1)
        cx, cy, cw, ch = map(int, f.groups()[1:])
        if 'rot=' in attrs or not end:
            continue
        ex = cx if 'flipH' in attrs else cx + cw
        ey = cy if 'flipV' in attrs else cy + ch
        at = ((ex - x) / w, (ey - y) / h)
        if abs(at[0] - middle[k][0]) < 0.006 and abs(at[1] - middle[k][1]) < 0.006:
            four[k] = int(end.group(1))
    table[name] = four
json.dump(table, open(f'{dir}/{tag}-points.json', 'w'))
EOF
}

measure wide 360 190 240 160
measure tall 405 120 150 300
measure square 380 170 200 200

python3 - "$dir" <<'EOF'
import json, sys
dir = sys.argv[1]
wide, tall, square = [json.load(open(f'{dir}/{t}-points.json')) for t in ('wide', 'tall', 'square')]
for name in sorted(wide):
    four = [a if a == b == c else None for a, b, c in zip(wide[name], tall[name], square[name])]
    if any(v is not None for v in four):
        cells = ', '.join('None' if v is None else f'Some({v})' for v in four)
        print(f'    ("{name}", [{cells}]),')
EOF
