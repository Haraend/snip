#!/usr/bin/env bash
# Launch the built app headlessly (Xvfb) and save a screenshot. Run via ../dev.
#
#   ../dev scripts/shot.sh .shots/main.png
#   ../dev scripts/shot.sh .shots/menu.png 'xdotool mousemove 900 20 click 1; sleep 0.5'
#   SHOT_SIZE=720x480 SHOT_WAIT=10 ../dev scripts/shot.sh .shots/light.png
#   SHOT_ARG=/path/to/clip.mp4 ../dev scripts/shot.sh .shots/open.png   (file argument, like a double-click)
#
# Arg 2 is an optional bash snippet run inside the X session before the shot
# (xdotool for mouse/keyboard: `xdotool mousemove X Y click 1`, `xdotool type 'text'`, `xdotool key Return`).
# Coordinates are window pixels == screenshot pixels. Several shots in one run: call
# `import -window root file.png` yourself inside the snippet.
set -euo pipefail
cd "$(dirname "$0")/.."
out="${1:?output png}"; actions="${2:-}"
mkdir -p "$(dirname "$out")"
bin="${BIN:-$(find src-tauri/target/debug -maxdepth 1 -type f -executable ! -name '*.so' ! -name '*.d' | head -1)}"
[ -x "$bin" ] || { echo "no debug binary; run: pnpm tauri build --debug --no-bundle" >&2; exit 1; }
export SHOT_SIZE="${SHOT_SIZE:-960x640}" SHOT_WAIT="${SHOT_WAIT:-6}" OUT="$out" ACTIONS="$actions" APP_BIN="$bin" SHOT_ARG="${SHOT_ARG:-}"
unset WAYLAND_DISPLAY
export GDK_BACKEND=x11 WEBKIT_DISABLE_DMABUF_RENDERER=1 WEBKIT_DISABLE_COMPOSITING_MODE=1 LIBGL_ALWAYS_SOFTWARE=1
export XDG_DATA_HOME="${SHOT_HOME:-$PWD/.shots/.data}" XDG_CONFIG_HOME="${SHOT_HOME:-$PWD/.shots/.data}/config" XDG_CACHE_HOME="${SHOT_HOME:-$PWD/.shots/.data}/cache"
xvfb-run -a -e "$(dirname "$out")/xvfb.log" -s "-screen 0 ${SHOT_SIZE}x24 -nolisten tcp" bash -c '
  "$APP_BIN" ${SHOT_ARG:+"$SHOT_ARG"} >"$(dirname "$OUT")/app.log" 2>&1 &
  pid=$!
  for i in $(seq 1 50); do
    wid=$(xdotool search --onlyvisible --pid $pid 2>/dev/null | tail -1) && [ -n "$wid" ] && break
    sleep 0.2
  done
  [ -n "${wid:-}" ] && xdotool windowmove "$wid" 0 0 windowsize "$wid" "${SHOT_SIZE%x*}" "${SHOT_SIZE#*x}" || echo "window not found" >&2
  sleep "$SHOT_WAIT"
  eval "$ACTIONS"
  import -window root "$OUT"
  kill $pid 2>/dev/null || true
'
echo "saved $out"
