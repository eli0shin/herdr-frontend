---
"herdr-frontend": patch
---

The working spinners no longer stutter or jump back a step when a popup, menu, dialog, copy mode's bar or the peek opens or closes. Those now draw in a surface of their own above the spinners, so the spinners keep turning in their own layers the whole time instead of being handed to the window and back, and the window no longer redraws for each step while a popup with no spinner of its own is open. The spinners also read the same clock as everything else the window animates, so a spinner the window draws (the picker's) and the sidebar's always show the same step.
