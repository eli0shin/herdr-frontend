//! Images and files for a terminal on another machine (`docs/send-files.md` "On iOS"): the
//! clipboard's items (and, in time, a picker's), read off the main thread, an image made into a
//! JPEG an agent can read when it isn't one and made smaller when it's too big, then handed to
//! the app, which sends them and pastes their paths there (`State::ios_send`).

use std::io::Read;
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
/// only an image, never the text.
pub fn paste(address: String, image_only: bool) -> Option<String> {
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
    load(address, providers);
    None
}

/// Reads each item in `providers` off the main thread, in order, then sends what could be read
/// to `address`'s terminal in one batch.
pub fn load(address: String, providers: Vec<Retained<NSItemProvider>>) {
    if providers.is_empty() {
        return;
    }
    let batch = Arc::new(Batch {
        address,
        uploads: Mutex::new(vec![None; providers.len()]),
        left: Mutex::new(providers.len()),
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
        let suggested = provider.suggestedName().map(|n| n.to_string());
        let batch = batch.clone();
        let handler = RcBlock::new(move |url: *mut NSURL, _error: *mut NSError| {
            // SAFETY: the URL the handler is given, valid for its call; null on an error.
            let url = unsafe { url.as_ref() };
            let upload = url.and_then(|url| read(url, suggested.as_deref(), is_image));
            batch.done(at, upload);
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

/// One paste's items, as they're read.
struct Batch {
    address: String,
    uploads: Mutex<Vec<Option<Upload>>>,
    left: Mutex<usize>,
}

impl Batch {
    /// Item `at` was read, or couldn't be. Once every item has been, what could be read goes to
    /// the app, on the main thread.
    fn done(self: &Arc<Self>, at: usize, upload: Option<Upload>) {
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
        if uploads.is_empty() {
            return;
        }
        let address = self.address.clone();
        dispatch2::DispatchQueue::main().exec_async(move || {
            super::with_host(|host| host.send_files(&address, uploads));
        });
    }
}

/// The file at `url` (the copy an item was read into), as it goes: under its own name, an image
/// agents can't read as a JPEG, and one too big made smaller.
fn read(url: &NSURL, suggested: Option<&str>, image: bool) -> Option<Upload> {
    let path = url.to_file_path()?;
    let data = if image {
        // Decoded whole, to be made a JPEG or smaller.
        std::fs::read(&path).ok()?
    } else {
        // Enough to know it's too big, which the app then says, without holding all of it.
        let mut data = Vec::new();
        std::fs::File::open(&path)
            .ok()?
            .take(files::MAX_BYTES + 1)
            .read_to_end(&mut data)
            .ok()?;
        data
    };
    let file = path.file_name().map(|n| n.to_string_lossy().into_owned());
    let extension = path
        .extension()
        .map(|e| e.to_string_lossy().into_owned())
        .unwrap_or_default();
    let fallback = format!("herdr-paste-{}", stamp());
    let (data, extension) =
        if image && (!files::readable_image(&extension) || data.len() as u64 > files::MAX_BYTES) {
            match jpeg_that_fits(&data) {
                Some(jpeg) => (jpeg, Some("jpg")),
                None => (data, None),
            }
        } else {
            (data, None)
        };
    Some(Upload::Bytes {
        name: files::file_name(suggested, file.as_deref(), &fallback, extension),
        data: data.into(),
    })
}

/// The image in `data` as a JPEG under the core's limit: at a lower quality first, then smaller.
/// `None` when it isn't an image UIKit reads.
fn jpeg_that_fits(data: &[u8]) -> Option<Vec<u8>> {
    let mut image = UIImage::imageWithData(&NSData::with_bytes(data))?;
    let mut jpeg = Vec::new();
    // Each pass makes it 10 % smaller at least; the bound only guards a codec that won't shrink.
    for _ in 0..20 {
        for quality in files::QUALITIES {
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
