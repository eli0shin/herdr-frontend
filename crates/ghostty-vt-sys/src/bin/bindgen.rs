use std::path::Path;
use std::process::{Command, ExitCode};

const INCLUDE_DIR: &str = env!("GHOSTTY_VT_INCLUDE_DIR");
const BINDINGS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src/bindings.rs");

fn main() -> ExitCode {
    let check = match std::env::args().nth(1).as_deref() {
        None => false,
        Some("--check") => true,
        Some(other) => {
            eprintln!("usage: ghostty-vt-bindgen [--check], not {other:?}");
            return ExitCode::FAILURE;
        }
    };

    let generated = generate();
    let path = Path::new(BINDINGS);
    if check {
        let committed = std::fs::read_to_string(path).unwrap_or_default();
        if committed != generated {
            eprintln!(
                "{} is stale: run `just bindings` and commit the result",
                path.display()
            );
            return ExitCode::FAILURE;
        }
        println!("{} is up to date", path.display());
    } else {
        std::fs::write(path, generated).unwrap();
        println!("wrote {}", path.display());
    }
    ExitCode::SUCCESS
}

fn generate() -> String {
    let include = Path::new(INCLUDE_DIR);
    let mut builder = bindgen::Builder::default()
        .header(include.join("ghostty/vt.h").to_str().unwrap())
        .clang_arg(format!("-I{}", include.display()));
    if cfg!(target_os = "macos") {
        let sdk = Command::new("xcrun")
            .arg("--show-sdk-path")
            .output()
            .expect("cannot run xcrun --show-sdk-path");
        assert!(sdk.status.success(), "xcrun --show-sdk-path failed");
        let sdk = String::from_utf8(sdk.stdout).unwrap();
        builder = builder.clang_arg(format!("-isysroot{}", sdk.trim()));
    }

    let bindings = builder
        .allowlist_function("ghostty_.*")
        .allowlist_type("Ghostty.*")
        .allowlist_var("GHOSTTY_.*")
        .blocklist_item("GHOSTTY_ENUM_MAX_VALUE")
        .prepend_enum_name(false)
        .derive_default(true)
        .generate()
        .expect("bindgen failed on ghostty/vt.h");
    bindings.to_string()
}
