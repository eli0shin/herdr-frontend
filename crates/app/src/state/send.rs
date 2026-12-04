use std::collections::BTreeMap;
use std::path::PathBuf;

use model::{Level, Toast};

use super::{State, quote_paths};
use crate::link::{PutFailed, Upload};

pub const SHOW_AFTER: f64 = 0.5;

#[derive(Debug, Default)]
pub struct Sends {
    next: u64,
    batches: BTreeMap<u64, Batch>,
    ended: Vec<(String, Vec<PutFailed>)>,
}

#[derive(Debug)]
struct Batch {
    address: String,
    what: String,
    names: Vec<String>,
    started: f64,
    sent: u64,
    total: u64,
    toast: Option<u64>,
}

impl State {
    pub fn on_this_device(&self, address: &str) -> bool {
        self.ios.is_none() && !address.contains('/')
    }

    fn machine_name(&self, address: &str) -> String {
        herdr_shared::machine_of(address)
            .map(str::to_owned)
            .unwrap_or_else(|| self.model.local_name().to_owned())
    }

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

    pub(super) fn sending(&mut self, id: u64, sent: u64, total: u64) {
        let Some(batch) = self.sends.batches.get_mut(&id) else {
            return;
        };
        (batch.sent, batch.total) = (sent, total);
        if let Some(held) = batch.toast {
            let toast = self.sending_toast(id);
            if self.toasts.update(held, toast) {
                self.redraw = true;
            }
        }
    }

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

    fn sent_failures(&mut self, address: &str, failed: &[PutFailed]) {
        let machine = self.machine_name(address);
        for failure in failed {
            self.toast(failed_toast(failure, &machine));
        }
    }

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

pub fn progress(sent: u64, total: u64) -> String {
    const MB: u64 = 1 << 20;
    if total < MB {
        format!("{} of {} KB", sent.div_ceil(1024), total.div_ceil(1024))
    } else {
        let mb = |n: u64| n as f64 / MB as f64;
        format!("{:.1} of {:.1} MB", mb(sent), mb(total))
    }
}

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
