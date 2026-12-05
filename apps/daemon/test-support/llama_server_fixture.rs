// Standalone, dependency-free fake of the llama-server child command and HTTP behavior.
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::time::Duration;

fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let argument = |key| args.windows(2).find(|pair| pair[0] == key).unwrap()[1].as_str();
    assert_eq!(argument("--host"), "127.0.0.1");
    assert_eq!(argument("-c"), "4096");
    assert_eq!(&std::fs::read(argument("-m")).unwrap()[..4], b"GGUF");
    assert!(std::env::var_os("LOOM_GATEWAY_TOKEN").is_none());
    let token = argument("--api-key");
    let port = argument("--port").parse::<u16>().unwrap();
    std::thread::sleep(Duration::from_millis(150));
    let server = TcpListener::bind(("127.0.0.1", port)).unwrap();
    for socket in server.incoming() {
        let mut socket = socket.unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut input = BufReader::new(&mut socket);
        let mut request = String::new();
        while let Ok(size) = input.read_line(&mut request) {
            if size == 0 || request.ends_with("\r\n\r\n") {
                break;
            }
        }
        if request.is_empty() {
            continue;
        }
        let (status, response) = if request.starts_with("GET /health ") {
            ("200 OK", r#"{"status":"ok"}"#)
        } else if request.starts_with("POST /v1/chat/completions ")
            && request.lines().any(|line| {
                line.split_once(':').is_some_and(|(key, value)| {
                    key.eq_ignore_ascii_case("authorization")
                        && value.trim() == format!("Bearer {token}")
                })
            })
        {
            let length = request
                .lines()
                .find_map(|line| {
                    let (key, value) = line.split_once(':')?;
                    key.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().unwrap())
                })
                .unwrap();
            let mut payload = vec![0; length];
            input.read_exact(&mut payload).unwrap();
            let payload = String::from_utf8(payload).unwrap();
            assert!(payload.contains("json_schema"));
            (
                "200 OK",
                r#"{"choices":[{"message":{"content":"structured fixture"}}]}"#,
            )
        } else {
            ("401 Unauthorized", "{}")
        };
        let _ = write!(
            socket,
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response}",
            response.len()
        );
    }
}
