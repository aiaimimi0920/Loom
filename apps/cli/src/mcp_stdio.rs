//! Stdio-to-HTTP MCP bridge (`loom mcp-stdio`) so desktop MCP hosts can consume Loom directly.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};

use crate::parse_http_url;

const MCP_STDIO_REQUEST_TIMEOUT: Duration = Duration::from_secs(120);
// /mcp uses the daemon's ordinary 1 MiB request-body limit.
const MAX_MCP_STDIO_BODY_BYTES: usize = 1024 * 1024;
// /mcp can return a 16 MiB Otter PNG expanded to Base64, plus JSON and OCR.
// Keep this larger allowance exclusive to the explicitly selected MCP bridge.
const MAX_MCP_STDIO_RESPONSE_BYTES: usize = 24 * 1024 * 1024;

pub(crate) fn run_mcp_stdio_bridge<R, W>(
    reader: R,
    writer: &mut W,
    daemon_url: &str,
    bearer_token: Option<&str>,
) -> Result<()>
where
    R: Read,
    W: Write,
{
    let mut buffered = BufReader::new(reader);
    let mut line = Vec::new();
    while let Some(trimmed) = read_mcp_line(&mut buffered, &mut line)? {
        if trimmed.is_empty() {
            continue;
        }
        let (status, response_body) =
            post_mcp_jsonrpc(daemon_url, bearer_token, trimmed.as_bytes())?;
        if !(200..300).contains(&status) {
            bail!("Loom /mcp returned HTTP {status}: {response_body}");
        }
        if status == 202 || response_body.trim().is_empty() {
            continue;
        }
        writeln!(writer, "{}", response_body.trim())?;
        writer.flush()?;
    }
    Ok(())
}

fn read_mcp_line<'a>(
    reader: &mut impl BufRead,
    buffer: &'a mut Vec<u8>,
) -> Result<Option<&'a str>> {
    buffer.clear();
    // Allow an optional UTF-8 BOM and CRLF without charging them to the JSON body.
    let read = reader
        .take((MAX_MCP_STDIO_BODY_BYTES + 5) as u64)
        .read_until(b'\n', buffer)
        .context("read MCP stdio line")?;
    if read == 0 {
        return Ok(None);
    }
    let line = buffer.strip_prefix(b"\xef\xbb\xbf").unwrap_or(buffer);
    let line = line
        .strip_suffix(b"\r\n")
        .or_else(|| line.strip_suffix(b"\n"))
        .unwrap_or(line);
    if line.len() > MAX_MCP_STDIO_BODY_BYTES {
        bail!("MCP stdio request exceeded {MAX_MCP_STDIO_BODY_BYTES} bytes");
    }
    Ok(Some(
        std::str::from_utf8(line)
            .context("MCP stdio line is not UTF-8")?
            .trim(),
    ))
}

