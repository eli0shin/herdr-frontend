//! Files sent beside a terminal on its machine, for [`super::Link::put`]: one batch, on a thread of
//! its own, reporting how far it got.
//!
//! A terminal on the core the app is connected to (`t7`) gets its files in pieces
//! (`terminal.put_begin/chunk/finish`): each piece is a call of its own, so keys typed meanwhile
//! go out between them, and each answer moves the progress on. A terminal the core reaches on
//! another machine (`devbox/t7`) gets each file in one `terminal.put`, which that core relays in
//! pieces of its own; its progress moves once per file.

use std::time::Duration;

use base64::Engine;
use herdr_client::{Connection, Error};
use herdr_proto::methods::{
    TerminalPut, TerminalPutAbort, TerminalPutBegin, TerminalPutChunk, TerminalPutFinish,
};

use super::{News, PutFailed, Upload};

/// The largest file `terminal.put` takes (`herdr-core-protocol.md` §3).
pub const MAX_BYTES: u64 = 8 << 20;

/// The bytes in one `terminal.put_chunk` (the core takes up to 1 MB): small enough that keys
/// typed while a file goes don't wait long behind a piece on a slow line.
const CHUNK: usize = 256 << 10;

/// How long a whole file in one `terminal.put` may take: the core relays it to another machine,
/// over that machine's line.
const WHOLE_FILE: Duration = Duration::from_secs(300);

/// Sends batch `id`'s files beside `address`'s terminal, in order. `report` hears
/// [`News::Sending`] as bytes go, then [`News::Put`] once.
pub fn send(
    connection: &Connection,
    id: u64,
    address: &str,
    uploads: &[Upload],
    mut report: impl FnMut(News),
) {
    // Each file's name and size, or why it can't go, before anything is sent: the total is
    // known from the start. The bytes are read one file at a time.
    let files: Vec<Result<(&Upload, String, u64), PutFailed>> = uploads
        .iter()
        .map(|upload| check(upload).map(|(name, size)| (upload, name, size)))
        .collect();
    let total = files.iter().flatten().map(|(_, _, size)| size).sum();
    let pieces = !address.contains('/')
        && connection
            .hello()
            .methods
            .iter()
            .any(|m| m == "terminal.put_begin");
    report(News::Sending { id, sent: 0, total });
    let (mut sent, mut paths, mut failed) = (0, Vec::new(), Vec::new());
    for file in files {
        let (upload, name, size) = match file {
            Ok(file) => file,
            Err(why) => {
                failed.push(why);
                continue;
            }
        };
        let landed = bytes(upload).and_then(|data| {
            let landed = if pieces {
                in_pieces(connection, address, &name, &data, |n| {
                    report(News::Sending {
                        id,
                        sent: sent + n,
                        total,
                    })
                })
            } else {
                whole(connection, address, &name, &data)
            };
            landed.map_err(|error| why(&error))
        });
        sent += size;
        report(News::Sending { id, sent, total });
        match landed {
            Ok(path) => paths.push(path),
            Err(why) => failed.push(PutFailed { name, why }),
        }
    }
    report(News::Put {
        id,
        address: address.to_owned(),
        paths,
        failed,
    });
}

/// An upload's name and size, or why it can't be sent.
fn check(upload: &Upload) -> Result<(String, u64), PutFailed> {
    let Some(name) = upload.name() else {
        let shown = match upload {
            Upload::File(path) => path.display().to_string(),
            Upload::Bytes { name, .. } => name.clone(),
        };
        return Err(PutFailed {
            name: shown,
            why: "it has no file name".into(),
        });
    };
    let size = match upload {
        Upload::File(path) => match std::fs::metadata(path) {
            Ok(meta) if meta.is_dir() => Err("it's a folder".to_owned()),
            Ok(meta) => Ok(meta.len()),
            Err(e) => Err(format!("can't read it: {e}")),
        },
        Upload::Bytes { data, .. } => Ok(data.len() as u64),
    };
    match size {
        Ok(size) if size > MAX_BYTES => Err(PutFailed {
            name,
            why: too_big(),
        }),
        Ok(size) => Ok((name, size)),
        Err(why) => Err(PutFailed { name, why }),
    }
}

/// An upload's bytes, read now.
fn bytes(upload: &Upload) -> Result<std::borrow::Cow<'_, [u8]>, String> {
    match upload {
        Upload::File(path) => match std::fs::read(path) {
            Ok(data) if data.len() as u64 > MAX_BYTES => Err(too_big()),
            Ok(data) => Ok(data.into()),
            Err(e) => Err(format!("can't read it: {e}")),
        },
        Upload::Bytes { data, .. } => Ok((&data[..]).into()),
    }
}

fn too_big() -> String {
    format!("it's over {} MB", MAX_BYTES >> 20)
}

/// One `terminal.put` with the whole file; where it landed.
fn whole(connection: &Connection, address: &str, name: &str, data: &[u8]) -> Result<String, Error> {
    let put = TerminalPut {
        terminal: address.to_owned(),
        name: name.to_owned(),
        data: base64::engine::general_purpose::STANDARD.encode(data),
        ..Default::default()
    };
    connection
        .call_timeout(put, Some(WHOLE_FILE))
        .wait()
        .map(|r| r.path)
}

/// The file in pieces; where it landed. `progress` hears the bytes the core has after each
/// piece. A failure gives the transfer up, so the core removes what came.
fn in_pieces(
    connection: &Connection,
    terminal: &str,
    name: &str,
    data: &[u8],
    mut progress: impl FnMut(u64),
) -> Result<String, Error> {
    let transfer = herdr_shared::fresh_id("");
    connection
        .call(TerminalPutBegin {
            terminal: terminal.to_owned(),
            name: name.to_owned(),
            bytes: data.len() as u64,
            transfer: transfer.clone(),
            ..Default::default()
        })
        .wait()?;
    let sent = (|| {
        let mut offset = 0;
        for piece in data.chunks(CHUNK) {
            let got = connection
                .call(TerminalPutChunk {
                    transfer: transfer.clone(),
                    offset,
                    data: base64::engine::general_purpose::STANDARD.encode(piece),
                    ..Default::default()
                })
                .wait()?;
            offset = got.bytes;
            progress(offset);
        }
        connection
            .call(TerminalPutFinish {
                transfer: transfer.clone(),
                ..Default::default()
            })
            .wait()
            .map(|r| r.path)
    })();
    if sent.is_err() {
        // Not waited on: a lost connection or terminal gives it up on the core's side anyway.
        drop(connection.call(TerminalPutAbort {
            transfer,
            ..Default::default()
        }));
    }
    sent
}

/// A failed call, in a few words for a toast.
fn why(error: &Error) -> String {
    match error {
        Error::Rpc(e) if !e.message.is_empty() => e.message.clone(),
        Error::Lost | Error::Closed => "the connection to herdr-core dropped".into(),
        Error::Timeout { .. } => "herdr-core didn't answer in time".into(),
        other => other.to_string(),
    }
}
