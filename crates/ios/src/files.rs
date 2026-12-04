pub const MAX_BYTES: u64 = herdr_frontend::link::PUT_MAX_BYTES;

const NOT_FILES: [&str; 9] = [
    "public.url",
    "public.file-url",
    "public.text",
    "public.plain-text",
    "public.utf8-plain-text",
    "public.utf16-plain-text",
    "com.apple.traditional-mac-plain-text",
    "public.html",
    "public.rtf",
];

const NOT_FILE_PREFIXES: [&str; 4] = [
    "dyn.",
    "com.apple.mobileslideshow.",
    "com.apple.DocumentManager.",
    "com.apple.coredevice.",
];

const READABLE: [(&str, &str); 4] = [
    ("public.png", "png"),
    ("public.jpeg", "jpg"),
    ("com.compuserve.gif", "gif"),
    ("org.webmproject.webp", "webp"),
];

pub fn type_to_read(types: &[String], image: bool) -> Option<&str> {
    let readable = READABLE
        .iter()
        .find_map(|(t, _)| types.iter().find(|have| have == t));
    let file = || {
        types.iter().find(|t| {
            !NOT_FILES.contains(&t.as_str()) && !NOT_FILE_PREFIXES.iter().any(|p| t.starts_with(p))
        })
    };
    if image {
        readable.or_else(file)
    } else {
        file()
    }
    .map(String::as_str)
}

pub fn image_extension(extension: &str) -> bool {
    const OTHERS: [&str; 5] = ["heic", "heif", "tif", "tiff", "bmp"];
    let extension = extension.to_ascii_lowercase();
    readable_image(&extension) || OTHERS.contains(&extension.as_str())
}

pub fn readable_image(extension: &str) -> bool {
    let extension = extension.to_ascii_lowercase();
    extension == "jpeg" || READABLE.iter().any(|(_, e)| *e == extension)
}

pub fn file_name(
    suggested: Option<&str>,
    file: Option<&str>,
    fallback: &str,
    extension: Option<&str>,
) -> String {
    let clean = |s: &str| {
        let s = s.trim().replace(['/', '\0'], "_");
        (!s.is_empty() && s != "." && s != "..").then_some(s)
    };
    let split = |n: &str| {
        n.rsplit_once('.')
            .filter(|(stem, ext)| !stem.is_empty() && !ext.is_empty())
            .map(|(stem, ext)| (stem.to_owned(), ext.to_owned()))
    };
    let file = file.and_then(clean);
    let name = suggested
        .and_then(clean)
        .or_else(|| file.clone())
        .unwrap_or_else(|| fallback.to_owned());
    match extension {
        Some(new) => {
            let stem = split(&name).map_or_else(|| name.clone(), |(stem, _)| stem);
            format!("{stem}.{new}")
        }
        None if split(&name).is_none() => match file.as_deref().and_then(split) {
            Some((_, ext)) => format!("{name}.{ext}"),
            None => name,
        },
        None => name,
    }
}

pub const QUALITIES: [f64; 3] = [0.9, 0.75, 0.6];

pub fn shrink(bytes: u64) -> f64 {
    (MAX_BYTES as f64 / bytes as f64).sqrt().min(1.0) * 0.9
}

#[cfg(test)]
mod tests {
    use super::*;

    fn types(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn an_image_reads_a_type_agents_read_when_it_has_one() {
        let photo = types(&["public.heic", "public.jpeg"]);
        assert_eq!(type_to_read(&photo, true), Some("public.jpeg"));
        let heic = types(&["public.heic"]);
        assert_eq!(type_to_read(&heic, true), Some("public.heic"));
        assert_eq!(type_to_read(&photo, false), Some("public.heic"));
    }

    #[test]
    fn where_it_came_from_and_text_are_not_files() {
        let copied = types(&["public.file-url", "public.url", "com.adobe.pdf"]);
        assert_eq!(type_to_read(&copied, false), Some("com.adobe.pdf"));
        let text = types(&["public.utf8-plain-text", "public.html"]);
        assert_eq!(type_to_read(&text, false), None);
        assert_eq!(type_to_read(&types(&["dyn.ah62d4rv4ge80"]), false), None);
    }

    #[test]
    fn what_photos_and_files_add_to_an_item_is_not_the_file() {
        let photo = types(&[
            "public.jpeg",
            "com.apple.mobileslideshow.asset.localidentifier",
        ]);
        assert_eq!(type_to_read(&photo, true), Some("public.jpeg"));
        let id_first = types(&[
            "com.apple.mobileslideshow.asset.localidentifier",
            "public.heic",
        ]);
        assert_eq!(type_to_read(&id_first, false), Some("public.heic"));
        let copied = types(&[
            "com.apple.DocumentManager.FINode.File",
            "com.apple.macbinary-archive",
        ]);
        assert_eq!(
            type_to_read(&copied, false),
            Some("com.apple.macbinary-archive")
        );
        let synced = types(&["com.apple.coredevice.dtpasteboardd.sync"]);
        assert_eq!(type_to_read(&synced, false), None);
    }

    #[test]
    fn a_picked_files_extension_says_whether_its_an_image() {
        for image in ["png", "JPG", "jpeg", "heic", "HEIF", "tiff", "webp"] {
            assert!(image_extension(image), "{image}");
        }
        for not in ["pdf", "md", "mov", ""] {
            assert!(!image_extension(not), "{not}");
        }
    }

    #[test]
    fn heic_and_tiff_are_made_jpeg() {
        for ok in ["png", "jpg", "JPEG", "gif", "webp"] {
            assert!(readable_image(ok), "{ok}");
        }
        for no in ["heic", "heif", "tiff", "bmp"] {
            assert!(!readable_image(no), "{no}");
        }
    }

    #[test]
    fn a_name_keeps_its_extension_or_gets_its_types() {
        assert_eq!(
            file_name(Some("report.pdf"), Some("tmp-1.pdf"), "x", None),
            "report.pdf"
        );
        assert_eq!(
            file_name(Some("IMG_0042"), Some("IMG_0042.heic"), "x", None),
            "IMG_0042.heic"
        );
        assert_eq!(
            file_name(Some("IMG_0042"), Some("IMG_0042.heic"), "x", Some("jpg")),
            "IMG_0042.jpg"
        );
        assert_eq!(
            file_name(None, Some("IMG_0042.HEIC"), "x", Some("jpg")),
            "IMG_0042.jpg"
        );
        assert_eq!(
            file_name(None, None, "herdr-paste-1", Some("png")),
            "herdr-paste-1.png"
        );
        assert_eq!(file_name(Some("a/b"), Some("t.txt"), "x", None), "a_b.txt");
        assert_eq!(file_name(Some(".."), None, "x", None), "x");
    }

    #[test]
    fn a_too_big_image_shrinks_by_the_root_of_the_overshoot() {
        let at = shrink(MAX_BYTES * 4);
        assert!((at - 0.45).abs() < 1e-9, "{at}");
        let just_over = shrink(MAX_BYTES + 1);
        assert!(
            just_over > 0.89 && just_over <= 0.9,
            "always some smaller: {just_over}"
        );
    }
}
