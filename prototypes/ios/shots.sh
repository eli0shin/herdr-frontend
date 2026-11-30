#!/usr/bin/env bash
# PROTOTYPE tooling (ticket 073): renders each prototype state headless with Google Chrome into
# docs/images/ios/, at 1x, for docs/research/ios.md. Usage: prototypes/ios/shots.sh [name-filter]
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
out="$here/../../docs/images/ios"
chrome="${CHROME:-/Applications/Google Chrome.app/Contents/MacOS/Google Chrome}"
mkdir -p "$out"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

declare -A size=([iphone-p]=402,874 [iphone-l]=874,402 [ipad-l]=1133,744 [ipad-p]=744,1133 [ipad11-l]=1210,834 [ipad11-p]=834,1210)

# name | variant | device | keyboard | script
shots=(
  "A-ipad-l|A|ipad-l|soft|"
  "A-ipad-p|A|ipad-p|soft|"
  "A-ipad-p-agents|A|ipad-p|soft|browse"
  "A-ipad-l-answer|A|ipad-l|soft|open:a1,kb"
  "A-ipad-p-answer|A|ipad-p|soft|open:a1,kb"
  "A-ipad11-l|A|ipad11-l|soft|"
  "A-iphone-p|A|iphone-p|soft|"
  "A-iphone-p-pick|A|iphone-p|soft|browse"
  "A-iphone-p-answer|A|iphone-p|soft|open:a1,kb"
  "A-iphone-p-answered|A|iphone-p|soft|open:a1,kb,key:1"
  "A-iphone-p-run|A|iphone-p|soft|tab:hf2,newtab,type:just test,key:Enter"
  "A-iphone-p-scroll|A|iphone-p|soft|tab:hf2,scrollup"
  "A-iphone-p-copy|A|iphone-p|soft|tab:hf2,select:t3:118:122"
  "A-iphone-p-attn|A|iphone-p|soft|tab:hf2,attn:a4"
  "A-iphone-p-spaces|A|iphone-p|soft|spaces"
  "A-iphone-p-panes|A|iphone-p|soft|tab:hf1,panemap"
  "A-iphone-p-prefix|A|iphone-p|soft|tab:hf2,kb,prefix"
  "A-iphone-l-hw|A|iphone-l|hw|tab:hf2,kb"
  "A-iphone-l-soft|A|iphone-l|soft|open:a1,kb"
  "B-ipad-l|B|ipad-l|soft|"
  "B-ipad-p|B|ipad-p|soft|"
  "B-ipad-l-spaces|B|ipad-l|soft|spaces"
  "B-ipad-p-answer|B|ipad-p|soft|open:a1,kb"
  "B-iphone-p|B|iphone-p|soft|"
  "B-iphone-p-answer|B|iphone-p|soft|open:a1,kb"
  "B-iphone-p-spaces|B|iphone-p|soft|spaces"
  "B-iphone-p-copy|B|iphone-p|soft|tab:hf2,select:t3:118:122"
  "B-iphone-p-attn|B|iphone-p|soft|tab:hf2,attn:a4"
  "B-iphone-l-hw|B|iphone-l|hw|tab:hf2,kb"
  "B-iphone-l-soft|B|iphone-l|soft|open:a1,kb"
  "C-ipad-l|C|ipad-l|soft|"
  "C-ipad-p|C|ipad-p|soft|"
  "C-ipad-l-palette|C|ipad-l|soft|palette"
  "C-ipad-p-answer|C|ipad-p|soft|open:a1,kb"
  "C-iphone-p|C|iphone-p|soft|"
  "C-iphone-p-answer|C|iphone-p|soft|open:a1,kb"
  "C-iphone-p-palette|C|iphone-p|soft|palette"
  "C-iphone-p-copy|C|iphone-p|soft|tab:hf2,select:t3:118:122"
  "C-iphone-p-attn|C|iphone-p|soft|tab:hf2,attn:a4"
  "C-iphone-l-hw|C|iphone-l|hw|tab:hf2,kb"
  "C-iphone-l-soft|C|iphone-l|soft|open:a1,kb"
)

for row in "${shots[@]}"; do
  IFS='|' read -r name v d kb script <<<"$row"
  if [[ -n "${1:-}" && "$name" != *"$1"* ]]; then continue; fi
  url="file://$here/index.html?fill=1&v=$v&d=$d&kb=$kb&s=$(python3 -c 'import sys,urllib.parse;print(urllib.parse.quote(sys.argv[1]))' "$script")"
  # Chrome sometimes exits non-zero after writing nothing; try again.
  for _ in 1 2 3; do
    "$chrome" --headless=new --disable-gpu --hide-scrollbars --force-device-scale-factor=1 \
      --window-size="${size[$d]}" --virtual-time-budget=1000 --screenshot="$tmp/$name.png" "$url" >/dev/null 2>&1 || true
    [[ -s "$tmp/$name.png" ]] && break
  done
  magick "$tmp/$name.png" -dither None -colors 256 "PNG8:$out/$name.png"
  echo "$name"
done
