use crate::common;

use common::FontFile;
use terminal::{CellSize, DesiredSize, Engine, FaceMetrics, Metrics, Modifier, Modifiers};

#[derive(Debug, PartialEq, Eq)]
struct Cell {
    size: (u32, u32),
    baseline: u32,
    underline: (u32, u32),
    strikethrough: (u32, u32),
    box_thickness: u32,
    cursor_height: u32,
}

fn cell(m: &Metrics) -> Cell {
    assert_eq!(m.overline_thickness, m.underline_thickness);
    assert_eq!((m.overline_position, m.cursor_thickness), (0, 1));
    Cell {
        size: (m.cell_width, m.cell_height),
        baseline: m.cell_baseline,
        underline: (m.underline_position, m.underline_thickness),
        strikethrough: (m.strikethrough_position, m.strikethrough_thickness),
        box_thickness: m.box_thickness,
        cursor_height: m.cursor_height,
    }
}

fn macos_size(points: f32, scale: f32) -> DesiredSize {
    let dpi = (scale * 72.0).round() as u16;
    DesiredSize {
        points,
        xdpi: dpi,
        ydpi: dpi,
    }
}

fn metrics(data: &[u8], points: f32, scale: f32) -> Metrics {
    Metrics::calc(
        &FaceMetrics::from_data_in(data, 0, macos_size(points, scale), Engine::CoreText).unwrap(),
    )
}

#[track_caller]
fn check(font: &FontFile, data: &[u8], points: f32, scale: f32, expected: Cell) {
    assert_eq!(
        cell(&metrics(data, points, scale)),
        expected,
        "{} at {points} pt × {scale}",
        font.name
    );
}

const ELI_POINTS: f32 = 17.0 * 1.1;

#[test]
fn operator_mono_book() {
    let font = common::operator_mono("Book");
    let Some(data) = font.load() else { return };

    check(
        &font,
        &data,
        ELI_POINTS,
        1.0,
        Cell {
            size: (10, 22),
            baseline: 5,
            underline: (19, 2),
            strikethrough: (11, 2),
            box_thickness: 2,
            cursor_height: 22,
        },
    );
    check(
        &font,
        &data,
        ELI_POINTS,
        2.0,
        Cell {
            size: (21, 45),
            baseline: 9,
            underline: (39, 3),
            strikethrough: (24, 3),
            box_thickness: 3,
            cursor_height: 45,
        },
    );
    check(
        &font,
        &data,
        17.0,
        2.0,
        Cell {
            size: (19, 41),
            baseline: 8,
            underline: (36, 3),
            strikethrough: (22, 3),
            box_thickness: 3,
            cursor_height: 41,
        },
    );
    check(
        &font,
        &data,
        17.0 * 1.2,
        2.0,
        Cell {
            size: (22, 49),
            baseline: 10,
            underline: (42, 3),
            strikethrough: (26, 3),
            box_thickness: 3,
            cursor_height: 49,
        },
    );

    let m = metrics(&data, ELI_POINTS, 1.0);
    assert!((m.face_width - 10.285).abs() < 1e-5, "{}", m.face_width);
    assert!((m.face_height - 22.44).abs() < 1e-5, "{}", m.face_height);
}

#[test]
fn operator_mono_styles_have_the_regular_cell() {
    for style in ["Bold", "BookItalic", "BoldItalic"] {
        let font = common::operator_mono(style);
        let Some(data) = font.load() else { continue };
        assert_eq!(
            metrics(&data, ELI_POINTS, 1.0).cell_size(),
            CellSize {
                width: 10,
                height: 22
            },
            "{style}"
        );
        assert_eq!(
            metrics(&data, ELI_POINTS, 2.0).cell_size(),
            CellSize {
                width: 21,
                height: 45
            },
            "{style}"
        );
    }
}

#[test]
fn jetbrains_mono() {
    let font = common::jetbrains_mono();
    let data = font.load().expect("checked in");

    check(
        &font,
        &data,
        14.0,
        1.0,
        Cell {
            size: (8, 18),
            baseline: 4,
            underline: (16, 1),
            strikethrough: (10, 1),
            box_thickness: 1,
            cursor_height: 18,
        },
    );
    check(
        &font,
        &data,
        14.0,
        2.0,
        Cell {
            size: (17, 37),
            baseline: 8,
            underline: (33, 2),
            strikethrough: (20, 2),
            box_thickness: 2,
            cursor_height: 37,
        },
    );
    check(
        &font,
        &data,
        13.0,
        2.0,
        Cell {
            size: (16, 34),
            baseline: 8,
            underline: (30, 2),
            strikethrough: (18, 2),
            box_thickness: 2,
            cursor_height: 34,
        },
    );
    check(
        &font,
        &data,
        14.0,
        1.5,
        Cell {
            size: (13, 28),
            baseline: 6,
            underline: (25, 2),
            strikethrough: (15, 2),
            box_thickness: 2,
            cursor_height: 28,
        },
    );
}

