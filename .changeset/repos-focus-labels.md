---
"herdr-frontend": minor
---
Two more labels move a window for a program, so repos no longer calls `horde`. `herdr.focus_from=<terminal id>#<nonce>` set on a terminal that's already in a pane focuses that pane, its tab and its space, in a window whose shown tab holds the named terminal; a fresh nonce asks again. `herdr.close_to=<terminal id>` on a terminal in the shown tab sends the window to the named terminal when that tab closes or its space is removed, ahead of the usual close rules. `herdr.focus_from` on the shell of a new space shows the new space the same way. Only a window on the caller's terminal moves, on the desktop and on iPhone and iPad; windows elsewhere stay put.
