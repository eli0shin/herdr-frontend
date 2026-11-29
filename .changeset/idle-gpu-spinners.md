---
"herdr-frontend": patch
---

herdr-frontend uses far less GPU while agents work and nothing else changes. A spinner step now redraws only the spinner instead of the whole window (Rune's macOS damage redraw), and each frame paints the window's background once instead of under every pane again. The window also has no shadow anymore: macOS redrew it for every frame, which cost more than drawing the frame. With two agents working and the window full screen on a 5K display, the GPU goes from 61% to 10% busy.