fn post_mcp_jsonrpc(
    base_url: &str,
    bearer_token: Option<&str>,
    body: &[u8],
) -> Result<(u16, String)> {
    let endpoint = parse_http_url(base_url)?;
    let mut stream = TcpStream::connect((endpoint.host.as_str(), endpoint.port))
        .with_context(|| format!("connect Loom MCP server at {base_url}"))?;
    stream.set_read_timeout(Some(MCP_STDIO_REQUEST_TIMEOUT))?;
    stream.set_write_timeout(Some(MCP_STDIO_REQUEST_TIMEOUT))?;

    let auth_header = bearer_token
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(|t| format!("Authorization: Bearer {t}\r\n"))
        .unwrap_or_default();
    let host_header = if endpoint.host.contains(':') && !endpoint.host.starts_with('[') {
        format!("[{}]:{}", endpoint.host, endpoint.port)
    } else {
        format!("{}:{}", endpoint.host, endpoint.port)
    };
    let mut request_bytes = format!(
        "POST /mcp HTTP/1.1\r\nHost: {host_header}\r\n{auth_header}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    request_bytes.extend_from_slice(body);
    stream.write_all(&request_bytes)?;
    stream.flush()?;

    let mut response_bytes = Vec::new();
    stream
        .take((MAX_MCP_STDIO_RESPONSE_BYTES + 1) as u64)
        .read_to_end(&mut response_bytes)?;
    if response_bytes.len() > MAX_MCP_STDIO_RESPONSE_BYTES {
        bail!("Loom /mcp response exceeded {MAX_MCP_STDIO_RESPONSE_BYTES} bytes");
    }
    let response = String::from_utf8(response_bytes).context("Loom /mcp response is not UTF-8")?;
    let (head, resp_body) = response
        .split_once("\r\n\r\n")
        .ok_or_else(|| anyhow!("malformed Loom /mcp HTTP response"))?;
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| anyhow!("missing HTTP status in Loom /mcp response: {head}"))?;
    Ok((status, resp_body.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn mcp_stdio_size_limit_excludes_bom_and_crlf_and_preserves_a_final_line() {
        let payload = "x".repeat(MAX_MCP_STDIO_BODY_BYTES);
        let mut input = Cursor::new(format!("\u{feff}{payload}\r\nlast"));
        let mut line = Vec::new();
        assert_eq!(
            read_mcp_line(&mut input, &mut line).unwrap(),
            Some(payload.as_str())
        );
        assert_eq!(read_mcp_line(&mut input, &mut line).unwrap(), Some("last"));
        assert_eq!(read_mcp_line(&mut input, &mut line).unwrap(), None);
        let mut over = Cursor::new(format!("{payload}x"));
        assert!(read_mcp_line(&mut over, &mut line)
            .unwrap_err()
            .to_string()
            .contains("exceeded"));
    }

    #[test]
    fn mcp_stdio_does_not_ignore_an_empty_http_error_response() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let fixture = thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(&socket);
            let mut header = String::new();
            loop {
                header.clear();
                assert!(reader.read_line(&mut header).unwrap() > 0);
                if header == "\r\n" {
                    break;
                }
            }
            reader.read_exact(&mut [0; 2]).unwrap();
            write!(socket, "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        });
        let mut out = Vec::new();
        let result = run_mcp_stdio_bridge(
            Cursor::new(b"{}\n"),
            &mut out,
            &format!("http://{addr}"),
            None,
        );
        fixture.join().unwrap();
        assert!(result.unwrap_err().to_string().contains("HTTP 503"));
        assert!(out.is_empty());
    }

    #[test]
    fn mcp_stdio_preserves_large_otter_image_content_without_raising_general_cli_limit() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let request =
            br#"{"id":1,"method":"tools/call","params":{"name":"otter_get_visual_context"}}"#;
        let body = format!(
            r#"{{"id":1,"result":{{"content":[{{"type":"image","mimeType":"image/png","data":"{}"}}]}}}}"#,
            "A".repeat((16_usize * 1024 * 1024).div_ceil(3) * 4)
        );
        let expected = body.len();
        let fixture = thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            socket
                .set_write_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            let mut reader = BufReader::new(&socket);
            let mut line = String::new();
            loop {
                line.clear();
                assert!(reader.read_line(&mut line).unwrap() > 0);
                if line == "\r\n" {
                    break;
                }
            }
            let mut incoming = vec![0; request.len()];
            reader.read_exact(&mut incoming).unwrap();
            assert_eq!(&incoming, request);
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        });
        let mut output = Vec::new();
        let input = [request.as_slice(), b"\n"].concat();
        run_mcp_stdio_bridge(
            input.as_slice(),
            &mut output,
            &format!("http://{addr}"),
            None,
        )
        .unwrap();
        fixture.join().unwrap();
        assert!(expected > crate::MAX_CLI_RESPONSE_BYTES);
        assert_eq!(output.len(), expected + 1);
        assert!(output.ends_with(b"\"}]}}\n"));
    }

    #[test]
    fn mcp_stdio_forwards_jsonrpc_and_skips_202_notifications() {
        const INITIALIZE: &str = r#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#;
        const INITIALIZED: &str = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
        const RESULT: &str =
            r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-06-18"}}"#;
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock mcp server");
        let addr = listener.local_addr().expect("addr");
        let server = thread::spawn(move || {
            for (expected, status, body) in [
                (INITIALIZE, "200 OK", RESULT),
                (INITIALIZED, "202 Accepted", r#"{"ignored":true}"#),
            ] {
                let (mut sock, _) = listener.accept().expect("accept");
                sock.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let mut reader = BufReader::new(&sock);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                assert_eq!(line, "POST /mcp HTTP/1.1\r\n");
                let mut authenticated = false;
                let mut content_length = None;
                loop {
                    line.clear();
                    assert!(reader.read_line(&mut line).unwrap() > 0);
                    if line == "\r\n" {
                        break;
                    }
                    authenticated |=
                        line == "Authorization: Bearer loom_mcp_test_secret_token_123456\r\n";
                    if let Some(value) = line.strip_prefix("Content-Length: ") {
                        content_length = Some(value.trim().parse::<usize>().unwrap());
                    }
                }
                assert!(authenticated);
                assert_eq!(content_length, Some(expected.len()));
                let mut received = vec![0; expected.len()];
                reader.read_exact(&mut received).unwrap();
                assert_eq!(received, expected.as_bytes());
                write!(
                    sock,
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });

        let input = format!("{INITIALIZE}\n{INITIALIZED}\n");
        let mut out = Vec::new();
        run_mcp_stdio_bridge(
            Cursor::new(input.as_bytes()),
            &mut out,
            &format!("http://{addr}"),
            Some("loom_mcp_test_secret_token_123456"),
        )
        .expect("bridge succeeds");
        server.join().expect("server thread");

        let rendered = String::from_utf8(out).expect("utf8");
        assert_eq!(rendered, format!("{RESULT}\n"));
    }
}
