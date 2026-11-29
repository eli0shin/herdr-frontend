---
"herdr-frontend": patch
---

Resizing the window or zooming in or out now lays the panes out in the same frame. Before, panes stayed at their old size for one frame. Working spinners also move with their row in the same refresh every time. Before, a spinner could trail its row by one refresh, for example just after a window resize ended.
