//! Files and images sent to the machine a terminal runs on (`docs/send-files.md`): a terminal on
//! this device gets their paths pasted at once, as Ghostty pastes a dropped file; any other gets
//! them copied beside it first ([`Link::put`]), then their paths there pasted. An upload that
//! takes a while shows an in-app toast with how far it got, in plain numbers; a file that can't
//! go says why in another.

use std::collections::BTreeMap;
use std::path::PathBuf;

use model::{Level, Toast};

use super::{State, quote_paths};
use crate::link::{PutFailed, Upload};

/// How long an upload goes before its toast shows, in seconds: a small one is pasted before
/// that, and no toast comes and goes.
pub const SHOW_AFTER: f64 = 0.5;

/// The uploads under way, by batch.
#[derive(Debug, Default)]
pub struct Sends {
    next: u64,
    batches: BTreeMap<u64, Batch>,
    /// Batches ended with no answer, their failures for the next pump to show: the app may not
    /// draw again until it's back in front, and a toast shown before then would have run out.
    ended: Vec<(String, Vec<PutFailed>)>,
}

/// One [`Link::put`] under way.
#[derive(Debug)]
struct Batch {
    address: String,
    /// The file's name, or "3 files".
    what: String,
    /// Each file's name, for the toasts if the batch never ends.
    names: Vec<String>,
    started: f64,
    sent: u64,
    total: u64,
    /// Its held toast, once it shows.
    toast: Option<u64>,
}

impl State {
    /// Whether `address`'s terminal runs on this device, so a path here is a path there: on the
    /// desktop, one on the core's own machine. On iOS nothing does: the core is another
    /// machine's, reached over SSH.
    pub fn on_this_device(&self, address: &str) -> bool {
        self.ios.is_none() && !address.contains('/')
    }

    /// The machine `address`'s terminal runs on, as a toast names it.
    fn machine_name(&self, address: &str) -> String {
        herdr_shared::machine_of(address)
            .map(str::to_owned)
            .unwrap_or_else(|| self.model.local_name().to_owned())
    }

    /// Files for a terminal: their paths, quoted, as a paste. One on another machine gets each
    /// file copied beside it first, and its path there.
    pub(super) fn drop_files(&mut self, address: &str, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        if self.on_this_device(address) {
            let paths: Vec<String> = paths
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect();
            self.paste_text(address, &quote_paths(&paths));
        } else {
            self.send(address, paths.into_iter().map(Upload::File).collect());
        }
    }

    /// Sends `uploads` beside `address`'s terminal; their paths are pasted once they land.
    pub fn send(&mut self, address: &str, uploads: Vec<Upload>) {
        if uploads.is_empty() {
            return;
        }
        let names: Vec<String> = uploads
            .iter()
            .map(|u| u.name().unwrap_or_else(|| "a file".into()))
            .collect();
        let what = match uploads.as_slice() {
            [one] => one.name().unwrap_or_else(|| "a file".into()),
            many => format!("{} files", many.len()),
        };
        self.sends.next += 1;
        let id = self.sends.next;
        self.sends.batches.insert(
            id,
            Batch {
                address: address.to_owned(),
                what,
                names,
                started: self.now,
                sent: 0,
                total: 0,
                toast: None,
            },
        );
        self.link.put(id, address, uploads);
        self.wake_at(self.now + SHOW_AFTER);
    }

    /// How far batch `id` got: its toast, if it shows, says so.
    pub(super) fn sending(&mut self, id: u64, sent: u64, total: u64) {
        let Some(batch) = self.sends.batches.get_mut(&id) else {
            return;
        };
        (batch.sent, batch.total) = (sent, total);
        if let Some(held) = batch.toast {
            let toast = self.sending_toast(id);
            // A toast clicked away stays away.
            if self.toasts.update(held, toast) {
                self.redraw = true;
            }
        }
    }

