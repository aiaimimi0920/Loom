//! Bootstrap only the desktop's host frameworks, never business packages.

use super::*;

pub(super) fn bootstrap_packaged_frameworks_from_exe(
    base_url: &str,
    current_exe: &Path,
) -> Result<PackagedFrameworkBootstrapResult, String> {
    let mut result = PackagedFrameworkBootstrapResult {
        applied: false,
        framework_ids: Vec::new(),
    };
    if is_remote_connection_mode() {
        return Ok(result);
    }
    let _guard = PACKAGED_FRAMEWORK_BOOTSTRAP_LOCK
        .lock()
        .map_err(|_| "Bundled framework bootstrap lock is poisoned.".to_owned())?;
    let frameworks = packaged_frameworks(current_exe)?;
    if frameworks.is_empty() {
        return Ok(result);
    }
    let response = http_get_json(base_url, "/v1/frameworks")?;
    let statuses = response
        .get("frameworks")
        .and_then(Value::as_array)
        .ok_or_else(|| "Loom local service did not return a frameworks array.".to_owned())?;
    for entry in frameworks {
        let qualified = format!("neuro.official/{}", entry.id);
        let status =
            statuses
                .iter()
                .find(|row| match row.get("qualifiedId").and_then(Value::as_str) {
                    Some(id) => id == qualified,
                    None => row.get("id").and_then(Value::as_str) == Some(entry.id.as_str()),
                });
        if let Some(row) = status {
            match row.get("installed").and_then(Value::as_bool) {
                // Installed Arts pin framework version and digest. An upgrade or repair
                // must be an explicit operation, not a side effect of opening Loom.
                Some(true) => continue,
                Some(false) => {}
                None => {
                    return Err(format!(
                        "Missing framework installation status: {}",
                        entry.id
                    ))
                }
            }
        }
        install_packaged_framework_from_exe(base_url, &entry.id, current_exe)?;
        result.framework_ids.push(entry.id);
    }
    result.applied = !result.framework_ids.is_empty();
    Ok(result)
}
