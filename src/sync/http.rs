//! Servidor HTTP/1.1 mínimo, só para o celular na rede local: uma requisição por
//! conexão, arquivos em blocos e `Range` para retomar downloads.

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::time::Duration;

const MAX_HEAD: usize = 16 * 1024;
const MAX_BODY: usize = 8 * 1024 * 1024;
const CHUNK: usize = 64 * 1024;
/// Quem conecta e fica mudo não pode segurar uma thread para sempre.
const TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, Default, PartialEq)]
pub struct Request {
    pub method: String,
    pub path: String,
    /// Nomes em minúsculas.
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
}

impl Request {
    pub fn header(&self, name: &str) -> &str {
        self.headers.get(name).map_or("", |s| s.as_str())
    }
}

pub enum Body {
    Bytes(Vec<u8>),
    File(PathBuf),
}

pub struct Response {
    pub status: u16,
    pub content_type: &'static str,
    pub headers: Vec<(&'static str, String)>,
    pub body: Body,
}

impl Response {
    pub fn json(v: &serde_json::Value) -> Self {
        Response {
            status: 200,
            content_type: "application/json",
            headers: Vec::new(),
            body: Body::Bytes(v.to_string().into_bytes()),
        }
    }

    pub fn error(status: u16, code: &str) -> Self {
        Response { status, ..Self::json(&serde_json::json!({ "error": code })) }
    }

    pub fn file(path: PathBuf, content_type: &'static str) -> Self {
        Response { status: 200, content_type, headers: Vec::new(), body: Body::File(path) }
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        206 => "Partial Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        413 => "Payload Too Large",
        416 => "Range Not Satisfiable",
        503 => "Service Unavailable",
        _ => "Internal Server Error",
    }
}

/// Atende uma conexão do começo ao fim.
pub fn serve(mut stream: TcpStream, handler: impl FnOnce(&Request) -> Response) {
    stream.set_read_timeout(Some(TIMEOUT)).ok();
    stream.set_write_timeout(Some(TIMEOUT)).ok();
    let (request, response) = match read_request(&mut stream) {
        Ok(r) => {
            let response = handler(&r);
            (r, response)
        }
        Err(status) => {
            let code = if status == 413 { "too_large" } else { "bad_request" };
            (Request::default(), Response::error(status, code))
        }
    };
    send(&mut stream, &request, response).ok();
    stream.shutdown(std::net::Shutdown::Write).ok();
    // Fechar com dados por ler faz o sistema mandar RST, que pode apagar a
    // resposta antes de o celular ler.
    let mut rest = [0u8; 1024];
    stream.set_read_timeout(Some(Duration::from_millis(300))).ok();
    for _ in 0..64 {
        if !matches!(stream.read(&mut rest), Ok(n) if n > 0) {
            break;
        }
    }
}

fn read_request(stream: &mut impl Read) -> Result<Request, u16> {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 4096];
    let head_end = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
        if buf.len() > MAX_HEAD {
            return Err(400);
        }
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return Err(400),
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    };
    let mut request = parse_head(&buf[..head_end]).ok_or(400u16)?;
    let length: usize = match request.header("content-length") {
        "" => 0,
        n => n.parse().map_err(|_| 400u16)?,
    };
    if length > MAX_BODY {
        return Err(413);
    }
    request.body = buf.split_off(head_end + 4);
    while request.body.len() < length {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return Err(400),
            Ok(n) => request.body.extend_from_slice(&chunk[..n]),
        }
    }
    request.body.truncate(length);
    Ok(request)
}

fn parse_head(head: &[u8]) -> Option<Request> {
    let text = String::from_utf8_lossy(head);
    let mut lines = text.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let method = first.next().filter(|m| !m.is_empty())?.to_ascii_uppercase();
    let target = first.next().filter(|t| t.starts_with('/'))?;
    let headers = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
        .collect();
    let path = target.split('?').next().unwrap_or("/").to_string();
    Some(Request { method, path, headers, body: Vec::new() })
}

/// `bytes=a-b`, `bytes=a-` ou `bytes=-n`. `None` quando não dá para atender.
fn parse_range(value: &str, size: u64) -> Option<(u64, u64)> {
    let (from, to) = value.trim().strip_prefix("bytes=")?.split_once('-')?;
    let last = size.checked_sub(1)?;
    let (start, end) = match (from.trim(), to.trim()) {
        ("", n) => (size.saturating_sub(n.parse::<u64>().ok().filter(|n| *n > 0)?), last),
        (a, "") => (a.parse().ok()?, last),
        (a, b) => (a.parse().ok()?, b.parse::<u64>().ok()?.min(last)),
    };
    (start <= end && start < size).then_some((start, end))
}

