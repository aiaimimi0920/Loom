#![cfg_attr(all(test, feature = "scoped-tests"), allow(dead_code, unused_imports))]

use std::collections::hash_map::DefaultHasher;
mod otter_broadcast_queue;
use otter_broadcast_queue::BroadcastReceiver;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::fs;
use std::hash::{Hash, Hasher};
use std::io::{ErrorKind, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use base64::engine::general_purpose::{STANDARD as BASE64, URL_SAFE_NO_PAD as BASE64_URL};
use base64::Engine as _;
use ed25519_dalek::{Signature, Verifier as _, VerifyingKey};
use fs2::FileExt;
use loom_capability_runtime::{
    CapabilityInvocation, CapabilityRuntimeHost, CapabilityRuntimePackage, RuntimeHostLimits,
};
#[cfg(not(test))]
use loom_configuration::default_configuration_root;
use loom_configuration::{
    built_in_registry, render_app_settings_page, render_settings_index, ConfigRegistry,
    FileDocumentStore, ManagedAppId, ManagedAppSet, ManagedConfigError, ManagedConfigErrorCode,
};
use loom_durable::{
    InMemoryRunEvidenceStore, RunEventDraft, RunEvidenceStore, RunStoreError, RunStoreStatus,
    SqliteRunEvidenceStore,
};
use loom_mcp::package::{uninstall_server_package, McpPackageError, MAX_MCP_SERVER_PACKAGE_BYTES};
use loom_mcp::{McpClient, McpServerConfig, McpTransport};
use loom_otter_bridge::{
    capabilities_updated_event, instantiate_workflow, sync_workflow, update_workflow_node,
    HOOK_BRIDGE_PORT,
};
use loom_plugin_security::{generate_signing_key, sign_message, SigningKeyDocument, TrustPolicy};
use loom_protocol::{
    device_session_signature_message, is_safe_package_id, is_safe_publisher_id,
    negotiate_extension_features, validate_extension_message, ArtRuntimeManifest,
    CapabilityErrorCode, ContributionSnapshot, DeviceSessionChallengeRequest,
    DeviceSessionChallengeResponse, DeviceSessionIssueRequest, DeviceSessionIssueResponse,
    ExtensionBridgeError, ExtensionBridgeRequest, ExtensionBridgeResponse, ExtensionBridgeStatus,
    ExtensionCommandInvokeRequest, ExtensionError, ExtensionHandshakeRequest, ExtensionInvocation,
    ExtensionMessage, ExtensionResourceKind, ExtensionResourceRef, ExtensionResourceUpload,
    ExtensionResult, ExtensionResultStatus, ExtensionSnapshotEvent, ExtensionSnapshotEventParams,
    ExtensionTarget, HookEvent, LiveBinaryFrame, LiveConditionOperator, LiveControlEnvelope,
    LiveControlMessage, LiveDeviceRole, LiveObservation, LiveObservationCapability,
    LiveObservationConfidence, LiveObservationSource, LiveObservationState, LiveScreenshotSession,
    LiveSessionState, LiveTriggerAudit, LiveTriggerBinding, LiveTriggerCondition,
    LiveTriggerOutcome, LiveVisibilityState, OtterArtAck, OtterArtCancelRequest,
    OtterArtCapability, OtterArtExecuteRequest, OtterArtFailure, OtterArtPortValue,
    OtterArtPreviewCommit, OtterArtProgress, OtterArtResourcesReleaseRequest, OtterArtResultCommit,
    OtterCapabilities, OtterHandshakeResponse, OtterRequest, OtterRequestStatus, OtterResponse,
    OtterTransportMode, PublisherTrustRecord, SurfaceActionCancelRequest, SurfaceActionStatus,
    SurfaceConfirmationDecision, SurfaceEvent, SurfaceExecutionFailure, SurfaceHostCapabilities,
    SurfaceInstanceMode, SurfaceInstancePersistence, SurfaceLifecycleEvent, SurfaceNode,
    SurfacePatch, SurfacePortValue, SurfacePreviewCommit, SurfaceResourceDescriptor,
    SurfaceResourceKind, SurfaceResourceTransport, SurfaceResourceTransportKind,
    SurfaceResultCommit, SurfaceRuntimeKind, SurfaceSnapshot, CAPABILITY_API_VERSION,
    DEVICE_SESSION_PROTOCOL_VERSION, EXTENSION_EVENT_SNAPSHOT_UPDATED, EXTENSION_PROTOCOL,
    HOOK_EVENT_CACHE_CONTROL, HOOK_EVENT_SETTINGS_UPDATED, SURFACE_EVENT_CONFIRMATION_REQUEST,
    SURFACE_EVENT_DISPOSE, SURFACE_EVENT_GENERATION, SURFACE_EVENT_LIFECYCLE, SURFACE_EVENT_PATCH,
    SURFACE_EVENT_SNAPSHOT,
};
use loom_shared_image::{SharedImageError, SharedImageFormat, SharedImageInfo, SharedImageStore};
use loom_tool_registry::art_settings::{
    apply_settings_metadata, art_is_locally_authored, art_parameter_definitions,
    credential_value_type_matches_parameter, validate_parameter_value, ArtParameterDefinition,
    ArtSettingsStore, ArtUpdateSource, ArtUserSettings,
};
use loom_tool_registry::credentials::{
    CredentialInput, CredentialScope, CredentialStore, CredentialValueType,
};
use loom_tool_registry::network_policy::{
    get_bounded, secure_client, validate_outbound_url, OutboundPolicy,
};
#[cfg(test)]
use loom_tool_registry::WorkflowExecutionBindings;
use loom_tool_registry::{
    framework::{read_dependencies, FrameworkRegistry},
    ToolDefinition, ToolExecution, ToolRegistry, ToolRegistryError,
};
use loom_workflow_runtime::{
    execute_tool_with_workflows_and_relay, workflow_node_tool_ids, WorkflowRuntimeError,
};
use loom_workflow_store::{WorkflowStore, WorkflowStoreError};
use rand_core::{OsRng, RngCore};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest as _, Sha256};
use uuid::Uuid;

