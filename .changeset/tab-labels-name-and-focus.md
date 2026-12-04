---
"herdr-frontend": minor
---
A program can name and focus the tab it opens with two labels on the terminal it starts: `herdr.tab_name=<name>` names the new tab once, when it lands unnamed (a later rename wins), and `herdr.focus_from=<terminal id>` focuses the new tab only in a window whose shown tab holds that terminal. Every other window places the tab and stays where it is, on any machine, on the desktop and on iPhone and iPad. This works whichever window or Herdr app placed the tab, so review can open its Diff and Review tabs with one `hc run` instead of `horde ls` and `horde do`, and a window on another computer doesn't move unless it's on the Review Queue. When the tab's program quits, the window goes back to the tab it was opened from.
