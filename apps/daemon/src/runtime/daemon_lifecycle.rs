// Daemon construction, owned runtime state, binding, serving, and shutdown.
pub struct LoomDaemon {
    listener: ListenerEvents,
    shutdown: DaemonShutdown,
    runtime: Arc<DaemonRuntime>,
    request_executor: RequestExecutorConfig,
}

#[cfg(test)]
static TEST_BOUND_DAEMON_TOKENS: OnceLock<Mutex<HashMap<u16, String>>> = OnceLock::new();

#[cfg(test)]
fn record_test_bound_daemon_token(port: u16, token: &str) {
    TEST_BOUND_DAEMON_TOKENS
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .expect("record test daemon token")
        .insert(port, token.to_owned());
}

#[cfg(test)]
fn test_bound_daemon_token(port: u16) -> Option<String> {
    TEST_BOUND_DAEMON_TOKENS
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .expect("read test daemon token")
        .get(&port)
        .cloned()
}

impl LoomDaemon {
    pub fn bind(config: DaemonConfig) -> Result<Self> {
        Self::bind_with_shutdown_handler(config, |_| Ok(()))
    }

    /// Register the stop signal before the discovery manifest advertises this daemon.
    pub fn bind_with_shutdown_handler(
        mut config: DaemonConfig,
        register: impl FnOnce(DaemonShutdown) -> Result<()>,
    ) -> Result<Self> {
        if config.surface_resource_gc_min_age_ms < MIN_RESOURCE_GC_AGE_MILLIS {
            anyhow::bail!(
                "Surface resource GC minimum age must be at least {MIN_RESOURCE_GC_AGE_MILLIS} ms"
            );
        }
        let allow_private_lan_bind = config.allow_lan_management && {
            let trimmed = config.host.trim().trim_matches(['[', ']']);
            trimmed == "0.0.0.0"
                || trimmed == "::"
                || trimmed
                    .parse::<IpAddr>()
                    .is_ok_and(|ip| match ip.to_canonical() {
                        IpAddr::V4(v4) => v4.is_private(),
                        IpAddr::V6(v6) => (v6.segments()[0] & 0xfe00) == 0xfc00,
                    })
        };
        if !config.tls_terminated && !allow_private_lan_bind && !is_loopback_bind_host(&config.host)
        {
            anyhow::bail!(
                "loom daemon refuses plaintext non-loopback bind {}; place it behind an authenticated TLS terminator (LOOM_TLS_TERMINATED=1) or set LOOM_ALLOW_LAN_MANAGEMENT=1 for private home-LAN binds",
                config.host
            );
        }
        if config.manifest_dir.is_some() && !is_loopback_bind_host(&config.host) {
            anyhow::bail!(
                "loom discovery manifest requires a loopback bind host, got {}",
                config.host
            );
        }
        let listener = TcpListener::bind((config.host.as_str(), config.port))
            .with_context(|| format!("bind loom daemon to {}:{}", config.host, config.port))?;
        let listener = ListenerEvents::new(listener).context("register daemon listener")?;
        let shutdown = DaemonShutdown::new(&listener);
        register(shutdown.clone())?;
        let local_addr = listener
            .local_addr()
            .context("read daemon local addr for manifest")?;
        let control_plane_root = config.control_plane_root.take().unwrap_or_else(|| {
            #[cfg(test)]
            {
                std::env::temp_dir().join(format!("loom-daemon-test-{}", Uuid::new_v4()))
            }
            #[cfg(not(test))]
            {
                std::env::var_os("LOOM_CONTROL_PLANE_ROOT")
                    .map(PathBuf::from)
                    .or_else(|| {
                        std::env::current_exe()
                            .ok()
                            .and_then(|exe| {
                                loom_local_data::resolve_portable_root(&exe).ok().flatten()
                            })
                            .map(|portable| portable.join("control-plane"))
                    })
                    .unwrap_or_else(default_control_plane_root)
            }
        });
        let config_root = config.configuration_root.take().unwrap_or_else(|| {
            #[cfg(test)]
            {
                control_plane_root.join("configuration")
            }
            #[cfg(not(test))]
            {
                std::env::var_os("LOOM_CONFIGURATION_ROOT")
                    .map(PathBuf::from)
                    .unwrap_or_else(default_configuration_root)
            }
        });
        let ai_gateway = build_ai_gateway(config.ai_gateway, Some(&control_plane_root))?;
        repair_legacy_control_plane_permissions(&control_plane_root).with_context(|| {
            format!(
                "repair Loom control-plane permissions in {}",
                control_plane_root.display()
            )
        })?;
        let auth_token = resolve_daemon_auth_token(config.auth_token.take(), &control_plane_root)?;
        #[cfg(test)]
        record_test_bound_daemon_token(local_addr.port(), &auth_token);
        let settings_base_url = settings_url_with_token(
            &std::env::var("LOOM_SETTINGS_BASE_URL")
                .unwrap_or_else(|_| format!("http://{local_addr}/settings")),
            &auth_token,
        );
        let mut run_store: Box<dyn RunEvidenceStore> = match &config.run_store {
            RunStoreConfig::Memory => Box::new(InMemoryRunEvidenceStore::default()),
            RunStoreConfig::Sqlite(path) => {
                Box::new(SqliteRunEvidenceStore::open(path).map_err(|error| {
                    anyhow::anyhow!("open Loom run store `{}`: {error}", path.display())
                })?)
            }
        };
        run_store
            .recover_interrupted_runs()
            .map_err(|error| anyhow::anyhow!("recover Loom run store: {error}"))?;
        let run_store_status = run_store.status();
        let mut capability_manifest = None;
        if let Some(manifest_dir) = config.manifest_dir.as_deref() {
            match write_local_capability_manifest(
                manifest_dir,
                local_addr,
                Some(auth_token.as_str()),
            ) {
                Ok(owner) => capability_manifest = Some(owner),
                Err(error) => handle_capability_manifest_error(local_addr, error)?,
            }
        }
        let request_executor = config.request_executor;
        let settings_store =
            LoomSettingsStore::new(control_plane_root.join("settings").join("settings.json"));
        apply_runtime_settings(&settings_store.settings);
        let mcp_servers = Arc::new(Mutex::new(load_persisted_mcp_servers(&control_plane_root)));
        let tool_registry = ToolRegistry::new(control_plane_root.join("tools"))
            .with_control_plane_root(&control_plane_root);
        let workflow_store = WorkflowStore::new(control_plane_root.join("workflows"));
        let mut bridge_runtime = OtterBridgeRuntime::new(control_plane_root.join("workflows"));
        bridge_runtime.discovery = capability_manifest;
        let hook_bridge = Arc::new(Mutex::new(bridge_runtime));
        let surface_instances = Arc::new(Mutex::new(
            SurfaceInstanceStore::new(
                control_plane_root
                    .join("surface-instances")
                    .join("instances.json"),
            )
            .context("open Surface instance store")?,
        ));
        let surface_resources = Arc::new(Mutex::new(
            SurfaceResourceStore::new_with_gc_min_age(
                control_plane_root.join("surface-resources"),
                config.surface_resource_gc_min_age_ms,
            )
            .context("open Surface resource store")?,
        ));
        // Startup is the one moment the whole reference set is knowable and nothing is mid-flight:
        // every lease minted by the previous process is either persisted or gone, and no request has
        // been accepted yet. Objects whose carrying instance was deleted while the daemon was down
        // are collected here; a running daemon collects on delete instead.
        let walls = Arc::new(
            WallStore::open(&control_plane_root.join("walls")).context("open wall store")?,
        );
        if config.discover_local_displays {
            walls.enable_local_display_discovery();
        }
        collect_surface_resource_garbage_logged(
            &surface_instances,
            &surface_resources,
            "startup",
            &walls,
        );
        let capability_resources =
            CapabilityResourceBroker::open(control_plane_root.join("capability-resources"))
                .context("open Capability Plugin resource broker")?;
        let surface_actions = Arc::new(
            SurfaceActionExecutor::new(
                Arc::clone(&mcp_servers),
                tool_registry.clone(),
                workflow_store.clone(),
                FrameworkRegistry::new(&control_plane_root),
                control_plane_root.to_path_buf(),
                Arc::clone(&surface_instances),
                Arc::clone(&surface_resources),
                Arc::clone(&hook_bridge),
            )
            .context("start Surface action executor")?,
        );
        surface_actions.recover_pending();
        let capability_runtime =
            build_capability_runtime_with_ai(&control_plane_root, Arc::clone(&ai_gateway))?;
        let capability_dispatch = Arc::new(CapabilityDispatchRegistry::with_core_commands(
            Arc::clone(&capability_runtime),
        ));
        let offline_peers = offline_peers::OfflinePeers::new(&control_plane_root)?;
        let loom_id = offline_peers.loom_id()?;
        let runtime = DaemonRuntime {
            shutting_down: AtomicBool::new(false),
            local_art_tasks: local_art::Tasks::default(),
            offline_peers,
            projection_owner: ProjectionOwner::new(control_plane_root.to_path_buf())?,
            run_store: Arc::new(Mutex::new(run_store)),
            auth_token,
            config_registry: Arc::new(built_in_registry()),
            config_store: FileDocumentStore::new(config_root),
            mcp_servers,
            tool_registry,
            workflow_store,
            canvas_workflow_root: control_plane_root.join("canvas-workflows"),
            framework_registry: FrameworkRegistry::new(&control_plane_root),
            control_plane_root: control_plane_root.to_path_buf(),
            bundled_art_sha256_allowlist: config.bundled_art_sha256_allowlist,
            hook_bridge,
            device_registry: Arc::new(Mutex::new(
                DeviceRegistryStore::new_with_identity(
                    control_plane_root.join("settings").join("devices.json"),
                    local_addr,
                    Some(&loom_id),
                )
                .context("open device registry")?,
            )),
            live_sessions: Arc::new(LiveSessionStore::new()),
            walls,
            surface_instances,
            surface_actions,
            surface_resources,
            capability_resources,
            settings: Arc::new(Mutex::new(settings_store)),
            shared_images: Arc::new(Mutex::new(SharedImageStore::new())),
            settings_base_url,
            mcp_registry_endpoint: config.mcp_registry_endpoint,
            allow_remote_management_host: config.tls_terminated || config.allow_lan_management,
            enable_management_ui: config.enable_management_ui,
            ai_gateway,
            capability_runtime,
            capability_dispatch,
            run_store_status,
            request_executor_status: request_executor.status(),
            serialized_route_lock: Mutex::new(()),
            #[cfg(test)]
            serialized_route_observer: None,
            #[cfg(test)]
            request_submission_observer: None,
            #[cfg(test)]
            shutdown_observer: None,
            #[cfg(test)]
            connection_accept_observer: None,
            #[cfg(test)]
            maintenance_observer: None,
        };
        let runtime = Arc::new(runtime);
        {
            let store = runtime
                .device_registry
                .lock()
                .map_err(|_| anyhow::anyhow!("device registry lock poisoned"))?;
            if store.lan.endpoint().is_some() {
                store.lan.bind_runtime(Arc::downgrade(&runtime))?;
            }
        }
        Ok(Self {
            shutdown,
            listener,
            runtime,
            request_executor,
        })
    }

