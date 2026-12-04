use std::fmt;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Rgb {
        Rgb { r, g, b }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub generation: u64,
    pub cols: u16,
    pub rows: u16,
    pub cell_width: u32,
    pub cell_height: u32,
    pub screen: Vec<Arc<Row>>,
    pub above: Vec<Arc<Row>>,
    pub below: Vec<Arc<Row>>,
    pub nudge: f32,
    pub scrolled: u64,
    pub dirty: Dirty,
    pub cursor: Cursor,
    pub colors: Colors,
    pub scrollbar: Scrollbar,
    pub active_screen: ActiveScreen,
    pub modes: Modes,
    pub title: String,
    pub pwd: String,
    pub find: Option<Found>,
    pub link: Vec<Span>,
    pub copy: Option<CopyView>,
    pub images: Arc<[Placement]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placement {
    pub image: Image,
    pub layer: ImageLayer,
    pub z: i32,
    pub col: i32,
    pub row: i32,
    pub offset_x: u32,
    pub offset_y: u32,
    pub width: u32,
    pub height: u32,
    pub source: ImageRect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ImageLayer {
    BelowBackground,
    BelowText,
    AboveText,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ImageRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone)]
pub struct Image {
    pub id: u32,
    pub generation: u64,
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<[u8]>,
}

impl PartialEq for Image {
    fn eq(&self, other: &Image) -> bool {
        self.generation == other.generation && self.id == other.id
    }
}

impl Eq for Image {}

impl fmt::Debug for Image {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Image")
            .field("id", &self.id)
            .field("generation", &self.generation)
            .field("size", &(self.width, self.height))
            .finish()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CopyView {
    pub row: usize,
    pub total: usize,
    pub message: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Found {
    pub total: usize,
    pub selected: Option<usize>,
    pub complete: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub row: u16,
    pub start: u16,
    pub end: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Match {
    pub start: u16,
    pub end: u16,
    pub selected: bool,
}

impl Snapshot {
    pub fn line(&self, y: usize) -> String {
        self.screen
            .get(y)
            .map(|row| row.text().trim_end().to_owned())
            .unwrap_or_default()
    }

    pub fn text(&self) -> String {
        let mut lines: Vec<String> = (0..self.screen.len()).map(|y| self.line(y)).collect();
        while lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        lines.join("\n")
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Dirty {
    Clean,
    Partial,
    #[default]
    Full,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct RowId(pub u128);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: RowId,
    pub wrapped: bool,
    pub cells: Vec<Cell>,
    pub selection: Option<(u16, u16)>,
    pub matches: Vec<Match>,
    pub link: Option<(u16, u16)>,
}

impl Row {
    pub fn text(&self) -> String {
        let mut text = String::with_capacity(self.cells.len());
        for cell in &self.cells {
            match cell.width {
                Width::SpacerTail | Width::SpacerHead => {}
                Width::Narrow | Width::Wide if cell.text.is_empty() => text.push(' '),
                Width::Narrow | Width::Wide => text.push_str(cell.text.as_str()),
            }
        }
        text
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cell {
    pub text: Grapheme,
    pub width: Width,
    pub fg: Option<Rgb>,
    pub bg: Option<Rgb>,
    pub underline: Underline,
    pub underline_color: Option<Rgb>,
    pub flags: CellFlags,
    pub hyperlink: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Width {
    #[default]
    Narrow,
    Wide,
    SpacerTail,
    SpacerHead,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Underline {
    #[default]
    None,
    Single,
    Double,
    Curly,
    Dotted,
    Dashed,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct CellFlags(u8);

impl CellFlags {
    pub const BOLD: CellFlags = CellFlags(1 << 0);
    pub const ITALIC: CellFlags = CellFlags(1 << 1);
    pub const FAINT: CellFlags = CellFlags(1 << 2);
    pub const BLINK: CellFlags = CellFlags(1 << 3);
    pub const INVERSE: CellFlags = CellFlags(1 << 4);
    pub const INVISIBLE: CellFlags = CellFlags(1 << 5);
    pub const STRIKETHROUGH: CellFlags = CellFlags(1 << 6);
    pub const OVERLINE: CellFlags = CellFlags(1 << 7);

    pub(crate) const fn from_style_bits(bits: u16) -> CellFlags {
        CellFlags((bits & 0xff) as u8)
    }

    pub const fn empty() -> CellFlags {
        CellFlags(0)
    }

    pub const fn contains(self, other: CellFlags) -> bool {
        self.0 & other.0 == other.0
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
}

impl std::ops::BitOr for CellFlags {
    type Output = CellFlags;

    fn bitor(self, rhs: CellFlags) -> CellFlags {
        CellFlags(self.0 | rhs.0)
    }
}

impl fmt::Debug for CellFlags {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const NAMES: [&str; 8] = [
            "BOLD",
            "ITALIC",
            "FAINT",
            "BLINK",
            "INVERSE",
            "INVISIBLE",
            "STRIKETHROUGH",
            "OVERLINE",
        ];
        let set: Vec<&str> = (0..8)
            .filter(|bit| self.0 & (1 << bit) != 0)
            .map(|bit| NAMES[bit])
            .collect();
        write!(f, "CellFlags({})", set.join(" | "))
    }
}

#[derive(Clone, Default, PartialEq, Eq, Hash)]
pub struct Grapheme(Repr);

#[derive(Clone, PartialEq, Eq, Hash)]
enum Repr {
    Inline {
        len: u8,
        bytes: [u8; Grapheme::INLINE],
    },
    Heap(Box<str>),
}

impl Default for Repr {
    fn default() -> Repr {
        Repr::Inline {
            len: 0,
            bytes: [0; Grapheme::INLINE],
        }
    }
}

impl Grapheme {
    const INLINE: usize = 14;

    pub fn new(text: &str) -> Grapheme {
        if text.len() <= Self::INLINE {
            let mut bytes = [0; Self::INLINE];
            bytes[..text.len()].copy_from_slice(text.as_bytes());
            Grapheme(Repr::Inline {
                len: text.len() as u8,
                bytes,
            })
        } else {
            Grapheme(Repr::Heap(text.into()))
        }
    }

    pub fn as_str(&self) -> &str {
        match &self.0 {
            Repr::Inline { len, bytes } => {
                std::str::from_utf8(&bytes[..*len as usize]).expect("built from a str")
            }
            Repr::Heap(text) => text,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.as_str().is_empty()
    }
}

impl fmt::Debug for Grapheme {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
    }
}

impl From<&str> for Grapheme {
    fn from(text: &str) -> Grapheme {
        Grapheme::new(text)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cursor {
    pub position: Option<(u16, u16)>,
    pub wide_tail: bool,
    pub visible: bool,
    pub blinking: bool,
    pub password_input: bool,
    pub style: CursorStyle,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CursorStyle {
    Bar,
    #[default]
    Block,
    Underline,
    BlockHollow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colors {
    pub foreground: Rgb,
    pub background: Rgb,
    pub cursor: Option<Rgb>,
    pub palette: [Rgb; 256],
}

impl Default for Colors {
    fn default() -> Colors {
        Colors {
            foreground: Rgb::default(),
            background: Rgb::default(),
            cursor: None,
            palette: [Rgb::default(); 256],
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Scrollbar {
    pub total: u64,
    pub offset: u64,
    pub len: u64,
    pub at_bottom: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ActiveScreen {
    #[default]
    Primary,
    Alternate,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modes {
    pub mouse_tracking: bool,
    pub bracketed_paste: bool,
    pub focus_reporting: bool,
    pub kitty_keyboard: u8,
    pub held: bool,
}
