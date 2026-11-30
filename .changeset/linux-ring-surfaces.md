---
"herdr-frontend": patch
---

On Linux under Wayland, the working spinners turn in small surfaces of their own, so a spinner's step no longer redraws the window: with two agents working, the GPU is about 6% busy instead of 15%.
