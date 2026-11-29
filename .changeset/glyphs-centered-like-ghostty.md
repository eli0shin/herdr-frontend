---
"herdr-frontend": patch
---

Terminal text in an installed font now sits centered in its cells where Ghostty draws it, within a fiftieth of a pixel. Before, every glyph was up to a quarter of a pixel off, to the left at some zooms and to the right at others, so narrow letters and icons in a column looked slightly out of line. The centered copies of the font are made the first time each size is drawn and kept in the state folder (`fonts/centered/`). Until they're ready, text draws as it did before.