mod account_login;
mod asset_library;
mod cloud_relay;
mod companion_config;
mod connected_users;
mod hosted_accounts;
mod local_art;
mod mcp_share_tokens;
mod otter_sync;
mod terminal_relay;
/// Shuts down the process-wide native download engine only during normal daemon process exit.
pub fn shutdown_download_engine() {
    asset_library::shutdown_download_engine();
}
mod ai_gateway;
mod ai_models;
mod capability_resources;
mod http_body_admission;
mod http_request;
mod listener_events;
mod naccount;
mod orch_uplink;
mod otter_canvas;
mod otter_locale;
mod otter_pin_interaction;
mod otter_shortcuts;
mod otter_visual_inbox;
mod otter_visual_tools;
mod otter_visual_wire;
mod otter_watermark;
mod periodic_maintenance;
pub use listener_events::DaemonShutdown;
use listener_events::ListenerEvents;
mod projection_settings;
mod request_executor;
mod surface_actions;
mod surface_resources;
mod surface_store;
mod wall_store;

use wall_store::{SharedWallStore, WallStore, WallStoreError};

use ai_gateway::{
    build_ai_gateway, AiGatewayConfig, AiGatewayConfigUpdate, AiGatewayRelayError, AiGatewayStatus,
    SharedAiGateway,
};
#[cfg(test)]
use ai_gateway::{AiChatCompletionOutcome, AiGatewayEndpointConfig, AiGatewayService};
use capability_resources::{
    CapabilityResourceBroker, CapabilityResourceError, SharedCapabilityResourceBroker,
};
use http_request::*;
mod offline_peers;
use request_executor::{
    BoundedRequestExecutor, RequestExecutorConfig, RequestExecutorStatus, SubmitError,
};
use surface_actions::{SharedSurfaceActionExecutor, SurfaceActionExecutor};
use surface_resources::{
    SharedSurfaceResourceStore, SurfaceResourceGcOutcome, SurfaceResourceStore,
    SurfaceResourceStoreError, DEFAULT_RESOURCE_GC_MIN_AGE_MILLIS, MAX_SURFACE_RESOURCE_BYTES,
    MIN_RESOURCE_GC_AGE_MILLIS,
};
use surface_store::{
    SharedSurfaceInstanceStore, SurfaceInstanceRecord, SurfaceInstanceStore, SurfaceStoreError,
};

