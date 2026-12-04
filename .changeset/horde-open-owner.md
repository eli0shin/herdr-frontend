---
"herdr-frontend": minor
---
A link a program opens itself now opens on the device whose Horde window owns the program's pane. Each window labels a terminal `herdr.owner` when it takes the terminal's size: focusing the pane, a click, typing, and on the desktop the mouse moving over it, which now takes a pane back from the phone. The new `horde-open <url>` script (`assets/bin/horde-open`, for your dotfiles to install) labels its terminal `herdr.open_url`. Only the owner window opens the link, as Cmd-click does (the iPhone and iPad once the iOS app's opener lands), and then it answers. When no window answers, `horde-open` says so. Outside a herdr-core terminal it uses the machine's own opener.
