//! Loopback HTTP server for the player. Real HTTP with Range requests is the fastest way to get a
//! multi-GB file into the webview's decoder (and the only way on Linux, where GStreamer cannot read
//! Tauri's `asset://` scheme). It also serves the live preview: `GET /<token>/live/<id>?t=<s>`
//! runs ffmpeg and streams fragmented MP4 until the client goes away or a newer stream starts.
//! Bound to 127.0.0.1 on a random port; every URL carries a random token and only files
//! registered by the app are served.

use std::collections::HashMap;
use std::io::SeekFrom;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt, BufReader};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

use crate::probe::Probe;
use crate::{preview, proc};

/// Parse a single `Range: bytes=…` header against a body of `len` bytes (from beam).
/// Returns the inclusive (start, end), `Err(())` when unsatisfiable, `Ok(None)` when absent
/// or not a form we serve (multiple ranges -> whole body).
#[allow(clippy::result_unit_err)]
pub fn parse_range(header: Option<&str>, len: u64) -> Result<Option<(u64, u64)>, ()> {
    let Some(h) = header else { return Ok(None) };
    let Some(spec) = h.trim().strip_prefix("bytes=") else { return Ok(None) };
    if spec.contains(',') {
        return Ok(None);
    }
    let (a, b) = spec.split_once('-').ok_or(())?;
    let (a, b) = (a.trim(), b.trim());
    let range = if a.is_empty() {
        let n: u64 = b.parse().map_err(|_| ())?;
        if n == 0 || len == 0 {
            return Err(());
        }
        (len.saturating_sub(n), len - 1)
    } else {
        let start: u64 = a.parse().map_err(|_| ())?;
        let end = if b.is_empty() { len.saturating_sub(1) } else { b.parse::<u64>().map_err(|_| ())?.min(len.saturating_sub(1)) };
        if start >= len || end < start {
            return Err(());
        }
        (start, end)
    };
    Ok(Some(range))
}

pub fn mime_for(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref() {
        Some("mp4" | "m4v") => "video/mp4",
        Some("webm") => "video/webm",
        Some("mkv") => "video/x-matroska",
        Some("mov") => "video/quicktime",
        Some("ts" | "mts" | "m2ts") => "video/mp2t",
        Some("avi") => "video/x-msvideo",
        Some("flv") => "video/x-flv",
        Some("wmv") => "video/x-ms-wmv",
        Some("ogv") => "video/ogg",
        Some("mpg" | "mpeg") => "video/mpeg",
        Some("3gp") => "video/3gpp",
        _ => "application/octet-stream",
    }
}

/// Counts a running ffmpeg for as long as it is alive.
struct Active<'a>(&'a AtomicUsize);

impl<'a> Active<'a> {
    fn new(n: &'a AtomicUsize) -> Self {
        n.fetch_add(1, Ordering::SeqCst);
        Active(n)
    }
}

impl Drop for Active<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Resolves when the client closes its end of the connection.
async fn until_closed(r: &mut BufReader<OwnedReadHalf>) {
    let mut sink = [0u8; 256];
    while matches!(r.read(&mut sink).await, Ok(n) if n > 0) {}
}

fn random_token() -> String {
    use std::hash::BuildHasher;
    let a = std::collections::hash_map::RandomState::new().hash_one(std::time::SystemTime::now());
    let b = std::collections::hash_map::RandomState::new().hash_one(std::process::id());
    format!("{a:016x}{b:016x}")
}

#[derive(Clone)]
pub struct LiveSource {
    pub ffmpeg: PathBuf,
    pub input: PathBuf,
    pub probe: Probe,
    /// Encoders to try, in order (`preview::live_encoders`).
    pub encoders: Vec<String>,
}

#[derive(Clone)]
pub struct MediaServer {
    port: u16,
    token: Arc<str>,
    files: Arc<Mutex<HashMap<String, PathBuf>>>,
    live: Arc<Mutex<HashMap<String, LiveSource>>>,
    /// Cancels the stream that is running now when a newer one starts.
    live_cancel: Arc<Mutex<Option<watch::Sender<bool>>>>,
    live_active: Arc<AtomicUsize>,
}

