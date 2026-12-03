---
"herdr-frontend": patch
---
`send:` bindings have readable names in the which-key popup, the keys help and the palette: `ctrl-g ctrl-l` is "Clear screen", `alt-left` / `alt-right` "Word back" / "Word forward", `alt-backspace` "Delete word", `cmd-left` / `cmd-right` "Line start" / "Line end", and `cmd-backspace` "Delete to line start". Any other `send:` text shows the keys that type it, such as "Send ctrl-k" or "Send esc d", instead of a Rust escape like `Send \u{c}`.
