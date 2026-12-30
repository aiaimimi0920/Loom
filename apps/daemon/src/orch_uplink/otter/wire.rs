use super::{err, UplinkResult, DENIED};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Poll {
    protocol: String,
    pub loom_id: String,
    device_id: String,
    pub machine: String,
    pub platform: String,
    pub session: String,
    pub seq: u64,
    pub grant_id: Option<String>,
    pub status: String,
    pub version: Option<String>,
    pub code: Option<String>,
    pub herdr: bool,
    pub sha256: Option<String>,
    pub offset: Option<u64>,
    pub frame: Option<String>,
    #[serde(default)]
    pub reset: bool,
}

fn hex(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

impl Poll {
    pub fn check(&self, id: &str) -> UplinkResult<()> {
        if self.protocol != "orch.otter.v1"
            || self.device_id != id
            || !hex(&self.session, 32)
            || !hex(&self.machine, 64)
            || self.seq == u64::MAX
            || self.platform.is_empty()
            || self.platform.len() > 48
            || !self
                .platform
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
            || self.loom_id.is_empty()
            || self.loom_id.len() > 128
            || self.grant_id.as_deref().is_some_and(|s| !hex(s, 32))
            || self.sha256.as_deref().is_some_and(|s| !hex(s, 64))
            || self.offset.is_some() != self.sha256.is_some()
            || self
                .frame
                .as_ref()
                .is_some_and(|s| s.is_empty() || s.len() > 1024 * 1024)
            || self.code.as_ref().is_some_and(|s| {
                s.len() > 64
                    || !s.starts_with("orch_")
                    || !s
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b == b'_' || b.is_ascii_digit())
            })
            || self
                .version
                .as_ref()
                .is_some_and(|v| v.len() > 32 || semver::Version::parse(v).is_err())
            || !matches!(
                self.status.as_str(),
                "preparing"
                    | "installing"
                    | "connecting"
                    | "connected"
                    | "updating"
                    | "busy"
                    | "failed"
                    | "restored"
            )
        {
            return Err(err(400, "orch_otter_input_invalid"));
        }
        if self.grant_id.is_none() && (self.frame.is_some() || self.offset.is_some() || self.reset)
        {
            return Err(err(403, DENIED));
        }
        Ok(())
    }
    pub fn reply(&self) -> Value {
        json!({"protocol":"orch.otter.v1","loomId":self.loom_id,"deviceId":self.device_id,
            "session":self.session,"seq":self.seq,"enabled":false})
    }
}

// This identifier is only a duplicate-capacity guard, never an authentication
// factor. The raw local volume identifier is not stored or transmitted.
#[cfg(windows)]
pub(super) fn local_machine(loom: &str) -> UplinkResult<String> {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetVolumeNameForVolumeMountPointW(mount: *const u16, out: *mut u16, len: u32) -> i32;
    }
    let mount = [67u16, 58, 92, 0];
    let mut out = [0u16; 64];
    // SAFETY: the mount is NUL-terminated and the output spans exactly len WCHARs.
    if unsafe {
        GetVolumeNameForVolumeMountPointW(mount.as_ptr(), out.as_mut_ptr(), out.len() as u32)
    } == 0
    {
        return Err(err(503, "orch_otter_machine_unknown"));
    }
    let name = String::from_utf16_lossy(&out);
    Ok(crate::sha256_bytes(
        format!(
            "orch.machine.v1\0{loom}\0{}",
            name.trim_end_matches('\0').to_ascii_lowercase()
        )
        .as_bytes(),
    ))
}
