---
"herdr-frontend": patch
---

The terminal no longer comes out a sliver short of another row. When the space left above the panes' last whole row is close to a full row, the tab bar and the sidebar's top row give up up to 6 pt of their padding (the tabs keep their size) and the panes get the extra row, so rows round to the nearest count instead of down. It follows splits, zooming a pane, the zoom, the font and window resizes, in the same frame, on the desktop and on iOS.
