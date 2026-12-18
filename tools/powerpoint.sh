#!/bin/sh
# Lets PowerPoint for Mac open a deck and save it as PDF, then cuts the PDF
# into one PNG per slide: the real test of whether a file opens, and of how
# it looks. PowerPoint may only write into its own container, so the PDF is
# made there and moved.
# Usage: tools/powerpoint.sh out/pitch.pptx out/powerpoint/pitch
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
in="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
box="$HOME/Library/Containers/com.microsoft.Powerpoint/Data/Documents"
mkdir -p "$box" "$2"
tmp="$box/kheru-check-$$"
cp "$in" "$tmp.pptx"
osascript <<EOF
with timeout of 120 seconds
  tell application "Microsoft PowerPoint"
    open POSIX file "$tmp.pptx"
    delay 2
    if (count of presentations) is 0 then error "PowerPoint opened nothing"
    save active presentation in (POSIX file "$tmp.pdf") as save as PDF
    close active presentation saving no
  end tell
end timeout
EOF
rm -f "$tmp.pptx" "$2"/*.png
mv "$tmp.pdf" "$2/slides.pdf"
osascript -l JavaScript "$here/pdf-pages.js" "$2/slides.pdf" "$2" 1280
