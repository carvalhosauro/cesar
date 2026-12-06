#!/usr/bin/env bash
# Module boundaries. The crate is single, so the compiler cannot enforce layers; this does.
#   1. GUI/WebKit crates only in the UI layer (src/ui/, main.rs, webkit_factory.rs, adblock/blocker.rs).
#   2. rusqlite only in src/store.rs.
#   3. Nothing outside src/ui/ (and main.rs) depends on crate::ui.
#   4. GStreamer only in src/record/encoder.rs.
set -euo pipefail
cd "$(dirname "$0")/.."

fail=0
violation() {
  echo "arch: $1" >&2
  while IFS= read -r line; do printf '  %s\n' "$line"; done <<< "$2" >&2
  fail=1
}

gui='\b(gtk|adw|gdk|gio|glib|gsk|cairo|pango|webkit6?|javascriptcore6?|soup3?)::'
gui_allowed='^src/(ui/|main\.rs|webkit_factory\.rs|adblock/blocker\.rs)'
hits=$(git grep -nE "$gui" -- 'src/*.rs' | grep -vE "$gui_allowed" || true)
[ -n "$hits" ] && violation "GUI/WebKit crates outside the UI layer" "$hits"

hits=$(git grep -nE '\brusqlite\b' -- 'src/*.rs' | grep -vE '^src/store\.rs:' || true)
[ -n "$hits" ] && violation "rusqlite outside src/store.rs" "$hits"

hits=$(git grep -nE 'crate::(ui\b|\{[^}]*\bui\b)' -- 'src/*.rs' | grep -vE '^src/(ui/|main\.rs)' || true)
[ -n "$hits" ] && violation "crate::ui used outside the UI layer" "$hits"

hits=$(git grep -nE '\b(gst|gstreamer|gstreamer_app)::' -- 'src/*.rs' | grep -vE '^src/record/encoder\.rs:' || true)
[ -n "$hits" ] && violation "GStreamer outside src/record/encoder.rs" "$hits"

exit "$fail"
