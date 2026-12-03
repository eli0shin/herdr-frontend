---
"herdr-frontend": patch
---
The which-key popup lists a run of keys that does one thing in turn as one row: the tab digits after the prefix and with Cmd are `1–9 ➜ Go to tab`, Ctrl's space digits are `1–9 ➜ Go to space`, the agent rows after the prefix are `!–) ➜ Go to agent row` (`1–9 · 0` with Shift on the iOS key bar), and H/J/K/L or the arrows bound to one pane action's four directions are one row, such as `h j k l ➜ Focus the pane (Neovim-aware)` with Ctrl or `← ↓ ↑ → ➜ Focus the pane` with Cmd+Alt. A key your `keys.json` binds to something else keeps its own row.
