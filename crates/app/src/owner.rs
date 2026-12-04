//! This window's id: what it writes as `herdr.owner` on the terminals whose size it holds
//! (`model::Model::claim`, `docs/cli.md` "Opening a link where you are"). It's the device's name,
//! for reading in `hc get`, and a random part that makes it unique across devices and windows.

use std::hash::{BuildHasher, Hasher};

/// A fresh window id: `<device>-<16 hex digits>`, the device being this computer's host name
/// (`mac`, say, from `mac.local`), or `device` where it's given (the iOS app's `iphone` or
/// `ipad`). Only letters, digits and `-` (for spaces), lowercased.
pub fn window_id(device: Option<&str>) -> String {
    let name = device.map(str::to_owned).or_else(host_name);
    let name: String = name
        .as_deref()
        .unwrap_or("")
        .split('.')
        .next()
        .unwrap_or("")
        .chars()
        .map(|c| if c.is_whitespace() { '-' } else { c })
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .map(|c| c.to_ascii_lowercase())
        .collect();
    let name = if name.is_empty() { "horde" } else { &name };
    format!("{name}-{:016x}", random())
}

/// 64 random bits: the standard library's per-process random hash keys, over the time and the
/// process id.
fn random() -> u64 {
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    hasher.write_u128(now.as_nanos());
    hasher.write_u32(std::process::id());
    hasher.finish()
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn host_name() -> Option<String> {
    let mut buf = [0u8; 256];
    // SAFETY: `buf` is writable for its whole length, which is what's passed.
    let ok = unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) } == 0;
    let end = buf.iter().position(|&b| b == 0)?;
    ok.then(|| String::from_utf8_lossy(&buf[..end]).into_owned())
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn host_name() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::window_id;

    #[test]
    fn ids_name_the_device_and_differ() {
        let id = window_id(Some("Eli's iPhone.local"));
        let (device, random) = id.rsplit_once('-').unwrap();
        assert_eq!(device, "elis-iphone");
        assert_eq!(random.len(), 16);
        assert!(random.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(window_id(Some("ipad")), window_id(Some("ipad")));
        assert!(window_id(Some("..")).starts_with("horde-"));
        let here = window_id(None);
        assert!(
            here.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
            "{here}"
        );
    }
}