    pub fn local_addr(&self) -> Result<SocketAddr> {
        self.listener.local_addr().context("read daemon local addr")
    }

    pub fn shutdown_handle(&self) -> DaemonShutdown {
        self.shutdown.clone()
    }

    /// Application entry: socket, read completion, explicit shutdown, or admission deadline.
    pub fn serve(self) -> Result<()> {
        self.serve_with(None)
    }

    /// Compatibility for synchronous library callers with their own std channel. Only this
    /// adapter needs a bounded check for a stop signal that cannot wake an OS selector.
    pub fn serve_until(self, shutdown: Receiver<()>) -> Result<()> {
        self.serve_with(Some(shutdown))
    }

    fn serve_with(mut self, mut legacy_stop: Option<Receiver<()>>) -> Result<()> {
        self.runtime
            .device_registry
            .lock()
            .map_err(|_| anyhow::anyhow!("device registry lock poisoned"))?
            .lan
            .bind_runtime(Arc::downgrade(&self.runtime))?;
        let _discovery =
            connection_discovery::Announcer::start(Arc::clone(&self.runtime.device_registry))?;
        let worker_runtime = Arc::clone(&self.runtime);
        let mut executor = match self.request_executor {
            RequestExecutorConfig::Inline => None,
            RequestExecutorConfig::Bounded {
                workers,
                queue_capacity,
            } => Some(BoundedRequestExecutor::new(
                "loom-request",
                workers,
                queue_capacity,
                move |job: RequestJob| handle_request_job(job, &worker_runtime),
            )?),
        };
        let surface_stream_runtime = Arc::clone(&self.runtime);
        let mut surface_stream_executor = BoundedRequestExecutor::new(
            "loom-surface-stream",
            SURFACE_STREAM_WORKERS,
            SURFACE_STREAM_QUEUE_CAPACITY,
            move |job: RequestJob| handle_request_job(job, &surface_stream_runtime),
        )?;
        // Results and polling must progress even when every workflow worker waits for a relay.
        let relay_runtime = Arc::clone(&self.runtime);
        let mut relay_control_executor =
            BoundedRequestExecutor::new("loom-relay-control", 2, 64, move |job: RequestJob| {
                handle_request_job(job, &relay_runtime)
            })?;

        // Reads happen on their own pool and come back through `ready_rx`, so the accept thread
        // never touches a client's byte stream. See `CONNECTION_READ_WORKERS`.
        let (ready_tx, ready_rx) = mpsc::channel::<ReadyConnection>();
        let read_draining = Arc::new(AtomicBool::new(false));
        let reader_draining = Arc::clone(&read_draining);
        let reader_runtime = Arc::clone(&self.runtime);
        let read_wake = Arc::clone(&self.listener.wake);
        let mut read_stage = BoundedRequestExecutor::new(
            "loom-read",
            CONNECTION_READ_WORKERS,
            CONNECTION_READ_QUEUE_CAPACITY,
            move |job: ConnectionReadJob| {
                read_connection(job, &reader_draining, &reader_runtime);
                // Every outcome releases its peer permit, even rejected bodies with no ready item.
                if let Err(error) = read_wake.wake() {
                    eprintln!("loom reader completion wake failed: {error}");
                }
            },
        )?;
        let peer_read_admission = PeerReadAdmission::new(CONNECTION_READ_PER_PEER_LIMIT);
        let mut pending_reads = ConnectionReadBacklog::default();

        let mut read_stage_result: std::io::Result<()> = Ok(());
        let maintenance_runtime = Arc::clone(&self.runtime);
        let mut maintenance =
            periodic_maintenance::PeriodicMaintenance::start(Duration::from_secs(1), move || {
                #[cfg(test)]
                if let Some(observer) = maintenance_runtime.maintenance_observer.as_ref() {
                    observer.record();
                }
                prune_wall_surfaces(
                    &maintenance_runtime.walls,
                    &maintenance_runtime.device_registry,
                    &maintenance_runtime.surface_instances,
                    &maintenance_runtime.surface_resources,
                    &maintenance_runtime.shared_images,
                );
                maintenance_runtime.live_sessions.prune_wall_controllers(
                    &maintenance_runtime.walls,
                    &maintenance_runtime.device_registry,
                );
                if let Err(error) = maintenance_runtime.capability_runtime.prune_idle() {
                    runtime_log_warn(format!(
                        "Capability Plugin idle maintenance failed: {error}"
                    ));
                }
                maintenance_runtime.local_art_tasks.prune();
                if let Some(models) = maintenance_runtime.ai_gateway.model_center() {
                    models.maintenance();
                }
            })?;
        let mut interrupted = None;
        let serve_result: Result<()> = 'serve: loop {
            if stop_requested(&self.shutdown, &mut legacy_stop) {
                break Ok(());
            }

            let mut progressed = false;
            if let Some(admission) = pending_reads.poll(&peer_read_admission, Instant::now()) {
                progressed = true;
                submit_connection_read(admission, &ready_tx, &read_stage, &self.runtime);
            }

            match self.listener.accept() {
                Ok((stream, peer)) => {
                    progressed = true;
                    if let Some(stream) = prepare_connection(stream) {
                        let admission =
                            if let Some(permit) = peer_read_admission.try_acquire(peer.ip()) {
                                Some(ConnectionReadAdmission::Ready { stream, permit })
                            } else {
                                pending_reads
                                    .defer(stream, peer.ip(), Instant::now())
                                    .err()
                                    .map(ConnectionReadAdmission::Refused)
                            };
                        if let Some(admission) = admission {
                            submit_connection_read(
                                admission,
                                &ready_tx,
                                &read_stage,
                                &self.runtime,
                            );
                        }
                    }
                }
                Err(error) if error.kind() == ErrorKind::WouldBlock => {}
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(error) => break Err(error).context("accept daemon connection"),
            }

            while let Ok(ready) = ready_rx.try_recv() {
                if stop_requested(&self.shutdown, &mut legacy_stop) {
                    interrupted = Some(ready);
                    break 'serve Ok(());
                }
                dispatch_connection(
                    ready,
                    &self.runtime,
                    &executor,
                    &surface_stream_executor,
                    &relay_control_executor,
                    false,
                );
            }
            if !progressed {
                let mut wait = pending_reads.next_wait(Instant::now());
                if legacy_stop.is_some() {
                    let bound = Duration::from_millis(50);
                    wait = Some(wait.map_or(bound, |duration| duration.min(bound)));
                }
                if let Err(error) = self.listener.wait(wait) {
                    break Err(error).context("wait for daemon listener");
                }
            }
        };

