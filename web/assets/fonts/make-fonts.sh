#!/bin/sh
# Rebuilds the woff2 subsets in this folder from the Google Fonts sources
# (github.com/google/fonts at ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9:
# ofl/inter, ofl/intertight, ofl/jetbrainsmono). Needs Python with fontTools
# and brotli.
#
#   make-fonts.sh <folder with the .ttf files> <output folder>
set -eu
# A fixed date in the head table, so a rebuild gives the same bytes.
export SOURCE_DATE_EPOCH=1735689600
SRC="$1"
OUT="$2"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
mkdir -p "$OUT"
# Printable ASCII and the no-break space: site-gen rejects any other character.
U="U+0020-007E,U+00A0"
inst() { # source-font axes output-name layout-features
  python3 -m fontTools.varLib.instancer -q "$SRC/$1" $2 -o "$TMP/inst.ttf"
  python3 -m fontTools.subset "$TMP/inst.ttf" --unicodes="$U" \
    --layout-features="$4" --flavor=woff2 --no-hinting --desubroutinize \
    --name-IDs='0,1,2,3,4,5,6' --output-file="$OUT/$3.woff2"
}
for w in 400 500 600; do
  inst "Inter[opsz,wght].ttf" "wght=$w opsz=14" "inter-$w" "kern,liga,calt,ccmp,locl,mark,mkmk"
done
inst "InterTight[wght].ttf" "wght=700" "inter-tight-700" "kern,liga,calt,ccmp,locl,mark,mkmk"
# No calt for the code font, so no programming ligatures.
for w in 400 500 700; do
  inst "JetBrainsMono[wght].ttf" "wght=$w" "jetbrains-mono-$w" "kern,ccmp,locl,mark,mkmk"
done
