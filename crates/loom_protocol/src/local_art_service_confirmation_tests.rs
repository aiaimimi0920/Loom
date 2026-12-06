//! Explicit confirmation protocol never widens legacy v1 fields; unknown/forged fields, invalid terminal states, and over-budget payloads are rejected.
use super::*;
use serde_json::json;
fn challenge() -> Challenge {
    Challenge {
        nonce: "challenge:one".into(),
        fingerprint: "a".repeat(64),
        plugin_id: "publisher/plugin".into(),
        command_id: "publisher/plugin.run".into(),
        package_digest: "b".repeat(64),
        scope_id: "scope:one".into(),
        expires_at_ms: 1234,
    }
}
#[test]
fn confirmation_challenge_rejects_invalid_identity_and_unknown_approval() {
    let valid = challenge();
    valid.validate().unwrap();
    let mut bad = valid.clone();
    bad.scope_id = "x\n批准".into();
    assert!(bad.validate().is_err());
    bad = valid.clone();
    bad.fingerprint = "A".repeat(64);
    assert!(bad.validate().is_err());
    bad = valid.clone();
    bad.expires_at_ms = 0;
    assert!(bad.validate().is_err());
    let mut value = serde_json::to_value(valid).unwrap();
    value["approved"] = json!(true);
    assert!(serde_json::from_value::<Challenge>(value).is_err());
}

#[test]
fn confirmation_parsers_report_the_size_limit_before_invalid_json() {
    assert_eq!(
        RequestControl::parse(&vec![b'x'; super::super::MAX_REQUEST + 1], true).unwrap_err(),
        Error::Limit
    );
    assert_eq!(
        Request::parse(&vec![b'x'; images::MAX_REQUEST + 1]).unwrap_err(),
        Error::Limit
    );
}

#[test]
fn confirmation_challenge_is_only_valid_before_a_terminal_reply() {
    let owner = super::super::tests::submit_fixture().owner;
    let mut response = Response {
        protocol_version: PROTOCOL.into(),
        reply: Reply {
            protocol_version: super::super::PROTOCOL.into(),
            owner: owner.clone(),
            sequence: 1,
            status: Status::Running,
            output: None,
            error: None,
            progress: None,
        },
        image: None,
        confirmation: Some(challenge()),
    };
    assert_eq!(response.validate(&owner, false), Ok(()));
    response.reply.status = Status::Succeeded;
    response.reply.output = Some(json!(null));
    assert_eq!(response.validate(&owner, false), Err(Error::State));
    response.confirmation = None;
    assert_eq!(response.validate(&owner, false), Ok(()));
}