#[test]
fn geist_mono() {
    let font = common::geist_mono();
    let data = font.load().expect("checked in");

    check(
        &font,
        &data,
        13.0,
        1.0,
        Cell {
            size: (8, 17),
            baseline: 4,
            underline: (14, 1),
            strikethrough: (9, 1),
            box_thickness: 1,
            cursor_height: 17,
        },
    );
    check(
        &font,
        &data,
        13.0,
        2.0,
        Cell {
            size: (16, 34),
            baseline: 8,
            underline: (29, 2),
            strikethrough: (18, 2),
            box_thickness: 2,
            cursor_height: 34,
        },
    );
    check(
        &font,
        &data,
        ELI_POINTS,
        2.0,
        Cell {
            size: (22, 49),
            baseline: 11,
            underline: (42, 2),
            strikethrough: (26, 2),
            box_thickness: 2,
            cursor_height: 49,
        },
    );
}

#[test]
fn menlo() {
    let font = FontFile {
        name: "Menlo",
        path: "/System/Library/Fonts/Menlo.ttc".into(),
        index: 0,
    };
    let Some(data) = font.load() else { return };

    check(
        &font,
        &data,
        12.0,
        1.0,
        Cell {
            size: (7, 14),
            baseline: 3,
            underline: (12, 1),
            strikethrough: (8, 1),
            box_thickness: 1,
            cursor_height: 14,
        },
    );
    check(
        &font,
        &data,
        13.0,
        2.0,
        Cell {
            size: (16, 30),
            baseline: 6,
            underline: (26, 2),
            strikethrough: (17, 2),
            box_thickness: 2,
            cursor_height: 30,
        },
    );
}

#[test]
fn modifiers_on_the_parity_font() {
    let font = common::operator_mono("Book");
    let Some(data) = font.load() else { return };
    let face =
        FaceMetrics::from_data_in(&data, 0, macos_size(ELI_POINTS, 2.0), Engine::CoreText).unwrap();

    let taller = Metrics::with_modifiers(
        &face,
        &Modifiers {
            cell_height: Some(Modifier::parse("20%").unwrap()),
            ..Default::default()
        },
    );
    assert_eq!(
        taller.cell_size(),
        CellSize {
            width: 21,
            height: 54
        }
    );
    assert_eq!(taller.cell_baseline, 9 + 5);
    assert_eq!(taller.underline_position, 39 + 4);
    assert_eq!(taller.strikethrough_position, 24 + 4);
    assert_eq!(taller.overline_position, 4);
    assert_eq!(taller.cursor_height, 45);

    let narrower = Metrics::with_modifiers(
        &face,
        &Modifiers {
            cell_width: Some(Modifier::parse("-1").unwrap()),
            underline_thickness: Some(Modifier::parse("-10").unwrap()),
            ..Default::default()
        },
    );
    assert_eq!(
        narrower.cell_size(),
        CellSize {
            width: 20,
            height: 45
        }
    );
    assert_eq!(narrower.underline_thickness, 1);
}

#[test]
fn freetype_cells_are_ghosttys_on_linux() {
    let cell = |data: &[u8], points: f32, scale: f32, engine: Engine| {
        let dpi = (96.0 * scale) as u16;
        let size = DesiredSize {
            points,
            xdpi: dpi,
            ydpi: dpi,
        };
        let m = Metrics::calc(&FaceMetrics::from_data_in(data, 0, size, engine).unwrap());
        (m.cell_width, m.cell_height)
    };
    let jetbrains = common::jetbrains_mono().load().expect("bundled");
    assert_eq!(cell(&jetbrains, 14.0, 1.0, Engine::FreeType), (11, 25));
    assert_eq!(cell(&jetbrains, 14.0, 2.0, Engine::FreeType), (22, 49));
    let Some(book) = common::operator_mono("Book").load() else {
        return;
    };
    for (points, scale, expected) in [
        (18.7, 1.0, (14, 30)),
        (18.7, 2.0, (27, 60)),
        (20.4, 1.0, (15, 32)),
        (20.4, 2.0, (30, 65)),
    ] {
        assert_eq!(
            cell(&book, points, scale, Engine::FreeType),
            expected,
            "Operator Mono at {points} pt × {scale}"
        );
    }
    assert_eq!(cell(&book, 20.4, 1.0, Engine::CoreText), (15, 33));
}