impl MediaServer {
    pub async fn start() -> std::io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let port = listener.local_addr()?.port();
        let server = MediaServer { port, token: random_token().into(), files: Arc::default(), live: Arc::default(), live_cancel: Arc::default(), live_active: Arc::default() };
        let s = server.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let s = s.clone();
                tokio::spawn(async move {
                    let _ = s.serve(stream).await;
                });
            }
        });
        Ok(server)
    }

    /// URL for `path`, registering it.
    pub fn url_for(&self, path: &Path) -> String {
        let id = format!("{:016x}", crate::library::fnv(path.as_os_str().as_encoded_bytes().iter().copied()));
        if let Ok(mut f) = self.files.lock() {
            f.insert(id.clone(), path.to_path_buf());
        }
        format!("http://127.0.0.1:{}/{}/{id}", self.port, self.token)
    }

    /// Base URL of a live stream for `src`; the player appends `?t=<seconds>`.
    pub fn live_url(&self, src: LiveSource) -> String {
        let id = format!("{:016x}", crate::library::fnv(src.input.as_os_str().as_encoded_bytes().iter().copied()));
        if let Ok(mut l) = self.live.lock() {
            l.insert(id.clone(), src);
        }
        format!("http://127.0.0.1:{}/{}/live/{id}", self.port, self.token)
    }

    /// ffmpeg processes serving a stream right now.
    #[cfg(test)]
    pub fn live_active(&self) -> usize {
        self.live_active.load(Ordering::SeqCst)
    }

    fn lookup(&self, target: &str) -> Option<PathBuf> {
        let mut parts = target.trim_start_matches('/').split('/');
        let (token, id) = (parts.next()?, parts.next()?);
        if token != &*self.token {
            return None;
        }
        self.files.lock().ok()?.get(id.split('?').next().unwrap_or(id)).cloned()
    }

    /// `/<token>/live/<id>?t=<seconds>` -> the source and start time.
    fn lookup_live(&self, target: &str) -> Option<(LiveSource, f64)> {
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let mut parts = path.trim_start_matches('/').split('/');
        let (token, kind, id) = (parts.next()?, parts.next()?, parts.next()?);
        if token != &*self.token || kind != "live" {
            return None;
        }
        let start = query.split('&').find_map(|kv| kv.strip_prefix("t=")).and_then(|v| v.parse::<f64>().ok()).filter(|t| t.is_finite()).unwrap_or(0.0);
        Some((self.live.lock().ok()?.get(id).cloned()?, start.max(0.0)))
    }

    /// Run ffmpeg for one live request and pipe its fragmented MP4 to the client. Ends (and kills
    /// ffmpeg) when the client disconnects or a newer stream replaces this one. Encoders are tried
    /// in order while ffmpeg fails before producing anything.
    async fn serve_live(&self, r: &mut BufReader<OwnedReadHalf>, w: &mut OwnedWriteHalf, src: LiveSource, start: f64, head_only: bool) -> std::io::Result<()> {
        const HEAD: &str = "HTTP/1.1 200 OK\r\nContent-Type: video/mp4\r\nCache-Control: no-store\r\nAccept-Ranges: none\r\nConnection: close\r\n\r\n";
        if head_only {
            return w.write_all(HEAD.as_bytes()).await;
        }
        let (tx, mut cancel) = watch::channel(false);
        if let Some(old) = self.live_cancel.lock().unwrap_or_else(|e| e.into_inner()).replace(tx) {
            let _ = old.send(true);
        }
        let mut closed = std::pin::pin!(until_closed(r));
        let mut last_err = String::from("ffmpeg could not start");
        let mut buf = vec![0u8; 64 * 1024];
        for encoder in &src.encoders {
            let args = preview::live_args(&src.probe, encoder, &src.input, start);
            let Ok(mut child) = proc::command(&src.ffmpeg).args(&args).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() else { continue };
            let _active = Active::new(&self.live_active);
            let (Some(mut out), Some(err)) = (child.stdout.take(), child.stderr.take()) else { continue };
            let stderr = tokio::spawn(async move {
                let mut s = String::new();
                let _ = err.take(16 * 1024).read_to_string(&mut s).await;
                s
            });
            let mut sent = false;
            let gone = loop {
                let n = tokio::select! {
                    n = out.read(&mut buf) => n.unwrap_or(0),
                    _ = &mut closed => break true,
                    _ = proc::cancelled(&mut cancel) => break true,
                };
                if n == 0 {
                    break false;
                }
                let mut chunk = Vec::with_capacity(n + HEAD.len());
                if !sent {
                    chunk.extend_from_slice(HEAD.as_bytes());
                    sent = true;
                }
                chunk.extend_from_slice(&buf[..n]);
                let written = tokio::select! {
                    r = w.write_all(&chunk) => r.is_ok(),
                    _ = &mut closed => false,
                    _ = proc::cancelled(&mut cancel) => false,
                };
                if !written {
                    break true;
                }
            };
            let _ = child.kill().await;
            if gone || sent {
                return Ok(());
            }
            last_err = stderr.await.unwrap_or_default().trim().to_string();
        }
        let msg = format!("HTTP/1.1 500 Internal Server Error\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{last_err}", last_err.len());
        w.write_all(msg.as_bytes()).await
    }

    async fn serve(&self, stream: TcpStream) -> std::io::Result<()> {
        let (r, mut w) = stream.into_split();
        let mut r = BufReader::new(r);
        loop {
            // Read one request head (bounded).
            let mut head = Vec::with_capacity(1024);
            loop {
                let mut byte = [0u8; 1];
                if r.read(&mut byte).await? == 0 {
                    return Ok(());
                }
                head.push(byte[0]);
                if head.ends_with(b"\r\n\r\n") {
                    break;
                }
                if head.len() > 16 * 1024 {
                    return Ok(());
                }
            }
            let text = String::from_utf8_lossy(&head);
            let mut lines = text.split("\r\n");
            let mut req = lines.next().unwrap_or("").split_whitespace();
            let (method, target) = (req.next().unwrap_or(""), req.next().unwrap_or(""));
            let mut range = None;
            let mut close = false;
            for l in lines {
                if let Some((k, v)) = l.split_once(':') {
                    if k.eq_ignore_ascii_case("range") {
                        range = Some(v.trim().to_string());
                    } else if k.eq_ignore_ascii_case("connection") && v.trim().eq_ignore_ascii_case("close") {
                        close = true;
                    }
                }
            }
            if let ("GET" | "HEAD", Some((src, start))) = (method, self.lookup_live(target)) {
                return self.serve_live(&mut r, &mut w, src, start, method == "HEAD").await;
            }
            let file = match (method, self.lookup(target)) {
                ("GET" | "HEAD", Some(p)) => tokio::fs::File::open(&p).await.ok().map(|f| (f, p)),
                _ => None,
            };
            let Some((mut file, path)) = file else {
                w.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await?;
                return Ok(());
            };
            let len = file.metadata().await?.len();
            let (status, start, end) = match parse_range(range.as_deref(), len) {
                Ok(Some((a, b))) => ("206 Partial Content", a, b),
                Ok(None) => ("200 OK", 0, len.saturating_sub(1)),
                Err(()) => {
                    let msg = format!("HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{len}\r\nContent-Length: 0\r\n\r\n");
                    w.write_all(msg.as_bytes()).await?;
                    if close {
                        return Ok(());
                    }
                    continue;
                }
            };
            let body_len = if len == 0 { 0 } else { end - start + 1 };
            let mut h = format!(
                "HTTP/1.1 {status}\r\nContent-Type: {}\r\nContent-Length: {body_len}\r\nAccept-Ranges: bytes\r\nCache-Control: no-cache\r\n",
                mime_for(&path)
            );
            if status.starts_with("206") {
                h.push_str(&format!("Content-Range: bytes {start}-{end}/{len}\r\n"));
            }
            h.push_str(if close { "Connection: close\r\n\r\n" } else { "Connection: keep-alive\r\n\r\n" });
            w.write_all(h.as_bytes()).await?;
            if method == "GET" && body_len > 0 {
                file.seek(SeekFrom::Start(start)).await?;
                // Large reads: a 160 Mbit/s recording is ~20 MB/s.
                let mut body = BufReader::with_capacity(512 * 1024, file.take(body_len));
                tokio::io::copy_buf(&mut body, &mut w).await?;
            }
            w.flush().await?;
            if close {
                return Ok(());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges() {
        assert_eq!(parse_range(Some("bytes=0-9"), 100), Ok(Some((0, 9))));
        assert_eq!(parse_range(Some("bytes=90-"), 100), Ok(Some((90, 99))));
        assert_eq!(parse_range(Some("bytes=-10"), 100), Ok(Some((90, 99))));
        assert_eq!(parse_range(Some("bytes=50-1000"), 100), Ok(Some((50, 99))));
        assert_eq!(parse_range(Some("bytes=100-"), 100), Err(()));
        assert_eq!(parse_range(Some("bytes=5-2"), 100), Err(()));
        assert_eq!(parse_range(Some("bytes=0-1,4-5"), 100), Ok(None));
        assert_eq!(parse_range(None, 100), Ok(None));
        assert_eq!(mime_for(Path::new("a.MKV")), "video/x-matroska");
        for (name, mime) in [("a.mp4", "video/mp4"), ("a.m4v", "video/mp4"), ("a.webm", "video/webm"), ("a.mov", "video/quicktime"), ("a.ts", "video/mp2t"), ("a.m2ts", "video/mp2t"), ("a.avi", "video/x-msvideo"), ("a.flv", "video/x-flv"), ("a.wmv", "video/x-ms-wmv"), ("a.xyz", "application/octet-stream")] {
            assert_eq!(mime_for(Path::new(name)), mime, "{name}");
        }
    }

    async fn request(port: u16, raw: &str) -> (String, Vec<u8>) {
        let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        s.write_all(raw.as_bytes()).await.unwrap();
        let mut buf = Vec::new();
        s.read_to_end(&mut buf).await.unwrap();
        let split = buf.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
        (String::from_utf8_lossy(&buf[..split]).into_owned(), buf[split..].to_vec())
    }

    #[tokio::test]
    async fn serves_ranges_only_for_registered_files_with_token() {
        let dir = crate::testutil::temp_dir("media");
        let file = dir.join("clip ü.mp4");
        std::fs::write(&file, (0u8..100).collect::<Vec<_>>()).unwrap();
        let server = MediaServer::start().await.unwrap();
        let url = server.url_for(&file);
        let path = url.split_once(&format!(":{}", server.port)).unwrap().1.to_string();

        let (h, body) = request(server.port, &format!("GET {path} HTTP/1.1\r\nRange: bytes=10-19\r\nConnection: close\r\n\r\n")).await;
        assert!(h.starts_with("HTTP/1.1 206") && h.contains("Content-Range: bytes 10-19/100") && h.contains("video/mp4"), "{h}");
        assert_eq!(body, (10u8..20).collect::<Vec<_>>());

        let (h, body) = request(server.port, &format!("GET {path} HTTP/1.1\r\nConnection: close\r\n\r\n")).await;
        assert!(h.starts_with("HTTP/1.1 200") && h.contains("Content-Length: 100"));
        assert_eq!(body.len(), 100);

        let (h, _) = request(server.port, &format!("GET {path} HTTP/1.1\r\nRange: bytes=200-\r\nConnection: close\r\n\r\n")).await;
        assert!(h.starts_with("HTTP/1.1 416"), "{h}");

        // Keep-alive: two requests on one connection.
        let mut s = TcpStream::connect(("127.0.0.1", server.port)).await.unwrap();
        let two = format!("HEAD {path} HTTP/1.1\r\n\r\nGET {path} HTTP/1.1\r\nRange: bytes=-2\r\nConnection: close\r\n\r\n");
        s.write_all(two.as_bytes()).await.unwrap();
        let mut buf = Vec::new();
        s.read_to_end(&mut buf).await.unwrap();
        let text = String::from_utf8_lossy(&buf);
        assert_eq!(text.matches("HTTP/1.1 ").count(), 2);
        assert!(buf.ends_with(&[98, 99]));

        let wrong_token = path.replacen(&*server.token, "0000", 1);
        let (h, _) = request(server.port, &format!("GET {wrong_token} HTTP/1.1\r\n\r\n")).await;
        assert!(h.starts_with("HTTP/1.1 404"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn mkv_type_head_and_a_file_that_is_still_growing() {
        let dir = crate::testutil::temp_dir("media-grow");
        let file = dir.join("OBS recording.mkv");
        std::fs::write(&file, vec![1u8; 1000]).unwrap();
        let server = MediaServer::start().await.unwrap();
        let path = server.url_for(&file).split_once(&format!(":{}", server.port)).unwrap().1.to_string();

        let (h, body) = request(server.port, &format!("HEAD {path} HTTP/1.1\r\nConnection: close\r\n\r\n")).await;
        assert!(h.contains("Content-Type: video/x-matroska") && h.contains("Content-Length: 1000") && body.is_empty(), "{h}");
        // The recorder appends: the next request sees the new length, open-ended ranges reach the end.
        let mut f = std::fs::OpenOptions::new().append(true).open(&file).unwrap();
        std::io::Write::write_all(&mut f, &[2u8; 500]).unwrap();
        let (h, body) = request(server.port, &format!("GET {path} HTTP/1.1\r\nRange: bytes=900-\r\nConnection: close\r\n\r\n")).await;
        assert!(h.starts_with("HTTP/1.1 206") && h.contains("Content-Range: bytes 900-1499/1500"), "{h}");
        assert_eq!(body.len(), 600);
        assert_eq!(body[100], 2);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
