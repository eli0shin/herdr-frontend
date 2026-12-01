//! What the native settings show, page by page (`docs/ios.md` "Settings"), as plain data the
//! UIKit host draws (`host::settings`): every page's sections and rows, and what each row does.
//! Plain on purpose, so it's tested on every platform.

use herdr_frontend::ios::machines::{Machine, SSH_PORT};
use herdr_frontend::ios::{Line, Settings};

/// What a row does.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    OpenFont,
    OpenMachines,
    PickFont(String),
    AddFontFiles,
    CopyKey,
    CopySetup,
    Connect(String),
    Delete(String),
    Edit(String),
    Add,
}

/// A row's look besides its title.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// A title alone.
    Plain,
    /// A value at the right.
    Value(String),
    /// A line under the title.
    Subtitle(String),
    /// A text field, for a form: its placeholder and text.
    Field { placeholder: String, text: String },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Accessory {
    None,
    Disclosure,
    Check,
    /// An info button: edits (a machine).
    Info,
    /// A stepper for the font size.
    Stepper {
        value: f64,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub title: String,
    pub kind: Kind,
    pub accessory: Accessory,
    /// Drawn as an action (system blue) or a destructive one (red).
    pub action: bool,
    pub destructive: bool,
    /// An SF Symbol at the left and its color: a machine's status dot.
    pub dot: Option<Dot>,
    pub select: Option<Act>,
    pub info: Option<Act>,
    pub delete: Option<Act>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dot {
    Up,
    Connecting,
    Down,
}

impl Row {
    fn new(title: impl Into<String>, kind: Kind) -> Row {
        Row {
            title: title.into(),
            kind,
            accessory: Accessory::None,
            action: false,
            destructive: false,
            dot: None,
            select: None,
            info: None,
            delete: None,
        }
    }

    fn action(title: impl Into<String>, act: Act) -> Row {
        Row {
            action: true,
            select: Some(act),
            ..Row::new(title, Kind::Plain)
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Section {
    pub header: Option<String>,
    pub footer: Option<String>,
    pub rows: Vec<Row>,
}

/// The pages.
#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    Settings,
    Font,
    Machines,
    /// Adding a machine (`None`) or editing one.
    Form(Option<Machine>),
}

/// The smallest and largest terminal font sizes the stepper sets, and its step.
pub const SIZE_MIN: f64 = herdr_frontend::ios::FONT_MIN as f64;
pub const SIZE_MAX: f64 = herdr_frontend::ios::FONT_MAX as f64;
pub const SIZE_STEP: f64 = 0.5;

/// A page's sections, from the settings.
pub fn sections(page: &Page, s: &Settings) -> Vec<Section> {
    match page {
        Page::Settings => vec![
            Section {
                header: Some("Terminal".into()),
                footer: Some("Pinch a terminal to change its font size too.".into()),
                rows: vec![
                    Row {
                        accessory: Accessory::Disclosure,
                        select: Some(Act::OpenFont),
                        ..Row::new("Font", Kind::Value(s.font.clone()))
                    },
                    Row {
                        accessory: Accessory::Stepper {
                            value: f64::from(s.size),
                        },
                        ..Row::new("Font Size", Kind::Value(format!("{} pt", short(s.size))))
                    },
                ],
            },
            Section {
                header: None,
                footer: None,
                rows: vec![Row {
                    accessory: Accessory::Disclosure,
                    select: Some(Act::OpenMachines),
                    ..Row::new(
                        "Machines",
                        Kind::Value(s.connected.clone().unwrap_or_default()),
                    )
                }],
            },
        ],
        Page::Font => vec![
            Section {
                header: None,
                footer: None,
                rows: s
                    .fonts
                    .iter()
                    .map(|f| Row {
                        accessory: if *f == s.font {
                            Accessory::Check
                        } else {
                            Accessory::None
                        },
                        select: Some(Act::PickFont(f.clone())),
                        ..Row::new(f.clone(), Kind::Plain)
                    })
                    .collect(),
            },
            Section {
                header: None,
                footer: Some(
                    "Pick a font's files in Files: its regular, bold and italic faces. They're \
                     copied into the app."
                        .into(),
                ),
                rows: vec![Row::action("Add from Files…", Act::AddFontFiles)],
            },
        ],
        Page::Machines => {
            let mut sections = vec![Section {
                header: None,
                footer: Some("Tap a machine to connect to it. Swipe to delete one.".into()),
                rows: s
                    .machines
                    .iter()
                    .map(|m| {
                        let line = if m.status.is_empty() {
                            m.destination.clone()
                        } else {
                            format!("{} · {}", m.destination, m.status)
                        };
                        let dot = match m.line {
                            Line::Up => Dot::Up,
                            Line::Connecting => Dot::Connecting,
                            Line::Down => Dot::Down,
                        };
                        Row {
                            accessory: Accessory::Info,
                            dot: Some(dot),
                            select: Some(Act::Connect(m.name.clone())),
                            info: Some(Act::Edit(m.name.clone())),
                            delete: Some(Act::Delete(m.name.clone())),
                            ..Row::new(m.name.clone(), Kind::Subtitle(line))
                        }
                    })
                    .collect(),
            }];
            sections.push(Section {
                header: None,
                footer: None,
                rows: vec![Row::action("Add Machine", Act::Add)],
            });
            if let Some(relay) = s.connected.as_ref().filter(|_| !s.relayed.is_empty()) {
                sections.push(Section {
                    header: Some(format!("Through {relay}")),
                    footer: Some(format!(
                        "The machines {relay} has added show through its core."
                    )),
                    rows: s
                        .relayed
                        .iter()
                        .map(|(name, up)| Row {
                            dot: Some(if *up { Dot::Up } else { Dot::Down }),
                            ..Row::new(name.clone(), Kind::Subtitle(format!("relayed by {relay}")))
                        })
                        .collect(),
                });
            }
            sections.push(Section {
                header: Some("This Device".into()),
                footer: Some(
                    "Run the setup command once on a machine to let this device in: it adds this \
                     device's SSH key to ~/.ssh/authorized_keys there."
                        .into(),
                ),
                rows: vec![
                    Row::action("Copy Setup Command", Act::CopySetup),
                    Row::action("Copy Public Key", Act::CopyKey),
                ],
            });
            sections
        }
        Page::Form(machine) => {
            let (user, host, port) =
                machine
                    .as_ref()
                    .map_or((String::new(), String::new(), String::new()), |m| {
                        (
                            m.user.clone(),
                            m.host.clone(),
                            if m.port == SSH_PORT {
                                String::new()
                            } else {
                                m.port.to_string()
                            },
                        )
                    });
            let field = |title: &str, placeholder: &str, text: String| {
                Row::new(
                    title,
                    Kind::Field {
                        placeholder: placeholder.into(),
                        text,
                    },
                )
            };
            let mut sections = vec![Section {
                header: None,
                footer: Some(
                    "The app reaches the machine over SSH with its own key, and runs hc connect \
                     there."
                        .into(),
                ),
                rows: vec![
                    field(
                        "Name",
                        "MacBook",
                        machine.as_ref().map(|m| m.name.clone()).unwrap_or_default(),
                    ),
                    field("User", "eli", user),
                    field("Host", "macbook.local", host),
                    field("Port", "22", port),
                ],
            }];
            if let Some(m) = machine {
                sections.push(Section {
                    header: None,
                    footer: None,
                    rows: vec![Row {
                        destructive: true,
                        ..Row::action("Delete Machine", Act::Delete(m.name.clone()))
                    }],
                });
            }
            sections
        }
    }
}

/// A size as the settings say it: 13, 12.5.
fn short(size: f32) -> String {
    if size.fract() == 0.0 {
        format!("{size:.0}")
    } else {
        format!("{size:.1}")
    }
}

/// The form's fields as a machine's name and destination (`user@host[:port]`).
pub fn destination(fields: &[String]) -> (String, String) {
    let get = |i: usize| {
        fields
            .get(i)
            .map(|f| f.trim().to_owned())
            .unwrap_or_default()
    };
    let (name, user, host, port) = (get(0), get(1), get(2), get(3));
    let host = if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host
    };
    let destination = if port.is_empty() {
        format!("{user}@{host}")
    } else {
        format!("{user}@{host}:{port}")
    };
    (name, destination)
}

#[cfg(test)]
mod tests {
    use super::*;
    use herdr_frontend::ios::{AppKey, MachineRow};

    fn settings() -> Settings {
        Settings {
            font: "SF Mono".into(),
            size: 12.5,
            fonts: vec!["Operator Mono".into(), "SF Mono".into()],
            machines: vec![
                MachineRow {
                    name: "MacBook".into(),
                    destination: "eli@macbookpro".into(),
                    connected: true,
                    status: "Connected".into(),
                    line: Line::Up,
                },
                MachineRow {
                    name: "devbox".into(),
                    destination: "eli@devbox:2222".into(),
                    connected: false,
                    status: String::new(),
                    line: Line::Down,
                },
            ],
            connected: Some("MacBook".into()),
            relayed: vec![("omarchy".into(), false)],
            key: AppKey::default(),
        }
    }

    fn titles(sections: &[Section]) -> Vec<Vec<String>> {
        sections
            .iter()
            .map(|s| s.rows.iter().map(|r| r.title.clone()).collect())
            .collect()
    }

    #[test]
    fn the_settings_page_has_font_its_size_and_machines() {
        let page = sections(&Page::Settings, &settings());
        assert_eq!(titles(&page), [vec!["Font", "Font Size"], vec!["Machines"]]);
        assert_eq!(page[0].rows[0].kind, Kind::Value("SF Mono".into()));
        assert_eq!(page[0].rows[0].select, Some(Act::OpenFont));
        assert_eq!(page[0].rows[1].kind, Kind::Value("12.5 pt".into()));
        assert_eq!(
            page[0].rows[1].accessory,
            Accessory::Stepper { value: 12.5 }
        );
        assert_eq!(page[1].rows[0].kind, Kind::Value("MacBook".into()));
    }

    #[test]
    fn the_font_page_checks_the_font_in_use_and_adds_from_files() {
        let page = sections(&Page::Font, &settings());
        assert_eq!(
            titles(&page),
            [vec!["Operator Mono", "SF Mono"], vec!["Add from Files…"]]
        );
        assert_eq!(page[0].rows[1].accessory, Accessory::Check);
        assert_eq!(
            page[0].rows[0].select,
            Some(Act::PickFont("Operator Mono".into()))
        );
        assert!(page[1].rows[0].action);
    }

    #[test]
    fn the_machines_page_connects_edits_deletes_and_adds_and_lists_what_the_core_relays() {
        let page = sections(&Page::Machines, &settings());
        assert_eq!(
            titles(&page),
            [
                vec!["MacBook", "devbox"],
                vec!["Add Machine"],
                vec!["omarchy"],
                vec!["Copy Setup Command", "Copy Public Key"],
            ]
        );
        let mac = &page[0].rows[0];
        assert_eq!(
            mac.kind,
            Kind::Subtitle("eli@macbookpro · Connected".into())
        );
        assert_eq!(mac.dot, Some(Dot::Up));
        assert_eq!(mac.select, Some(Act::Connect("MacBook".into())));
        assert_eq!(mac.info, Some(Act::Edit("MacBook".into())));
        assert_eq!(mac.delete, Some(Act::Delete("MacBook".into())));
        assert_eq!(page[0].rows[1].dot, Some(Dot::Down));
        assert_eq!(page[2].header.as_deref(), Some("Through MacBook"));
        assert!(
            page[2].rows[0].select.is_none(),
            "relayed machines aren't added here"
        );
    }

    #[test]
    fn the_form_edits_every_part_of_a_machine_and_deletes_it() {
        let machine = Machine {
            name: "devbox".into(),
            host: "devbox".into(),
            port: 2222,
            user: "eli".into(),
            host_key: None,
            command: None,
        };
        let page = sections(&Page::Form(Some(machine)), &settings());
        assert_eq!(
            titles(&page),
            [vec!["Name", "User", "Host", "Port"], vec!["Delete Machine"]]
        );
        let text = |i: usize| match &page[0].rows[i].kind {
            Kind::Field { text, .. } => text.clone(),
            other => panic!("{other:?}"),
        };
        assert_eq!(
            (text(0), text(1), text(2), text(3)),
            (
                "devbox".into(),
                "eli".into(),
                "devbox".into(),
                "2222".into()
            )
        );
        assert!(page[1].rows[0].destructive);
        // Adding: empty fields, nothing to delete.
        assert_eq!(sections(&Page::Form(None), &settings()).len(), 1);
    }

    #[test]
    fn the_forms_fields_make_a_destination() {
        let f = |v: &[&str]| destination(&v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>());
        assert_eq!(
            f(&["MacBook", "eli", "macbookpro", ""]),
            ("MacBook".into(), "eli@macbookpro".into())
        );
        assert_eq!(
            f(&["", " eli ", "devbox", "2222"]),
            (String::new(), "eli@devbox:2222".into())
        );
        assert_eq!(
            f(&["", "eli", "fd7a::1", "22"]),
            (String::new(), "eli@[fd7a::1]:22".into())
        );
    }
}
