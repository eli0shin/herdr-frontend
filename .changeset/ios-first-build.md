---
"herdr-frontend": minor
---

herdr-frontend builds for iPhone and iPad (`docs/ios.md`): a UIKit host draws the app through Rune, connected to herdr-core on a machine over SSH with the app's own key, with the desktop's keymap on a hardware keyboard (held keys repeat), a key bar with Escape, latching modifiers and paste over the on-screen keyboard, which resizes the terminal, touch scrolling with iOS momentum, iOS-style touch selection with Copy and Paste, trackpad scrolling on iPad, the desktop's icon, and SF Mono or a font picked in Files. `just ios-sim` opens it in the simulator and `just ios-install` installs it on paired devices. Its screens come next.
