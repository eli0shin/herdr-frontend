# iPhone and iPad: the design

Ticket 076. Every screen and state of the iOS and iPadOS app, built from system components in a
design build (`design/ios/`) that runs in the iOS Simulator, with the research behind it.
Nothing in the real app changes until Eli approves this; then ticket 075 wires the real app to
it.

- **Run it:** `just ios-design` opens it in the Simulator on the iPad mini (A17 Pro);
  `just ios-design "iPhone 17"` on the iPhone. It installs beside the real app as **herdr design**
  (`dev.herdr.frontend.design`, an icon with a yellow DESIGN band) over a pretend herd, and never
  connects anywhere. Tap through it as the real app would work.
- **Settings › Design Build** picks the state the screens show (no machines, connecting,
  connected, reconnecting, MacBook offline, host key changed) and whether Machines and Add
  Machine are **desktop popups (A)** or **native (B)**.
- **Screenshots:** `just ios-design-shots` taps through every screen on its own simulators with
  an XCUITest (`design/ios/HerdrDesignShots`), so the keyboards, menus, pastes and rotations
  below are real system events, and writes them to `docs/design/ios/`.

## What Eli decided, and how the design follows it

| Decision | In the design |
|---|---|
| Agent-centric | The Agents list is the root on iPhone and the middle column on iPad; opening an agent opens its terminal. |
| The Agents list looks like the desktop sidebar's | Drawn as `crates/app/src/view/sidebar.rs` draws it: sections and counts, two-line rows, program icons, status marks and the 12-step spinner, edges, chips, tree lines, jump labels, the focused row's wash, at the desktop's sizes, in the terminal font as the desktop uses `ui_font`. |
| The terminal, the Agents sidebar, the agents popup and the machine-filter popup keep the desktop look | The terminal is arctic, at the core's grid. The agents popup is the desktop's Go to… picker (`cmd-p`); the machine filter and the sort menu are the desktop's popups (`Popups.swift`). |
| The desktop's popup language through the app | Popups use the desktop's frame (`view/overlay.rs`: popover color, 1 pt border, radius 8, title and keys, selection-blue rows). Text fields in them are system text fields styled to match. |
| Native interactions | System text fields (selection, copy, paste, dictation, AutoFill), the glass Back button, swipe actions, context menus, sheets, the system keyboard and edit menu. |
| Settings stays native | A system form. |
| Machines and Add Machine: show both | Variant A (desktop popups) and B (native), side by side below. |
| Spaces and the machines list as in prototype B | Spaces: a card per space with each tab drawn as a map of its panes, then New Tab. Machines: a dot, the name, then how it's reached and its version or what's wrong. |
| iPad mini first, then iPhone; no Stage Manager or Split View | Laid out for 744 × 1133 pt in both orientations, then the iPhone 17 (402 × 874) in portrait and in landscape with a hardware keyboard. |
| The desktop keymap on a hardware keyboard | ctrl-b shows and hides the Agents list, ctrl-; shows the jump keys (then a label opens the agent), ctrl-g is the prefix (t, v, h, q, …), cmd-p opens Go to…. They're the app's menu commands too, so they work wherever the focus is and iPadOS lists them when ⌘ is held; while the jump keys show, the labels and Esc are commands as well. |
| Key bar: software Esc, ctrl, option, cmd and the prefix; a double tap latches | A system toolbar over the keyboard: esc, ctrl, opt, cmd, ⌃G, tab, the arrows, the system paste button and Hide. A tap makes a modifier pending (highlighted) for the next key; a second tap within 0.4 s latches it (filled) until it's tapped again. Hide takes away the keyboard and the bar. |
| The keyboard resizes the terminal | The pane gets the rows above the keyboard and key bar (compare the iPad landscape shots with and without it). |
| Font size pinchable; fonts from Files; Operator Mono never bundled | A pinch on a terminal sets the size; Settings › Font lists fonts added from Files (the system document picker), then SF Mono, Menlo and Courier New; Settings › Size is a system stepper. |
| SSH, durable, direct or through another machine, with the key command | Add Machine connects directly (address, port, name, and the command that adds this device's key to `authorized_keys`, with Copy and Share) or through a connected machine (its SSH reaches the host; no key to add). |
| Machines by their real names; starts with no machines | "MacBook", "devbox, relayed by MacBook"; never "This computer". First launch is the empty state. |
| No notifications; no split or new-tab buttons by the terminal | None. Splits and tabs come from the keys and Go to…. |
| Icons from the desktop's sets | Only `assets/icons` (the program icons and Lucide), the desktop chrome's monitor and server, and further Lucide glyphs (ISC, `assets/icons/LICENSE-Lucide.txt`). The only system glyphs are the ones inside system components (Back, the stepper's − and +, the sidebar button). |

## Research

### Apple's Human Interface Guidelines

The source of truth for everything outside the terminal and the Agents list. Read for this
design (Apple's pages, fetched 2026-11-29):

- [Split views](https://developer.apple.com/design/human-interface-guidelines/split-views):
  "Prefer using a split view in a regular — not a compact — environment"; "persistently
  highlight the current selection in each pane that leads to the detail view"; "Provide multiple
  ways to reveal hidden panes … a toolbar button or a menu command — including a keyboard
  shortcut". → iPad only: a three-column `NavigationSplitView` (Mail's layout), with the system
  sidebar button, the edge swipe and ctrl-b.
- [Sidebars](https://developer.apple.com/design/human-interface-guidelines/sidebars): "Consider
  letting people hide the sidebar … in iPadOS, people expect to use the built-in edge swipe
  gesture"; "Avoid hiding the sidebar by default"; "To display a sidebar only, use
  NavigationSplitView". → The Agents column shows by default in landscape.
- [Tab bars](https://developer.apple.com/design/human-interface-guidelines/tab-bars) and
  [Sidebars](https://developer.apple.com/design/human-interface-guidelines/sidebars) ("Consider
  using a tab bar first"). → iPhone: a system tab bar (Agents, Spaces, Settings, plus Machines in
  variant B). A pushed terminal hides it.
- [Sheets](https://developer.apple.com/design/human-interface-guidelines/sheets): "for sheets
  with a single view, the Cancel button belongs on the leading edge … the Done button belongs on
  the trailing edge"; "Prefer using the page or form sheet presentation styles in an iPadOS app".
  → Add Machine (B) is a form sheet with Cancel and Add.
- [Text fields](https://developer.apple.com/design/human-interface-guidelines/text-fields),
  [Entering data](https://developer.apple.com/design/human-interface-guidelines/entering-data)
  ("let people provide data by dragging and dropping it or by pasting it"; "make the button
  available only after people enter the data you require"; "Dynamically validate field values")
  and [Virtual keyboards](https://developer.apple.com/design/human-interface-guidelines/virtual-keyboards)
  ("Choose a keyboard that matches the type of content"). → System text fields with the URL
  keyboard for addresses, the number pad for the port, nothing autocorrected; Add is disabled
  until there's an address; the error shows under the fields.
- [Virtual keyboards](https://developer.apple.com/design/human-interface-guidelines/virtual-keyboards):
  "Place custom controls above the keyboard thoughtfully … If you use a standard toolbar to
  contain your controls, it automatically adopts Liquid Glass"; "Use the keyboard layout guide".
  → The key bar is a system `UIToolbar` input accessory; the terminal follows the keyboard's
  frame.
- [Keyboards](https://developer.apple.com/design/human-interface-guidelines/keyboards) (physical):
  "Respect standard keyboard shortcuts"; "Write descriptive shortcut titles" for the ⌘-hold
  list. → The desktop keymap, as menu commands named "Show or Hide Agents", "Jump to Agent…".
- [Lists and tables](https://developer.apple.com/design/human-interface-guidelines/lists-and-tables):
  checkmarks for a chosen option, disclosure for drilling in. → The font list and Machines (B).
- [Settings](https://developer.apple.com/design/human-interface-guidelines/settings): "Minimize
  the number of settings"; "people often use the standard Command-Comma". → Font, size and the
  SSH key only.
- [Dark Mode](https://developer.apple.com/design/human-interface-guidelines/dark-mode): "In rare
  cases, consider using only a dark appearance". → The app is dark only: the terminal theme is
  arctic, and a light frame around it would glare.
- Also read: [Layout](https://developer.apple.com/design/human-interface-guidelines/layout),
  [Toolbars](https://developer.apple.com/design/human-interface-guidelines/toolbars),
  [Menus](https://developer.apple.com/design/human-interface-guidelines/menus),
  [Context menus](https://developer.apple.com/design/human-interface-guidelines/context-menus),
  [Pointing devices](https://developer.apple.com/design/human-interface-guidelines/pointing-devices),
  [File management](https://developer.apple.com/design/human-interface-guidelines/file-management),
  [Managing accounts](https://developer.apple.com/design/human-interface-guidelines/managing-accounts).

### Other iOS terminal apps

Per Eli, these aren't models; a third-party idea is used only where it beats the standard
pattern.

- **Moshi** ([App Store](https://apps.apple.com/us/app/moshi-herdr-tmux-on-ssh-mosh/id6757859949),
  [keyboard docs](https://getmoshi.app/docs/keyboard),
  [keyboard guide](https://getmoshi.app/articles/moshi-keyboard-guide)). Used: latched modifiers
  ("Single tap: Activate the modifier for the next key … Double tap (within 400ms): Lock the
  modifier"), which is Eli's rule; the system has no equivalent. Not used: its toolbar stays on
  screen with the keyboard hidden, and it adds a D-pad, shortcut panels and a custom bar instead
  of a system toolbar.
- **Herdr's iOS app** ([App Store](https://apps.apple.com/us/app/herdr/id6828898364),
  [herdr.dev/mobile](https://herdr.dev/mobile/)). Used: swipe a row to send Esc, pin or mark
  read ("Swipe right to pin an agent or mark it read, left to send it Esc"), since swipe actions
  are a system list feature; swiping the terminal's header for the next pane of a split tab, on
  the iPhone only. Not used: its custom chrome and compose box.
- **Termius** ([App Store](https://apps.apple.com/us/app/termius-modern-ssh-client/id549039908)).
  Considered: Secure Enclave keys. Not used: the key is Ed25519 (a Secure Enclave key can only be
  P-256), and its host form adds groups and options herdr doesn't need.
- **Blink**: not used.

## Structure

| | iPad mini | iPhone |
|---|---|---|
| Root | Three-column split view: the sidebar (Agents, Spaces, Machines, Settings), the middle column (the Agents list, or Spaces, Machines (B), Settings), the terminal | Tab bar: Agents, Spaces, (Machines in B), Settings |
| Terminal | The detail column; a split tab shows its panes side by side | Pushed over the list, full screen, tab bar hidden; a split tab shows one pane (the title says "pane 1 of 2"; swipe the title for the next) |
| Agents list | Middle column in landscape; over the terminal in portrait; ctrl-b, the sidebar button or an edge swipe hides it | The Agents tab's root |
| Title | The terminal's title (program icon, title, space · machine) opens Go to… | Same |
| Status | The Agents column's bottom bar: "All machines connected", "Reconnecting to MacBook…", … (as Mail's "Updated Just Now") | Same |

## Screens

All screenshots are the design build in the Simulator: iPad mini (A17 Pro) and iPhone 17, iOS
27, at 1x.

### The Agents list and the terminal (iPad)

| Landscape: the Agents list beside the terminal | ctrl-b: Agents hidden, a split tab |
|---|---|
| <img src="ios/ipad-l-agents.jpg" width="440"> | <img src="ios/ipad-l-hidden-agents.jpg" width="440"> |

| The sidebar shown (all three columns) | Portrait: the terminal | Portrait: the Agents list over it |
|---|---|---|
| <img src="ios/ipad-l-sidebar.jpg" width="380"> | <img src="ios/ipad-p-terminal.jpg" width="200"> | <img src="ios/ipad-p-agents.jpg" width="200"> |

### The keyboard and the key bar

The terminal resizes above the keyboard. A tap on ctrl makes it pending (highlighted); a quick
second tap latches it (filled).

| iPad landscape, keyboard up | ctrl pending | ctrl latched | Hide: keyboard and bar gone |
|---|---|---|---|
| <img src="ios/ipad-l-keyboard.jpg" width="300"> | <img src="ios/ipad-l-keybar-ctrl-pending.jpg" width="300"> | <img src="ios/ipad-l-keybar-ctrl-latched.jpg" width="300"> | <img src="ios/ipad-l-keyboard-hidden.jpg" width="300"> |

| iPad portrait, keyboard up | iPhone, keyboard up | iPhone, ctrl pending | iPhone, ctrl latched |
|---|---|---|---|
| <img src="ios/ipad-p-keyboard.jpg" width="200"> | <img src="ios/iphone-p-keyboard.jpg" width="180"> | <img src="ios/iphone-p-keybar-ctrl-pending.jpg" width="180"> | <img src="ios/iphone-p-keybar-ctrl-latched.jpg" width="180"> |

### Paste, copy and selection in the terminal

A tap on the terminal while the keyboard is up shows the system edit menu: Paste, Select All. A
long press selects with the system's handles and loupe, and the menu has Copy. The key bar's
paste button is the system paste control, which pastes without the "Allow Paste" prompt.

| Tap: Paste (iPad) | Pasted at the prompt | Long press: selection with Copy | Tap: Paste (iPhone) | Pasted (iPhone) |
|---|---|---|---|---|
| <img src="ios/ipad-l-edit-menu.jpg" width="260"> | <img src="ios/ipad-l-pasted.jpg" width="260"> | <img src="ios/ipad-l-select.jpg" width="260"> | <img src="ios/iphone-p-edit-menu.jpg" width="150"> | <img src="ios/iphone-p-pasted.jpg" width="150"> |

### The jump keys and the prefix (hardware keyboard)

| ctrl-; with the list showing | ctrl-; with it hidden: it comes back | 8: "fix flaky checkout test" | ctrl-g: the prefix's keys in the title |
|---|---|---|---|
| <img src="ios/ipad-l-jump.jpg" width="300"> | <img src="ios/ipad-l-jump-from-hidden.jpg" width="300"> | <img src="ios/ipad-l-jump-done.jpg" width="300"> | <img src="ios/ipad-l-prefix.jpg" width="300"> |

| iPhone landscape, hardware keyboard: the terminal | ctrl-; there | The Agents list |
|---|---|---|
| <img src="ios/iphone-l-terminal.jpg" width="360"> | <img src="ios/iphone-l-jump.jpg" width="360"> | <img src="ios/iphone-l-agents.jpg" width="360"> |

### The desktop popups: Go to…, the machine filter, sort

| Go to… from the title (iPad) | The machine filter | Sort |
|---|---|---|
| <img src="ios/ipad-l-goto.jpg" width="320"> | <img src="ios/ipad-l-machine-filter.jpg" width="320"> | <img src="ios/ipad-l-sort.jpg" width="320"> |

| iPhone: Agents | The terminal | Go to… | From the title | The machine filter |
|---|---|---|---|---|
| <img src="ios/iphone-p-agents.jpg" width="150"> | <img src="ios/iphone-p-terminal.jpg" width="150"> | <img src="ios/iphone-p-goto.jpg" width="150"> | <img src="ios/iphone-p-goto-from-title.jpg" width="150"> | <img src="ios/iphone-p-machine-filter.jpg" width="150"> |

### Spaces and tabs

Prototype B's cards: each tab as a map of its panes (the shown tab outlined, its focused pane
filled), its agent's icon and status, then New Tab. A tap opens the tab; a long press has Open,
Rename… and Close Tab. In a terminal, Go to… switches tabs and spaces.

| iPad landscape | iPad portrait | iPhone | iPhone: a split tab, one pane at a time |
|---|---|---|---|
| <img src="ios/ipad-l-spaces.jpg" width="340"> | <img src="ios/ipad-p-spaces.jpg" width="190"> | <img src="ios/iphone-p-spaces.jpg" width="170"> | <img src="ios/iphone-p-split-tab.jpg" width="170"> |

### Machines: A (desktop popups) and B (native)

Both list the same states: MacBook connected directly, devbox relayed by MacBook, omarchy
offline, buildbox failing for want of this device's key.

**A: desktop popups.** The desktop's Machines dialog over the app; a tap on a machine opens its
menu (Connect now, Copy the command, Rename…, Remove…). On iPad the sidebar's Machines opens it;
on iPhone, Settings › Machines and the status line do.

| iPad | A machine's menu | iPhone |
|---|---|---|
| <img src="ios/ipad-l-machines-a.jpg" width="340"> | <img src="ios/ipad-l-machines-a-menu.jpg" width="340"> | <img src="ios/iphone-p-machines-a.jpg" width="170"> |

**B: native.** A system list in the middle column (iPad) or the Machines tab (iPhone), and a
form per machine.

| Connected | Relayed | Offline | Missing key | Host key changed |
|---|---|---|---|---|
| <img src="ios/ipad-l-machines-b-connected.jpg" width="230"> | <img src="ios/ipad-l-machines-b-relayed.jpg" width="230"> | <img src="ios/ipad-l-machines-b-offline.jpg" width="230"> | <img src="ios/ipad-l-machines-b-error.jpg" width="230"> | <img src="ios/ipad-l-machines-b-hostkey.jpg" width="230"> |

| iPhone: the list | iPhone: missing key |
|---|---|
| <img src="ios/iphone-p-machines-b.jpg" width="170"> | <img src="ios/iphone-p-machines-b-error.jpg" width="170"> |

### Add Machine: A and B

The flow in both: type or paste the address → Add → "Permission denied (publickey)" when the
machine doesn't have this device's key → Copy the command, run it there → Add again → the
machine connects and the dialog closes. Through a machine needs only the host as that machine's
SSH knows it.

**A: desktop popup.** The same system text field inside the desktop's field: long press, Paste
(shown for B below; the screenshot test doesn't reach A's field yet, so A's pasted, missing-key
and copied steps aren't captured; tap through them in the build).

| iPad | iPad portrait | iPhone |
|---|---|---|
| <img src="ios/ipad-l-add-a.jpg" width="320"> | <img src="ios/ipad-p-add-a.jpg" width="190"> | <img src="ios/iphone-p-add-a.jpg" width="160"> |

**B: native form sheet**

| 1. Empty | 2. Long press: Paste | 3. Pasted | 4. Add: missing key | 5. Command copied |
|---|---|---|---|---|
| <img src="ios/ipad-l-add-b.jpg" width="230"> | <img src="ios/ipad-l-add-b-paste-menu.jpg" width="230"> | <img src="ios/ipad-l-add-b-filled.jpg" width="230"> | <img src="ios/ipad-l-add-b-failed.jpg" width="230"> | <img src="ios/ipad-l-add-b-copied.jpg" width="230"> |

| Through a machine (iPad portrait) | iPhone: empty | Paste | Pasted | Missing key |
|---|---|---|---|---|
| <img src="ios/ipad-p-add-b-relayed.jpg" width="190"> | <img src="ios/iphone-p-add-b.jpg" width="150"> | <img src="ios/iphone-p-add-b-paste-menu.jpg" width="150"> | <img src="ios/iphone-p-add-b-filled.jpg" width="150"> | <img src="ios/iphone-p-add-b-failed.jpg" width="150"> |

### First launch: no machines

| iPad | Add Machine from it | iPhone |
|---|---|---|
| <img src="ios/ipad-l-empty.jpg" width="340"> | <img src="ios/ipad-l-empty-add.jpg" width="340"> | <img src="ios/iphone-p-empty.jpg" width="170"> |

### Connection states

The last screen stays, dimmed, under the system's progress or unavailable view; the Agents
column's status line says the same. herdr reconnects on its own; nothing needs a tap unless the
machine needs something done.

| Connecting | Reconnecting | Offline | Host key changed |
|---|---|---|---|
| <img src="ios/ipad-l-conn-connecting.jpg" width="300"> | <img src="ios/ipad-l-conn-reconnecting.jpg" width="300"> | <img src="ios/ipad-l-conn-offline.jpg" width="300"> | <img src="ios/ipad-l-conn-error.jpg" width="300"> |

| iPhone: reconnecting | Offline | Host key changed |
|---|---|---|
| <img src="ios/iphone-p-conn-reconnecting.jpg" width="170"> | <img src="ios/iphone-p-conn-offline.jpg" width="170"> | <img src="ios/iphone-p-conn-error.jpg" width="170"> |

### Settings, fonts and Files

The flow: Settings → Font → Add Font from Files… → the system document picker → pick the
family's files (Operator Mono Book, Book Italic, Bold, Bold Italic) → Open → Operator Mono is
added and chosen; the terminal and the Agents list draw in it. Size is a system stepper and a
pinch; the preview follows both.

| Settings (iPad) | Font | Files | Picked | Added and chosen |
|---|---|---|---|---|
| <img src="ios/ipad-l-settings.jpg" width="230"> | <img src="ios/ipad-l-fonts.jpg" width="230"> | <img src="ios/ipad-l-files.jpg" width="230"> | <img src="ios/ipad-l-files-selected.jpg" width="230"> | <img src="ios/ipad-l-fonts-added.jpg" width="230"> |

| iPhone: Settings | iPhone: Font |
|---|---|
| <img src="ios/iphone-p-settings.jpg" width="170"> | <img src="ios/iphone-p-fonts.jpg" width="170"> |

## The design build

`design/ios/` is an Xcode project (`HerdrDesign.xcodeproj`, file-system synchronized folders),
SwiftUI with UIKit where SwiftUI has no system equivalent (the terminal's keyboard input,
`UITextInteraction` selection, `UIToolbar` key bar, `UIPasteControl`, `UIEditMenuInteraction`).
Nothing in `crates/` uses it.

| File | What |
|---|---|
| `HerdrDesignApp.swift` | The app, its keyboard commands and the launch arguments the shots use |
| `Root.swift` | The iPad split view and the iPhone tab bar |
| `AgentsList.swift`, `AgentsColumn.swift` | The desktop-look Agents list and its screen |
| `Terminal.swift`, `TerminalInput.swift`, `Screens.swift` | The pretend terminal, its keys, key bar, selection, paste and pinch, and what each pane shows |
| `Popups.swift` | The desktop popups: Go to…, the machine filter, sort, Machines and Add Machine (A) |
| `MachinesView.swift`, `AddMachineView.swift` | Machines and Add Machine (B) |
| `SpacesView.swift`, `SettingsView.swift` | Spaces; Settings, the font list and the Files import |
| `Model.swift`, `Theme.swift` | The pretend herd and the scenarios; arctic and the glyphs |
| `HerdrDesignShots/Shots.swift` | The UI test that takes every screenshot here |

A device build is optional: the project signs automatically under the team (`GY6L5GL2Z7`), so it
also runs on a paired iPad or iPhone from Xcode.

## Open questions for Eli

1. **Machines and Add Machine: A or B?**
2. **The iPhone key bar doesn't fit.** At 402 pt the system toolbar puts the arrows, paste and
   Hide behind its "…" overflow (see the iPhone keyboard shots). Options: two rows; fewer keys
   (drop cmd on the iPhone); or the arrows as one key that opens a small pad.
3. **The pending and latched looks** are the system toolbar's selected (tinted) and prominent
   (filled) styles. Enough difference?
4. **Long-press selection** in the build: the screenshot above is the system selection, from an
   earlier build in which the keyboard didn't come up for the terminal. Splitting the keys from
   the selection fixed the keyboard, but in the current build the long press stalls the app
   under the screenshot test; it still needs a fix. It's left out of `just ios-design-shots`
   until it's fixed.
