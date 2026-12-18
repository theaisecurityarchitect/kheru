#!/bin/sh
# Lets PowerPoint for Mac open a deck and save it again as a presentation:
# what PowerPoint understood of a file shows in what it writes back.
# Usage: tools/resave.sh out/comments.pptx out/comments-resaved.pptx
set -eu
in="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
box="$HOME/Library/Containers/com.microsoft.Powerpoint/Data/Documents"
mkdir -p "$box"
tmp="$box/kheru-resave-$$"
cp "$in" "$tmp.pptx"
osascript <<EOF2
with timeout of 120 seconds
  tell application "Microsoft PowerPoint"
    open POSIX file "$tmp.pptx"
    delay 2
    if (count of presentations) is 0 then error "PowerPoint opened nothing"
    save active presentation in (POSIX file "$tmp-out.pptx") as save as Open XML presentation
    close active presentation saving no
  end tell
end timeout
EOF2
rm -f "$tmp.pptx"
mv "$tmp-out.pptx" "$2"
