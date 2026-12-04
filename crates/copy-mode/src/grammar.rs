use crate::command::{Command, FindKind, Motion, Object, Visual};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    Char(char),
    Ctrl(char),
    Escape,
    Enter,
    Backspace,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Prompt {
    pub backward: bool,
    pub query: String,
    count: Option<usize>,
    yank: Option<Option<usize>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pending {
    G,
    Find(FindKind),
    Mark,
    Jump { exact: bool },
    Object { inner: bool },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Step {
    pub commands: Vec<Command>,
    pub leave: bool,
    pub taken: bool,
}

impl Step {
    fn taken() -> Step {
        Step {
            taken: true,
            ..Step::default()
        }
    }

    fn run(commands: Vec<Command>) -> Step {
        Step {
            commands,
            taken: true,
            leave: false,
        }
    }

    fn leave(commands: Vec<Command>) -> Step {
        Step {
            commands,
            taken: true,
            leave: true,
        }
    }

    fn yank(commands: Vec<Command>) -> Step {
        Step::run(commands)
    }

    pub fn yanks(&self) -> bool {
        self.commands.iter().any(Command::yanks)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Vim {
    visual: Option<Visual>,
    count: Option<usize>,
    pending: Option<Pending>,
    yank: Option<Option<usize>>,
    prompt: Option<Prompt>,
    last_find: Option<(FindKind, char)>,
    typed: String,
}

const MAX_COUNT: usize = 99_999;

impl Vim {
    pub fn visual(&self) -> Option<Visual> {
        self.visual
    }

    pub fn prompt(&self) -> Option<&Prompt> {
        self.prompt.as_ref()
    }

    pub fn typed(&self) -> &str {
        &self.typed
    }

    pub fn key(&mut self, key: Key) -> Step {
        if self.prompt.is_some() {
            return self.prompt_key(key);
        }
        if let Some(pending) = self.pending.take() {
            let step = self.pending_key(pending, key);
            if !step.taken {
                self.cancel();
            }
            return step;
        }
        if let Key::Char(c @ '0'..='9') = key
            && (c != '0' || self.count.is_some())
        {
            let digit = c as usize - '0' as usize;
            self.count = Some((self.count.unwrap_or(0) * 10 + digit).min(MAX_COUNT));
            self.typed.push(c);
            return Step::taken();
        }
        let step = self.normal_key(key);
        if (!step.taken || step.leave || !step.commands.is_empty())
            && self.pending.is_none()
            && self.prompt.is_none()
            && self.yank.is_none()
        {
            self.count = None;
            self.typed.clear();
        }
        if !step.taken {
            self.cancel();
        }
        step
    }

    fn cancel(&mut self) {
        self.count = None;
        self.pending = None;
        self.yank = None;
        self.typed.clear();
    }

    fn normal_key(&mut self, key: Key) -> Step {
        use Key as K;
        if let Some(motion) = motion_key(key) {
            return self.motion(motion);
        }
        let c = match key {
            K::Escape => {
                if self.yank.is_some() || self.count.is_some() {
                    self.cancel();
                    return Step::taken();
                }
                if self.visual.take().is_some() {
                    return Step::run(vec![Command::Visual(None)]);
                }
                return Step::leave(vec![]);
            }
            K::Ctrl('c') => return Step::leave(vec![]),
            K::Ctrl('v') => return self.select(Visual::Block),
            K::Enter if self.visual.is_some() => return Step::yank(vec![Command::Yank]),
            K::Enter => return Step::leave(vec![]),
            K::Char(c) => c,
            _ => return Step::default(),
        };
        let count = self.count;
        match c {
            'q' => Step::leave(vec![]),
            'v' | ' ' => self.select(Visual::Chars),
            'V' => self.select(Visual::Lines),
            'o' | 'O' if self.visual.is_some() => Step::run(vec![Command::SwapEnds]),
            'y' if self.visual.is_some() => Step::yank(vec![Command::Yank]),
            'Y' if self.visual.is_some() => {
                let mut commands = Vec::new();
                if self.visual == Some(Visual::Chars) {
                    self.visual = Some(Visual::Lines);
                    commands.push(Command::Visual(Some(Visual::Lines)));
                }
                commands.push(Command::Yank);
                Step::yank(commands)
            }
            'y' => match self.yank {
                Some(before) => Step::yank(vec![Command::YankLines {
                    count: times(before, count).unwrap_or(1),
                }]),
                None => {
                    self.yank = Some(count);
                    self.count = None;
                    self.typed.push('y');
                    Step::taken()
                }
            },
            'Y' => Step::yank(vec![Command::YankLines {
                count: times(self.yank.flatten(), count).unwrap_or(1),
            }]),
            'i' | 'a' if self.visual.is_some() || self.yank.is_some() => {
                self.wait(Pending::Object { inner: c == 'i' }, c)
            }
            'g' => self.wait(Pending::G, c),
            'f' => self.wait(Pending::Find(FindKind::Onto), c),
            'F' => self.wait(Pending::Find(FindKind::OntoBack), c),
            't' => self.wait(Pending::Find(FindKind::Till), c),
            'T' => self.wait(Pending::Find(FindKind::TillBack), c),
            'm' if self.yank.is_none() => self.wait(Pending::Mark, c),
            '\'' => self.wait(Pending::Jump { exact: false }, c),
            '`' => self.wait(Pending::Jump { exact: true }, c),
            ';' | ',' => match self.last_find {
                Some((kind, ch)) => self.motion(Motion::Find {
                    kind: if c == ',' { kind.reversed() } else { kind },
                    ch,
                    repeat: true,
                }),
                None => Step::taken(),
            },
            '/' | '?' => {
                let yank = self.yank.take().map(|before| times(before, count));
                self.prompt = Some(Prompt {
                    backward: c == '?',
                    query: String::new(),
                    count: if yank.is_some() { None } else { count },
                    yank,
                });
                self.count = None;
                self.typed.clear();
                Step::taken()
            }
            _ => Step::default(),
        }
    }

    fn select(&mut self, kind: Visual) -> Step {
        self.yank = None;
        self.visual = (self.visual != Some(kind)).then_some(kind);
        Step::run(vec![Command::Visual(self.visual)])
    }

    fn wait(&mut self, pending: Pending, c: char) -> Step {
        self.pending = Some(pending);
        self.typed.push(c);
        Step::taken()
    }

    fn pending_key(&mut self, pending: Pending, key: Key) -> Step {
        if key == Key::Escape {
            self.cancel();
            return Step::taken();
        }
        let Key::Char(c) = key else {
            return Step::default();
        };
        match pending {
            Pending::G => match c {
                'g' => self.motion(Motion::Top),
                'e' => self.motion(Motion::WordEndBack { big: false }),
                'E' => self.motion(Motion::WordEndBack { big: true }),
                '0' => self.motion(Motion::LineStart),
                '^' => self.motion(Motion::FirstText),
                '$' | '_' => self.motion(Motion::LineEnd),
                _ => Step::default(),
            },
            Pending::Find(kind) => {
                self.last_find = Some((kind, c));
                self.motion(Motion::Find {
                    kind,
                    ch: c,
                    repeat: false,
                })
            }
            Pending::Mark if c.is_ascii_alphabetic() => {
                self.typed.clear();
                self.count = None;
                Step::run(vec![Command::Mark(c)])
            }
            Pending::Mark => Step::default(),
            Pending::Jump { exact } if c.is_ascii_alphabetic() || c == '\'' || c == '`' => {
                self.motion(Motion::Mark { name: c, exact })
            }
            Pending::Jump { .. } => Step::default(),
            Pending::Object { inner } => {
                let Some(object) = object_key(c) else {
                    return Step::default();
                };
                let count = times(self.yank.flatten(), self.count).unwrap_or(1);
                self.count = None;
                self.typed.clear();
                if self.yank.take().is_some() {
                    return Step::yank(vec![Command::YankObject {
                        object,
                        inner,
                        count,
                    }]);
                }
                let mut commands = Vec::new();
                if object.linewise() && self.visual != Some(Visual::Lines) {
                    self.visual = Some(Visual::Lines);
                    commands.push(Command::Visual(Some(Visual::Lines)));
                }
                commands.push(Command::Select {
                    object,
                    inner,
                    count,
                });
                Step::run(commands)
            }
        }
    }

    fn motion(&mut self, motion: Motion) -> Step {
        let count = self.count.take();
        self.typed.clear();
        if let Some(before) = self.yank.take()
            && !motion.scrolls()
        {
            return Step::yank(vec![Command::YankMotion {
                motion,
                count: times(before, count),
            }]);
        }
        Step::run(vec![Command::Move { motion, count }])
    }

    fn prompt_key(&mut self, key: Key) -> Step {
        let prompt = self.prompt.as_mut().expect("a prompt");
        match key {
            Key::Char(c) => prompt.query.push(c),
            Key::Backspace if prompt.query.is_empty() => self.prompt = None,
            Key::Backspace => {
                prompt.query.pop();
            }
            Key::Ctrl('u') => prompt.query.clear(),
            Key::Ctrl('w') => {
                let kept = prompt.query.trim_end().rfind(' ').map_or(0, |i| i + 1);
                prompt.query.truncate(kept);
            }
            Key::Escape | Key::Ctrl('c') => self.prompt = None,
            Key::Enter => {
                let prompt = self.prompt.take().expect("a prompt");
                let motion = Motion::Search {
                    query: prompt.query,
                    backward: prompt.backward,
                };
                return match prompt.yank {
                    Some(count) => Step::yank(vec![Command::YankMotion { motion, count }]),
                    None => Step::run(vec![Command::Move {
                        motion,
                        count: prompt.count,
                    }]),
                };
            }
            _ => {}
        }
        Step::taken()
    }
}

fn times(a: Option<usize>, b: Option<usize>) -> Option<usize> {
    match (a, b) {
        (None, None) => None,
        (a, b) => Some((a.unwrap_or(1) * b.unwrap_or(1)).min(MAX_COUNT)),
    }
}

fn motion_key(key: Key) -> Option<Motion> {
    use Key as K;
    use Motion as M;
    Some(match key {
        K::Left | K::Backspace | K::Char('h') => M::Left,
        K::Right | K::Char('l') => M::Right,
        K::Up | K::Char('k') | K::Ctrl('p') => M::Up,
        K::Down | K::Char('j') | K::Ctrl('n') => M::Down,
        K::Home | K::Char('0') => M::LineStart,
        K::Char('^') => M::FirstText,
        K::End | K::Char('$') => M::LineEnd,
        K::Char('|') => M::Column,
        K::Char('+') => M::NextLine,
        K::Char('-') => M::PrevLine,
        K::Char('w') => M::WordForward { big: false },
        K::Char('W') => M::WordForward { big: true },
        K::Char('b') => M::WordBack { big: false },
        K::Char('B') => M::WordBack { big: true },
        K::Char('e') => M::WordEnd { big: false },
        K::Char('E') => M::WordEnd { big: true },
        K::Char('G') => M::Bottom,
        K::Char('H') => M::ViewTop,
        K::Char('M') => M::ViewMiddle,
        K::Char('L') => M::ViewBottom,
        K::Char('%') => M::Match,
        K::Char('}') => M::ParagraphForward,
        K::Char('{') => M::ParagraphBack,
        K::Char('n') => M::SearchNext { reverse: false },
        K::Char('N') => M::SearchNext { reverse: true },
        K::Char('*') => M::SearchWord { backward: false },
        K::Char('#') => M::SearchWord { backward: true },
        K::Ctrl('d') => M::HalfPageDown,
        K::Ctrl('u') => M::HalfPageUp,
        K::Ctrl('f') | K::PageDown => M::PageDown,
        K::Ctrl('b') | K::PageUp => M::PageUp,
        K::Ctrl('e') => M::ScrollDown,
        K::Ctrl('y') => M::ScrollUp,
        _ => return None,
    })
}

fn object_key(c: char) -> Option<Object> {
    Some(match c {
        'w' => Object::Word { big: false },
        'W' => Object::Word { big: true },
        'p' => Object::Paragraph,
        '"' | '\'' | '`' => Object::Quote(c),
        '(' | ')' | 'b' => Object::Bracket('('),
        '[' | ']' => Object::Bracket('['),
        '{' | '}' | 'B' => Object::Bracket('{'),
        '<' | '>' => Object::Bracket('<'),
        _ => return None,
    })
}