// Responsibility-focused daemon implementation slices share the crate root to preserve the public API.
include!("runtime/daemon_config.rs");
include!("runtime/capability_runtime_state.rs");
include!("runtime/capability_dispatch_registry.rs");
include!("runtime/daemon_lifecycle.rs");
include!("runtime/connection_dispatch.rs");
include!("runtime/request_concurrency.rs");
include!("runtime/connection_read_admission.rs");
include!("runtime/http_routing.rs");
include!("runtime/capability_plugin_api.rs");
include!("runtime/capability_plugin_settings.rs");
include!("runtime/capability_plugin_catalog_api.rs");
include!("runtime/capability_plugin_runtime_api.rs");
include!("runtime/secure_persistence.rs");
include!("runtime/mcp_persistence_models.rs");
include!("runtime/settings_ocr_runtime.rs");
include!("runtime/otter_bridge_connections.rs");
include!("runtime/otter_bridge_liveness.rs");
include!("runtime/otter_bridge_extension_command.rs");
include!("runtime/otter_bridge_state.rs");
const LOCAL_REGISTRY_HOST: &str = "device-000-local";
include!("runtime/device_registry_store.rs");
mod connection_discovery;
mod connection_policy;
mod lan_http;
mod lan_http_live;
mod lan_http_surface;
mod lan_http_wall;
mod lan_listener;
include!("runtime/otter_connection_requests.rs");
include!("runtime/otter_connection_routes.rs");
include!("runtime/otter_connection_lease.rs");
include!("runtime/device_pairing_budget.rs");
mod projection_edit;
include!("runtime/projection_snapshot.rs");
include!("runtime/projection_store.rs");
include!("runtime/projection_routes.rs");
include!("runtime/projection_settings_routes.rs");
include!("runtime/projection_v2_owner.rs");
include!("runtime/projection_v2_api.rs");
include!("runtime/device_auth.rs");
include!("runtime/wall_routes.rs");
include!("runtime/wall_image_routes.rs");
include!("runtime/wall_surface_models.rs");
include!("runtime/wall_surface_views.rs");
include!("runtime/wall_surface_routes.rs");
include!("runtime/wall_input_models.rs");
include!("runtime/wall_input_control.rs");
include!("runtime/wall_input_routes.rs");
include!("runtime/live_session_state.rs");
include!("runtime/live_session_state_helpers.rs");
include!("runtime/live_session_events.rs");
include!("runtime/live_session_media.rs");
include!("runtime/live_media_diagnostics.rs");
include!("runtime/live_media_representation.rs");
include!("runtime/live_video_negotiation.rs");
include!("runtime/live_session_control.rs");
include!("runtime/live_session_local_control.rs");
include!("runtime/live_session_input.rs");
include!("runtime/live_session_observation.rs");
include!("runtime/live_session_triggers.rs");
include!("runtime/live_session_trigger_evaluation.rs");
include!("runtime/live_session_local_trigger.rs");
include!("runtime/live_session_local_trigger_operations.rs");
include!("runtime/live_session_trigger_dispatch.rs");
include!("runtime/live_session_routes.rs");
include!("runtime/live_session_create.rs");
include!("runtime/live_session_direct_viewer.rs");

