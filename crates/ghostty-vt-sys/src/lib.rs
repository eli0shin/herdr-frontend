use std::ffi::CStr;
use std::fmt;

pub use bindings::*;

#[allow(
    non_camel_case_types,
    non_snake_case,
    non_upper_case_globals,
    unsafe_op_in_unsafe_fn,
    clippy::all
)]
mod bindings {
    include!("bindings.rs");
}

pub const PINNED_VERSION: &str = env!("GHOSTTY_VT_PINNED_VERSION");

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub major: usize,
    pub minor: usize,
    pub patch: usize,
    pub full: String,
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.full)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionMismatch {
    pub library: Version,
    pub headers: &'static str,
}

impl fmt::Display for VersionMismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "libghostty-vt {} is linked, but the bindings need {}.x at {} or newer",
            self.library, GHOSTTY_VT_VERSION_MAJOR, self.headers
        )
    }
}

impl std::error::Error for VersionMismatch {}

pub fn library_version() -> Version {
    unsafe {
        let number = |key| {
            let mut n = 0usize;
            let result = ghostty_build_info(key, (&raw mut n).cast());
            assert_eq!(result, GHOSTTY_SUCCESS, "ghostty_build_info({key})");
            n
        };
        Version {
            major: number(GHOSTTY_BUILD_INFO_VERSION_MAJOR),
            minor: number(GHOSTTY_BUILD_INFO_VERSION_MINOR),
            patch: number(GHOSTTY_BUILD_INFO_VERSION_PATCH),
            full: CStr::from_ptr(ghostty_version())
                .to_string_lossy()
                .into_owned(),
        }
    }
}

pub fn check_version() -> Result<Version, VersionMismatch> {
    let library = library_version();
    let compatible = library.major == GHOSTTY_VT_VERSION_MAJOR as usize
        && library.minor >= GHOSTTY_VT_VERSION_MINOR as usize;
    if compatible {
        Ok(library)
    } else {
        Err(VersionMismatch {
            library,
            headers: header_version(),
        })
    }
}

pub fn header_version() -> &'static str {
    CStr::from_bytes_with_nul(GHOSTTY_VT_VERSION)
        .expect("GHOSTTY_VT_VERSION is NUL-terminated")
        .to_str()
        .expect("GHOSTTY_VT_VERSION is ASCII")
}
