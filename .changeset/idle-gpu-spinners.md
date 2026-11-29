---
"herdr-frontend": patch
---

herdr-frontend uses far less GPU. A spinner step now redraws only the spinner instead of the whole window (Rune's macOS damage redraw). Each frame paints the window's background once, from the frame's clear, instead of filling it again under the tab area and every pane. And the window has no shadow anymore: macOS redrew it for every frame, which cost more than drawing the frame. Without it, the light line macOS drew along the window's edges is gone too, so tiled under SketchyBar the terminal background runs right up to the bar. Full screen on a 5K display, with agents working the GPU goes from 67% to 13% busy, and with a terminal streaming output from 70% to 25%.
