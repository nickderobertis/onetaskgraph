#!/usr/bin/env bash
# Throwaway: render the hard-coded refusal to spike-visual/out/copy-refusal.png.
# Provisions the pinned renderer itself. Flags match scripts/screenshots.sh.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
bash scripts/screenshots-freeze.sh ensure
freeze="$(bash scripts/screenshots-freeze.sh resolve)"
mkdir -p spike-visual/out
"$freeze" spike-visual/refusal.txt --language ansi \
  --font.file screenshots/fonts/JetBrainsMono-Regular.ttf --font.family "JetBrains Mono" \
  --font.size 14 --window --background "#0d1117" --padding "20,30" --margin 0 \
  --border.radius 8 --width 843 --wrap 93 -o spike-visual/out/copy-refusal.png </dev/null
