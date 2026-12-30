use super::*;

fn grant() -> Grant {
    Grant {
        epoch: 7,
        key: "paired-key".into(),
        machine: None,
        grant_id: "a".repeat(32),
        batch: "b".repeat(32),
        manifest: None,
        refresh: true,
    }
}

fn package(path: PathBuf) -> Arc<package::Package> {
    Arc::new(package::Package {
        manifest: serde_json::from_value(json!({
            "protocol":"orch.loom-node.v1","platform":PLATFORM,"version":"1.0.0",
            "size":7,"sha256":crate::sha256_bytes(b"payload"),"signature":"fixture"
        }))
        .unwrap(),
        path,
        hit: true,
    })
}

fn launch(jobs: &mut Jobs, key: &Key, now: Instant) -> (Grant, Arc<DownloadEngineState>) {
    let mut started = None;
    let result = offer_at(jobs, key, &grant(), now, |request, engine| {
        started = Some((request, engine));
        true
    });
    assert!(result.is_none());
    started.expect("expected a new check")
}

fn poll(jobs: &mut Jobs, key: &Key, now: Instant) -> Option<ResultSlot> {
    offer_at(jobs, key, &grant(), now, |_, _| panic!("unexpected launch"))
}

#[test]
fn one_initial_attempt_and_two_poll_driven_retries_per_batch() {
    let mut jobs = Jobs::new();
    let key = (PathBuf::from("store"), grant().batch);
    let mut now = Instant::now();
    for (code, delay) in [("orch_download_failed", 1), (CACHE, 2)] {
        let (_, engine) = launch(&mut jobs, &key, now);
        assert!(poll(&mut jobs, &key, now).is_none());
        complete(&mut jobs, &key, &engine, Err(code), now);
        now += Duration::from_secs(delay);
        assert!(poll(&mut jobs, &key, now - Duration::from_millis(1)).is_none());
        // Neither late completion nor repeated invalidations renew the budget.
        complete(&mut jobs, &key, &engine, Err("orch_package_invalid"), now);
        jobs.get_mut(&key).unwrap().invalidate(now);
    }
    let (_, third) = launch(&mut jobs, &key, now);
    complete(&mut jobs, &key, &third, Err(CACHE), now);
    for _ in 0..3 {
        now += Duration::from_secs(60);
        jobs.get_mut(&key).unwrap().invalidate(now);
        assert!(matches!(poll(&mut jobs, &key, now), Some(Err(CACHE))));
    }
}

#[test]
fn trust_configuration_and_authorization_failures_do_not_retry() {
    let key = (PathBuf::from("store"), grant().batch);
    let now = Instant::now();
    for code in [
        "orch_package_invalid",
        "orch_package_signature_invalid",
        "orch_package_digest_invalid",
        "orch_package_rollback",
        "orch_package_key_missing",
        "orch_package_origin_missing",
        "orch_cache_full",
        "orch_compute_inactive",
        "orch_unknown_failure",
    ] {
        let mut jobs = Jobs::new();
        let (_, engine) = launch(&mut jobs, &key, now);
        complete(&mut jobs, &key, &engine, Err(code), now);
        assert!(matches!(poll(&mut jobs,&key,now),Some(Err(e)) if e == code));
        assert!(
            matches!(poll(&mut jobs,&key,now+Duration::from_secs(60)),Some(Err(e)) if e == code)
        );
    }
    let mut jobs = Jobs::new();
    assert!(matches!(
        offer_at(&mut jobs, &key, &grant(), now, |_, _| false),
        Some(Err(BUSY))
    ));
    assert!(matches!(poll(&mut jobs, &key, now), Some(Err(BUSY))));
}

#[test]
fn cache_rechecks_keep_the_verified_manifest_and_original_attempt_budget() {
    let mut jobs = Jobs::new();
    let key = (PathBuf::from("store"), grant().batch);
    let mut now = Instant::now();
    let pkg = package(key.0.join("payload"));
    for i in 0..3 {
        let (request, engine) = launch(&mut jobs, &key, now);
        if i == 0 {
            assert!(request.refresh && request.manifest.is_none());
        } else {
            assert!(!request.refresh);
            assert_eq!(json!(request.manifest), json!(pkg.manifest));
        }
        complete(&mut jobs, &key, &engine, Ok(pkg.clone()), now);
        assert!(matches!(poll(&mut jobs,&key,now),Some(Ok(p)) if Arc::ptr_eq(&p,&pkg)));
        jobs.get_mut(&key).unwrap().invalidate(now);
        if i < 2 {
            assert!(poll(&mut jobs, &key, now).is_none());
            now += Duration::from_secs(i + 1);
        }
    }
    assert!(matches!(poll(&mut jobs, &key, now), Some(Err(CACHE))));
}

#[test]
fn waiting_does_not_occupy_download_slots_or_allow_stale_completion() {
    let mut jobs = Jobs::new();
    let now = Instant::now();
    let key = (PathBuf::from("store"), grant().batch);
    let (_, old) = launch(&mut jobs, &key, now);
    complete(&mut jobs, &key, &old, Err(CACHE), now);
    for i in 0..4 {
        launch(
            &mut jobs,
            &(PathBuf::from(format!("other{i}")), grant().batch),
            now,
        );
    }
    let later = now + BACKOFF[0];
    assert!(poll(&mut jobs, &key, later).is_none());
    jobs.remove(&(PathBuf::from("other0"), grant().batch));
    let (_, new) = launch(&mut jobs, &key, later);
    assert!(!Arc::ptr_eq(&old, &new));
    complete(&mut jobs, &key, &old, Err("orch_compute_inactive"), later);
    assert!(poll(&mut jobs, &key, later).is_none());
    complete(
        &mut jobs,
        &key,
        &new,
        Err("orch_package_digest_invalid"),
        later,
    );
    assert!(matches!(
        poll(&mut jobs, &key, later),
        Some(Err("orch_package_digest_invalid"))
    ));
}

#[test]
fn broken_file_invalidates_only_a_cached_success_and_retirement_cancels_recheck() {
    let root = tempfile::tempdir().unwrap();
    let grant = grant();
    let key = (root.path().to_path_buf(), grant.batch.clone());
    let pkg = package(root.path().join("unavailable"));
    JOBS.lock().unwrap().insert(
        key.clone(),
        Job {
            phase: Phase::Done(Ok(pkg.clone())),
            retries: 0,
            pinned: None,
        },
    );
    assert_eq!(chunk(&pkg, 0).unwrap_err().code, CACHE);
    invalidate(root.path(), &grant);
    invalidate(root.path(), &grant);
    let engine = Arc::new(DownloadEngineState::default());
    {
        let mut jobs = JOBS.lock().unwrap();
        let job = jobs.get_mut(&key).unwrap();
        assert_eq!(job.retries, 1);
        assert!(matches!(job.phase, Phase::Waiting(_)));
        job.phase = Phase::Fetching(engine.clone());
    }
    retain(root.path(), None);
    assert_ne!(engine.control.load(Ordering::Acquire), 0);
    invalidate(root.path(), &grant);
    assert!(!JOBS.lock().unwrap().contains_key(&key));
}
