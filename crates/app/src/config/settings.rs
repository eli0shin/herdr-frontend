use std::collections::BTreeMap;
use std::time::Duration;

use serde::Deserialize;
use serde_json::Value;

pub const ZOOM_MIN: f32 = 0.5;
pub const ZOOM_MAX: f32 = 3.0;

pub const UI_FONT_SIZE: f32 = 13.0;

pub const UPDATE_CHECK_MINUTES: f32 = 60.0;

pub const UPDATE_CHECK_MIN_MINUTES: f32 = 5.0;

pub const FONT: &str = "Operator Mono";

pub const PANEL_STYLES: [Option<&str>; 4] = [
    Some("Medium"),
    Some("Bold"),
    Some("Medium Italic"),
    Some("Bold Italic"),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    System,
    Light,
    #[default]
    Dark,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub zoom: f32,
    pub font: String,
    pub font_size: f32,
    pub font_style: Option<String>,
    pub font_style_bold: Option<String>,
    pub font_style_italic: Option<String>,
    pub font_style_bold_italic: Option<String>,
    pub ui_font: String,
    pub terminal_line_height: f32,
    pub terminal_cell_width: f32,
    pub terminal_scroll_speed: f32,
    pub minimum_contrast: f32,
    pub pane_scrollbars: bool,
    pub copy_on_select: bool,
    pub appearance: Appearance,
    pub theme: String,
    pub colors: BTreeMap<String, String>,
    pub update_check_minutes: f32,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            zoom: 1.1,
            font: FONT.into(),
            font_size: 17.0,
            font_style: Some("Book".into()),
            font_style_bold: Some("Bold".into()),
            font_style_italic: Some("Book Italic".into()),
            font_style_bold_italic: Some("Bold Italic".into()),
            ui_font: FONT.into(),
            terminal_line_height: 1.0,
            terminal_cell_width: 1.0,
            terminal_scroll_speed: 1.0,
            minimum_contrast: 1.0,
            pane_scrollbars: false,
            copy_on_select: true,
            appearance: Appearance::Dark,
            theme: "arctic".into(),
            colors: BTreeMap::new(),
            update_check_minutes: UPDATE_CHECK_MINUTES,
        }
    }
}

impl Settings {
    pub fn fixture() -> Settings {
        Settings {
            zoom: 1.0,
            font: "JetBrains Mono".into(),
            font_size: 14.0,
            font_style: None,
            font_style_bold: None,
            font_style_italic: None,
            font_style_bold_italic: None,
            ui_font: "JetBrains Mono".into(),
            ..Settings::default()
        }
    }

    pub fn font_styles(&self) -> [Option<&str>; 4] {
        [
            &self.font_style,
            &self.font_style_bold,
            &self.font_style_italic,
            &self.font_style_bold_italic,
        ]
        .map(|s| s.as_deref())
    }

    pub fn update_check_every(&self) -> Duration {
        Duration::try_from_secs_f32(self.update_check_minutes * 60.0).unwrap_or(Duration::MAX)
    }

    pub fn parse(text: &str) -> Result<(Settings, Vec<String>), String> {
        let value: Value = serde_json::from_str(text).map_err(|e| format!("settings.json: {e}"))?;
        let mut settings: Settings =
            Settings::deserialize(&value).map_err(|e| format!("settings.json: {e}"))?;
        let problems = settings.check();
        if !settings.font.trim().eq_ignore_ascii_case(FONT) {
            let given = |key: &str| value.get(key).is_some();
            for (key, style) in [
                ("font_style", &mut settings.font_style),
                ("font_style_bold", &mut settings.font_style_bold),
                ("font_style_italic", &mut settings.font_style_italic),
                (
                    "font_style_bold_italic",
                    &mut settings.font_style_bold_italic,
                ),
            ] {
                if !given(key) {
                    *style = None;
                }
            }
        }
        Ok((settings, problems))
    }

