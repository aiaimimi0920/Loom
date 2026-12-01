//! Publishes locally authored Loom Art packages directly to Trove (`POST /v1/loom/publish`).
use super::ORIGIN;
use loom_plugin_security::SigningKeyDocument;
use loom_security::network::{secure_client, OutboundPolicy};
use loom_tool_registry::{ToolDefinition, ToolRegistry};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{io::Read, path::Path, time::Duration};

pub(crate) fn publish_art_to_trove(
    tool: &mut ToolDefinition,
    art_id: &str,
    art_dir: &Path,
    publisher_id: &str,
    signing_key: &SigningKeyDocument,
    tool_registry: &ToolRegistry,
    control_plane_root: &Path,
) -> anyhow::Result<(u16, String)> {
    let token = match crate::naccount::access_token(control_plane_root) {
        Ok(token) => token,
        Err(err) => {
            return Ok((
                err.status,
                serde_json::to_string(&json!({
                    "error": {
                        "code": err.code,
                        "message": "请先在「账户」页面登录 NAccount 后再发布到 Trove 商店"
                    }
                }))?,
            ));
        }
    };

    let zip = match loom_tool_registry::install::package_signed_art_to_zip(
        tool,
        art_dir,
        publisher_id,
        signing_key,
    ) {
        Ok(bytes) => bytes,
        Err(error) => {
            return Ok((
                500,
                serde_json::to_string(&json!({
                    "error": { "code": "art_package_failed", "message": error.to_string() }
                }))?,
            ));
        }
    };

    let digest = format!("{:x}", Sha256::digest(&zip));
    let idempotency_key = format!("loom-art-{}", &digest[..32]);
    let existing_resource = tool
        .metadata
        .as_ref()
        .and_then(|meta| meta.get("art"))
        .and_then(|art| art.get("troveResourceId"))
        .and_then(Value::as_str)
        .filter(|value| uuid::Uuid::parse_str(value).is_ok_and(|u| u.get_version_num() == 4))
        .map(str::to_owned);

    let client = secure_client(
        "Loom-AssetLibrary/1",
        Duration::from_secs(30),
        OutboundPolicy {
            allow_http_loopback: false,
            allow_private_networks: false,
            allowed_domains: vec![],
            max_redirects: 0,
        },
    )
    .map_err(|_| anyhow::anyhow!("build Trove publish client"))?;

    let url = format!("{ORIGIN}/v1/loom/publish");
    let mut request = client
        .post(&url)
        .bearer_auth(token)
        .header("Content-Type", "application/zip")
        .header("Idempotency-Key", idempotency_key)
        .header("X-Package-Kind", "art")
        .header("X-Package-Sha256", &digest);
    if let Some(ref resource_id) = existing_resource {
        request = request.header("X-Resource-Id", resource_id);
    }

    let response = match request.body(zip).send() {
        Ok(response) => response,
        Err(error) => {
            return Ok((
                502,
                serde_json::to_string(&json!({
                    "error": {
                        "code": "art_store_publish_failed",
                        "message": format!("连接 Trove 商店失败：{error}")
                    }
                }))?,
            ));
        }
    };

    let status = response.status().as_u16();
    let mut body_bytes = Vec::new();
    response.take(65536).read_to_end(&mut body_bytes)?;
    let parsed: Value = serde_json::from_slice(&body_bytes).unwrap_or_else(|_| json!({}));
    if !(200..300).contains(&status) {
        let remote_code = parsed["error"].as_str().unwrap_or("PUBLISH_REJECTED");
        let message = match remote_code {
            "VERSION_ALREADY_EXISTS" => "该版本号已发布，请先提升 Art 版本号后再发布",
            "UNAUTHENTICATED" => "NAccount 登录已过期，请重新登录后再试",
            other => other,
        };
        return Ok((
            status,
            serde_json::to_string(&json!({
                "error": { "code": "art_store_publish_failed", "message": message }
            }))?,
        ));
    }

    let resource_id = parsed["resourceId"].as_str().unwrap_or_default().to_owned();
    let publication_id = parsed["publicationId"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let global_id = parsed["globalId"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| format!("trove:{resource_id}"));

    if !resource_id.is_empty() {
        let root = tool.metadata.get_or_insert_with(|| json!({}));
        if !root.is_object() {
            *root = json!({});
        }
        if let Some(meta_obj) = root.as_object_mut() {
            let art = meta_obj
                .entry("art".to_owned())
                .or_insert_with(|| json!({}));
            if !art.is_object() {
                *art = json!({});
            }
            if let Some(art_obj) = art.as_object_mut() {
                art_obj.insert("troveResourceId".to_owned(), json!(resource_id));
                art_obj.insert("trovePublicationId".to_owned(), json!(publication_id));
                art_obj.insert("globalId".to_owned(), json!(global_id));
            }
        }
        let _ = tool_registry.save_tool(tool.clone());
    }

    Ok((
        200,
        serde_json::to_string(&json!({
            "artId": art_id,
            "globalId": global_id,
            "resourceId": resource_id,
            "publicationId": publication_id,
            "sha256": digest,
            "published": true
        }))?,
    ))
}
