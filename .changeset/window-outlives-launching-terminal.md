---
"herdr-frontend": patch
---

Horde no longer quits when the terminal or `hc exec` it was opened from ends. `open Horde.app` passes that terminal's environment to the app, and herdr-core ends every process that still carries an ended exec's `HC_SCOPE` token. The window now starts itself again without the terminal's variables (`HC_SCOPE`, `HC_TERMINAL_ID`, `HC_TERMINAL_SOCKET`, `OSC7577_TOKEN`) before anything else runs. The `horde` CLI keeps them, as before.
