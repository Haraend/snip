//! Loopback HTTP server for video on Linux. WebKitGTK hands media to GStreamer, which cannot read
//! Tauri's custom `asset://` scheme reliably; plain HTTP with Range requests works. Bound to
//! 127.0.0.1 on a random port; every URL carries a random token and only files registered by the
//! app are served.

use std::collections::HashMap;
use std::io::SeekFrom;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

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

fn random_token() -> String {
    use std::hash::BuildHasher;
    let a = std::collections::hash_map::RandomState::new().hash_one(std::time::SystemTime::now());
    let b = std::collections::hash_map::RandomState::new().hash_one(std::process::id());
    format!("{a:016x}{b:016x}")
}

#[derive(Clone)]
pub struct MediaServer {
    port: u16,
    token: Arc<str>,
    files: Arc<Mutex<HashMap<String, PathBuf>>>,
}

impl MediaServer {
    pub async fn start() -> std::io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let port = listener.local_addr()?.port();
        let server = MediaServer { port, token: random_token().into(), files: Arc::default() };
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

    fn lookup(&self, target: &str) -> Option<PathBuf> {
        let mut parts = target.trim_start_matches('/').split('/');
        let (token, id) = (parts.next()?, parts.next()?);
        if token != &*self.token {
            return None;
        }
        self.files.lock().ok()?.get(id.split('?').next().unwrap_or(id)).cloned()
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
                let mut body = file.take(body_len);
                tokio::io::copy(&mut body, &mut w).await?;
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
}
