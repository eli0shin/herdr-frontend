use herdr_proto::methods::{
    MachineExec, TerminalGet, TerminalKeep, TerminalKill, TerminalLabel, TerminalRead, TerminalRun,
};
use herdr_shared::{Raise, Round};

use crate::action::{Action, AppCommand, Popup, TerminalAction};
use crate::control::CallId;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Token(pub u64);

#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    Run(Box<TerminalRun>),
    Get(TerminalGet),
    Kill(TerminalKill),
    Keep(TerminalKeep),
    Label(TerminalLabel),
    Exec(MachineExec),
    Read(TerminalRead),
}

#[derive(Clone, Debug, PartialEq)]
pub enum TerminalCommand {
    Action(TerminalAction),
    CopyStart,
    Copy(copy_mode::Command),
    CopyEnd,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Focus {
    Pane(String),
    Popup,
    Peek,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Toast {
    pub level: Level,
    pub title: String,
    pub body: String,
    pub action: Option<Action>,
    pub copy: Option<String>,
}

impl Toast {
    pub fn new(level: Level, title: impl Into<String>, body: impl Into<String>) -> Toast {
        Toast {
            level,
            title: title.into(),
            body: body.into(),
            action: None,
            copy: None,
        }
    }

    pub fn login(machine: &str) -> Toast {
        let command = format!("hc machine login {}", crate::machines::shell_arg(machine));
        Toast {
            copy: Some(command.clone()),
            ..Toast::new(
                Level::Error,
                format!("{machine} needs a login: run"),
                command,
            )
        }
    }

    pub fn on_click(mut self, action: Action) -> Toast {
        self.action = Some(action);
        self
    }

    pub fn terminal(&self) -> Option<&str> {
        match self.action.as_ref()? {
            Action::FocusAgent(address) | Action::Peek(address) => Some(address),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Choose,
    Toggle,
    CloseItem,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Call {
        token: Token,
        request: Request,
    },
    Doc {
        machine: Option<String>,
        round: Round,
    },
    Terminal {
        address: String,
        command: TerminalCommand,
    },
    App(AppCommand),
    Focus(Focus),
    Toast(Toast),
    Alert(Raise),
    Pick {
        popup: Popup,
        how: Pick,
        cursor: usize,
        query: String,
    },
    Machine(crate::machines::MachineCall),
    Clipboard(String),
    NotYet(Action),
    Open(String),
    OpenFor {
        url: String,
        terminal: String,
        nonce: String,
    },
    WakeAt(f64),
    SaveView,
    Answer {
        id: CallId,
        reply: serde_json::Value,
    },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Effects {
    pub list: Vec<Effect>,
    pub handled: bool,
}

impl Effects {
    pub fn push(&mut self, effect: Effect) {
        self.list.push(effect);
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    pub fn iter(&self) -> std::slice::Iter<'_, Effect> {
        self.list.iter()
    }
}

impl IntoIterator for Effects {
    type Item = Effect;
    type IntoIter = std::vec::IntoIter<Effect>;

    fn into_iter(self) -> Self::IntoIter {
        self.list.into_iter()
    }
}

impl Extend<Effect> for Effects {
    fn extend<I: IntoIterator<Item = Effect>>(&mut self, iter: I) {
        self.list.extend(iter);
    }
}