        if serve_result.is_ok() {
            let drained = drain_accept_backlog(&self.listener, &mut pending_reads);
            begin_shutdown(
                &self.runtime,
                &mut executor,
                &mut surface_stream_executor,
                &mut relay_control_executor,
                &read_draining,
            );
            // Join readers before consuming their last replies, including those racing shutdown.
            read_stage_result = read_stage.shutdown();
            for ready in interrupted
                .into_iter()
                .chain(drained)
                .chain(ready_rx.try_iter())
            {
                dispatch_connection(
                    ready,
                    &self.runtime,
                    &executor,
                    &surface_stream_executor,
                    &relay_control_executor,
                    true,
                );
            }
        }
        // Sockets still queued for a read are answered rather than read: the daemon is on its way
        // out, and a queued client may be one that never finishes sending.
        read_draining.store(true, Ordering::SeqCst);
        self.runtime.shutting_down.store(true, Ordering::Release);
        if let Some(models) = self.runtime.ai_gateway.model_center() {
            models.shutdown();
        }
        let shutdown_result = executor
            .as_mut()
            .map(BoundedRequestExecutor::shutdown)
            .transpose();
        let surface_stream_shutdown_result = surface_stream_executor.shutdown();
        let relay_control_shutdown_result = relay_control_executor.shutdown();
        let read_stage_shutdown_result = read_stage.shutdown();
        let maintenance_result = maintenance.shutdown();
        self.runtime.local_art_tasks.shutdown();
        // Drained request workers cannot restart the bridge after its final revocation.
        let retired_lan = self
            .runtime
            .device_registry
            .lock()
            .ok()
            .and_then(|mut store| store.lan.stop());
        drop(retired_lan);
        let bridge_shutdown_result =
            stop_otter_bridge(&self.runtime.hook_bridge, &self.runtime.shared_images);
        if let Err(error) = serve_result {
            let _ = shutdown_result;
            let _ = surface_stream_shutdown_result;
            let _ = relay_control_shutdown_result;
            let _ = read_stage_shutdown_result;
            let _ = read_stage_result;
            let _ = maintenance_result;
            let _ = bridge_shutdown_result;
            self.runtime.live_sessions.shutdown_media_workers();
            self.runtime.capability_runtime.deactivate_all();
            return Err(error);
        }
        shutdown_result.context("shutdown Loom request executor")?;
        surface_stream_shutdown_result.context("shutdown Loom Surface stream executor")?;
        relay_control_shutdown_result.context("shutdown Loom relay control executor")?;
        read_stage_result.context("shutdown Loom connection reader")?;
        read_stage_shutdown_result.context("shutdown Loom connection reader")?;
        maintenance_result.context("shutdown Loom maintenance worker")?;
        bridge_shutdown_result.context("shutdown Loom Otter bridge")?;
        self.runtime.live_sessions.shutdown_media_workers();
        self.runtime.capability_runtime.deactivate_all();
        Ok(())
    }
}
