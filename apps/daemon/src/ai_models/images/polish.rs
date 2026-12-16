//! Single-flight multimodal requests share the image grant, not general chat credentials.
use super::*;
use loom_gateway::GatewayPolishRequest;
use std::sync::atomic::AtomicBool;

const PRIORITY: [&str; 5] = [
    "gpt-6.3-astra",
    "gpt-6.1-sol",
    "gpt-6-astra",
    "gpt-6.2-sol",
    "gpt-6.2-astra",
];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Request<'a> {
    version: u8,
    config_id: &'a str,
    request_id: &'a str,
    redaction_reviewed: bool,
    system_prompt: String,
    user_prompt: String,
    #[serde(borrow, deserialize_with = "wire::bounded_images::<_, 6>")]
    images: Vec<&'a str>,
}

fn select(configured: &str, models: &Value) -> Checked<String> {
    let listed = super::super::external::extract_model_ids(models);
    if !configured.is_empty() {
        return listed
            .into_iter()
            .find(|id| id == configured)
            .ok_or((502, "image_polish_model_missing"));
    }
    PRIORITY
        .into_iter()
        .find(|id| listed.iter().any(|entry| entry == id))
        .map(str::to_owned)
        .ok_or((502, "image_polish_model_unavailable"))
}

struct Permit<'a>(&'a AtomicBool);
impl Drop for Permit<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

pub(super) fn execute(
    body: &str,
    access: &Access,
    grant: &Grant,
    config_id: &str,
    gateway: &SharedAiGateway,
    center: &ModelCenter,
    devices: &SharedDeviceRegistryStore,
) -> Checked<Arc<String>> {
    if !grant.allows_upload(&access.caller) {
        return Err(DENIED);
    }
    let deadline = Instant::now() + Duration::from_secs(grant.timeout_seconds.min(90));
    let remaining = || {
        deadline
            .checked_duration_since(Instant::now())
            .filter(|t| *t >= Duration::from_millis(1))
            .ok_or(TIMEOUT)
    };
    let req: Request = serde_json::from_str(body).map_err(|_| INVALID)?;
    let id = wire::request_id(req.version, req.request_id)?;
    if req.config_id != config_id {
        return Err(CHANGED);
    }
    if [&req.system_prompt, &req.user_prompt]
        .into_iter()
        .any(|s| s.trim().is_empty() || s.len() > 8192 || s.contains('\0'))
    {
        return Err(INVALID);
    }
    let check = || {
        remaining()?;
        access.recheck(gateway, center, devices, req.redaction_reviewed, config_id)
    };
    let (endpoints, channel) = check()?;
    // Do not queue sensitive bodies behind a slow provider or occupy every daemon worker.
    let busy = &center.images.polishing;
    busy.compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
        .map_err(|_| BUSY)?;
    let _permit = Permit(busy);
    let images = req
        .images
        .into_iter()
        .map(wire::png_decoder(12 * 1024 * 1024))
        .collect::<Checked<_>>()?;
    let client = endpoints.client(channel, gateway, center)?;
    let models = client
        .list_models_with_timeout(remaining()?.min(Duration::from_secs(15)))
        .map_err(upstream)?;
    check()?;
    let model = select(&grant.polish_model, &models)?;
    let request = GatewayPolishRequest {
        model,
        system_prompt: req.system_prompt,
        user_prompt: req.user_prompt,
        images,
    };
    let reply = client
        .polish_multimodal_guarded(request, remaining()?, || check().is_ok())
        .map_err(upstream)?;
    check()?;
    Ok(Arc::new(
        json!({"version":1,"requestId":id,"model":reply.model,"content":reply.content}).to_string(),
    ))
}

#[cfg(test)]
#[test]
fn configured_model_is_mandatory_and_auto_selection_follows_priority_not_inventory_order() {
    for index in 0..PRIORITY.len() {
        let models = json!({"data":PRIORITY[index..].iter().rev().collect::<Vec<_>>()});
        assert_eq!(select("", &models).unwrap(), PRIORITY[index]);
        assert_eq!(
            select("custom", &models),
            Err((502, "image_polish_model_missing"))
        );
    }
    let models = json!({"models":[{"name":"custom"}]});
    assert_eq!(select("custom", &models).unwrap(), "custom");
    assert_eq!(
        select("", &models),
        Err((502, "image_polish_model_unavailable"))
    );
}
