#!/bin/sh
# Lets PowerPoint for Mac play a deck into a film, and cuts pictures from it:
# what each effect looks like while it plays. Clicks on elements do not
# happen in a film. Needs ffmpeg.
# Usage: tools/movie.sh out/deck.pptx out/film [pictures a second]
set -eu
in="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
box="$HOME/Library/Containers/com.microsoft.Powerpoint/Data/Documents"
mkdir -p "$box" "$2"
name="kheru-movie-$$"
cp "$in" "$box/$name.pptx"
osascript <<EOF2
with timeout of 300 seconds
  tell application "Microsoft PowerPoint"
    open POSIX file "$box/$name.pptx"
    delay 3
    if (count of presentations) is 0 then error "PowerPoint opened nothing"
    save active presentation in (POSIX file "$box/$name.mp4") as save as movie
  end tell
end timeout
EOF2
# The film is written after the command is over.
tries=0
while [ ! -s "$box/$name.mp4" ] && [ $tries -lt 180 ]; do
  sleep 2
  tries=$((tries + 1))
done
osascript -e "tell application \"Microsoft PowerPoint\" to close (every presentation whose name is \"$name.pptx\") saving no" || true
mv "$box/$name.mp4" "$2/film.mp4"
rm -f "$box/$name.pptx"
ffmpeg -v error -y -i "$2/film.mp4" -vf "fps=${3:-2},scale=320:-1,tile=8x8" "$2/sheet-%02d.png"
ls "$2"
