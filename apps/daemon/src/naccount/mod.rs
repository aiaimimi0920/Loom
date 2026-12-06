//! Native NAccount OAuth session; does not replace Platform projection device identity.
mod browser;
pub(crate) use browser::callback_response;
mod oidc;
mod store;
mod transport;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use rand_core::{OsRng, RngCore};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    path::Path,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};
use store::{Account, Store};

pub(crate) const ISSUER: &str = "https://auth.aiaimimi.com";
pub(crate) const ACCOUNT_CENTER_URL: &str = "https://account.aiaimimi.com/";
pub(crate) fn user_summary(root: &Path) -> Result<Option<crate::connected_users::User>> {
    let _lock = LOCK.lock().map_err(|_| error(503, "naccount_busy"))?;
    Ok(Store::new(root)
        .read()?
        .filter(|a| !a.access_token.is_empty())
        .map(|a| crate::connected_users::User {
            issuer: ISSUER.into(),
            name: if a.name.is_empty() {
                a.principal.clone()
            } else {
                a.name
            },
            account_id: a.principal,
        }))
}
pub(crate) const CALLBACK: &str = "http://127.0.0.1:8765/v1/naccount/callback";
const DEFAULT_CLIENT_ID: &str = "E2C4ea99CC5Fee924b9023D76986397f7593282D25AF979d727D26eaB09A0c10";
static LOCK: Mutex<()> = Mutex::new(());
#[derive(Debug)]
pub(crate) struct Error {
    pub status: u16,
    pub code: &'static str,
}
pub(crate) type Result<T> = std::result::Result<T, Error>;
pub(crate) fn error(status: u16, code: &'static str) -> Error {
    Error { status, code }
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn random() -> String {
    let mut bytes = [0; 32];
    OsRng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}
fn client_id() -> Result<String> {
    let value =
        std::env::var("LOOM_NACCOUNT_CLIENT_ID").unwrap_or_else(|_| DEFAULT_CLIENT_ID.into());
    if value.is_empty()
        || value.len() > 128
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(error(503, "naccount_not_configured"));
    }
    Ok(value)
}
fn authorization(account: &Account) -> String {
    let mut url =
        reqwest::Url::parse(&format!("{ISSUER}/oauth2/v1/authorize")).expect("fixed issuer");
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(account.verifier.as_bytes()));
    url.query_pairs_mut().extend_pairs([
        ("client_id", account.client_id.as_str()),
        ("response_type", "code"),
        ("redirect_uri", CALLBACK),
        ("state", &account.state),
        ("code_challenge", &challenge),
        ("code_challenge_method", "S256"),
        ("scope", "openid profile offline_access"),
    ]);
    url.into()
}
fn sanitize_avatar_url(raw: Option<&str>) -> String {
    let Some(value) = raw.map(str::trim).filter(|v| !v.is_empty()) else {
        return String::new();
    };
    if value.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return String::new();
    }
    if value.len() <= 65_536
        && (value.starts_with("data:image/png;base64,")
            || value.starts_with("data:image/jpeg;base64,")
            || value.starts_with("data:image/webp;base64,"))
    {
        return value.to_owned();
    }
    if value.len() <= 512 && value.starts_with("https://") {
        if let Ok(parsed) = reqwest::Url::parse(value) {
            if parsed.scheme() == "https"
                && parsed.username().is_empty()
                && parsed.password().is_none()
                && parsed.fragment().is_none()
            {
                return parsed.into();
            }
        }
    }
    String::new()
}

