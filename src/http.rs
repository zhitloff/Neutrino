//! Minimal HTTP/1.1 client over `std::net` for the loopback Fermion API.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use crate::protocol::BenchmarkOk;

#[derive(Debug)]
pub struct Response {
    pub status: u16,
    pub body: String,
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn header_value(headers: &str, name: &str) -> Option<String> {
    headers.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.trim()
            .eq_ignore_ascii_case(name)
            .then(|| value.trim().to_string())
    })
}

fn response_complete(buf: &[u8]) -> bool {
    let Some(end) = find_header_end(buf) else {
        return false;
    };
    let head = String::from_utf8_lossy(&buf[..end]);
    let body = &buf[end + 4..];
    if let Some(len) = header_value(&head, "content-length").and_then(|v| v.parse::<usize>().ok()) {
        return body.len() >= len;
    }
    if header_value(&head, "transfer-encoding")
        .is_some_and(|te| te.to_ascii_lowercase().contains("chunked"))
    {
        return body.windows(5).any(|w| w == b"0\r\n\r\n");
    }
    false
}

fn decode_chunked(mut data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(line_end) = data.windows(2).position(|w| w == b"\r\n") {
        let size_text = String::from_utf8_lossy(&data[..line_end]);
        let size_text = size_text.split(';').next().unwrap_or("").trim();
        let Ok(size) = usize::from_str_radix(size_text, 16) else {
            break;
        };
        data = &data[line_end + 2..];
        if size == 0 || data.len() < size {
            break;
        }
        out.extend_from_slice(&data[..size]);
        data = &data[size..];
        if data.starts_with(b"\r\n") {
            data = &data[2..];
        }
    }
    out
}

pub fn request(
    port: u16,
    method: &str,
    path: &str,
    body: Option<&str>,
    timeout: Duration,
) -> Result<Response, String> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let connect_timeout = timeout.min(Duration::from_millis(1200));
    let mut stream = TcpStream::connect_timeout(&addr, connect_timeout)
        .map_err(|e| format!("нет соединения с 127.0.0.1:{port}: {e}"))?;
    let deadline = Instant::now() + timeout;
    let body_bytes = body.map(str::as_bytes).unwrap_or(&[]);
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAccept: application/json\r\nConnection: close\r\n"
    );
    if body.is_some() {
        req.push_str("Content-Type: application/json\r\n");
        req.push_str(&format!("Content-Length: {}\r\n", body_bytes.len()));
    }
    req.push_str("\r\n");
    let _ = stream.set_write_timeout(Some(timeout));
    stream
        .write_all(req.as_bytes())
        .and_then(|_| stream.write_all(body_bytes))
        .and_then(|_| stream.flush())
        .map_err(|e| format!("не удалось отправить запрос: {e}"))?;

    let mut buf = Vec::new();
    let mut tmp = [0u8; 8192];
    loop {
        let now = Instant::now();
        if now >= deadline {
            if buf.is_empty() {
                return Err("сервер не ответил вовремя".into());
            }
            break;
        }
        let wait = (deadline - now).min(Duration::from_millis(400));
        let _ = stream.set_read_timeout(Some(wait));
        match stream.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                if response_complete(&buf) {
                    break;
                }
            }
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {
                continue;
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => {
                if buf.is_empty() {
                    return Err(format!("ошибка чтения ответа: {e}"));
                }
                break;
            }
        }
    }

    let Some(end) = find_header_end(&buf) else {
        return Err("сервер вернул некорректный HTTP-ответ".into());
    };
    let head = String::from_utf8_lossy(&buf[..end]).to_string();
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| "не удалось разобрать статус HTTP-ответа".to_string())?;
    let raw_body = &buf[end + 4..];
    let body_bytes = if header_value(&head, "transfer-encoding")
        .is_some_and(|v| v.to_ascii_lowercase().contains("chunked"))
    {
        decode_chunked(raw_body)
    } else if let Some(len) =
        header_value(&head, "content-length").and_then(|v| v.parse::<usize>().ok())
    {
        raw_body[..raw_body.len().min(len)].to_vec()
    } else {
        raw_body.to_vec()
    };
    Ok(Response {
        status,
        body: String::from_utf8_lossy(&body_bytes).to_string(),
    })
}

/// True when a Fermion-compatible OpenAI server answers `GET /v1/models` on the port.
pub fn probe(port: u16) -> bool {
    match request(port, "GET", "/v1/models", None, Duration::from_millis(900)) {
        Ok(resp) => {
            resp.status == 200
                && resp.body.contains("\"data\"")
                && resp.body.contains("\"object\"")
        }
        Err(_) => false,
    }
}

/// Send a tiny chat completion to measure speed when no real client is talking to the model.
pub fn benchmark(port: u16, timeout: Duration) -> Result<BenchmarkOk, String> {
    let body = r#"{"model":"neutrino-2","messages":[{"role":"user","content":"Перечисли числа от 1 до 20 через запятую, без пояснений."}],"reasoning_effort":"none","max_tokens":64,"temperature":0}"#;
    let started = Instant::now();
    let resp = request(port, "POST", "/v1/chat/completions", Some(body), timeout)?;
    let seconds = started.elapsed().as_secs_f64();
    if resp.status != 200 {
        let detail = resp.body.chars().take(200).collect::<String>();
        return Err(format!("сервер ответил HTTP {}: {detail}", resp.status));
    }
    let value: serde_json::Value =
        serde_json::from_str(&resp.body).map_err(|e| format!("некорректный JSON ответа: {e}"))?;
    let tokens = value
        .pointer("/usage/completion_tokens")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let tps_wall = if seconds > 0.0 && tokens > 0 {
        tokens as f64 / seconds
    } else {
        0.0
    };
    Ok(BenchmarkOk {
        tokens,
        seconds,
        tps_wall,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::thread;

    fn serve_once(response: &'static str) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 2048];
                let _ = stream.read(&mut buf);
                let _ = stream.write_all(response.as_bytes());
            }
        });
        port
    }

    #[test]
    fn probes_an_openai_models_response() {
        let port = serve_once(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 43\r\nConnection: close\r\n\r\n{\"object\":\"list\",\"data\":[{\"id\":\"neutrino-2\"}]}",
        );
        assert!(probe(port));
    }

    #[test]
    fn probe_rejects_closed_ports_and_other_http() {
        let port = serve_once("HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
        assert!(!probe(port));
        let closed = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        assert!(!probe(closed));
    }

    #[test]
    fn reads_a_content_length_response() {
        let port = serve_once("HTTP/1.1 200 OK\r\nContent-Length: 11\r\n\r\nhello world");
        let resp = request(port, "GET", "/", None, Duration::from_secs(2)).unwrap();
        assert_eq!(resp.status, 200);
        assert_eq!(resp.body, "hello world");
    }

    #[test]
    fn reads_a_chunked_response() {
        let port = serve_once(
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n",
        );
        let resp = request(port, "GET", "/", None, Duration::from_secs(2)).unwrap();
        assert_eq!(resp.status, 200);
        assert_eq!(resp.body, "hello world");
    }
}
