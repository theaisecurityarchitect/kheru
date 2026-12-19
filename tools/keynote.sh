#!/bin/sh
# Lets Keynote open a deck and save it as PDF, then cuts the PDF into one PNG
# per slide: whether a file opens there, and how it looks. Other documents
# that are open are left alone. The first time macOS asks whether Keynote may
# be controlled, and Keynote shows a welcome window that has to be closed.
# Usage: tools/keynote.sh out/pitch.pptx out/keynote/pitch
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
in="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
mkdir -p "$2"
out="$(cd "$2" && pwd)"
rm -f "$out"/*.png "$out/slides.pdf"
name="$(basename "$in")"
name="${name%.*}"
ran="$(pgrep -x Keynote >/dev/null && echo yes || echo no)"
if [ "$ran" = yes ] && osascript - "$name" <<'EOF' | grep -q true
on run {called}
  with timeout of 10 seconds
    tell application id "com.apple.Keynote" to return (name of documents) contains called
  end timeout
end run
EOF
then
  echo "a document named $name is open already; close it first" >&2
  exit 1
fi
# Keynote may only read what macOS hands to it: a file that a script tells it
# to open is refused.
open -g -b com.apple.Keynote "$in"
osascript - "$name" "$out/slides.pdf" "$ran" <<'EOF'
on run {called, target, ran}
  set problem to ""
  set found to false
  repeat 60 times
    try
      with timeout of 5 seconds
        tell application id "com.apple.Keynote" to set found to (name of documents) contains called
      end timeout
    end try
    if found then exit repeat
    delay 0.5
  end repeat
  if not found then error "Keynote did not open the file; it may be showing a message"
  with timeout of 180 seconds
    tell application id "com.apple.Keynote"
      set deck to document called
      try
        export deck to (POSIX file target) as PDF with properties {PDF image quality:Best, skipped slides:true}
      on error why
        set problem to why
      end try
      set many to count of slides of deck
      close deck saving no
      if ran is "no" and (count of documents) is 0 then quit
    end tell
  end timeout
  if problem is not "" then error problem
  return (many as text) & " slides"
end run
EOF
osascript -l JavaScript "$here/pdf-pages.js" "$out/slides.pdf" "$out" 1280