fn send(out: &mut impl Write, request: &Request, mut r: Response) -> std::io::Result<()> {
    let mut file = None;
    let mut length = 0;
    if let Body::File(path) = &r.body {
        match std::fs::File::open(path).and_then(|f| Ok((f.metadata()?.len(), f))) {
            Err(_) => r = Response::error(404, "not_found"),
            Ok((size, mut f)) => {
                length = size;
                let range = request.header("range");
                if !range.is_empty() {
                    match parse_range(range, size) {
                        Some((a, b)) => {
                            f.seek(SeekFrom::Start(a))?;
                            length = b - a + 1;
                            r.status = 206;
                            r.headers.push(("Content-Range", format!("bytes {a}-{b}/{size}")));
                        }
                        None => {
                            r = Response::error(416, "bad_range");
                            r.headers.push(("Content-Range", format!("bytes */{size}")));
                        }
                    }
                }
                if r.status != 416 {
                    r.headers.push(("Accept-Ranges", "bytes".into()));
                    file = Some(f);
                }
            }
        }
    }
    if let Body::Bytes(b) = &r.body {
        length = b.len() as u64;
    }
    let mut head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {length}\r\n",
        r.status,
        reason(r.status),
        r.content_type
    );
    for (k, v) in &r.headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("Connection: close\r\n\r\n");
    out.write_all(head.as_bytes())?;
    if request.method == "HEAD" {
        return Ok(());
    }
    if let Body::Bytes(b) = &r.body {
        return out.write_all(b);
    }
    if let Some(f) = file {
        let mut f = f.take(length);
        let mut chunk = vec![0u8; CHUNK];
        loop {
            match f.read(&mut chunk)? {
                0 => break,
                n => out.write_all(&chunk[..n])?,
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_request_with_body_split_across_reads() {
        struct Slow(Vec<Vec<u8>>);
        impl Read for Slow {
            fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
                if self.0.is_empty() {
                    return Ok(0);
                }
                let part = self.0.remove(0);
                b[..part.len()].copy_from_slice(&part);
                Ok(part.len())
            }
        }
        let parts = ["post /v1/push?x=1 HTTP/1.1\r\nContent-Le", "ngth: 5\r\nX-Lumen-Token: T\r\n\r\nab", "cde"];
        let r = read_request(&mut Slow(parts.map(|s| s.as_bytes().to_vec()).to_vec())).unwrap();
        assert_eq!((r.method.as_str(), r.path.as_str()), ("POST", "/v1/push"));
        assert_eq!((r.header("x-lumen-token"), r.body.as_slice()), ("T", &b"abcde"[..]));
    }

    #[test]
    fn refuses_malformed_and_oversized() {
        let read = |s: &str| read_request(&mut s.as_bytes());
        assert_eq!(read("lixo"), Err(400));
        assert_eq!(read("GET sem-barra HTTP/1.1\r\n\r\n"), Err(400));
        assert_eq!(read("POST / HTTP/1.1\r\nContent-Length: 99999999\r\n\r\n"), Err(413));
        assert_eq!(read("POST / HTTP/1.1\r\nContent-Length: -1\r\n\r\n"), Err(400));
        assert_eq!(read(&"a".repeat(MAX_HEAD * 2)), Err(400));
    }

    #[test]
    fn ranges() {
        assert_eq!(parse_range("bytes=0-", 10), Some((0, 9)));
        assert_eq!(parse_range("bytes=3-5", 10), Some((3, 5)));
        assert_eq!(parse_range("bytes=3-500", 10), Some((3, 9)));
        assert_eq!(parse_range("bytes=-4", 10), Some((6, 9)));
        for bad in ["bytes=10-", "bytes=5-3", "bytes=-0", "bytes=x-", "items=0-1"] {
            assert_eq!(parse_range(bad, 10), None, "{bad}");
        }
        assert_eq!(parse_range("bytes=0-", 0), None);
    }

    #[test]
    fn sends_part_of_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a");
        std::fs::write(&path, "0123456789").unwrap();
        let get = |range: &str, method: &str| {
            let headers = HashMap::from([("range".to_string(), range.to_string())]);
            let req = Request { method: method.into(), headers, ..Default::default() };
            let mut out = Vec::new();
            send(&mut out, &req, Response::file(path.clone(), "x/y")).unwrap();
            String::from_utf8(out).unwrap()
        };
        let part = get("bytes=4-6", "GET");
        assert!(part.starts_with("HTTP/1.1 206") && part.contains("Content-Range: bytes 4-6/10"));
        assert!(part.ends_with("\r\n\r\n456"));
        assert!(get("", "GET").ends_with("\r\n\r\n0123456789"));
        assert!(get("", "HEAD").ends_with("\r\n\r\n"));
        assert!(get("bytes=99-", "GET").contains("416"));
    }
}
