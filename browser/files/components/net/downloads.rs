// SPDX-License-Identifier: MPL-2.0
//! Let Fetch finish its policy checks, then hand a navigation to the shell
//! without treating the file as a new document or retaining it in the HTTP cache.
use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use bytes::Bytes;
use futures::StreamExt;
use http::{Method, StatusCode, header};
use net_traits::http_status::HttpStatus;
use net_traits::request::{Destination, Initiator, Request, RequestId, RequestMode};
use net_traits::response::{Response, ResponseBody};
use parking_lot::Mutex;
use percent_encoding::percent_decode_str;
use servo_config::nautilus::downloads::{self, Job, State};
use tokio::io::AsyncWriteExt;
use tokio::sync::oneshot;
use tokio::time::{sleep, timeout};

use crate::async_runtime::spawn_task;
use crate::decoder::Decoder;
use crate::fetch::methods::{Data, DoneChannel};

type Gates = HashMap<RequestId, oneshot::Sender<Arc<Job>>>;
static GATES: LazyLock<Mutex<Gates>> = LazyLock::new(Default::default);

fn header_value<'a>(response: &'a Response, key: header::HeaderName) -> &'a str {
    response
        .headers
        .get(key)
        .and_then(|h| h.to_str().ok())
        .unwrap_or_default()
}

pub(crate) fn candidate(request: &Request, response: &Response) -> bool {
    if downloads::directory().is_none()
        || !request.integrity_metadata.is_empty()
        || request.synchronous
        || response.status.raw_code() != 200
        || request.method == Method::HEAD
    {
        return false;
    }
    if request.initiator == Initiator::Download {
        return true;
    }
    if request.mode != RequestMode::Navigate
        || request.destination != Destination::Document
        || !matches!(request.current_url().scheme(), "https" | "http")
    {
        return false;
    }
    let main = |s: &str, target: &str| {
        s.split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .eq_ignore_ascii_case(target)
    };
    main(
        header_value(response, header::CONTENT_DISPOSITION),
        "attachment",
    ) || [
        "application/octet-stream",
        "application/zip",
        "application/x-7z-compressed",
        "application/x-rar-compressed",
        "application/vnd.rar",
        "application/gzip",
        "application/x-msdownload",
        "application/x-msdos-program",
        "application/vnd.microsoft.portable-executable",
        "application/pdf",
    ]
    .iter()
    .any(|mime| main(header_value(response, header::CONTENT_TYPE), mime))
}

// Don't pull any bytes off the network until Fetch has accepted the response
// AND the user has explicitly approved it in native UI.
pub(crate) fn defer(id: RequestId, body: Decoder) {
    let (tx, rx) = oneshot::channel();
    GATES.lock().insert(id, tx);
    spawn_task(async move {
        match timeout(Duration::from_secs(60), rx).await {
            Ok(Ok(job)) => run(job, Source::Network(Box::new(body))).await,
            _ => {
                GATES.lock().remove(&id);
            }
        }
    });
}

fn disposition_name(value: &str) -> Option<String> {
    let mut plain = None;
    for param in value.split(';').skip(1) {
        let Some((key, v)) = param.trim().split_once('=') else {
            continue;
        };
        let v = v.trim().trim_matches('"');
        if key.trim().eq_ignore_ascii_case("filename*") {
            let mut parts = v.splitn(3, '\'');
            if parts
                .next()
                .is_some_and(|e| e.eq_ignore_ascii_case("utf-8"))
                && let Some(encoded) = parts.nth(1)
                && !encoded.is_empty()
            {
                return Some(percent_decode_str(encoded).decode_utf8_lossy().into_owned());
            }
        } else if key.trim().eq_ignore_ascii_case("filename") && !v.is_empty() {
            plain = Some(v.to_owned());
        }
    }
    plain
}

