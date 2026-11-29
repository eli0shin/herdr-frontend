---
"herdr-frontend": patch
---

What you type shows up about 15 ms sooner (the median, on a 60 Hz display). The frame that sends a key, an input method's commit or a click waits up to 4 ms for the program's echo and draws it. An echo that comes later draws in an urgent frame that doesn't wait for the display's next refresh. Output you didn't type, a flood included, keeps the display's pace and costs the GPU what it did.
