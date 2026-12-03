//! Collect a tool catalog without resetting the operation's timeout or response budget per page.
use super::*;
use std::collections::BTreeSet;

const MAX_TOOL_PAGES: usize = 32;
const MAX_LISTED_TOOLS: usize = 4096;
const MAX_CURSOR_BYTES: usize = 4096;

pub(super) fn page_request(id: u64, cursor: Option<&str>) -> JsonValue {
    let mut request = tools_list_request(id);
    if let Some(cursor) = cursor {
        request["params"]["cursor"] = JsonValue::String(cursor.to_owned());
    }
    request
}

pub(super) fn collect(
    timeout: Duration,
    cancellation: Option<&AtomicBool>,
    mut read: impl FnMut(Option<&str>, Duration) -> McpResult<(JsonValue, usize)>,
) -> McpResult<JsonValue> {
    let started = Instant::now();
    let mut cursor: Option<String> = None;
    let mut seen = BTreeSet::new();
    let mut envelope = None;
    let mut tools = Vec::new();
    let mut remaining_bytes = MCP_MAX_MESSAGE_BYTES;
    for _ in 0..MAX_TOOL_PAGES {
        if cancellation.is_some_and(|flag| flag.load(Ordering::Acquire)) {
            return Err(McpError::Cancelled);
        }
        let remaining = timeout.saturating_sub(started.elapsed());
        if remaining.is_zero() {
            return Err(McpError::Timeout {
                timeout_ms: timeout.as_millis(),
                stderr: String::new(),
            });
        }
        let (mut page, bytes) = read(cursor.as_deref(), remaining)?;
        remaining_bytes = remaining_bytes
            .checked_sub(bytes)
            .ok_or(McpError::OutputLimit {
                limit: MCP_MAX_MESSAGE_BYTES,
            })?;
        let fields = page
            .as_object_mut()
            .ok_or_else(|| McpError::Protocol("invalid tools/list result".into()))?;
        let Some(JsonValue::Array(items)) = fields.remove("tools") else {
            return Err(McpError::Protocol(
                "tools/list result requires a tools array".into(),
            ));
        };
        if tools.len() + items.len() > MAX_LISTED_TOOLS {
            return Err(McpError::Protocol(
                "tools/list exceeds the catalog item limit".into(),
            ));
        }
        if tools.is_empty() {
            tools = items;
        } else {
            tools.extend(items);
        }
        cursor = match fields.remove("nextCursor") {
            None | Some(JsonValue::Null) => None,
            Some(JsonValue::String(value))
                if value.len() <= MAX_CURSOR_BYTES && seen.insert(value.clone()) =>
            {
                Some(value)
            }
            _ => {
                return Err(McpError::Protocol(
                    "invalid or repeated tools/list cursor".into(),
                ))
            }
        };
        // Keep the first page's metadata and every tool's schema; never return a partial catalog.
        let first = envelope.get_or_insert(page);
        if cursor.is_none() {
            first["tools"] = JsonValue::Array(tools);
            return Ok(first.take());
        }
    }
    Err(McpError::Protocol(
        "tools/list exceeds the catalog page limit".into(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn paging_rejects_cycles_bad_results_and_exhausted_budgets_without_partial_success() {
        let timeout = Duration::from_secs(2);
        let page = || json!({"tools": [], "nextCursor":"k"});
        let mut calls = 0;
        assert!(collect(timeout, None, |_, _| {
            calls += 1;
            Ok((page(), 32))
        })
        .is_err());
        assert_eq!(calls, 2);
        assert!(collect(timeout, None, |_, _| Ok((json!({}), 2))).is_err());
        assert!(matches!(
            collect(timeout, None, |_, _| Ok((page(), MCP_MAX_MESSAGE_BYTES))),
            Err(McpError::OutputLimit { .. })
        ));
        assert!(collect(timeout, None, |_, _| Ok((
            json!({"tools": vec![0; MAX_LISTED_TOOLS + 1]}),
            16384
        )))
        .is_err());
        let mut pages = 0;
        assert!(collect(timeout, None, |_, _| {
            pages += 1;
            Ok((json!({"tools": [], "nextCursor":pages.to_string()}), 64))
        })
        .is_err());
        assert_eq!(pages, MAX_TOOL_PAGES);
    }

    #[test]
    fn cancelled_or_expired_discovery_does_not_issue_another_page_request() {
        let cancel = AtomicBool::new(false);
        let result = collect(Duration::from_secs(2), Some(&cancel), |cursor, _| {
            assert!(cursor.is_none());
            cancel.store(true, Ordering::Release);
            Ok((json!({"tools": [], "nextCursor":""}), 32))
        });
        assert!(matches!(result, Err(McpError::Cancelled)));
        assert!(matches!(
            collect(Duration::ZERO, None, |_, _| unreachable!()),
            Err(McpError::Timeout { .. })
        ));
    }
}
