---
"herdr-frontend": patch
---

The update check, `herdr-frontend update` and `install.sh` read the latest release with the GitHub CLI's token when `gh` is installed and logged in, so they get GitHub's 5000 requests an hour instead of the 60 an address gets without one. The token goes to `curl` on its stdin, never in its arguments or on disk; without `gh`, or logged out, the check works as before.
