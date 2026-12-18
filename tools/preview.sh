#!/bin/sh
# Renders every slide of a deck as a PNG with Quick Look, one slide per file.
# Usage: tools/preview.sh examples/pitch.json out/preview/pitch
set -eu
json="$1"; dir="$2"; bin="${KHERU:-target/debug/kheru}"
mkdir -p "$dir"
n=$(python3 -I -c 'import json,sys; print(len(json.load(open(sys.argv[1]))["slides"]))' "$json")
i=0
while [ "$i" -lt "$n" ]; do
  one="$dir/slide-$(printf %02d $((i+1)))"
  python3 -I -c 'import json,sys; d=json.load(open(sys.argv[1])); d["slides"]=[d["slides"][int(sys.argv[2])]]; json.dump(d,open(sys.argv[3],"w"))' "$json" "$i" "$one.json"
  "$bin" render "$one.json" -o "$one.pptx" --assets "$(dirname "$json")" 2>/dev/null || echo "slide $((i+1)) failed"
  qlmanage -t -s 1280 -o "$dir" "$one.pptx" >/dev/null 2>&1 || true
  rm -f "$one.json"
  i=$((i+1))
done
ls "$dir"/*.png 2>/dev/null | wc -l
