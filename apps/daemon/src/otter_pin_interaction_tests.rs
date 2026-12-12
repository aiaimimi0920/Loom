use super::*;

#[test]
fn pin_interaction_generation_revision_expiration_and_receipt_are_fenced() {
    let mut store = Store::default();
    let report = |receiver: &str, gen: Option<&str>, revision, action: &str, result| {
        serde_json::from_value::<Report>(json!({
            "protocol":PROTOCOL,"receiverId":receiver,"receiverGeneration":gen,"revision":revision,
            "policy":{"doubleClickAction":action,"forceRedaction":false},"supportedDoubleClickActions":["minify","close"],"result":result
        })).unwrap()
    };
    let intent = |revision, action| {
        serde_json::from_value::<Intent>(json!({
            "expectedRevision":revision,"policy":{"doubleClickAction":action,"forceRedaction":false}
        }))
        .unwrap()
    };
    let first = store
        .report(
            "loom",
            "device",
            1,
            100_000,
            report("receiver", None, 0, "minify", Value::Null),
            1000,
        )
        .unwrap();
    let generation = first["receiverGeneration"].as_str().unwrap();
    assert_eq!(generation.len(), 32);
    assert_eq!(first["loomId"], "loom");
    assert_eq!(first["deviceId"], "device");
    assert_eq!(
        store
            .submit("missing", 1, intent(0, "close"), 1000)
            .unwrap_err()
            .0,
        409
    );
    assert_eq!(
        store
            .submit("device", 1, intent(1, "close"), 1000)
            .unwrap_err()
            .0,
        409
    );
    assert_eq!(
        store
            .submit("device", 1, intent(0, "none"), 1000)
            .unwrap_err()
            .0,
        422
    );
    let queued = store.submit("device", 1, intent(0, "close"), 1000).unwrap();
    let id = queued["pendingRequestId"].as_str().unwrap();
    assert_eq!(queued["policy"]["doubleClickAction"], "minify");
    assert_eq!(
        store
            .submit("device", 1, intent(0, "close"), 1001)
            .unwrap_err()
            .0,
        409
    );
    let deliver = store
        .report(
            "loom",
            "device",
            1,
            100_000,
            report("receiver", Some(generation), 0, "minify", Value::Null),
            2000,
        )
        .unwrap();
    assert_eq!(deliver["request"]["validForMs"], 10000);
    assert_eq!(deliver["request"]["expiresAt"], 11000);
    assert_eq!(deliver["request"]["requestId"], id);
    let forged = json!({"requestId":id,"status":"applied","code":"ok","appliedRevision":1});
    assert_eq!(
        store
            .report(
                "loom",
                "device",
                1,
                100_000,
                report("receiver", Some(generation), 1, "minify", forged.clone()),
                2100
            )
            .unwrap_err()
            .0,
        409
    );
    assert_eq!(store.view("device", 1, 2100)["pendingRequestId"], id);
    for now in [2200, 2300] {
        let received = store
            .report(
                "loom",
                "device",
                1,
                100_000,
                report("receiver", Some(generation), 1, "close", forged.clone()),
                now,
            )
            .unwrap();
        assert!(received["request"].is_null());
        let view = store.view("device", 1, now);
        assert_eq!(view["revision"], 1);
        assert_eq!(view["lastReceipt"], forged);
        assert!(view["pendingRequestId"].is_null());
    }
    let queued = store
        .submit("device", 1, intent(1, "minify"), 3000)
        .unwrap();
    assert_eq!(
        store.view("device", 1, 12_999)["pendingRequestId"],
        queued["pendingRequestId"]
    );
    let expired = store.view("device", 1, 13_000);
    assert!(expired["pendingRequestId"].is_null());
    assert_eq!(
        expired["lastReceipt"]["requestId"],
        queued["pendingRequestId"]
    );
    assert_eq!(expired["lastReceipt"]["status"], "expired");
    store
        .submit("device", 1, intent(1, "minify"), 13_001)
        .unwrap();
    let replacement = store
        .report(
            "loom",
            "device",
            1,
            100_000,
            report("next-receiver", None, 1, "close", Value::Null),
            13_002,
        )
        .unwrap();
    assert_ne!(replacement["receiverGeneration"], generation);
    assert!(replacement["request"].is_null());
    assert_eq!(
        store
            .report(
                "loom",
                "device",
                1,
                100_000,
                report("receiver", Some(generation), 1, "close", Value::Null),
                13_003
            )
            .unwrap_err()
            .0,
        409
    );
    assert_eq!(store.view("device", 2, 13_003)["online"], false);
    store.revoke("device");
    assert_eq!(
        store.view("device", 1, 13_003)["receiverGeneration"],
        Value::Null
    );
}
