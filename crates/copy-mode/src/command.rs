#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Visual {
    Chars,
    Lines,
    Block,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FindKind {
    Onto,
    OntoBack,
    Till,
    TillBack,
}

impl FindKind {
    pub fn reversed(self) -> FindKind {
        match self {
            FindKind::Onto => FindKind::OntoBack,
            FindKind::OntoBack => FindKind::Onto,
            FindKind::Till => FindKind::TillBack,
            FindKind::TillBack => FindKind::Till,
        }
    }

    pub fn forward(self) -> bool {
        matches!(self, FindKind::Onto | FindKind::Till)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Motion {
    Left,
    Right,
    Up,
    Down,
    LineStart,
    FirstText,
    LineEnd,
    Column,
    NextLine,
    PrevLine,
    WordForward {
        big: bool,
    },
    WordBack {
        big: bool,
    },
    WordEnd {
        big: bool,
    },
    WordEndBack {
        big: bool,
    },
    Top,
    Bottom,
    ViewTop,
    ViewMiddle,
    ViewBottom,
    Find {
        kind: FindKind,
        ch: char,
        repeat: bool,
    },
    Match,
    ParagraphForward,
    ParagraphBack,
    HalfPageDown,
    HalfPageUp,
    PageDown,
    PageUp,
    ScrollDown,
    ScrollUp,
    Search {
        query: String,
        backward: bool,
    },
    SearchNext {
        reverse: bool,
    },
    SearchWord {
        backward: bool,
    },
    Mark {
        name: char,
        exact: bool,
    },
}

impl Motion {
    pub(crate) fn kind(&self) -> Reach {
        use Motion as M;
        match self {
            M::Up
            | M::Down
            | M::NextLine
            | M::PrevLine
            | M::Top
            | M::Bottom
            | M::ViewTop
            | M::ViewMiddle
            | M::ViewBottom
            | M::HalfPageDown
            | M::HalfPageUp
            | M::PageDown
            | M::PageUp
            | M::ScrollDown
            | M::ScrollUp => Reach::Lines,
            M::Mark { exact: false, .. } => Reach::Lines,
            M::LineEnd
            | M::WordEnd { .. }
            | M::WordEndBack { .. }
            | M::Match
            | M::Find {
                kind: FindKind::Onto | FindKind::Till,
                ..
            } => Reach::Inclusive,
            _ => Reach::Exclusive,
        }
    }

    pub(crate) fn jumps(&self) -> bool {
        use Motion as M;
        matches!(
            self,
            M::Top
                | M::Bottom
                | M::ViewTop
                | M::ViewMiddle
                | M::ViewBottom
                | M::Match
                | M::ParagraphForward
                | M::ParagraphBack
                | M::Search { .. }
                | M::SearchNext { .. }
                | M::SearchWord { .. }
                | M::Mark { .. }
        )
    }

    pub fn scrolls(&self) -> bool {
        use Motion as M;
        matches!(
            self,
            M::HalfPageDown | M::HalfPageUp | M::PageDown | M::PageUp | M::ScrollDown | M::ScrollUp
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reach {
    Exclusive,
    Inclusive,
    Lines,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Object {
    Word { big: bool },
    Paragraph,
    Quote(char),
    Bracket(char),
}

impl Object {
    pub fn linewise(self) -> bool {
        self == Object::Paragraph
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Command {
    Move {
        motion: Motion,
        count: Option<usize>,
    },
    Visual(Option<Visual>),
    SwapEnds,
    Select {
        object: Object,
        inner: bool,
        count: usize,
    },
    Mark(char),
    Yank,
    YankMotion {
        motion: Motion,
        count: Option<usize>,
    },
    YankObject {
        object: Object,
        inner: bool,
        count: usize,
    },
    YankLines {
        count: usize,
    },
}

impl Command {
    pub fn yanks(&self) -> bool {
        matches!(
            self,
            Command::Yank
                | Command::YankMotion { .. }
                | Command::YankObject { .. }
                | Command::YankLines { .. }
        )
    }
}
