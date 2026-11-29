//! Files another process polls for. Ghostty's control loop (`ghostty::CONTROL`) waits for `next`
//! to exist and reads it at once, so a file created empty and then written could hand it an empty
//! command. A published file appears whole or not at all.

use std::path::Path;

/// Writes `body` to `path` through a hidden file beside it, renamed into place: on one file
/// system the rename is atomic, so a reader that sees `path` sees all of `body`.
pub fn publish(path: &Path, body: &str) -> Result<(), String> {
    let name = path
        .file_name()
        .ok_or_else(|| format!("{}: no file name", path.display()))?;
    let temp = path.with_file_name(format!(".{}.tmp", name.to_string_lossy()));
    std::fs::write(&temp, body).map_err(|e| format!("{}: {e}", temp.display()))?;
    std::fs::rename(&temp, path).map_err(|e| {
        let _ = std::fs::remove_file(&temp);
        format!("{}: {e}", path.display())
    })
}
