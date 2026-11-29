---
"herdr-frontend": patch
---

herdr-frontend uses far less GPU while agents work and nothing else changes. A spinner step now redraws only the spinner instead of the whole window (Rune's macOS damage redraw), and each frame paints the window's background once instead of under every pane again. With two agents working and the window full screen on a 5K display, herdr-frontend's own GPU time drops from about 10 ms to about 1.3 ms a frame, and the GPU from 61% to 45% busy. Most of what's left is macOS redrawing the window's shadow for each frame.
