#!/bin/sh
# Asks PowerPoint for Mac what it sees move in a deck: for every slide the
# transition, and every effect of the timeline with the shape it acts on.
# What Kheru wrote and what PowerPoint understood can be compared this way.
# Usage: tools/effects.sh out/deck.pptx
set -eu
in="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
box="$HOME/Library/Containers/com.microsoft.Powerpoint/Data/Documents"
mkdir -p "$box"
tmp="$box/kheru-effects-$$.pptx"
cp "$in" "$tmp"
osascript <<EOF2
with timeout of 300 seconds
  tell application "Microsoft PowerPoint"
    open POSIX file "$tmp"
    delay 2
    if (count of presentations) is 0 then error "PowerPoint opened nothing"
    set p to active presentation
    set report to ""
    repeat with i from 1 to (count of slides of p)
      set tr to slide show transition of slide i of p
      set report to report & "slide " & i & ": " & ((entry effect of tr) as text) & ", " & (transition duration of tr) & " s"
      if advance on time of tr then set report to report & ", moves on after " & (advance time of tr) & " s"
      if not (advance on click of tr) then set report to report & ", no click"
      set report to report & linefeed
      set sq to main sequence of timeline of slide i of p
      repeat with k from 1 to (count of effects of sq)
        set fx to effect k of sq
        set line_ to "  " & k & ". " & (name of shape of fx) & ": " & ((animation effect type of fx) as text)
        if exit animation of fx then set line_ to line_ & " (leaves)"
        try
          set line_ to line_ & ", paragraph " & (target paragraph of fx)
        end try
        set line_ to line_ & ", " & (duration of timing of fx) & " s"
        set report to report & line_ & linefeed
      end repeat
    end repeat
    close p saving no
    return report
  end tell
end timeout
EOF2
rm -f "$tmp"
