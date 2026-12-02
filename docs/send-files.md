# Sending files to a terminal's machine

Ticket 078. Eli, December 2026: "I shouldn't feel the barrier of working on multiple machines."
When a terminal runs on another machine, getting an image or a file to an agent there is as easy
as on this one.

The rules live in `crates/app/src/state/send.rs` (what goes where, the toasts) and
`crates/app/src/link/put.rs` (the calls). Tests: `crates/app/tests/suite/send_files.rs` (the fake core
and real, isolated cores), `crates/app/tests/suite/input.rs` (drops and pastes on this computer),
`crates/app/tests/suite/ios_input.rs` and `crates/ios/src/files.rs`.

## Where a terminal runs

- **Desktop.** The app is connected to the local core, so a bare address (`t4`) runs on this
  computer, and another machine's terminals come as `devbox/t4`, relayed ones included
  (`docs/machines.md`).
- **iOS.** The app is connected to a Mac's core over SSH (`hc connect`), so nothing runs on the
  device: every terminal is on another machine, the Mac's own `t4` included.

`State::on_this_device` is that rule, the one place that decides.

## What a paste or a drop does

- **A terminal on this device** (desktop, bare address): copied or dropped files paste their
  paths, quoted for the shell, as Ghostty pastes them. An image alone is Ctrl+V for the program,
  which reads the clipboard itself (Herdr app's `paste_image`). Nothing is sent.
- **A terminal on another machine:** each file is sent beside it first (below) and the paths it
  landed at there are pasted, in order, as one paste. An image alone goes as
  `herdr-paste-<nanoseconds>.png`, since the program there can't read this clipboard.

## On iOS

Every terminal is on another machine, so a paste or a pick always sends; the paths it pastes are
the machine's.

- **Paste** (the key bar's, the edit menu's, ⌘V on a hardware keyboard): the clipboard's text
  pastes as text, as before. A clipboard with no text sends its items: a copied photo, an image
  from a web page, files copied in Files. "Paste an image" (Ctrl+Shift+V) sends only an image,
  even when there's text too.
- **Share** (the key bar's box with an arrow out of it) opens a menu by the key, Photos or Files,
  then that picker (`crates/ios/src/host/share.rs`), each presented with no animation:
  - Photos (`PHPickerViewController`, run outside the app, so it needs no access to the
    library): images, as many as are picked, numbered as they're picked and sent in that
    order (its ordered selection), as JPEG where they're HEIC (its compatible representation).
  - Files (`UIDocumentPickerViewController`, import mode): any files, as many as are picked,
    under their own names; Files' copies in the app are removed once read. An image among them
    goes by its extension, as a paste's image goes by its type.
- The host (`crates/ios/src/host/send.rs`) reads each item off the main thread, as a file
  (`NSItemProvider`'s file representation), of the item's own type: not what Photos (its id in
  the library) or Files (its node for the file) add beside it. An image is read as PNG, JPEG,
  GIF or WebP when the item has one; else (HEIC, TIFF) it's made into a JPEG, since agents
  can't read the others. Any other file goes as it is.
- Pasting from another app needs the person's leave: iOS asks each time ("Allow Paste") unless
  Settings › Apps › Horde › Paste from Other Apps allows it. When iOS refuses, a toast
  says so ("Pasting from other apps isn't allowed") and where to allow it.
- An image over 8 MB is made a JPEG at lower qualities, then smaller, until it fits; agents
  scale images down anyway. A file over 8 MB isn't sent, and says so.
- A file goes under the item's own name, else the name of the copy iOS hands over, with the
  copy's extension when the name has none, and `herdr-paste-<nanoseconds>` with neither
  (`crates/ios/src/files.rs`); an image made a JPEG ends in `.jpg`.
- The items of one paste go as one batch, in order, through `State::ios_send`. Items still
  being read when the app connects to another machine are dropped, never sent to the same
  address there. An upload under way when the app goes to the background carries on while the
  app keeps its core (`docs/ios.md` "Machines and connections"): back in time, its toast is
  still there, and paths that landed meanwhile are pasted once the pane has attached again.
  When the app lets the core go, an upload under way ends: its toast goes, and each of its files
  says it wasn't sent once the app is back. Items read in the background, or before the core
  has connected, go once the app is in front and connected.

## How a file gets there

herdr-core does the moving: Horde never dials another machine.

- **A terminal on the connected core** (`t4`, iOS's usual case) gets each file in pieces of
  256 KB: `terminal.put_begin`, `terminal.put_chunk` for each piece, `terminal.put_finish`. The
  schema calls these "between cores", but a client's framed connection may use them too, for a
  terminal on the core it's connected to. Each piece is its own call, so keys typed meanwhile
  go out between pieces on a slow SSH line, and each answer moves the progress on. A piece that
  fails gives the transfer up (`terminal.put_abort`), so the core removes what came.
- **A terminal on a machine the core added** (`devbox/t4`) gets each file in one
  `terminal.put`, which the core relays in pieces of its own. The call may take 5 minutes, as
  the relay runs at the other machine's line. Its progress moves once per file.

Where a file lands is the core's choice: a folder of the terminal's own,
`~/.local/state/herdr-core/<session>/files/<terminal>/<name>` on the terminal's machine. The
name is kept (so `.png` stays `.png`), and a name already there gets a suffix (`shot-2.png`).
The folder goes when the terminal is removed: it outlives a killed program and goes with
`hc rm`.

## Limits and what shows

- At most 8 MB per file, the core's limit. A larger file isn't read or sent.
- An upload that has gone on for half a second shows an in-app toast, "Sending shot.png to
  devbox" (or "Sending 3 files to devbox"), with how far it got in plain numbers ("1.5 of
  6.4 MB", or KB under a megabyte). It stays until the upload ends, and then goes. A quicker
  upload is pasted before that, with no toast. A click puts the toast away early; the upload
  goes on.
- A file that can't be sent says why in an error toast ("Couldn't send big.mov to devbox" over
  "It's over 8 MB"; or a folder, a file that can't be read, the core's reason, a dropped
  connection), one toast for each file. The files that did land are still pasted.
- No native notification and no sound, as everywhere (`AGENTS.md`).
