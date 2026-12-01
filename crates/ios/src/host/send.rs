//! Images and files for a terminal on another machine (`docs/send-files.md` "On iOS"): the
//! clipboard's items and what the key bar's share picks (`super::share`), read off the main
//! thread, an image made into a JPEG an agent can read when it isn't one and made smaller when
//! it's too big, then handed to the app, which sends them and pastes their paths there
//! (`State::ios_send`).

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2_core_foundation::CGSize;
use objc2_foundation::{NSData, NSError, NSItemProvider, NSString, NSURL};
use objc2_ui_kit::{UIImage, UIPasteboard};

use herdr_frontend::link::Upload;

use crate::files;

/// Pastes the clipboard into `address`'s terminal: the text it holds, which the caller pastes,
/// else its images and files, read and sent there. With `image_only` (the "paste an image" key)
/// only an image, never the text. `era` is the host's, which the files are sent in.
pub fn paste(address: String, image_only: bool, era: u64) -> Option<String> {
    if !image_only && let Some(text) = super::ui::pasted().filter(|t| !t.is_empty()) {
        return Some(text);
    }
    let board = UIPasteboard::generalPasteboard();
    // SAFETY: the general pasteboard's items, read on the main thread.
    let providers: Vec<Retained<NSItemProvider>> =
        unsafe { board.itemProviders() }.iter().collect();
    let image = NSString::from_str("public.image");
    let providers = providers
        .into_iter()
        .filter(|p| !image_only || p.hasItemConformingToTypeIdentifier(&image))
        .collect();
    load(address, era, providers);
    None
}

/// Reads each item in `providers` off the main thread, in order, then sends what could be read
/// to `address`'s terminal in one batch, if the host is still in `era`. When nothing could be, a
/// toast says why.
pub fn load(address: String, era: u64, providers: Vec<Retained<NSItemProvider>>) {
    if providers.is_empty() {
        return;
    }
    let batch = Arc::new(Batch {
        address,
        era,
        uploads: Mutex::new(vec![None; providers.len()]),
        left: Mutex::new(providers.len()),
        refused: Mutex::new(None),
    });
    let image = NSString::from_str("public.image");
    for (at, provider) in providers.iter().enumerate() {
        let types: Vec<String> = provider
            .registeredTypeIdentifiers()
            .iter()
            .map(|t| t.to_string())
            .collect();
        let is_image = provider.hasItemConformingToTypeIdentifier(&image);
        let Some(kind) = files::type_to_read(&types, is_image) else {
            batch.done(at, None);
            continue;
        };
        let item = Item {
            suggested: provider.suggestedName().map(|n| n.to_string()),
            image: is_image,
        };
        let batch = batch.clone();
        let handler = RcBlock::new(move |url: *mut NSURL, error: *mut NSError| {
            // SAFETY: the URL and error the handler is given, valid for its call; null when
            // absent.
            let (url, error) = unsafe { (url.as_ref(), error.as_ref()) };
            if let Some(error) = error {
                batch.refused(error);
            }
            batch.done(at, url.and_then(|url| from_file(url, &item)));
        });
        // SAFETY: the handler is `Send` (it holds only `Send` data) and copies what it needs
        // from the file before it returns, as the file goes after.
        let _progress = unsafe {
            provider.loadFileRepresentationForTypeIdentifier_completionHandler(
                &NSString::from_str(kind),
                &handler,
            )
        };
    }
}

/// How one item goes.
struct Item {
    /// What it calls itself.
    suggested: Option<String>,
    image: bool,
}

/// One paste's items, as they're read.
struct Batch {
    address: String,
    /// The host's era when it was pasted.
    era: u64,
    uploads: Mutex<Vec<Option<Upload>>>,
    left: Mutex<usize>,
    /// Why iOS wouldn't hand an item over (a toast's title and body), for when none could be
    /// read.
    refused: Mutex<Option<(String, String)>>,
}

impl Batch {
    /// iOS wouldn't hand an item over. Pasting from another app needs the person's leave:
    /// iOS asks each time, unless Settings allows it; "Don't Allow" fails every read.
    fn refused(&self, error: &NSError) {
        // `PBErrorDomain` 13, "Operation not authorized", under the item provider's own.
        let unauthorized =
            |e: &NSError| e.domain().to_string() == "PBErrorDomain" && e.code() == 13;
        let why =
            if unauthorized(error) || error.underlyingErrors().iter().any(|e| unauthorized(&e)) {
                (
                    "Pasting from other apps isn't allowed".to_owned(),
                    "Allow it in Settings › Apps › herdr-frontend".to_owned(),
                )
            } else {
                (
                    "Couldn't paste".to_owned(),
                    error.localizedDescription().to_string(),
                )
            };
        self.refused
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_or_insert(why);
    }

