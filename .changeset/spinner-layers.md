---
"herdr-frontend": patch
---

Working spinners no longer cost the GPU anything you'd notice. Each one turns in a small layer of its own, so a step redraws only that spinner and the rest of the window stays untouched. They also step 12 times a turn instead of 36, still once every 0.9 s. Full screen on a 5K display with an agent working, herdr-frontend goes from about 13% GPU busy to under 1%, about what it costs with no agent working. While a popup, menu, dialog or the peek is open, spinners turn the way they did before, so nothing draws over it.
