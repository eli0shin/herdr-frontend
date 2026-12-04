use rune::Color;
use rune::color::srgb_decode;
use terminal::{Rgb, Theme};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub selection_background: Option<Rgb>,
    pub selection_foreground: Option<Rgb>,
    pub cursor: Option<Rgb>,
    pub cursor_text: Option<Rgb>,
    pub faint_opacity: f32,
    pub minimum_contrast: f32,
    pub search: (Rgb, Rgb),
    pub search_selected: (Rgb, Rgb),
}

impl Default for Look {
    fn default() -> Look {
        Look {
            selection_background: None,
            selection_foreground: None,
            cursor: None,
            cursor_text: None,
            faint_opacity: 0.5,
            minimum_contrast: 1.0,
            search: (Rgb::new(0, 0, 0), Rgb::new(0xff, 0xe0, 0x82)),
            search_selected: (Rgb::new(0, 0, 0), Rgb::new(0xf2, 0xa5, 0x7e)),
        }
    }
}

impl Look {
    pub(crate) fn key(&self) -> [u32; 10] {
        let rgb = |c: Option<Rgb>| {
            c.map_or(u32::MAX, |c| {
                u32::from(c.r) << 16 | u32::from(c.g) << 8 | u32::from(c.b)
            })
        };
        [
            rgb(self.selection_background),
            rgb(self.selection_foreground),
            rgb(self.cursor),
            rgb(self.cursor_text),
            self.faint_opacity.to_bits(),
            self.minimum_contrast.to_bits(),
            rgb(Some(self.search.0)),
            rgb(Some(self.search.1)),
            rgb(Some(self.search_selected.0)),
            rgb(Some(self.search_selected.1)),
        ]
    }
}

pub fn arctic() -> (Theme, Look) {
    let arctic = crate::config::theme::Theme::arctic();
    (arctic.terminal(), arctic.look(1.0))
}

pub fn color(c: Rgb) -> Color {
    let channel = |v: u8| srgb_decode(f32::from(v) / 255.0);
    Color {
        r: channel(c.r),
        g: channel(c.g),
        b: channel(c.b),
        a: 1.0,
    }
}