    /// Item `at` was read, or couldn't be. Once every item has been, what could be read goes to
    /// the app, on the main thread.
    fn done(&self, at: usize, upload: Option<Upload>) {
        self.uploads.lock().unwrap_or_else(PoisonError::into_inner)[at] = upload;
        let mut left = self.left.lock().unwrap_or_else(PoisonError::into_inner);
        *left -= 1;
        if *left > 0 {
            return;
        }
        let uploads: Vec<Upload> =
            std::mem::take(&mut *self.uploads.lock().unwrap_or_else(PoisonError::into_inner))
                .into_iter()
                .flatten()
                .collect();
        let refused = self
            .refused
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        let (address, era) = (self.address.clone(), self.era);
        dispatch2::DispatchQueue::main().exec_async(move || {
            super::with_host(|host| match (uploads.is_empty(), refused) {
                (false, _) => host.send_files(era, &address, uploads),
                (true, Some((title, body))) => host.toast_error(era, &title, &body),
                (true, None) => {}
            });
        });
    }
}

/// The file at `url`, the copy `item` was read into.
fn from_file(url: &NSURL, item: &Item) -> Option<Upload> {
    from_path(&url.to_file_path()?, item)
}

/// Sends the files at `paths` (copies a picker made, which go once read) to `address`'s
/// terminal, read off the main thread, if the host is still in `era`.
pub fn send_paths(address: String, era: u64, paths: Vec<PathBuf>) {
    if paths.is_empty() {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("ios-picked".into())
        .spawn(move || {
            let uploads: Vec<Upload> = paths
                .iter()
                .filter_map(|path| {
                    let image = path
                        .extension()
                        .is_some_and(|e| files::image_extension(&e.to_string_lossy()));
                    let upload = from_path(
                        path,
                        &Item {
                            suggested: None,
                            image,
                        },
                    );
                    let _ = std::fs::remove_file(path);
                    upload
                })
                .collect();
            if uploads.is_empty() {
                return;
            }
            dispatch2::DispatchQueue::main().exec_async(move || {
                super::with_host(|host| host.send_files(era, &address, uploads));
            });
        });
    if let Err(e) = spawned {
        eprintln!("herdr-frontend-ios: can't read the picked files: {e}");
    }
}

/// The file at `path`, as it goes: under its own name, an image agents can't read as a JPEG,
/// and one too big made smaller. Any other file over the limit is read just far enough to be
/// refused for it, which the app then says.
fn from_path(path: &Path, item: &Item) -> Option<Upload> {
    let file = std::fs::File::open(path).ok()?;
    let mut data = Vec::new();
    file.take(if item.image {
        u64::MAX
    } else {
        files::MAX_BYTES + 1
    })
    .read_to_end(&mut data)
    .ok()?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
    let extension = path
        .extension()
        .map(|e| e.to_string_lossy().into_owned())
        .unwrap_or_default();
    let too_big = data.len() as u64 > files::MAX_BYTES;
    let jpeg = (item.image && (!files::readable_image(&extension) || too_big))
        .then(|| jpeg_that_fits(&data))
        .flatten();
    let (mut data, extension) = match jpeg {
        Some(jpeg) => (jpeg, Some("jpg")),
        None => (data, None),
    };
    data.truncate(files::MAX_BYTES as usize + 1);
    let fallback = format!("herdr-paste-{}", stamp());
    Some(Upload::Bytes {
        name: files::file_name(
            item.suggested.as_deref(),
            name.as_deref(),
            &fallback,
            extension,
        ),
        data: data.into(),
    })
}

/// The image in `data` as a JPEG under the core's limit: at a lower quality first, then smaller.
/// `None` when it isn't an image UIKit reads.
fn jpeg_that_fits(data: &[u8]) -> Option<Vec<u8>> {
    let mut image = UIImage::imageWithData(&NSData::with_bytes(data))?;
    let mut jpeg = Vec::new();
    // Each pass makes it 10 % smaller at least; the bound only guards a codec that won't shrink.
    for pass in 0..20 {
        // Every quality at its own size, then only the last at each smaller one.
        let qualities = if pass == 0 {
            &files::QUALITIES[..]
        } else {
            &files::QUALITIES[files::QUALITIES.len() - 1..]
        };
        for &quality in qualities {
            jpeg = image.jpeg_representation(quality)?.to_vec();
            if jpeg.len() as u64 <= files::MAX_BYTES {
                return Some(jpeg);
            }
        }
        let scale = files::shrink(jpeg.len() as u64);
        // SAFETY: an image's size, read on this thread, which alone holds it.
        let size = unsafe { image.size() };
        let smaller = CGSize::new(
            (size.width * scale).floor().max(1.0),
            (size.height * scale).floor().max(1.0),
        );
        image = image.imageByPreparingThumbnailOfSize(smaller)?;
    }
    Some(jpeg)
}

/// Nanoseconds since 1970, for a name nothing else has.
fn stamp() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos())
}
