---
"herdr-frontend": patch
---

The frontend selection file, which tells Eli's tools whether to drive herdr-frontend or Herdr app, moved to herdr-frontend's own config folder: `~/.config/herdr-frontend/frontend` (or `$XDG_CONFIG_HOME/herdr-frontend/frontend`). The herdr TUI's `~/.config/herdr/frontend` is no longer read.
