use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

use loom_capability_runtime::{ModelCompletionProvider, ModelCompletionRequest};
use serde_json::{json, Value};

use super::BrokerProvider;
use crate::ai_gateway::{build_ai_gateway, AiGatewayConfig, AiGatewayConfigUpdate};

fn read_http_json(listener: &TcpListener) -> (TcpStream, Value) {
    let (mut stream, _) = listener.accept().unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut reader = BufReader::new(&mut stream);
    let mut headers = String::new();
    loop {
        let mut line = String::new();
        assert_ne!(reader.read_line(&mut line).unwrap(), 0);
        if line == "\r\n" {
            break;
        }
        headers.push_str(&line);
    }
    let len = headers
        .lines()
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.eq_ignore_ascii_case("content-length")
                .then(|| v.trim().parse::<usize>().unwrap())
        })
        .unwrap();
    let mut buf = vec![0; len];
    reader.read_exact(&mut buf).unwrap();
    drop(reader);
    (stream, serde_json::from_slice(&buf).unwrap())
}

fn reply_ok(mut stream: TcpStream, model: &str, content: &str) {
    let body = json!({
        "model": model,
        "choices": [{ "message": { "content": content } }]
    })
    .to_string();
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    )
    .unwrap();
}

fn translation_schema(id: usize) -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["translations"],
        "properties": {
            "translations": {
                "type": "array",
                "minItems": 1,
                "maxItems": 1,
                "prefixItems": [{
                    "type": "array",
                    "minItems": 2,
                    "maxItems": 2,
                    "prefixItems": [
                        { "const": id },
                        { "type": "string", "minLength": 1 }
                    ]
                }]
            }
        }
    })
}

