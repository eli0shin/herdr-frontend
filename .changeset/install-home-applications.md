---
"herdr-frontend": patch
---

On macOS, `install.sh`, `herdr-frontend update` and the window's own update always install herdr-frontend into `~/Applications` and link the `herdr-frontend` command to it, so installing never needs sudo or admin rights. An older install's copy in `/Applications` moves there: it's removed where that needs no sudo, and otherwise left in place with one line saying so. A window restarts from the new copy.
