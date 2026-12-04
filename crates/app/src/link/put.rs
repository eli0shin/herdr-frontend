use std::time::Duration;

use base64::Engine;
use herdr_client::{Connection, Error};
use herdr_proto::methods::{
    TerminalPut, TerminalPutAbort, TerminalPutBegin, TerminalPutChunk, TerminalPutFinish,
};

use super::{News, PutFailed, Upload};

pub const MAX_BYTES: u64 = 8 << 20;

const CHUNK: usize = 256 << 10;

const WHOLE_FILE: Duration = Duration::from_secs(300);

pub fn send(
    connection: &Connection,
    id: u64,
    address: &str,
    uploads: &[Upload],
    mut report: impl FnMut(News),
) {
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
        drop(connection.call(TerminalPutAbort {
            transfer,
            ..Default::default()
        }));
    }
    sent
}

fn why(error: &Error) -> String {
    match error {
        Error::Rpc(e) if !e.message.is_empty() => e.message.clone(),
        Error::Lost | Error::Closed => "the connection to herdr-core dropped".into(),
        Error::Timeout { .. } => "herdr-core didn't answer in time".into(),
        other => other.to_string(),
    }
}
