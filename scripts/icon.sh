#!/usr/bin/env bash
# Generate all app icons from a flat colour + a lucide icon.
#   ../dev scripts/icon.sh '#5b6ee1' arrow-down-to-line
# Renders icon.svg -> app-icon.png -> src-tauri/icons/* (png, icns, ico).
set -euo pipefail
cd "$(dirname "$0")/.."
color="${1:?accent colour, e.g. #5b6ee1}"
glyph="${2:?lucide icon name, e.g. download}"
src="node_modules/lucide-static/icons/$glyph.svg"
[ -f "$src" ] || { echo "no lucide icon '$glyph' (pnpm add -D lucide-static?)" >&2; exit 1; }
inner="$(sed -n '/^>/,/<\/svg>/p' "$src" | sed '1d;$d')"
cat > icon.svg <<SVG
<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">
  <rect x="64" y="64" width="896" height="896" rx="200" fill="$color"/>
  <g transform="translate(272 272) scale(20)" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
$inner
  </g>
</svg>
SVG
rsvg-convert -w 1024 -h 1024 icon.svg -o app-icon.png
cargo tauri icon app-icon.png >/dev/null 2>&1
rm -rf src-tauri/icons/android src-tauri/icons/ios
echo "icons written to src-tauri/icons"
