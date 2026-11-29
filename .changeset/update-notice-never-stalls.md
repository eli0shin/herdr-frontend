---
"herdr-frontend": patch
---

The "herdr-frontend <version> is ready" notice now appears reliably: the update check and download no longer stall when the window connects to herdr-core at the same moment, and Restart to update no longer gets stuck on "Checking…" or "Restarting…". `herdr-frontend update` no longer says a window that's slow to answer is too old to restart.
