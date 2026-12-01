# Sending files to a terminal's machine

Ticket 078. Eli, December 2026: "I shouldn't feel the barrier of working on multiple machines."
When a terminal runs on another machine, getting an image or a file to an agent there is as easy
as on this one.

The rules live in `crates/app/src/state/send.rs` (what goes where, the toasts) and
`crates/app/src/link/put.rs` (the calls). Tests: `crates/app/tests/send_files.rs` (the fake core
and real, isolated cores), `crates/app/tests/input.rs` (drops and pastes on this computer) and
`crates/app/tests/ios_input.rs`.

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

## How a file gets there

herdr-core does the moving: herdr-frontend never dials another machine.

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
  connection). Several in one batch share one toast that lists each. The files that did land
  are still pasted.
- No native notification and no sound, as everywhere (`AGENTS.md`).
