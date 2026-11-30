---
"herdr-frontend": patch
---

On macOS, a window that quit unexpectedly no longer looks like it's still running. A program the window started just as it opened its control socket could keep that socket answering after the window was gone. The next launch then opened no window.
