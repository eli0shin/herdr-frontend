---
"herdr-frontend": patch
---
On iPhone and iPad the key bar has Shift and End, right before the arrow keys. Shift works like ctrl, opt and cmd: tap it once for the next key, or twice to keep it on until you tap it again. It sends real Shift to the terminal, the same as the desktop: Shift with the arrows, Shift+Tab, Shift+Return, Shift+End, capital letters and shifted symbols, and with ctrl, opt or cmd. End sends the End key. Capitals and symbols like `:` typed with the on-screen keyboard's own Shift now reach programs that use the kitty keyboard protocol as shifted keys, instead of as their lowercase key.

The iPad key bar now works like the iPhone's. It stays under the terminal with the keyboard up or down, its keys, paste and share scroll sideways when they don't fit, and a keyboard button pinned on the right puts the keyboard away or brings it back. That button replaces the iPad's Hide key. While a hardware keyboard is connected, the key bar is hidden on iPhone and iPad and the terminal gets the space. It comes back when the keyboard disconnects, with the on-screen keyboard as it was.