#[test]
fn gateway_batches_five_ocr_paragraphs_into_one_call_with_zero_400_and_persists_protocol_cache() {
    let root = tempfile::tempdir().unwrap();
    let gateway = build_ai_gateway(AiGatewayConfig::Unconfigured, Some(root.path())).unwrap();
    let center = gateway.model_center().unwrap();
    let provider = BrokerProvider(gateway.clone());

    let gw_srv = TcpListener::bind("127.0.0.1:0").unwrap();
    let gw_port = gw_srv.local_addr().unwrap().port();
    gateway
        .update_config(
            AiGatewayConfigUpdate {
                enabled: true,
                base_url: gw_port.to_string(),
                default_model: Some("gpt-6.2-sol".into()),
                timeout_seconds: None,
                auth_token: Some("gw-token".into()),
                clear_auth_token: false,
            },
            root.path(),
        )
        .unwrap();
    center
        .update(json!({
            "mode": "gateway",
            "local": { "source": "managed", "model": null },
            "idleSeconds": 300,
            "primaryRoute": "gateway1",
            "fallbackRoute": null
        }))
        .unwrap();

    let invocation_input = json!({
        "text": "Header\nFirst item\nSecond item\nThird item\nFooter",
        "targetLanguage": "zh-CN",
        "providerMode": "auto",
        "sourceWidth": 800.0,
        "sourceHeight": 900.0,
        "textBlocks": [
            { "text": "Header", "left": 40.0, "top": 20.0, "width": 200.0, "height": 28.0, "textColor": "#111111", "backgroundColor": "#FFFFFF" },
            { "text": "First item", "left": 40.0, "top": 120.0, "width": 220.0, "height": 22.0, "textColor": "#222222", "backgroundColor": "#FFFFFF" },
            { "text": "Second item", "left": 40.0, "top": 210.0, "width": 230.0, "height": 22.0, "textColor": "#222222", "backgroundColor": "#FFFFFF" },
            { "text": "Third item", "left": 40.0, "top": 300.0, "width": 210.0, "height": 22.0, "textColor": "#222222", "backgroundColor": "#FFFFFF" },
            { "text": "Footer", "left": 40.0, "top": 420.0, "width": 180.0, "height": 20.0, "textColor": "#666666", "backgroundColor": "#FFFFFF" }
        ]
    });

    let gw_srv_batch = gw_srv.try_clone().unwrap();
    let batch_thread = std::thread::spawn(move || {
        // Exactly ONE HTTP request must arrive for all 5 paragraphs, with NO `response_format`.
        let (stream, body) = read_http_json(&gw_srv_batch);
        assert_eq!(body["model"], "gpt-6.2-sol");
        assert!(body.get("response_format").is_none());
        let user_text = body["messages"][1]["content"].as_str().unwrap();
        let user_json: Value = serde_json::from_str(user_text).unwrap();
        assert_eq!(user_json["texts"].as_array().unwrap().len(), 5);
        reply_ok(
            stream,
            "gpt-6.2-sol",
            r#"{"translations":[[0,"页眉"],[1,"第一项"],[2,"第二项"],[3,"第三项"],[4,"页脚"]]}"#,
        );
    });

    provider.begin_invocation(
        "neuro.official/text-translation",
        "neuro.official/text-translation.toggle",
        &invocation_input,
    );
    let expected = [
        (0usize, "Header", r#"{"translations":[[0,"页眉"]]}"#),
        (1, "First item", r#"{"translations":[[1,"第一项"]]}"#),
        (2, "Second item", r#"{"translations":[[2,"第二项"]]}"#),
        (3, "Third item", r#"{"translations":[[3,"第三项"]]}"#),
        (4, "Footer", r#"{"translations":[[4,"页脚"]]}"#),
    ];
    for (id, src, want) in expected {
        let out = provider
            .complete(ModelCompletionRequest {
                plugin_id: Some("neuro.official/text-translation".into()),
                system: "Translate paragraph.".into(),
                user: json!({ "targetLanguage": "zh-CN", "texts": [[id, src]] }).to_string(),
                response_schema: Some(translation_schema(id)),
                provider_mode: Some("auto".into()),
            })
            .unwrap();
        assert_eq!(out, want);
    }
    provider.end_invocation("neuro.official/text-translation");
    batch_thread.join().unwrap();

    // Confirm no extra connections were queued on the Gateway listener!
    gw_srv.set_nonblocking(true).unwrap();
    assert_eq!(
        gw_srv.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    gw_srv.set_nonblocking(false).unwrap();

    // Single-paragraph translation with Draft 2020-12 `prefixItems` ALSO skips `response_format`
    // upfront on Gateway -> 1 HTTP request, zero 400 protocol errors!
    let single_thread = std::thread::spawn(move || {
        let (stream, body) = read_http_json(&gw_srv);
        assert!(body.get("response_format").is_none());
        reply_ok(
            stream,
            "gpt-6.2-sol",
            r#"{"translations":[[0,"单段直接成功"]]}"#,
        );
    });
    let single_out = provider
        .complete(ModelCompletionRequest {
            plugin_id: Some("neuro.official/text-translation".into()),
            system: "Translate paragraph.".into(),
            user: r#"{"targetLanguage":"zh-CN","texts":[[0,"Single paragraph"]]}"#.into(),
            response_schema: Some(translation_schema(0)),
            provider_mode: Some("auto".into()),
        })
        .unwrap();
    single_thread.join().unwrap();
    assert_eq!(single_out, r#"{"translations":[[0,"单段直接成功"]]}"#);

    // Persisted protocol cache survives a fresh ManagedAiGateway restart on the same control-plane root.
    center
        .protocol_cache()
        .record_plain_json_only(&format!("http://127.0.0.1:{gw_port}"), "gpt-6.2-sol");
    let reloaded = build_ai_gateway(AiGatewayConfig::Unconfigured, Some(root.path())).unwrap();
    assert!(reloaded
        .model_center()
        .unwrap()
        .protocol_cache()
        .prefers_plain_json(&format!("http://127.0.0.1:{gw_port}"), "gpt-6.2-sol"));
}
