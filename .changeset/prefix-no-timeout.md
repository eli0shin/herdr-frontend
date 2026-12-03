---
"herdr-frontend": patch
---
A key that starts a sequence (`ctrl-g`) no longer gives up after a second: it waits for the next key however long you take, on the desktop and on iPhone and iPad. Esc cancels it, and the Esc doesn't reach the terminal.