pub(crate) fn dispatch(request: &Request, response: &mut Response, done: &mut DoneChannel) {
    if request.initiator != Initiator::Download && request.mode != RequestMode::Navigate {
        return;
    }
    let gate = GATES.lock().remove(&request.id);
    if response.is_network_error() || !candidate(request, response.actual_response()) {
        return;
    }
    let url = request.current_url();
    let meta = response.actual_response();
    let remote = matches!(url.scheme(), "http" | "https");
    let source = if remote {
        url.as_url().origin().ascii_serialization()
    } else {
        request
            .download_source
            .clone()
            .unwrap_or_else(|| url.scheme().to_owned())
    };
    let name = disposition_name(header_value(meta, header::CONTENT_DISPOSITION))
        .or_else(|| request.download_name.clone().filter(|n| !n.is_empty()))
        .or_else(|| {
            remote.then(|| {
                percent_decode_str(url.path().rsplit('/').next().unwrap_or_default())
                    .decode_utf8_lossy()
                    .into_owned()
            })
        })
        .unwrap_or_default();
    let total = if meta.headers.contains_key(header::CONTENT_ENCODING) {
        None
    } else {
        header_value(meta, header::CONTENT_LENGTH).parse().ok()
    };
    if let Some(job) = Job::offer(source, name, total) {
        if let Some(tx) = gate {
            if tx.send(job.clone()).is_err() {
                job.change(State::Waiting, State::Failed);
            }
        } else if let Some((_, rx)) = done.take() {
            spawn_task(run(job, Source::Channel(rx)));
        } else {
            let source = match &*meta.body.lock() {
                ResponseBody::Done(b) => Some(Source::Memory(Some(Bytes::copy_from_slice(b)))),
                _ => None,
            };
            if let Some(source) = source {
                spawn_task(run(job, source));
            } else {
                job.change(State::Waiting, State::Failed);
            }
        }
    }
    // Servo already implements the "keep the previous document" path for 204.
    response.status = HttpStatus::new(StatusCode::NO_CONTENT, b"No Content".to_vec());
    response.actual_response_mut().status =
        HttpStatus::new(StatusCode::NO_CONTENT, b"No Content".to_vec());
    *done = None;
}

enum Source {
    Network(Box<Decoder>),
    Channel(tokio::sync::mpsc::UnboundedReceiver<Data>),
    Memory(Option<Bytes>),
}

impl Source {
    async fn next(&mut self) -> io::Result<Option<Bytes>> {
        match self {
            Self::Network(decoder) => decoder.next().await.transpose(),
            Self::Memory(data) => Ok(data.take()),
            Self::Channel(rx) => loop {
                match rx.recv().await {
                    Some(Data::Payload(chunk)) => return Ok(Some(chunk)),
                    Some(Data::Done) => return Ok(None),
                    Some(Data::ContentLength(_)) => continue,
                    _ => return Err(io::ErrorKind::UnexpectedEof.into()),
                }
            },
        }
    }
}

async fn run(job: Arc<Job>, mut source: Source) {
    let wait = async {
        while job.state() == State::Waiting {
            sleep(Duration::from_millis(100)).await;
        }
    };
    if timeout(Duration::from_secs(120), wait).await.is_err() {
        job.change(State::Waiting, State::Cancelled);
    }
    if job.state() != State::Running {
        return;
    }
    job.finish(write_file(&job, &mut source).await);
}

async fn write_file(job: &Job, source: &mut Source) -> io::Result<String> {
    let dir = downloads::directory().ok_or(io::ErrorKind::NotFound)?;
    tokio::fs::create_dir_all(dir).await?;
    let tmp = tempfile::Builder::new()
        .prefix(".nautilus-")
        .suffix(".part")
        .tempfile_in(dir)?;
    let mut out =
        tokio::io::BufWriter::with_capacity(128 * 1024, tokio::fs::File::from_std(tmp.reopen()?));
    let mut count = 0u64;
    while job.state() == State::Running {
        let Ok(result) = timeout(Duration::from_millis(300), source.next()).await else {
            continue;
        };
        let Some(chunk) = result? else { break };
        out.write_all(&chunk).await?;
        count += chunk.len() as u64;
        job.progress(count);
    }
    if job.total.is_some_and(|len| len != count) {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    out.flush().await?;
    out.get_ref().sync_all().await?;
    drop(out);
    if !job.change(State::Running, State::Finishing) {
        return Err(io::ErrorKind::Interrupted.into());
    }
    #[cfg(windows)]
    {
        // Preserve the Windows Internet zone mark without writing URL tokens to disk.
        let mut zone = tmp.path().as_os_str().to_owned();
        zone.push(":Zone.Identifier");
        std::fs::write(zone, b"[ZoneTransfer]\r\nZoneId=3\r\n")?;
    }
    persist(tmp, dir, &job.name())
}

fn persist(mut tmp: tempfile::NamedTempFile, dir: &Path, name: &str) -> io::Result<String> {
    let path = Path::new(name);
    let stem = path
        .file_stem()
        .and_then(|n| n.to_str())
        .unwrap_or("download");
    let extension = path
        .extension()
        .and_then(|n| n.to_str())
        .map(|n| format!(".{n}"))
        .unwrap_or_default();
    for i in 0..1000 {
        let candidate = if i == 0 {
            name.to_owned()
        } else {
            format!("{stem} ({i}){extension}")
        };
        match tmp.persist_noclobber(dir.join(&candidate)) {
            Ok(_) => return Ok(candidate),
            Err(e) if e.error.kind() == io::ErrorKind::AlreadyExists => tmp = e.file,
            Err(e) => return Err(e.error),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}
