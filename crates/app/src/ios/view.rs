//! What the iOS app draws until its screens are specified (`docs/ios.md` "Screens"): the
//! desktop's shell, inside the safe area and above the on-screen keyboard, so the keyboard
//! resizes the terminal as in any app.

use rune::{Cx, El, col, el};

use crate::State;

/// `shell` inside the safe area, above the keyboard.
pub fn view(s: &State, shell: impl FnOnce(&State, &mut Cx<State>) -> El, cx: &mut Cx<State>) -> El {
    let [top, right, bottom, left] = cx.safe_area();
    let keyboard = cx.keyboard_inset();
    col()
        .key("ios-root")
        .w_full()
        .h_full()
        .fill(s.chrome.chrome)
        .pt(top)
        .pl(left)
        .pr(right)
        .pb(bottom.max(keyboard))
        .child(
            el().key("ios-content")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .child(shell(s, cx)),
        )
}
