// Keep Surface store internals in one private lexical module while separating
// persistence, lifecycle, event, validation, and JSON mutation responsibilities.
include!("surface_store/model.rs");
mod canonical_fragment;
mod disk_json;
mod lazy_state;
pub(crate) use lazy_state::{with_resource_projection, LazyState};
mod result_payload;
use result_payload::{freeze_result, StoredResult};
include!("surface_store/read_create.rs");
include!("surface_store/attachments.rs");
include!("surface_store/ephemeral.rs");
include!("surface_store/ephemeral_events.rs");
include!("surface_store/lifecycle_results.rs");
include!("surface_store/events_confirmations.rs");
include!("surface_store/cancel_persist.rs");
include!("surface_store/validation.rs");
include!("surface_store/resource_json_ops.rs");
include!("surface_store/json_pointer.rs");

#[cfg(test)]
mod tests {
    include!("surface_store/tests/fixtures.rs");
    include!("surface_store/tests/json_pointer.rs");
    include!("surface_store/tests/persistence.rs");
    include!("surface_store/tests/generation_failure.rs");
    include!("surface_store/tests/result_payload.rs");
    include!("surface_store/tests/events_lifecycle.rs");
    include!("surface_store/tests/projection_expiry.rs");
    include!("surface_store/tests/ephemeral.rs");
    include!("surface_store/tests/ephemeral_events.rs");
}