include!("runtime/live_source_binding.rs");
include!("runtime/live_session_route_support.rs");
include!("runtime/live_media_device_grant.rs");
include!("runtime/live_media_transport.rs");
#[path = "runtime/live_media_send.rs"]
mod live_media_send;
include!("runtime/live_media_websocket.rs");
include!("runtime/wall_media_encoding.rs");
include!("runtime/wall_png_cache.rs");
include!("runtime/wall_live_media.rs");
include!("runtime/route_dispatch.rs");
include!("runtime/management_ui_routes.rs");
include!("runtime/ai_gateway_routes.rs");
include!("runtime/unified_store_routes.rs");
include!("runtime/mcp_share_server.rs");
include!("runtime/mcp_share_handlers.rs");
include!("runtime/device_hierarchy_routes.rs");
#[path = "runtime/asset_library_art_graph.rs"]
mod asset_library_art_graph;
#[path = "runtime/asset_library_capability_dependencies.rs"]
mod asset_library_capability_dependencies;
#[path = "runtime/asset_library_dependencies.rs"]
mod asset_library_dependencies;
include!("runtime/asset_library_install.rs");
include!("runtime/route_dispatch/surfaces_devices.rs");
include!("runtime/route_dispatch/mcp_art.rs");
include!("runtime/route_dispatch/framework_tools.rs");
include!("runtime/route_dispatch/settings_runs.rs");
include!("runtime/device_deduplication.rs");
include!("runtime/device_handlers.rs");
include!("runtime/surface_stream_poll.rs");
include!("runtime/surface_request_models.rs");
include!("runtime/surface_resource_leases.rs");
include!("runtime/surface_instance_routes.rs");
include!("runtime/surface_lifecycle.rs");
include!("runtime/surface_commit_events.rs");
include!("runtime/surface_javascript_source.rs");
include!("runtime/surface_remount_state.rs");
include!("runtime/surface_instance_mounting.rs");
include!("runtime/surface_host_routes.rs");
include!("runtime/settings_mcp_servers.rs");
include!("runtime/mcp_server_lifecycle.rs");
include!("runtime/mcp_tool_execution.rs");
include!("runtime/art_lifecycle.rs");
include!("runtime/art_install_result.rs");
include!("runtime/art_management.rs");
include!("runtime/art_updates_publisher.rs");
include!("runtime/publisher_store.rs");
include!("runtime/art_store_install_publish.rs");
include!("runtime/framework_diagnostics_trust.rs");
include!("runtime/publisher_framework_tools.rs");
include!("runtime/tool_capability_helpers.rs");
include!("runtime/python_art_io.rs");
include!("runtime/python_art_discovery.rs");
include!("runtime/tool_execution.rs");
include!("runtime/shared_image_routes.rs");
include!("runtime/settings_workflow_routes.rs");
include!("runtime/canvas_workflow_persistence.rs");
include!("runtime/canvas_bridge_routes.rs");
include!("runtime/otter_canvas_preview_session.rs");
include!("runtime/otter_art_request_lifecycle.rs");
include!("runtime/otter_canvas_live_persistence.rs");
include!("runtime/capability_extension_resources.rs");
include!("runtime/capability_extension_state.rs");
include!("runtime/capability_extension_authorization.rs");
include!("runtime/capability_extension_bridge.rs");
include!("runtime/capability_extension_responses.rs");
include!("runtime/otter_bridge_server.rs");
include!("runtime/local_capability_manifest.rs");
include!("runtime/otter_bridge_websocket.rs");
#[cfg(target_os = "windows")]
#[path = "runtime/otter_live_dib.rs"]
mod win32_otter_live_dib;
include!("runtime/otter_live_window_capture.rs");
include!("runtime/otter_live_chrome_curves.rs");
include!("runtime/otter_live_chrome_links.rs");
include!("runtime/otter_live_windows.rs");
include!("runtime/otter_canvas_cache.rs");
include!("runtime/otter_canvas_sources.rs");
include!("runtime/otter_protocol_dispatch.rs");
include!("runtime/otter_art_execution.rs");
include!("runtime/otter_art_results_broadcast.rs");
include!("runtime/surface_recovery_errors.rs");
include!("runtime/workflow_error_responses.rs");
include!("runtime/capability_command_dispatch.rs");
include!("runtime/capability_invocation.rs");
include!("runtime/run_http_responses.rs");

