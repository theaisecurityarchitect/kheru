#!/bin/sh
# Lets Keynote play a deck into a film, film.m4v: how transitions and
# animations run there. What waits for a click goes on by itself. Other
# documents that are open are left alone. See keynote.sh for the first time.
# Usage: tools/keynote-movie.sh out/motion.pptx out/keynote/motion
set -eu
in="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
mkdir -p "$2"
out="$(cd "$2" && pwd)"
rm -f "$out/film.m4v"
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
open -g -b com.apple.Keynote "$in"
osascript - "$name" "$out/film.m4v" "$ran" <<'EOF'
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
  with timeout of 900 seconds
    tell application id "com.apple.Keynote"
      set deck to document called
      try
        export deck to (POSIX file target) as QuickTime movie with properties {movie format:format720p}
      on error why
        set problem to why
      end try
      close deck saving no
      if ran is "no" and (count of documents) is 0 then quit
    end tell
  end timeout
  if problem is not "" then error problem
  return target
end run
EOF