    fn check(&mut self) -> Vec<String> {
        let d = Settings::default();
        let mut problems = Vec::new();
        let mut within = |name: &str, value: &mut f32, lo: f32, hi: f32, default: f32| {
            if !value.is_finite() || !(lo..=hi).contains(value) {
                problems.push(format!(
                    "settings.json: {name} {value} is outside {lo}..{hi}; using {default}"
                ));
                *value = default;
            }
        };
        within("zoom", &mut self.zoom, ZOOM_MIN, ZOOM_MAX, d.zoom);
        within("font_size", &mut self.font_size, 6.0, 72.0, d.font_size);
        within(
            "minimum_contrast",
            &mut self.minimum_contrast,
            1.0,
            21.0,
            d.minimum_contrast,
        );
        if !self.update_check_minutes.is_finite() {
            problems.push(format!(
                "settings.json: update_check_minutes {} isn't a number of minutes; using {}",
                self.update_check_minutes, d.update_check_minutes
            ));
            self.update_check_minutes = d.update_check_minutes;
        } else if self.update_check_minutes < UPDATE_CHECK_MIN_MINUTES {
            problems.push(format!(
                "settings.json: update_check_minutes {} is under {UPDATE_CHECK_MIN_MINUTES}; using {UPDATE_CHECK_MIN_MINUTES}",
                self.update_check_minutes
            ));
            self.update_check_minutes = UPDATE_CHECK_MIN_MINUTES;
        }
        let clamp = |v: f32, lo: f32, hi: f32| if v.is_finite() { v.clamp(lo, hi) } else { 1.0 };
        self.terminal_line_height = clamp(self.terminal_line_height, 0.8, 2.0);
        self.terminal_cell_width = clamp(self.terminal_cell_width, 0.8, 2.0);
        self.terminal_scroll_speed = clamp(self.terminal_scroll_speed, 0.1, 5.0);
        if self.font.trim().is_empty() {
            self.font = d.font;
        }
        for style in [
            &mut self.font_style,
            &mut self.font_style_bold,
            &mut self.font_style_italic,
            &mut self.font_style_bold_italic,
        ] {
            if style.as_deref().is_some_and(|s| s.trim().is_empty()) {
                *style = None;
            }
        }
        if self.ui_font.trim().is_empty() {
            self.ui_font = d.ui_font;
        }
        if self.theme.trim().is_empty() {
            self.theme = d.theme;
        }
        problems
    }

    pub fn dark(&self, system_dark: bool) -> bool {
        match self.appearance {
            Appearance::Dark => true,
            Appearance::Light => false,
            Appearance::System => system_dark,
        }
    }
}

