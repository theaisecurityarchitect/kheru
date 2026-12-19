#!/bin/sh
# Lets LibreOffice open decks and cuts each into one PNG per slide, without
# a window and with a profile of its own, so that it disturbs nobody.
# Usage: tools/libreoffice.sh out/libreoffice a.pptx b.pptx ...
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
mkdir -p "$1"
out="$(cd "$1" && pwd)"
shift
profile="$(mktemp -d)"
trap 'rm -rf "$profile"' EXIT
"${SOFFICE:-/Applications/LibreOffice.app/Contents/MacOS/soffice}" --headless \
  "-env:UserInstallation=file://$profile" --convert-to pdf --outdir "$out" "$@" >/dev/null 2>&1
for deck in "$@"; do
  name="$(basename "$deck" .pptx)"
  # It ends without an error when a file does not open.
  [ -s "$out/$name.pdf" ] || { echo "$name: LibreOffice did not open it" >&2; exit 1; }
  mkdir -p "$out/$name"
  rm -f "$out/$name"/*.png
  mv "$out/$name.pdf" "$out/$name/slides.pdf"
  echo "$name: $(osascript -l JavaScript "$here/pdf-pages.js" "$out/$name/slides.pdf" "$out/$name" 1280)"
done
