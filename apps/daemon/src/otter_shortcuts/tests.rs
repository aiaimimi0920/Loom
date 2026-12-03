use super::*;
fn policy() -> serde_json::Value {
    json!({"bindings":[],"fullscreen":{"enabled":false,"scope":"games_only"}})
}
#[test]
fn otter_shortcuts_reserves_existing_commands_and_admits_each_static_tool_after_unbind() {
    let check = |bindings: serde_json::Value| {
        let mut p = policy();
        p["bindings"] = bindings;
        serde_json::from_value::<model::Policy>(p)
            .unwrap()
            .validate()
    };
    for tool in [
        "tool.spot.rect",
        "tool.spot.round",
        "tool.spot.ellipse",
        "tool.magnifier",
    ] {
        let binding = json!({"action":tool,"chord":{"key":66,"modifiers":0}});
        assert!(check(json!([binding])).is_err());
        assert!(check(json!([{"action":"tool.brush","chord":null},binding])).is_ok());
        assert!(check(json!([{"action":tool,"chord":{"key":67,"modifiers":2}}])).is_err());
    }
    for (key, modifiers, accepted) in [(52, 0, false), (0x73, 1, false), (52, 2, true)] {
        assert_eq!(
            check(json!([{"action":"capture.delay","chord":{"key":key,"modifiers":modifiers}}]))
                .is_ok(),
            accepted
        );
    }
}
fn report(g: Option<&str>, revision: u64, receipt: Option<serde_json::Value>) -> Report {
    serde_json::from_value(json!({"protocol":PROTOCOL,"receiverId":"a","receiverGeneration":g,"revision":revision,"policy":policy(),"enabled":true,"suppressed":false,"registered":[true,true,true,false,false,false],"result":receipt})).unwrap()
}
#[test]
fn exact_target_poll_ack_retry_epoch_and_expiry() {
    let mut s = Store::default();
    let claim = s.report("a", 1, 60_000, report(None, 0, None), 0).unwrap();
    let g = claim["receiverGeneration"].as_str().unwrap();
    let i: Intent = serde_json::from_value(
        json!({"receiverGeneration":g,"requestId":"one","expectedRevision":0,"policy":policy()}),
    )
    .unwrap();
    assert!(s.submit("b", 1, i.clone(), 1).is_err());
    assert_eq!(s.submit("a", 1, i.clone(), 1).unwrap().0, 202);
    assert_eq!(s.submit("a", 1, i.clone(), 2).unwrap().0, 200);
    assert!(s.report("b", 1, 60_000, report(None, 0, None), 3).unwrap()["request"].is_null());
    let received = s
        .report("a", 1, 60_000, report(Some(g), 0, None), 3)
        .unwrap();
    assert_eq!(received["request"]["requestId"], "one");
    let result = json!({"requestId":"one","status":"applied","code":"applied","appliedRevision":1});
    assert!(s
        .report("a", 1, 60_000, report(Some(g), 0, Some(result.clone())), 4)
        .is_err());
    assert!(s
        .report("a", 1, 60_000, report(Some(g), 1, Some(result)), 5)
        .unwrap()["request"]
        .is_null());
    assert_eq!(
        s.submit("a", 1, i.clone(), 6).unwrap().1["status"],
        "applied"
    );
    let mut bad = i.clone();
    bad.expected_revision = 1;
    assert!(s.submit("a", 1, bad.clone(), 6).is_err());
    bad.request_id = "two".into();
    assert!(s.submit("a", 1, bad.clone(), 20_000).is_err());
    assert!(s.submit("a", 2, bad, 6).is_err());
    s.revoke("a");
    assert!(s.view("a", 1, 7).is_null());
}
