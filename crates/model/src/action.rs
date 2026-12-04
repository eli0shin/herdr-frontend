use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

impl Direction {
    pub const ALL: [Direction; 4] = [
        Direction::Left,
        Direction::Right,
        Direction::Up,
        Direction::Down,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Direction::Left => "left",
            Direction::Right => "right",
            Direction::Up => "up",
            Direction::Down => "down",
        }
    }

    pub fn parse(word: &str) -> Option<Direction> {
        Direction::ALL.into_iter().find(|d| d.as_str() == word)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Split {
    Right,
    Down,
}

impl Split {
    pub fn as_str(self) -> &'static str {
        match self {
            Split::Right => "right",
            Split::Down => "down",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Popup {
    Palette,
    Settings,
    Help,
    Picker,
    SpacePicker,
    NewSpace,
    AgentMachines,
    PrFinder,
    AgentJump,
    SortMenu,
    Machines,
    MachineAdd,
    ReviewOn,
}

impl Popup {
    pub const ALL: [Popup; 13] = [
        Popup::Palette,
        Popup::Settings,
        Popup::Help,
        Popup::Picker,
        Popup::SpacePicker,
        Popup::NewSpace,
        Popup::AgentMachines,
        Popup::PrFinder,
        Popup::AgentJump,
        Popup::SortMenu,
        Popup::Machines,
        Popup::MachineAdd,
        Popup::ReviewOn,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Popup::Palette => "palette",
            Popup::Settings => "settings",
            Popup::Help => "help",
            Popup::Picker => "picker",
            Popup::SpacePicker => "space-picker",
            Popup::NewSpace => "new-space",
            Popup::AgentMachines => "agent-machines",
            Popup::PrFinder => "pr-finder",
            Popup::AgentJump => "agent-jump",
            Popup::SortMenu => "sort-menu",
            Popup::Machines => "machines",
            Popup::MachineAdd => "machine-add",
            Popup::ReviewOn => "review-on",
        }
    }

    pub fn parse(word: &str) -> Option<Popup> {
        Popup::ALL.into_iter().find(|p| p.as_str() == word)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AppCommand {
    Quit,
    Hide,
    HideOthers,
    Reset,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    ToggleSidebar,
    LayoutSwitch,
    CloseWindow,
    Maximize,
    Update,
}

impl AppCommand {
    pub const ALL: [AppCommand; 12] = [
        AppCommand::Quit,
        AppCommand::Hide,
        AppCommand::HideOthers,
        AppCommand::Reset,
        AppCommand::ZoomIn,
        AppCommand::ZoomOut,
        AppCommand::ZoomReset,
        AppCommand::ToggleSidebar,
        AppCommand::LayoutSwitch,
        AppCommand::CloseWindow,
        AppCommand::Maximize,
        AppCommand::Update,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            AppCommand::Quit => "app.quit",
            AppCommand::Hide => "app.hide",
            AppCommand::HideOthers => "app.hide_others",
            AppCommand::Reset => "app.reset",
            AppCommand::ZoomIn => "app.zoom_in",
            AppCommand::ZoomOut => "app.zoom_out",
            AppCommand::ZoomReset => "app.zoom_reset",
            AppCommand::ToggleSidebar => "sidebar.toggle",
            AppCommand::LayoutSwitch => "layout.switch",
            AppCommand::CloseWindow => "window.close",
            AppCommand::Maximize => "window.maximize",
            AppCommand::Update => "app.update",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum TerminalAction {
    Search,
    Copy,
    Paste,
    PasteImage,
    SelectAll,
    Send(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum PopupAction {
    Up,
    Down,
    Choose,
    Close,
    Toggle,
    CloseItem,
    PageUp,
    PageDown,
    Query(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CopyAction {
    Left,
    Down,
    Up,
    Right,
    LineStart,
    FirstText,
    LineEnd,
    Top,
    Bottom,
    ViewTop,
    ViewMiddle,
    ViewBottom,
    HalfPageUp,
    HalfPageDown,
    PageUp,
    PageDown,
    SelectChars,
    SelectLines,
    Yank,
    Quit,
    Escape,
}

impl CopyAction {
    pub const ALL: [CopyAction; 21] = [
        CopyAction::Left,
        CopyAction::Down,
        CopyAction::Up,
        CopyAction::Right,
        CopyAction::LineStart,
        CopyAction::FirstText,
        CopyAction::LineEnd,
        CopyAction::Top,
        CopyAction::Bottom,
        CopyAction::ViewTop,
        CopyAction::ViewMiddle,
        CopyAction::ViewBottom,
        CopyAction::HalfPageUp,
        CopyAction::HalfPageDown,
        CopyAction::PageUp,
        CopyAction::PageDown,
        CopyAction::SelectChars,
        CopyAction::SelectLines,
        CopyAction::Yank,
        CopyAction::Quit,
        CopyAction::Escape,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            CopyAction::Left => "left",
            CopyAction::Down => "down",
            CopyAction::Up => "up",
            CopyAction::Right => "right",
            CopyAction::LineStart => "line_start",
            CopyAction::FirstText => "first_text",
            CopyAction::LineEnd => "line_end",
            CopyAction::Top => "top",
            CopyAction::Bottom => "bottom",
            CopyAction::ViewTop => "view_top",
            CopyAction::ViewMiddle => "view_middle",
            CopyAction::ViewBottom => "view_bottom",
            CopyAction::HalfPageUp => "half_page_up",
            CopyAction::HalfPageDown => "half_page_down",
            CopyAction::PageUp => "page_up",
            CopyAction::PageDown => "page_down",
            CopyAction::SelectChars => "select_chars",
            CopyAction::SelectLines => "select_lines",
            CopyAction::Yank => "yank",
            CopyAction::Quit => "quit",
            CopyAction::Escape => "escape",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Edge {
    Center,
    Left,
    Right,
    Top,
    Bottom,
}

impl Edge {
    pub fn side(self) -> Option<herdr_shared::Side> {
        use herdr_shared::Side;
        match self {
            Edge::Center => None,
            Edge::Left => Some(Side::Left),
            Edge::Right => Some(Side::Right),
            Edge::Top => Some(Side::Top),
            Edge::Bottom => Some(Side::Bottom),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    App(AppCommand),
    Open(Popup),
    CopyMode,
    Review,

    TabNew,
    TabClose,
    TabNext,
    TabPrev,
    TabSelect(u8),
    TabRename,
    JumpBack,
    JumpForward,

    SpaceNew(Option<String>),
    SpaceNext,
    SpacePrev,
    SpaceSelect(u8),
    SpaceRename,
    SpaceClose,

    AgentNext,
    AgentPrev,
    AgentSelect(u8),

    PaneSplit(Split),
    PaneClose,
    PaneZoom,
    PaneGo(Direction),
    PaneNavigate(Direction),
    PaneSwap(Direction),
    PaneResize(Direction),

    Terminal(TerminalAction),
    Popup(PopupAction),
    AgentJumpKey(char),
    Copy(CopyAction),

    ShowTab(String),
    RenameTabOf(String),
    CloseTabOf(String),
    MoveTab {
        tab: String,
        to: usize,
    },
    TabMenu(String),
    NewTabIn(String),
    FocusPane(String),
    FocusAgent(String),
    Peek(String),
    ClosePeek,
    KeepPeek,
    FoldSubagents(String),
    TerminalMenu(String),
    PeekMenu,

    ShowSpace(String),
    FromPalette(Box<Action>),
    RenamePaneOf(String),
    RightClicks {
        terminal: String,
        to_program: bool,
    },
    Park(String),
    NewSpaceIn {
        machine: Option<String>,
        folder: Option<String>,
    },
    EditFile(String),
    OpenLink {
        pane: String,
        link: String,
    },
    Machine(crate::machines::MachineAction),
    CopyText(String),
    RearrangePane {
        pane: String,
        target: String,
        edge: Edge,
    },
    ResizeSplit {
        sizes: Vec<(String, herdr_shared::Size)>,
    },
    DragDivider {
        container: String,
        index: usize,
        at: f32,
    },
}

const ALIASES: &[(&str, &str)] = &[
    ("navigator-status.tab-next", "tab.next"),
    ("navigator-status.tab-prev", "tab.prev"),
    ("navigator-status.jump-list-back", "jump.back"),
    ("navigator-status.jump-list-forward", "jump.forward"),
    ("navigator-status.review", "review"),
    ("navigator-status.left", "pane.navigate:left"),
    ("navigator-status.right", "pane.navigate:right"),
    ("navigator-status.up", "pane.navigate:up"),
    ("navigator-status.down", "pane.navigate:down"),
    ("layout.toggle:sidebar", "sidebar.toggle"),
    ("app.palette", "popup.palette"),
    ("app.settings", "popup.settings"),
    ("app.help", "popup.help"),
    ("mod.open:copy-mode", "copy_mode"),
    ("copy-mode.escape", "copy_mode.escape"),
];

impl Action {
    pub fn name(&self) -> Option<String> {
        Some(match self {
            Action::App(command) => command.as_str().to_owned(),
            Action::Open(popup) => format!("popup.{}", popup.as_str()),
            Action::CopyMode => "copy_mode".into(),
            Action::Review => "review".into(),
            Action::TabNew => "tab.new".into(),
            Action::TabClose => "tab.close".into(),
            Action::TabNext => "tab.next".into(),
            Action::TabPrev => "tab.prev".into(),
            Action::TabSelect(n) => format!("tab.select:{n}"),
            Action::TabRename => "tab.rename".into(),
            Action::JumpBack => "jump.back".into(),
            Action::JumpForward => "jump.forward".into(),
            Action::SpaceNew(None) => "space.new".into(),
            Action::SpaceNext => "space.next".into(),
            Action::SpacePrev => "space.prev".into(),
            Action::SpaceSelect(n) => format!("space.select:{n}"),
            Action::SpaceRename => "space.rename".into(),
            Action::SpaceClose => "space.close".into(),
            Action::AgentNext => "agent.next".into(),
            Action::AgentPrev => "agent.prev".into(),
            Action::AgentSelect(n) => format!("agent.select:{n}"),
            Action::PaneSplit(split) => format!("pane.split:{}", split.as_str()),
            Action::PaneClose => "pane.close".into(),
            Action::PaneZoom => "pane.zoom".into(),
            Action::PaneGo(d) => format!("pane.go:{}", d.as_str()),
            Action::PaneNavigate(d) => format!("pane.navigate:{}", d.as_str()),
            Action::PaneSwap(d) => format!("pane.swap:{}", d.as_str()),
            Action::PaneResize(d) => format!("pane.resize:{}", d.as_str()),
            Action::Terminal(TerminalAction::Search) => "terminal.search".into(),
            Action::Terminal(TerminalAction::Copy) => "terminal.copy".into(),
            Action::Terminal(TerminalAction::Paste) => "terminal.paste".into(),
            Action::Terminal(TerminalAction::PasteImage) => "terminal.paste_image".into(),
            Action::Terminal(TerminalAction::SelectAll) => "terminal.select_all".into(),
            Action::Terminal(TerminalAction::Send(text)) => format!("send:{text}"),
            Action::Popup(PopupAction::Up) => "popup.up".into(),
            Action::Popup(PopupAction::Down) => "popup.down".into(),
            Action::Popup(PopupAction::Choose) => "popup.choose".into(),
            Action::Popup(PopupAction::Close) => "popup.close".into(),
            Action::Popup(PopupAction::Toggle) => "popup.toggle".into(),
            Action::Popup(PopupAction::CloseItem) => "popup.close_item".into(),
            Action::Popup(PopupAction::PageUp) => "popup.page_up".into(),
            Action::Popup(PopupAction::PageDown) => "popup.page_down".into(),
            Action::Copy(copy) => format!("copy_mode.{}", copy.as_str()),
            Action::Popup(PopupAction::Query(_))
            | Action::SpaceNew(Some(_))
            | Action::ShowSpace(_)
            | Action::FromPalette(_)
            | Action::RenamePaneOf(_)
            | Action::RightClicks { .. }
            | Action::Park(_)
            | Action::EditFile(_)
            | Action::NewSpaceIn { .. }
            | Action::Machine(_)
            | Action::CopyText(_)
            | Action::AgentJumpKey(_)
            | Action::ShowTab(_)
            | Action::RenameTabOf(_)
            | Action::CloseTabOf(_)
            | Action::MoveTab { .. }
            | Action::TabMenu(_)
            | Action::NewTabIn(_)
            | Action::FocusPane(_)
            | Action::FocusAgent(_)
            | Action::Peek(_)
            | Action::ClosePeek
            | Action::KeepPeek
            | Action::FoldSubagents(_)
            | Action::TerminalMenu(_)
            | Action::PeekMenu
            | Action::OpenLink { .. }
            | Action::RearrangePane { .. }
            | Action::ResizeSplit { .. }
            | Action::DragDivider { .. } => return None,
        })
    }

    pub fn parse(name: &str) -> Option<Action> {
        if let Some(text) = name.strip_prefix("send:") {
            return Some(Action::Terminal(TerminalAction::Send(text.to_owned())));
        }
        let name = ALIASES
            .iter()
            .find(|(alias, _)| *alias == name)
            .map_or(name, |(_, canonical)| canonical);
        if let Some(command) = AppCommand::ALL.into_iter().find(|c| c.as_str() == name) {
            return Some(Action::App(command));
        }
        if let Some(rest) = name.strip_prefix("copy_mode.") {
            return CopyAction::ALL
                .into_iter()
                .find(|c| c.as_str() == rest)
                .map(Action::Copy);
        }
        if let Some(n) = name.strip_prefix("navigator-status.tab-") {
            return number(n, 9).map(Action::TabSelect);
        }
        if let Some(n) = name.strip_prefix("navigator-status.agent-") {
            return number(n, 10).map(Action::AgentSelect);
        }
        if let Some(popup) = name.strip_prefix("mod.open:") {
            return Popup::parse(popup).map(Action::Open);
        }
        let (head, arg) = match name.split_once(':') {
            Some((head, arg)) => (head, Some(arg)),
            None => (name, None),
        };
        let direction = || arg.and_then(Direction::parse);
        Some(match (head, arg) {
            ("copy_mode", None) => Action::CopyMode,
            ("review", None) => Action::Review,
            ("tab.new", None) => Action::TabNew,
            ("tab.close", None) => Action::TabClose,
            ("tab.next", None) => Action::TabNext,
            ("tab.prev", None) => Action::TabPrev,
            ("tab.select", Some(n)) => Action::TabSelect(number(n, 9)?),
            ("tab.rename", None) => Action::TabRename,
            ("jump.back", None) => Action::JumpBack,
            ("jump.forward", None) => Action::JumpForward,
            ("space.new", None) => Action::SpaceNew(None),
            ("space.next", None) => Action::SpaceNext,
            ("space.prev", None) => Action::SpacePrev,
            ("space.select", Some(n)) => Action::SpaceSelect(number(n, 9)?),
            ("space.rename", None) => Action::SpaceRename,
            ("space.close", None) => Action::SpaceClose,
            ("agent.next", None) => Action::AgentNext,
            ("agent.prev", None) => Action::AgentPrev,
            ("agent.select", Some(n)) => Action::AgentSelect(number(n, 10)?),
            ("pane.split", Some("right")) => Action::PaneSplit(Split::Right),
            ("pane.split", Some("down")) => Action::PaneSplit(Split::Down),
            ("pane.close", None) => Action::PaneClose,
            ("pane.zoom", None) => Action::PaneZoom,
            ("pane.go", Some(_)) => Action::PaneGo(direction()?),
            ("pane.navigate", Some(_)) => Action::PaneNavigate(direction()?),
            ("pane.swap", Some(_)) => Action::PaneSwap(direction()?),
            ("pane.resize", Some(_)) => Action::PaneResize(direction()?),
            ("terminal.search", None) => Action::Terminal(TerminalAction::Search),
            ("terminal.copy", None) => Action::Terminal(TerminalAction::Copy),
            ("terminal.paste", None) => Action::Terminal(TerminalAction::Paste),
            ("terminal.paste_image", None) => Action::Terminal(TerminalAction::PasteImage),
            ("terminal.select_all", None) => Action::Terminal(TerminalAction::SelectAll),
            ("popup.up", None) => Action::Popup(PopupAction::Up),
            ("popup.down", None) => Action::Popup(PopupAction::Down),
            ("popup.choose", None) => Action::Popup(PopupAction::Choose),
            ("popup.close", None) => Action::Popup(PopupAction::Close),
            ("popup.toggle", None) => Action::Popup(PopupAction::Toggle),
            ("popup.close_item", None) => Action::Popup(PopupAction::CloseItem),
            ("popup.page_up", None) => Action::Popup(PopupAction::PageUp),
            ("popup.page_down", None) => Action::Popup(PopupAction::PageDown),
            (popup, None) if popup.starts_with("popup.") => {
                Action::Open(Popup::parse(&popup["popup.".len()..])?)
            }
            _ => return None,
        })
    }
}

fn number(text: &str, max: u8) -> Option<u8> {
    text.parse().ok().filter(|n| (1..=max).contains(n))
}

impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.name() {
            Some(name) => f.write_str(&name),
            None => write!(f, "{self:?}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named() -> Vec<Action> {
        let mut all: Vec<Action> = AppCommand::ALL.into_iter().map(Action::App).collect();
        all.extend(Popup::ALL.into_iter().map(Action::Open));
        all.extend([
            Action::CopyMode,
            Action::Review,
            Action::TabNew,
            Action::TabClose,
            Action::TabNext,
            Action::TabPrev,
            Action::TabRename,
            Action::JumpBack,
            Action::JumpForward,
            Action::SpaceNext,
            Action::SpaceNew(None),
            Action::SpacePrev,
            Action::SpaceRename,
            Action::SpaceClose,
            Action::AgentNext,
            Action::AgentPrev,
            Action::PaneSplit(Split::Right),
            Action::PaneSplit(Split::Down),
            Action::PaneClose,
            Action::PaneZoom,
            Action::Terminal(TerminalAction::Search),
            Action::Terminal(TerminalAction::Copy),
            Action::Terminal(TerminalAction::Paste),
            Action::Terminal(TerminalAction::PasteImage),
            Action::Terminal(TerminalAction::SelectAll),
            Action::Terminal(TerminalAction::Send("\u{1b}b".into())),
            Action::Popup(PopupAction::Up),
            Action::Popup(PopupAction::Down),
            Action::Popup(PopupAction::Choose),
            Action::Popup(PopupAction::Close),
            Action::Popup(PopupAction::Toggle),
            Action::Popup(PopupAction::CloseItem),
            Action::Popup(PopupAction::PageUp),
            Action::Popup(PopupAction::PageDown),
        ]);
        all.extend((1..=9).map(Action::TabSelect));
        all.extend((1..=9).map(Action::SpaceSelect));
        all.extend((1..=10).map(Action::AgentSelect));
        for d in Direction::ALL {
            all.extend([
                Action::PaneGo(d),
                Action::PaneNavigate(d),
                Action::PaneSwap(d),
                Action::PaneResize(d),
            ]);
        }
        all.extend(CopyAction::ALL.into_iter().map(Action::Copy));
        all
    }

    #[test]
    fn every_named_action_reads_back_from_its_name() {
        let all = named();
        let mut names = std::collections::BTreeSet::new();
        for action in &all {
            let name = action.name().expect("named");
            assert!(names.insert(name.clone()), "{name} is used twice");
            assert_eq!(Action::parse(&name).as_ref(), Some(action), "{name}");
        }
    }

    #[test]
    fn elis_key_file_names_read_as_the_actions_they_run() {
        for (eli, action) in [
            ("navigator-status.tab-next", Action::TabNext),
            ("navigator-status.tab-prev", Action::TabPrev),
            ("navigator-status.tab-1", Action::TabSelect(1)),
            ("navigator-status.tab-9", Action::TabSelect(9)),
            ("navigator-status.agent-1", Action::AgentSelect(1)),
            ("navigator-status.agent-10", Action::AgentSelect(10)),
            ("navigator-status.jump-list-back", Action::JumpBack),
            ("navigator-status.jump-list-forward", Action::JumpForward),
            ("navigator-status.review", Action::Review),
            (
                "navigator-status.left",
                Action::PaneNavigate(Direction::Left),
            ),
            (
                "navigator-status.down",
                Action::PaneNavigate(Direction::Down),
            ),
            ("navigator-status.up", Action::PaneNavigate(Direction::Up)),
            (
                "navigator-status.right",
                Action::PaneNavigate(Direction::Right),
            ),
            (
                "layout.toggle:sidebar",
                Action::App(AppCommand::ToggleSidebar),
            ),
            ("layout.switch", Action::App(AppCommand::LayoutSwitch)),
            ("app.palette", Action::Open(Popup::Palette)),
            ("app.settings", Action::Open(Popup::Settings)),
            ("app.help", Action::Open(Popup::Help)),
            ("mod.open:agent-jump", Action::Open(Popup::AgentJump)),
            ("mod.open:new-space", Action::Open(Popup::NewSpace)),
            ("mod.open:picker", Action::Open(Popup::Picker)),
            ("mod.open:space-picker", Action::Open(Popup::SpacePicker)),
            (
                "mod.open:agent-machines",
                Action::Open(Popup::AgentMachines),
            ),
            ("mod.open:pr-finder", Action::Open(Popup::PrFinder)),
            ("mod.open:copy-mode", Action::CopyMode),
            ("copy-mode.escape", Action::Copy(CopyAction::Escape)),
            ("space.select:3", Action::SpaceSelect(3)),
            ("pane.split:right", Action::PaneSplit(Split::Right)),
            (
                "send:\u{15}",
                Action::Terminal(TerminalAction::Send("\u{15}".into())),
            ),
            ("window.close", Action::App(AppCommand::CloseWindow)),
        ] {
            assert_eq!(Action::parse(eli), Some(action), "{eli}");
        }
    }

    #[test]
    fn names_out_of_range_or_unknown_read_as_nothing() {
        for name in [
            "tab.select:0",
            "tab.select:10",
            "agent.select:11",
            "navigator-status.tab-0",
            "pane.go:sideways",
            "pane.split:left",
            "mod.open:files",
            "popup.nothing",
            "tab.next:1",
            "nonsense",
            "",
        ] {
            assert_eq!(Action::parse(name), None, "{name}");
        }
    }

    #[test]
    fn targeted_actions_have_no_name_and_print_as_debug() {
        let action = Action::FocusPane("p1".into());
        assert_eq!(action.name(), None);
        assert_eq!(action.to_string(), "FocusPane(\"p1\")");
        assert_eq!(Action::TabNew.to_string(), "tab.new");
    }
}
