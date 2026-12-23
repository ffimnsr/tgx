//! Local loopback HTTP range server and shared progressive buffer for
//! GStreamer playback. GStreamer's HTTP source blocks on missing byte ranges
//! while the runtime fetches Telegram `upload.getFile` chunks, mirroring
//! tdesktop's streaming reader instead of reading sparse holes from disk.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use tgx_core::api::raw_tl_stream::MEDIA_STREAM_CHUNK_SIZE;

use super::stream::ProgressiveMediaBuffer;

pub enum BlockingRead {
    Data(Vec<u8>),
    Eof,
    Cancelled,
}

/// Thread-safe wrapper around [`ProgressiveMediaBuffer`] with a condvar used
/// to wake blocked HTTP readers when chunks arrive or the stream is cancelled.
pub struct SharedMediaStream {
    buffer: Mutex<ProgressiveMediaBuffer>,
    wake: Condvar,
    cancelled: AtomicBool,
}

impl SharedMediaStream {
    pub fn new(buffer: ProgressiveMediaBuffer) -> Arc<Self> {
        Arc::new(Self {
            buffer: Mutex::new(buffer),
            wake: Condvar::new(),
            cancelled: AtomicBool::new(false),
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, ProgressiveMediaBuffer> {
        self.buffer
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    pub fn ingest_chunk(&self, offset: u64, bytes: Vec<u8>, total_size: Option<u64>, eof: bool) {
        self.lock().ingest_chunk(offset, bytes, total_size, eof);
        self.wake.notify_all();
    }

    pub fn take_requests(&self) -> Vec<u64> {
        self.lock().take_fetch_requests()
    }

    pub fn seek_requests(&self, offset: u64) -> Vec<u64> {
        let requests = {
            let mut guard = self.lock();
            let _ = guard.seek(offset);
            guard.take_fetch_requests()
        };
        self.wake.notify_all();
        requests
    }

    pub fn buffered_ratio(&self) -> f32 {
        self.lock().buffered_ratio()
    }

    pub fn total_size(&self) -> Option<u64> {
        self.lock().total_size
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.lock().cancel();
        self.wake.notify_all();
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    pub fn read_blocking(&self, offset: u64, max_len: usize) -> BlockingRead {
        loop {
            if self.is_cancelled() {
                return BlockingRead::Cancelled;
            }
            let mut guard = self.lock();
            if guard.cancelled {
                return BlockingRead::Cancelled;
            }
            match guard.read_at(offset, max_len) {
                super::stream::StreamRead::Ready(bytes) if !bytes.is_empty() => {
                    return BlockingRead::Data(bytes);
                }
                super::stream::StreamRead::Ready(_) | super::stream::StreamRead::Eof => {
                    return BlockingRead::Eof
                }
                super::stream::StreamRead::Cancelled => return BlockingRead::Cancelled,
                super::stream::StreamRead::NeedChunks(_) => {
                    let (next, _) = self
                        .wake
                        .wait_timeout(guard, Duration::from_millis(250))
                        .unwrap_or_else(|error| error.into_inner());
                    drop(next);
                }
            }
        }
    }

    fn wait_for_total(&self) -> Option<u64> {
        loop {
            if self.is_cancelled() {
                return None;
            }
            let guard = self.lock();
            if let Some(total) = guard.total_size.filter(|total| *total > 0) {
                return Some(total);
            }
            if let Some(eof) = guard.eof_offset.filter(|eof| *eof > 0) {
                if guard.is_fully_buffered() {
                    return Some(eof);
                }
            }
            let (next, _) = self
                .wake
                .wait_timeout(guard, Duration::from_millis(250))
                .unwrap_or_else(|error| error.into_inner());
            drop(next);
        }
    }
}

/// Loopback HTTP server serving the shared stream with byte-range support.
pub struct StreamServer {
    addr: SocketAddr,
    cancelled: Arc<AtomicBool>,
    stream: Arc<SharedMediaStream>,
    accept: Option<JoinHandle<()>>,
}

impl StreamServer {
    pub fn start(stream: Arc<SharedMediaStream>) -> Result<Self, String> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .map_err(|error| format!("stream server bind failed: {error}"))?;
        let addr = listener
            .local_addr()
            .map_err(|error| format!("stream server address failed: {error}"))?;
        let cancelled = Arc::new(AtomicBool::new(false));
        let accept_cancelled = Arc::clone(&cancelled);
        let accept_stream = Arc::clone(&stream);
        let accept = thread::Builder::new()
            .name("tgx-stream-http".into())
            .spawn(move || accept_loop(listener, accept_stream, accept_cancelled))
            .map_err(|error| format!("stream server thread failed: {error}"))?;
        Ok(Self {
            addr,
            cancelled,
            stream,
            accept: Some(accept),
        })
    }

    pub fn url(&self) -> String {
        format!("http://{}/stream", self.addr)
    }
}

impl Drop for StreamServer {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.stream.cancel();
        let _ = TcpStream::connect(self.addr);
        if let Some(accept) = self.accept.take() {
            let _ = accept.join();
        }
    }
}

fn accept_loop(listener: TcpListener, stream: Arc<SharedMediaStream>, cancelled: Arc<AtomicBool>) {
    while !cancelled.load(Ordering::SeqCst) {
        let Ok((socket, _)) = listener.accept() else {
            if cancelled.load(Ordering::SeqCst) {
                break;
            }
            continue;
        };
        if cancelled.load(Ordering::SeqCst) {
            break;
        }
        let stream = Arc::clone(&stream);
        let _ = thread::Builder::new()
            .name("tgx-stream-conn".into())
            .spawn(move || handle_connection(socket, stream));
    }
}

fn handle_connection(mut socket: TcpStream, stream: Arc<SharedMediaStream>) {
    let _ = socket.set_nodelay(true);
    let _ = socket.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = socket.set_write_timeout(Some(Duration::from_secs(8)));
    let Some(request) = read_request(&mut socket) else {
        return;
    };
    if request.method != "GET" && request.method != "HEAD" {
        let _ = socket.write_all(
            b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
        return;
    }
    serve_request(&mut socket, &request, &stream);
}

struct Request {
    method: String,
    head_only: bool,
    range: Option<(Option<u64>, Option<u64>)>,
}

fn read_request(socket: &mut TcpStream) -> Option<Request> {
    let mut raw = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    while raw.len() < 16 * 1024 {
        let read = socket.read(&mut chunk).ok()?;
        if read == 0 {
            return None;
        }
        raw.extend_from_slice(&chunk[..read]);
        if raw.windows(4).any(|window| window == b"\r\n\r\n") {
            break;
        }
    }
    let text = String::from_utf8_lossy(&raw);
    let mut lines = text.lines();
    let mut start = lines.next()?.split_whitespace();
    let method = start.next()?.to_string();
    let _target = start.next()?;
    let head_only = method == "HEAD";
    let mut range = None;
    for line in lines {
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("range") {
                range = parse_range(value);
            }
        }
    }
    Some(Request {
        method,
        head_only,
        range,
    })
}

fn parse_range(value: &str) -> Option<(Option<u64>, Option<u64>)> {
    let spec = value.trim().strip_prefix("bytes=")?;
    let first = spec.split(',').next()?.trim();
    let (start, end) = first.split_once('-')?;
    let start = if start.trim().is_empty() {
        None
    } else {
        Some(start.trim().parse().ok()?)
    };
    let end = if end.trim().is_empty() {
        None
    } else {
        Some(end.trim().parse().ok()?)
    };
    Some((start, end))
}

fn serve_request(socket: &mut TcpStream, request: &Request, stream: &SharedMediaStream) {
    let Some(total) = stream.wait_for_total() else {
        stream_unknown_length(socket, request, stream);
        return;
    };
    let (start, end, status, range_header) = match request.range {
        Some((Some(start), end)) => {
            if start >= total {
                let response = format!(
                    "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{total}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                let _ = socket.write_all(response.as_bytes());
                return;
            }
            let end = end.unwrap_or(total - 1).min(total - 1);
            if end < start {
                let response = format!(
                    "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{total}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                let _ = socket.write_all(response.as_bytes());
                return;
            }
            (
                start,
                end,
                "206 Partial Content",
                Some(format!("Content-Range: bytes {start}-{end}/{total}\r\n")),
            )
        }
        Some((None, suffix)) => {
            let suffix = suffix.unwrap_or(0);
            let start = total.saturating_sub(suffix);
            if suffix == 0 || start >= total {
                let response = format!(
                    "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{total}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                let _ = socket.write_all(response.as_bytes());
                return;
            }
            let end = total - 1;
            (
                start,
                end,
                "206 Partial Content",
                Some(format!("Content-Range: bytes {start}-{end}/{total}\r\n")),
            )
        }
        None => (0, total.saturating_sub(1), "200 OK", None),
    };
    let length = end.saturating_sub(start) + 1;
    if start >= total || length == 0 {
        let response = format!(
            "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{total}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
        let _ = socket.write_all(response.as_bytes());
        return;
    }
    let mut headers = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/octet-stream\r\nAccept-Ranges: bytes\r\nContent-Length: {length}\r\n"
    );
    if let Some(range_header) = range_header {
        headers.push_str(&range_header);
    }
    headers.push_str("Connection: close\r\n\r\n");
    if socket.write_all(headers.as_bytes()).is_err() {
        return;
    }
    if request.head_only {
        let _ = socket.flush();
        return;
    }
    let mut position = start;
    while position <= end && !stream.is_cancelled() {
        let want = ((end - position + 1) as usize).min(MEDIA_STREAM_CHUNK_SIZE);
        match stream.read_blocking(position, want) {
            BlockingRead::Data(bytes) => {
                let take = bytes.len().min((end - position + 1) as usize);
                if take == 0 || socket.write_all(&bytes[..take]).is_err() {
                    break;
                }
                position += take as u64;
            }
            BlockingRead::Eof | BlockingRead::Cancelled => break,
        }
    }
    let _ = socket.flush();
}

fn stream_unknown_length(socket: &mut TcpStream, request: &Request, stream: &SharedMediaStream) {
    let start = match request.range {
        Some((Some(start), _)) => start,
        _ => 0,
    };
    let headers = "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n";
    if socket.write_all(headers.as_bytes()).is_err() {
        return;
    }
    if request.head_only {
        let _ = socket.flush();
        return;
    }
    let mut position = start;
    while !stream.is_cancelled() {
        match stream.read_blocking(position, MEDIA_STREAM_CHUNK_SIZE) {
            BlockingRead::Data(bytes) => {
                if bytes.is_empty() || socket.write_all(&bytes).is_err() {
                    break;
                }
                position += bytes.len() as u64;
            }
            BlockingRead::Eof | BlockingRead::Cancelled => break,
        }
    }
    let _ = socket.flush();
}

#[cfg(test)]
mod tests {
    use super::*;
    use tgx_core::model::{MessageId, PeerId};

    #[test]
    fn serves_byte_ranges_from_shared_buffer() {
        let chunk = 4096usize;
        let total = (chunk * 2) as u64;
        let buffer = ProgressiveMediaBuffer::new(PeerId(1), MessageId(2), Some(total))
            .with_chunk_size(chunk);
        let stream = SharedMediaStream::new(buffer);
        stream.ingest_chunk(0, vec![0xAA; chunk], Some(total), false);
        stream.ingest_chunk(chunk as u64, vec![0xBB; chunk], Some(total), true);
        let server = StreamServer::start(Arc::clone(&stream)).unwrap();
        let addr = server.url();
        let addr = addr
            .strip_prefix("http://")
            .and_then(|rest| rest.split('/').next())
            .unwrap();
        let mut socket = TcpStream::connect(addr).unwrap();
        socket
            .write_all(b"GET /stream HTTP/1.1\r\nHost: localhost\r\nRange: bytes=100-4195\r\n\r\n")
            .unwrap();
        let mut response = Vec::new();
        socket.read_to_end(&mut response).unwrap();
        let header_end = response
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .unwrap();
        let headers = String::from_utf8_lossy(&response[..header_end]);
        assert!(headers.starts_with("HTTP/1.1 206 Partial Content"));
        assert!(headers.contains("Content-Range: bytes 100-4195/8192"));
        assert!(headers.contains("Content-Length: 4096"));
        let body = &response[header_end + 4..];
        assert_eq!(body.len(), 4096);
        assert!(body[..chunk - 100].iter().all(|byte| *byte == 0xAA));
        assert!(body[chunk - 100..].iter().all(|byte| *byte == 0xBB));
    }

    #[test]
    fn blocks_range_read_until_requested_chunk_arrives() {
        use std::time::{Duration, Instant};

        let chunk = 4096usize;
        let total = (chunk * 20) as u64;
        let buffer = ProgressiveMediaBuffer::new(PeerId(1), MessageId(2), Some(total))
            .with_chunk_size(chunk);
        let stream = SharedMediaStream::new(buffer);
        let server = StreamServer::start(Arc::clone(&stream)).unwrap();
        let addr = server
            .url()
            .strip_prefix("http://")
            .and_then(|rest| rest.split('/').next())
            .unwrap()
            .to_string();
        let target_offset = (chunk * 15) as u64;
        let mut socket = TcpStream::connect(&addr).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let range = format!(
            "GET /stream HTTP/1.1\r\nHost: localhost\r\nRange: bytes={target_offset}-{}\r\n\r\n",
            target_offset + chunk as u64 - 1
        );
        socket.write_all(range.as_bytes()).unwrap();

        let deadline = Instant::now() + Duration::from_secs(3);
        let mut requested = Vec::new();
        while Instant::now() < deadline {
            requested = stream.take_requests();
            if requested.contains(&target_offset) {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        assert!(
            requested.contains(&target_offset),
            "range request should fetch chunk at {target_offset}, got {requested:?}"
        );
        stream.ingest_chunk(target_offset, vec![0xCC; chunk], Some(total), false);

        let mut response = Vec::new();
        socket.read_to_end(&mut response).unwrap();
        let header_end = response
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .unwrap();
        let headers = String::from_utf8_lossy(&response[..header_end]);
        assert!(headers.starts_with("HTTP/1.1 206 Partial Content"));
        assert!(headers.contains(&format!(
            "Content-Range: bytes {target_offset}-{}/{total}",
            target_offset + chunk as u64 - 1
        )));
        let body = &response[header_end + 4..];
        assert_eq!(body.len(), chunk);
        assert!(body.iter().all(|byte| *byte == 0xCC));
    }
}