#[cfg(all(
    test,
    any(
        not(feature = "scoped-tests"),
        feature = "test-canvas",
        feature = "test-live",
        feature = "test-wall",
        feature = "test-projection",
        feature = "test-art",
        feature = "test-cloud",
        feature = "test-suite",
    )
))]
mod tests {
    // Only explicit joint gates can replace the receiver process. No daemon
    // endpoint, real profile or source-side admin token is passed to the launcher.
    #[cfg(any(
        not(feature = "scoped-tests"),
        feature = "test-art",
        feature = "test-projection",
        all(windows, feature = "test-live")
    ))]
    fn joint_receiver(exe: &std::path::Path) -> std::process::Command {
        let Some(script) = std::env::var_os("OTTER_JOINT_RECEIVER_LAUNCHER") else {
            return std::process::Command::new(exe);
        };
        let path = std::path::Path::new(&script);
        assert!(path.is_absolute() && path.is_file());
        let mut command = std::process::Command::new("python");
        command.arg("-I").arg(path).arg(exe);
        command
    }

    include!("tests/support_core.rs");
    include!("tests/support_runtime.rs");
    include!("tests/support_packages.rs");
    include!("tests/support_live_wall.rs");
    include!("tests/suite/part_35.rs");

    #[cfg(not(any(not(feature = "scoped-tests"), feature = "test-wall")))]
    mod wall_http {
        pub(super) use super::wall_http_client::*;
    }

    #[cfg(any(not(feature = "scoped-tests"), feature = "test-art"))]
    include!("tests/local_art_http.rs");
    #[cfg(any(not(feature = "scoped-tests"), feature = "test-art"))]
    include!("tests/local_bridge_security.rs");
    #[cfg(any(not(feature = "scoped-tests"), feature = "test-art"))]
    include!("tests/otter_bridge_liveness.rs");

    #[cfg(any(not(feature = "scoped-tests"), feature = "test-projection"))]
    include!("tests/projection_http.rs");

    #[cfg(any(not(feature = "scoped-tests"), feature = "test-wall"))]
    include!("tests/wall_http.rs");
    #[cfg(any(not(feature = "scoped-tests"), feature = "test-wall"))]
    include!("tests/wall_png_benchmark.rs");
    #[cfg(any(not(feature = "scoped-tests"), feature = "test-wall"))]
    include!("tests/wall_png_cache.rs");

    #[cfg(any(not(feature = "scoped-tests"), feature = "test-canvas"))]
    include!("tests/otter_canvas_cache.rs");
    #[cfg(any(not(feature = "scoped-tests"), feature = "test-canvas"))]
    include!("tests/otter_canvas_sources.rs");
    #[cfg(any(not(feature = "scoped-tests"), feature = "test-canvas"))]
    include!("tests/otter_live_chrome_curves.rs");
    #[cfg(any(not(feature = "scoped-tests"), feature = "test-canvas"))]
    include!("tests/suite/part_15.rs");
    #[cfg(any(not(feature = "scoped-tests"), feature = "test-canvas"))]
    include!("tests/suite/part_16.rs");

    #[cfg(any(not(feature = "scoped-tests"), feature = "test-live"))]
    include!("tests/connection_read_admission.rs");
    #[cfg(any(not(feature = "scoped-tests"), feature = "test-live"))]
    include!("tests/maintenance_isolation.rs");
    #[cfg(any(not(feature = "scoped-tests"), feature = "test-live"))]
    include!("tests/live_media_diagnostics.rs");
    #[cfg(any(not(feature = "scoped-tests"), feature = "test-live"))]
    include!("tests/live_media_connection_cleanup.rs");
    #[cfg(any(not(feature = "scoped-tests"), feature = "test-live"))]
    include!("tests/live_video_negotiation.rs");
    #[cfg(any(not(feature = "scoped-tests"), feature = "test-live"))]
    include!("tests/live_video_socket.rs");
    #[cfg(any(not(feature = "scoped-tests"), feature = "test-live"))]
    include!("tests/live_media_device_auth.rs");
    #[cfg(any(not(feature = "scoped-tests"), feature = "test-live"))]
    include!("tests/live_jpeg.rs");
    #[cfg(any(
        not(feature = "scoped-tests"),
        feature = "test-live",
        feature = "test-wall"
    ))]
    include!("tests/live_h264_continuity.rs");
    #[cfg(any(not(feature = "scoped-tests"), feature = "test-live"))]
    include!("tests/device_deduplication.rs");
    #[cfg(any(not(feature = "scoped-tests"), feature = "test-live"))]
    include!("tests/suite/part_38.rs");
    #[cfg(any(not(feature = "scoped-tests"), feature = "test-live"))]
    include!("tests/suite/part_39.rs");
    #[cfg(any(not(feature = "scoped-tests"), feature = "test-live"))]
    include!("tests/suite/part_40.rs");
    #[cfg(any(not(feature = "scoped-tests"), feature = "test-live"))]
    include!("tests/suite/part_41.rs");

    #[cfg(any(not(feature = "scoped-tests"), feature = "test-cloud"))]
    include!("tests/cloud_package_install.rs");
    #[cfg(any(not(feature = "scoped-tests"), feature = "test-cloud"))]
    include!("tests/cloud_capability_update.rs");
    #[cfg(any(not(feature = "scoped-tests"), feature = "test-cloud"))]
    include!("tests/cloud_mcp_install.rs");
    #[cfg(all(windows, any(not(feature = "scoped-tests"), feature = "test-cloud")))]
    include!("tests/cloud_art_dependencies.rs");
    #[cfg(all(windows, any(not(feature = "scoped-tests"), feature = "test-cloud")))]
    include!("tests/cloud_art_graph.rs");
    #[cfg(all(windows, any(not(feature = "scoped-tests"), feature = "test-cloud")))]
    include!("tests/cloud_art_framework_dependencies.rs");
    #[cfg(all(windows, any(not(feature = "scoped-tests"), feature = "test-cloud")))]
    include!("tests/cloud_official_art_trial.rs");
    #[cfg(all(windows, any(not(feature = "scoped-tests"), feature = "test-cloud")))]
    include!("tests/cloud_official_runtime_readback.rs");
    #[cfg(all(windows, any(not(feature = "scoped-tests"), feature = "test-cloud")))]
    include!("tests/cloud_art_capability_dependencies.rs");
    #[cfg(any(not(feature = "scoped-tests"), feature = "test-cloud"))]
    include!("tests/cloud_application_install.rs");
    #[cfg(any(not(feature = "scoped-tests"), feature = "test-cloud"))]
    include!("tests/cloud_art_execution.rs");
    #[cfg(any(not(feature = "scoped-tests"), feature = "test-cloud"))]
    include!("tests/management_ui_edition.rs");
    #[cfg(any(not(feature = "scoped-tests"), feature = "test-cloud"))]
    include!("tests/hybrid_workflow_relay.rs");
    #[cfg(any(not(feature = "scoped-tests"), feature = "test-cloud"))]
    include!("tests/m4_hub_mcp_sync.rs");

    #[cfg(any(not(feature = "scoped-tests"), feature = "test-suite"))]
    include!("tests/suite_all.rs");
}
