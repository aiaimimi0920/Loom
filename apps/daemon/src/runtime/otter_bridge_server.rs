// Accepts Otter bridge sockets and delegates each connection to a tracked worker.
fn run_otter_bridge_websocket_server(
    mut listener: ListenerEvents,
    identity: Arc<loom_local_channel::ServerIdentity>,
    stopped: Arc<AtomicBool>,
    connected_clients: Arc<AtomicUsize>,
    extension_clients: Arc<AtomicUsize>,
    ocr_text_clients: Arc<AtomicUsize>,
    connections: OtterBridgeConnections,
    broadcast_hub: OtterBridgeBroadcastHub,
    capability_runtime: SharedCapabilityRuntime,
    capability_resources: SharedCapabilityResourceBroker,
    surface_resources: SharedSurfaceResourceStore,
    mcp_servers: SharedMcpServerStore,
    tool_registry: ToolRegistry,
    workflow_store: WorkflowStore,
    settings: SharedLoomSettingsStore,
    shared_images: SharedImageStoreHandle,
    framework_registry: FrameworkRegistry,
    control_plane_root: PathBuf,
    workflow_root: PathBuf,
    run_store: SharedRunStore,
    surface_instances: SharedSurfaceInstanceStore,
    surface_actions: SharedSurfaceActionExecutor,
) {
    loop {
        if stopped.load(Ordering::Acquire) {
            return;
        }

        connections.reap_finished();
        match listener.accept() {
            Ok((stream, _)) => {
                if connections.at_capacity() {
                    continue;
                }
                if let Err(error) = stream.set_nonblocking(false) {
                    eprintln!("loom bridge worker socket setup failed: {error}");
                    continue;
                }
                let Ok(interrupt) = stream.try_clone() else {
                    continue;
                };
                let identity = Arc::clone(&identity);
                let connection_cancelled = connections.cancellation();
                let idle_timeout = connections.idle_timeout();
                let connected_clients = Arc::clone(&connected_clients);
                let extension_clients = Arc::clone(&extension_clients);
                let ocr_text_clients = Arc::clone(&ocr_text_clients);
                let broadcast_hub = broadcast_hub.clone();
                let capability_runtime = Arc::clone(&capability_runtime);
                let capability_resources = Arc::clone(&capability_resources);
                let surface_resources = Arc::clone(&surface_resources);
                let mcp_servers = Arc::clone(&mcp_servers);
                let tool_registry = tool_registry.clone();
                let workflow_store = workflow_store.clone();
                let settings = Arc::clone(&settings);
                let shared_images = Arc::clone(&shared_images);
                let framework_registry = framework_registry.clone();
                let control_plane_root = control_plane_root.clone();
                let workflow_root = workflow_root.clone();
                let run_store = Arc::clone(&run_store);
                let surface_instances = Arc::clone(&surface_instances);
                let surface_actions = Arc::clone(&surface_actions);
                let (done, completion) = listener_events::NotifyOnFinish::pair(&listener.wake);
                let worker = thread::Builder::new()
                    .name("otter-bridge-client".into())
                    .spawn(move || {
                        let _completion = completion;
                        handle_otter_bridge_websocket_connection(
                            stream,
                            identity,
                            connection_cancelled,
                            idle_timeout,
                            connected_clients,
                            extension_clients,
                            ocr_text_clients,
                            broadcast_hub,
                            capability_runtime,
                            capability_resources,
                            surface_resources,
                            mcp_servers,
                            tool_registry,
                            workflow_store,
                            settings,
                            shared_images,
                            framework_registry,
                            control_plane_root,
                            workflow_root,
                            run_store,
                            surface_instances,
                            surface_actions,
                        );
                    });
                if let Ok(worker) = worker {
                    connections.track(worker, interrupt, done);
                }
            }
            Err(error) if error.kind() == ErrorKind::WouldBlock => {
                if let Err(error) = listener.wait(None) {
                    eprintln!("loom bridge listener wait failed: {error}");
                    return;
                }
            }
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(_) => return,
        }
    }
}