pub fn next_zoom(zoom: f32, steps: i32) -> f32 {
    if steps == 0 {
        return 1.0;
    }
    ((zoom * 10.0).round() + steps as f32).clamp(ZOOM_MIN * 10.0, ZOOM_MAX * 10.0) / 10.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_file_is_elis_settings() {
        let (s, problems) = Settings::parse("{}").unwrap();
        assert!(problems.is_empty());
        assert_eq!(s, Settings::default());
        assert_eq!(s.zoom, 1.1);
        assert_eq!(s.font, "Operator Mono");
        assert_eq!(s.ui_font, "Operator Mono");
        assert_eq!(s.font_size, 17.0);
        assert_eq!(
            s.font_styles(),
            [
                Some("Book"),
                Some("Bold"),
                Some("Book Italic"),
                Some("Bold Italic")
            ]
        );
        assert_eq!(
            (
                s.terminal_line_height,
                s.terminal_cell_width,
                s.terminal_scroll_speed
            ),
            (1.0, 1.0, 1.0)
        );
        assert_eq!(s.minimum_contrast, 1.0);
        assert!(!s.pane_scrollbars);
        assert!(s.copy_on_select);
        assert_eq!(s.appearance, Appearance::Dark);
        assert_eq!(s.theme, "arctic");
        assert_eq!(s.update_check_minutes, 60.0);
        assert_eq!(s.update_check_every(), Duration::from_secs(60 * 60));
    }

    #[test]
    fn elis_herdr_app_settings_file_reads_as_it_is() {
        let text = r#"{
          "zoom": 1.100000023841858,
          "sounds": { "enabled": false },
          "font": "Operator Mono",
          "font_size": 17.0,
          "font_ligatures": false,
          "terminal_line_height": 1.0,
          "terminal_cell_width": 1.0,
          "terminal_scroll_speed": 1.0,
          "ui_font": "Operator Mono",
          "telemetry": false,
          "pane_scrollbars": false,
          "minimum_contrast": 1.0,
          "appearance": "dark",
          "theme": "arctic"
        }"#;
        let (s, problems) = Settings::parse(text).unwrap();
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(s, Settings::default());
    }

    #[test]
    fn values_out_of_range_take_their_default_or_are_clamped() {
        let (s, problems) = Settings::parse(
            r#"{"zoom": 9, "font_size": 2, "minimum_contrast": 30,
                "terminal_line_height": 3, "terminal_cell_width": 0.1, "terminal_scroll_speed": 9,
                "font": " "}"#,
        )
        .unwrap();
        assert_eq!((s.zoom, s.font_size, s.minimum_contrast), (1.1, 17.0, 1.0));
        assert_eq!(
            (
                s.terminal_line_height,
                s.terminal_cell_width,
                s.terminal_scroll_speed
            ),
            (2.0, 0.8, 5.0)
        );
        assert_eq!(s.font, "Operator Mono");
        assert_eq!(problems.len(), 3, "{problems:?}");
        assert!(problems[0].contains("zoom 9 is outside 0.5..3"));
    }

    #[test]
    fn the_update_check_takes_minutes_down_to_five() {
        let (s, problems) = Settings::parse(r#"{"update_check_minutes": 15}"#).unwrap();
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(s.update_check_every(), Duration::from_secs(15 * 60));
        let (s, problems) = Settings::parse(r#"{"update_check_minutes": 7.5}"#).unwrap();
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(s.update_check_every(), Duration::from_secs(450));
        for under in ["1", "0", "-60", "4.9"] {
            let (s, problems) =
                Settings::parse(&format!(r#"{{"update_check_minutes": {under}}}"#)).unwrap();
            assert_eq!(s.update_check_minutes, 5.0, "{under}");
            assert_eq!(problems.len(), 1, "{problems:?}");
            assert!(problems[0].contains("is under 5; using 5"), "{problems:?}");
        }
        let (s, _) = Settings::parse(r#"{"update_check_minutes": 3e38}"#).unwrap();
        assert_eq!(s.update_check_every(), Duration::MAX);
        assert!(Settings::parse(r#"{"update_check_minutes": "hourly"}"#).is_err());
    }

    #[test]
    fn the_style_names_go_with_operator_mono() {
        let (s, _) = Settings::parse(r#"{"font": "Menlo", "font_style_bold": "Bold"}"#).unwrap();
        assert_eq!(s.font_styles(), [None, Some("Bold"), None, None]);
        let (s, _) = Settings::parse(
            r#"{"font": "operator mono", "font_style_italic": null, "font_style": " "}"#,
        )
        .unwrap();
        assert_eq!(
            s.font_styles(),
            [None, Some("Bold"), None, Some("Bold Italic")]
        );
        let (s, _) = Settings::parse(r#"{"font": ""}"#).unwrap();
        assert_eq!(s, Settings::default());
    }

    #[test]
    fn a_broken_file_is_an_error() {
        assert!(
            Settings::parse("{")
                .unwrap_err()
                .starts_with("settings.json:")
        );
        assert!(Settings::parse(r#"{"zoom": "big"}"#).is_err());
        assert!(Settings::parse(r#"{"appearance": "sepia"}"#).is_err());
    }

    #[test]
    fn zoom_steps_in_tenths_within_range_and_resets_to_one() {
        assert_eq!(next_zoom(1.1, 1), 1.2);
        assert_eq!(next_zoom(1.1, -1), 1.0);
        assert_eq!(next_zoom(1.1, 0), 1.0);
        assert_eq!(next_zoom(3.0, 1), 3.0);
        assert_eq!(next_zoom(0.5, -1), 0.5);
        assert_eq!(next_zoom(1.13, 1), 1.2);
    }
}