    /// Batch `id` is over: its paths are pasted, in order, and what failed says why.
    /// An answer for a batch already ended ([`State::end_sends`]) is dropped.
    pub(super) fn sent(&mut self, id: u64, address: &str, paths: &[String], failed: &[PutFailed]) {
        let Some(batch) = self.sends.batches.remove(&id) else {
            return;
        };
        if let Some(toast) = batch.toast {
            self.toasts.release(toast);
            self.redraw = true;
        }
        if !paths.is_empty() {
            self.paste_when_attached(address, quote_paths(paths));
        }
        self.sent_failures(address, failed);
    }

    /// Ends every batch under way, as failed for `why`: the core they went to was let go (the
    /// iOS app went to the background), so no answer will come, and their toasts would stay.
    pub(super) fn end_sends(&mut self, why: &str) {
        for (_, batch) in std::mem::take(&mut self.sends.batches) {
            if let Some(toast) = batch.toast {
                self.toasts.release(toast);
                self.redraw = true;
            }
            let failed: Vec<PutFailed> = batch
                .names
                .into_iter()
                .map(|name| PutFailed {
                    name,
                    why: why.to_owned(),
                })
                .collect();
            self.sends.ended.push((batch.address, failed));
        }
    }

    /// One error toast for each file that couldn't be sent to `address`'s machine.
    fn sent_failures(&mut self, address: &str, failed: &[PutFailed]) {
        let machine = self.machine_name(address);
        for failure in failed {
            self.toast(failed_toast(failure, &machine));
        }
    }

    /// Shows the toast of each upload that has gone on for [`SHOW_AFTER`]; on each pump.
    /// The failures of batches that ended with no answer show now, for their full time.
    pub(super) fn show_sends(&mut self) {
        for (address, failed) in std::mem::take(&mut self.sends.ended) {
            self.sent_failures(&address, &failed);
        }
        let now = self.now;
        let due: Vec<u64> = self
            .sends
            .batches
            .iter()
            .filter(|(_, b)| b.toast.is_none() && now >= b.started + SHOW_AFTER)
            .map(|(id, _)| *id)
            .collect();
        for id in due {
            let held = self.toasts.hold(self.sending_toast(id));
            if let Some(batch) = self.sends.batches.get_mut(&id) {
                batch.toast = Some(held);
            }
            self.redraw = true;
        }
    }

    /// "Sending shot.png to devbox", and how far it got.
    fn sending_toast(&self, id: u64) -> Toast {
        let batch = &self.sends.batches[&id];
        Toast::new(
            Level::Info,
            format!(
                "Sending {} to {}",
                batch.what,
                self.machine_name(&batch.address)
            ),
            progress(batch.sent, batch.total),
        )
    }
}

/// How far an upload got, in plain numbers: "1.5 of 6.4 MB", or KB under one megabyte.
pub fn progress(sent: u64, total: u64) -> String {
    const MB: u64 = 1 << 20;
    if total < MB {
        format!("{} of {} KB", sent.div_ceil(1024), total.div_ceil(1024))
    } else {
        let mb = |n: u64| n as f64 / MB as f64;
        format!("{:.1} of {:.1} MB", mb(sent), mb(total))
    }
}

/// The toast for a file that couldn't be sent: one each, as a toast shows one line of its body.
fn failed_toast(failed: &PutFailed, machine: &str) -> Toast {
    Toast::new(
        Level::Error,
        format!("Couldn't send {} to {machine}", failed.name),
        capitalized(&failed.why),
    )
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_is_plain_numbers() {
        assert_eq!(progress(0, 300 * 1024), "0 of 300 KB");
        assert_eq!(progress(1, 300 * 1024), "1 of 300 KB");
        assert_eq!(progress(3 << 19, 13 << 19), "1.5 of 6.5 MB");
        assert_eq!(progress(8 << 20, 8 << 20), "8.0 of 8.0 MB");
    }

    #[test]
    fn failures_say_which_file_and_why() {
        let one = failed_toast(
            &PutFailed {
                name: "big.mov".into(),
                why: "it's over 8 MB".into(),
            },
            "devbox",
        );
        assert_eq!(one.level, Level::Error);
        assert_eq!(one.title, "Couldn't send big.mov to devbox");
        assert_eq!(one.body, "It's over 8 MB");
    }
}
