---
"herdr-frontend": patch
---

The app checks for a new release every hour instead of every 6 hours, and `update_check_minutes` in `settings.json` sets how often (at least 5 minutes; an edit applies without a restart). It also checks right after the machine wakes from sleep or the network comes back.
