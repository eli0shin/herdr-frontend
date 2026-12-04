use model::mode::{self, JumpPopup};
use rune::{El, row, text};

use crate::State;
use crate::view::overlay::Place;

pub const WIDTH: f32 = 360.0;
pub const HEIGHT: f32 = 32.0;
pub const OFFSET: f32 = 6.0;
pub const MARGIN: f32 = 8.0;

pub fn top(zoom: f32) -> f32 {
    OFFSET.max(MARGIN / zoom)
}

pub fn place(s: &State) -> Place {
    Place::Top {
        offset: top(s.zoom()),
        width: WIDTH,
        height: HEIGHT,
    }
}

pub fn view(s: &State, jump: &JumpPopup) -> El {
    let c = &s.chrome;
    let count = s.model.agent_rows().len();
    let typed = (!jump.typed.is_empty()).then(|| {
        text(jump.typed.clone())
            .key("jump-typed")
            .font(s.ui_font(12.0, 600.0))
            .color(c.foreground)
    });
    row()
        .key("jump-bar")
        .w_full()
        .h(HEIGHT)
        .px(12.0)
        .gap(12.0)
        .items_center()
        .child(
            text("JUMP")
                .key("jump-title")
                .font(s.ui_font(12.0, 600.0))
                .color(c.working),
        )
        .child(
            text(mode::jump_hint(count))
                .key("jump-hint")
                .font(s.ui_font(12.0, 400.0))
                .color(c.dim)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .children(typed)
}