fn view(account: Option<&Account>) -> Value {
    match account {
        Some(a) if !a.access_token.is_empty() => json!({
            "status": "signed_in",
            "principal": a.principal,
            "name": a.name,
            "email": a.email,
            "avatarUrl": a.avatar_url,
            "accountCenterUrl": ACCOUNT_CENTER_URL,
        }),
        Some(a) => {
            json!({"status":"pending", "requestId":a.state, "authorizationUrl":authorization(a)})
        }
        None => json!({
            "status": "signed_out",
            "configured": client_id().is_ok(),
            "accountCenterUrl": ACCOUNT_CENTER_URL,
        }),
    }
}
fn accept(account: &mut Account, provider: &oidc::Provider, token: Value) -> Result<()> {
    let access = token["access_token"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 8192)
        .ok_or(error(502, "naccount_response_invalid"))?;
    let subject = match token.get("id_token") {
        Some(jwt) => oidc::verified_subject(
            jwt.as_str()
                .ok_or(error(502, "naccount_response_invalid"))?,
            &account.client_id,
            &oidc::get(&provider.jwks)?,
        )?,
        None if !account.principal.is_empty() => account.principal.clone(),
        None => return Err(error(502, "naccount_response_invalid")),
    };
    let user = transport::profile(&provider.userinfo, access)?;
    let principal = user["sub"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 200)
        .ok_or(error(502, "naccount_response_invalid"))?;
    if subject != principal || (!account.principal.is_empty() && account.principal != principal) {
        return Err(error(401, "naccount_identity_changed"));
    }
    account.principal = principal.into();
    let nickname: String = user["nickname"]
        .as_str()
        .or_else(|| user["preferred_username"].as_str())
        .map(str::trim)
        .unwrap_or_default()
        .chars()
        .take(80)
        .collect();
    let email: String = user["email"]
        .as_str()
        .map(str::trim)
        .unwrap_or_default()
        .chars()
        .take(200)
        .collect();
    account.name = if !nickname.is_empty() {
        nickname
    } else if !email.is_empty() {
        email.clone()
    } else {
        principal.chars().take(200).collect()
    };
    account.email = email;
    account.avatar_url =
        sanitize_avatar_url(user["picture"].as_str().or_else(|| user["avatar"].as_str()));
    account.access_token = access.into();
    if let Some(refresh) = token["refresh_token"].as_str() {
        if refresh.is_empty() || refresh.len() > 8192 {
            return Err(error(502, "naccount_response_invalid"));
        }
        account.refresh_token = refresh.into();
    }
    account.verifier.clear();
    account.state.clear();
    Ok(())
}
pub(crate) fn handle(root: &Path, action: &str) -> Result<Value> {
    let _lock = LOCK.lock().map_err(|_| error(503, "naccount_busy"))?;
    let store = Store::new(root);
    let mut current = store.read()?;
    if current
        .as_ref()
        .is_some_and(|a| a.access_token.is_empty() && now().saturating_sub(a.started) >= 600)
    {
        store.clear()?;
        current = None;
    }
    match action {
        "status" => Ok(view(current.as_ref())),
        "start" => {
            if current.is_some() {
                return Err(error(409, "naccount_logout_required"));
            }
            oidc::Provider::discover()?;
            let account = Account {
                issuer: ISSUER.into(),
                client_id: client_id()?,
                state: random(),
                verifier: random(),
                started: now(),
                ..Default::default()
            };
            store.save(&account)?;
            Ok(view(Some(&account)))
        }
        "refresh" => {
            crate::asset_library::cancel_account_downloads(root);
            let a = current.as_mut().ok_or(error(401, "naccount_signed_out"))?;
            if a.refresh_token.is_empty() {
                store.clear()?;
                return Ok(view(None));
            }
            let result = refresh(a);
            if result.as_ref().is_err_and(|e| e.status == 401) {
                store.clear()?;
                return Ok(view(None));
            }
            result?;
            store.save(a)?;
            Ok(view(Some(a)))
        }
        "logout" => {
            crate::asset_library::cancel_account_downloads(root);
            let revoked = current.as_ref().is_none_or(|a| {
                a.refresh_token.is_empty() || transport::revoke(&a.client_id, &a.refresh_token)
            });
            store.clear()?;
            Ok(
                json!({"status":"signed_out", "remoteRevoked":revoked, "configured":client_id().is_ok()}),
            )
        }
        _ => Err(error(404, "naccount_route_unknown")),
    }
}
fn refresh(a: &mut Account) -> Result<()> {
    let provider = oidc::Provider::discover()?;
    let token = transport::token(
        &provider.token,
        &[
            ("grant_type", "refresh_token"),
            ("client_id", &a.client_id),
            ("refresh_token", &a.refresh_token),
        ],
    )?;
    accept(a, &provider, token)
}
fn callback_code(path: &str, account: &Account, time: u64) -> Result<Option<String>> {
    let url = reqwest::Url::parse(&format!("http://127.0.0.1:8765{path}"))
        .map_err(|_| error(400, "naccount_callback_invalid"))?;
    let pairs: Vec<_> = url.query_pairs().collect();
    let values = |key: &str| {
        pairs
            .iter()
            .filter(|(name, _)| name == key)
            .map(|(_, value)| value.to_string())
            .collect::<Vec<_>>()
    };
    let states = values("state");
    let mut codes = values("code");
    let errors = values("error");
    if url.path() != "/v1/naccount/callback"
        || url.fragment().is_some()
        || states.len() != 1
        || codes.len() + errors.len() != 1
        || states[0] != account.state
        || account.state.is_empty()
        || codes
            .iter()
            .chain(&errors)
            .any(|s| s.is_empty() || s.len() > 4096)
        || time < account.started
        || time - account.started >= 600
        || !account.access_token.is_empty()
    {
        return Err(error(400, "naccount_callback_invalid"));
    }
    Ok(codes.pop())
}
pub(crate) fn callback(root: &Path, path: &str) -> Result<Value> {
    let _lock = LOCK.lock().map_err(|_| error(503, "naccount_busy"))?;
    let store = Store::new(root);
    let mut a = store
        .read()?
        .ok_or(error(400, "naccount_callback_invalid"))?;
    let code = callback_code(path, &a, now())?;
    // Require re-login when authorization code redemption outcome is unknown; never redeem twice.
    store.clear()?;
    let code = code.ok_or(error(403, "naccount_authorization_denied"))?;
    let provider = oidc::Provider::discover()?;
    let token = transport::token(
        &provider.token,
        &[
            ("grant_type", "authorization_code"),
            ("client_id", &a.client_id),
            ("code", &code),
            ("redirect_uri", CALLBACK),
            ("code_verifier", &a.verifier),
        ],
    )?;
    accept(&mut a, &provider, token)?;
    store.save(&a)?;
    Ok(json!({"status":"signed_in", "message":"Signed in successfully. You may return to Loom."}))
}
pub(crate) fn access_token(root: &Path) -> Result<String> {
    let a = Store::new(root)
        .read()?
        .ok_or(error(401, "naccount_signed_out"))?;
    if a.access_token.is_empty() {
        return Err(error(401, "naccount_signed_out"));
    }
    Ok(a.access_token)
}

