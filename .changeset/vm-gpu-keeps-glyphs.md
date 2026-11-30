---
"herdr-frontend": patch
---

In a macOS virtual machine, terminal text no longer loses characters a moment after it shows. On a virtual machine's GPU the window now draws with wgpu, because Rune's native Metal backend drops glyphs there. Real Macs still draw with Metal.
