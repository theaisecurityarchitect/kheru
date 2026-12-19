#!/bin/sh
# Measures the room PowerPoint for Mac leaves for text in its preset shapes,
# and writes crates/kheru-ooxml/src/rooms.txt, which a test compares with
# what `rooms.rs` works out.
#
# Every shape is made at three sizes and settings of its handles, once with
# a letter at the top left and once with one at the bottom right, and
# PowerPoint is asked where the letters are.
#
# Needs PowerPoint, python3 and a built target/debug/kheru.
# Usage: tools/text-rooms.sh        (run from the top of the repository)
set -eu
dir=out/rooms
mkdir -p "$dir"
box="$HOME/Library/Containers/com.microsoft.Powerpoint/Data/Documents"
mkdir -p "$box"
python3 - "$dir" <<'EOF'
import json, re, sys
dir = sys.argv[1]
src = open('crates/kheru-ooxml/src/drawing.rs').read()
start = src.index('pub const PRESETS: &[&str] = &[')
names = re.findall(r'"(\w+)"', src[start:src.index('];', start)])
names = [n for n in names if not re.match(r'(line|straightConnector|bentConnector|curvedConnector)', n)]
src = open('crates/kheru-ooxml/src/handles.rs').read()
src = src[src.index('HANDLES: &[(&str'):]
handles = {m[1]: [(a, float(b)) for a, b in re.findall(r'(Share|Angle)\((-?[\d.]+)\)', m[2])]
           for m in re.finditer(r'"(\w+)",\s*&\[(.*?)\],?\s*\)', src, re.S)}
json.dump(names, open(f'{dir}/names.json', 'w'))
slides = []
for n in names:
    els = []
    for k, (w, h, by) in enumerate([(300, 200, 1), (160, 300, .8), (400, 150, 1.2)]):
        for c, (align, valign) in enumerate([('left', 'top'), ('right', 'bottom')]):
            e = {"type": "shape", "shape": n, "name": f"S{k}{c}", "x": 300, "y": 100, "width": w, "height": h,
                 "inset": 0, "valign": valign,
                 "content": [{"type": "paragraph", "text": "x", "size": 8, "align": align}]}
            if n in handles:
                e["adjust"] = [round(v * by, 5) if t == 'Share' else v + (by - 1) * 50 for t, v in handles[n]]
            els.append(e)
    slides.append({"layout": "blank", "elements": els})
json.dump({"kheru": 1, "slides": slides}, open(f'{dir}/rooms.json', 'w'))
EOF
target/debug/kheru render "$dir/rooms.json" -o "$dir/rooms.pptx" >/dev/null 2>&1
cp "$dir/rooms.pptx" "$box/kheru-rooms.pptx"
osascript > "$dir/measured.txt" <<EOF
with timeout of 900 seconds
  tell application "Microsoft PowerPoint"
    open POSIX file "$box/kheru-rooms.pptx"
    delay 3
    set p to active presentation
    set told to ""
    repeat with i from 1 to (count of slides of p)
      repeat with k from 0 to 2
        repeat with c from 0 to 1
          set r to text range of text frame of (shape ("S" & k & c) of slide i of p)
          set told to told & i & " " & k & " " & c & " " & (left bounds of r) & " " & (top bounds of r) & linefeed
        end repeat
      end repeat
    end repeat
    close p saving no
    return told
  end tell
end timeout
EOF
rm -f "$box/kheru-rooms.pptx"
python3 - "$dir" <<'EOF'
import json, sys
dir = sys.argv[1]
names = json.load(open(f'{dir}/names.json'))
at = {}
for line in open(f'{dir}/measured.txt'):
    words = line.replace(',', '.').split()
    if len(words) == 5:
        at[tuple(map(int, words[:3]))] = [float(v) for v in words[3:]]
out = open('crates/kheru-ooxml/src/rooms.txt', 'w')
out.write('# Left, top, right and bottom of the room for text in points, measured in\n'
          '# PowerPoint for Mac by tools/text-rooms.sh; see the test in rooms.rs.\n')
for i, n in enumerate(names, 1):
    row = []
    for k in range(3):
        (l, t), (r, b) = at[i, k, 0], at[i, k, 1]
        # The letter is 4 points wide, and its line 9.6 high.
        row += [l - 300, t - 100, r + 4 - 300, b + 9.6 - 100]
    out.write(n + ' ' + ' '.join(f'{v + 0.0001:.1f}' for v in row) + '\n')
EOF
echo "crates/kheru-ooxml/src/rooms.txt written"
