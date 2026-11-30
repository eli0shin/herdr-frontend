---
"herdr-frontend": patch
---

A machine whose core refuses its layout ("needs update" or "needs login") right after announcing a change is no longer read again and again in a tight loop. It's read again on the next change, a reconnect or a resync.