// Shares the same lock with sign-out and refresh so credential reads and short-lived task registration cannot interleave with account switching.
pub(crate) fn with_access_token<T>(
    root: &Path,
    action: impl FnOnce(String) -> Result<T>,
) -> Result<T> {
    let _lock = LOCK.lock().map_err(|_| error(503, "naccount_busy"))?;
    action(access_token(root)?)
}

pub(crate) fn is_signed_in(root: &Path) -> bool {
    let Ok(_lock) = LOCK.lock() else {
        return false;
    };
    Store::new(root)
        .read()
        .ok()
        .flatten()
        .is_some_and(|a| !a.access_token.is_empty())
}

pub(crate) fn vault_call(
    root: &Path,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> Result<Value> {
    let _lock = LOCK.lock().map_err(|_| error(503, "naccount_busy"))?;
    let store = Store::new(root);
    let mut a = store.read()?.ok_or(error(401, "naccount_signed_out"))?;
    if a.access_token.is_empty() {
        return Err(error(401, "naccount_signed_out"));
    }
    match transport::vault_request(method, path, &a.access_token, body) {
        Ok(value) => Ok(value),
        Err(first) if first.status == 401 && !a.refresh_token.is_empty() => {
            let refreshed = refresh(&mut a);
            if refreshed.as_ref().is_err_and(|e| e.status == 401) {
                store.clear()?;
                return Err(error(401, "naccount_signed_out"));
            }
            refreshed?;
            store.save(&a)?;
            transport::vault_request(method, path, &a.access_token, body)
        }
        Err(err) => Err(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    #[test]
    fn naccount_cutover_and_denied_callback_never_reuse_credentials() {
        let root = tempfile::tempdir().unwrap();
        let store = Store::new(root.path());
        let mut a = Account {
            state: random(),
            verifier: random(),
            client_id: "fixture".into(),
            started: now(),
            ..Default::default()
        };
        store.save(&a).unwrap();
        assert!(store.read().unwrap().is_none());
        a.issuer = ISSUER.into();
        store.save(&a).unwrap();
        assert_eq!(
            callback(
                root.path(),
                "/v1/naccount/callback?error=denied&state=wrong"
            )
            .unwrap_err()
            .status,
            400
        );
        assert!(store.read().unwrap().is_some());
        let denied = format!("/v1/naccount/callback?error=denied&state={}", a.state);
        assert_eq!(
            callback(root.path(), &denied).unwrap_err().code,
            "naccount_authorization_denied"
        );
        assert_eq!(callback(root.path(), &denied).unwrap_err().status, 400);
        assert!(store.read().unwrap().is_none());
    }
    #[test]
    fn naccount_pkce_and_callback_contract() {
        let a = Account {
            client_id: "loom".into(),
            state: random(),
            verifier: "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk".into(),
            started: 100,
            ..Default::default()
        };
        let url = reqwest::Url::parse(&authorization(&a)).unwrap();
        assert_eq!(url.origin().ascii_serialization(), ISSUER);
        assert_eq!(url.path(), "/oauth2/v1/authorize");
        for (name, expected) in [
            ("redirect_uri", CALLBACK),
            ("client_id", "loom"),
            ("response_type", "code"),
            ("state", a.state.as_str()),
            ("code_challenge_method", "S256"),
            (
                "code_challenge",
                "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM",
            ),
        ] {
            let values: Vec<_> = url
                .query_pairs()
                .filter(|(key, _)| key == name)
                .map(|(_, value)| value)
                .collect();
            assert_eq!(values, [expected], "{name}");
        }
        assert!(!url.as_str().contains(&a.verifier));
        let path = format!("/v1/naccount/callback?state={}&code=one", a.state);
        assert_eq!(
            callback_code(&path, &a, 101).unwrap().as_deref(),
            Some("one")
        );
        let denial = format!(
            "/v1/naccount/callback?state={}&error=access_denied",
            a.state
        );
        assert_eq!(callback_code(&denial, &a, 101).unwrap(), None);
        assert!(callback_code(&format!("{denial}&code=x"), &a, 101).is_err());
        assert!(callback_code(&format!("{denial}&error=y"), &a, 101).is_err());
        assert!(callback_code(&path, &a, 700).is_err());
        assert!(callback_code(&format!("{path}&code=two"), &a, 101).is_err());
        assert!(callback_code("/v1/naccount/callback?state=wrong&code=x", &a, 101).is_err());
        let visible = view(Some(&a)).to_string();
        assert!(!visible.contains(&a.verifier));
    }
}
