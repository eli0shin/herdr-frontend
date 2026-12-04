# Recorded streams

What programs wrote to their terminal, replayed by the terminal tests. Each was recorded from this
directory with `record.py`:

```sh
python3 -I record.py OUT.bin COLS ROWS -- PROGRAM [ARGS...] < SCRIPT
```

The program runs on a fresh pty with `TERM=xterm-256color`, in a scratch home and working
directory. `SCRIPT` is one step per line: `sleep SECONDS`, or `send TEXT` where `TEXT` is a Python
string literal (`\x1b` is Esc, `\x17` Ctrl-W, `\x05` Ctrl-E, `\x04` Ctrl-D, `\x19` Ctrl-Y). The
recorder answers the startup queries programs wait on as a dark terminal would, and the mode
queries as our terminal does, so the replies the tests check are our terminal's own.

- `nvim-startup.bin`: NVIM v0.12.6.

  ```sh
  python3 -I record.py nvim-startup.bin 80 24 -- nvim --clean sample.txt < steps
  ```

  ```text
  sleep 1.5
  send "jjj"
  sleep 0.5
  send "A // edited"
  sleep 0.5
  send "\x1b"
  sleep 0.5
  send ":q!\r"
  sleep 1
  ```

- `less-alt-screen.bin`: macOS `/usr/bin/less`.

  ```sh
  python3 -I record.py less-alt-screen.bin 80 24 -- less pager.txt < steps
  ```

  ```text
  sleep 1
  send " "
  sleep 0.5
  send "q"
  sleep 0.5
  ```

- `meters.bin`: `meters.py`, an htop-style curses screen (htop's own output depends on the
  machine), with ncurses 6.

  ```sh
  python3 -I record.py meters.bin 80 24 -- python3 -I meters.py < steps
  ```

  ```text
  sleep 1.2
  send "q"
  sleep 0.5
  ```

- `nvim-floats.bin`: Neovim 0.12.6 in diff mode with `nvim-floats.lua`, synchronized output on.

  ```sh
  python3 -I record.py nvim-floats.bin 100 30 -- \
      nvim -n -i NONE -u "$PWD/nvim-floats.lua" -d sample.txt pager.txt < steps
  ```

  ```text
  sleep 1.5
  send "\x17l"
  sleep 0.3
  send "20j"
  sleep 0.3
  send "\x05\x05\x05"
  sleep 0.3
  send "\x04"
  sleep 0.3
  send ":lua Float()\r"
  sleep 0.5
  send "jj"
  sleep 0.3
  send ":close\r"
  sleep 0.3
  send ":vsplit\r"
  sleep 0.3
  send ":split\r"
  sleep 0.3
  send "\x19\x19"
  sleep 0.3
  send ":only\r"
  sleep 0.3
  send ":tabnew sample.txt\r"
  sleep 0.3
  send ":tabclose\r"
  sleep 0.3
  send "gg"
  sleep 0.3
  send ":qa!\r"
  sleep 0.5
  ```

- `kitty-icat.bin`: `kitten` 0.51.1 from kitty's release page, drawing `kitty-images.py`'s test
  images on an 80 × 30 screen of 17 × 37 px cells.

  ```sh
  echo "sleep 4" | python3 -I record.py kitty-icat.bin 80 30 -- \
      python3 -I kitty-images.py show /path/to/kitten
  ```
