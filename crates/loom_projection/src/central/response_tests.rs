use super::operation::CentralOperation;
use super::response::{server_error, validate};
use crate::{
    AccountSession, CentralResponse, Envelope, Identity, InitialImage, Peer, Record, Status, View,
};
use ed25519_dalek::SigningKey;

const NOW: u64 = 100;
const ORIGIN: &str = "https://platform.example";

fn identity(device_id: &str, account_id: &str) -> Identity {
    let key = SigningKey::from_bytes(&loom_security::os_random_bytes());
    let session = AccountSession {
        protocol: "neuro.loom-account.v1".to_owned(),
        device_id: device_id.to_owned(),
        account_id: account_id.to_owned(),
        username: "fixture".to_owned(),
        device_name: format!("device-{device_id}"),
        public_key: base64::Engine::encode(
            &base64::engine::general_purpose::STANDARD,
            key.verifying_key().as_bytes(),
        ),
        expires_at_ms: NOW + 600_000,
    };
    Identity::new(ORIGIN.to_owned(), session, key, NOW).unwrap()
}

fn invitation(identity: &Identity) -> Envelope {
    identity
        .invitation("sticker:source", "sticker", &"a".repeat(64), NOW)
        .unwrap()
}

fn record(identity: &Identity) -> Record {
    let envelope = invitation(identity);
    Record {
        envelope,
        initial_image: InitialImage {
            width: 100,
            height: 120,
            byte_length: 2_048,
        },
        revision: 1,
        digest: "a".repeat(64),
        width: 100,
        height: 120,
        byte_length: 2_048,
        status: Status::Invited,
        receiver: None,
        expires_at_ms: NOW + 300_000,
        updated_at_ms: NOW,
    }
}

#[test]
fn inspect_allows_unlinked_receiver_but_sync_requires_participant() {
    let source = identity("00000000-0000-4000-8000-000000000001", "account:fixture");
    let receiver = identity("00000000-0000-4000-8000-000000000002", "account:receiver");
    let record = record(&source);
    let envelope = record.envelope.clone();
    let peer = Peer {
        device_id: source.session().device_id.clone(),
        public_key: source.session().public_key.clone(),
        device_name: source.session().device_name.clone(),
        endpoint: None,
    };
    let mut inspect = CentralResponse::Projection {
        view: View {
            record: record.clone(),
            available: true,
            authorized_until_ms: NOW + 30_000,
            peer: Some(peer),
        },
    };
    validate(
        &mut inspect,
        &CentralOperation::Inspect {
            envelope: envelope.clone(),
        },
        &receiver,
        NOW,
    )
    .unwrap();
    let mut sync = CentralResponse::Sync {
        views: vec![View {
            record,
            available: true,
            authorized_until_ms: NOW + 30_000,
            peer: None,
        }],
    };
    assert_eq!(
        validate(
            &mut sync,
            &CentralOperation::Sync {
                endpoint: crate::EndpointAddress {
                    endpoint_id: "a".repeat(64),
                    addresses: vec![],
                    relay_url: None,
                },
            },
            &receiver,
            NOW,
        )
        .unwrap_err()
        .code,
        "projection_response_invalid"
    );
}

#[test]
fn cross_account_accept_binds_original_receiver_unit_revision_and_digest() {
    let source = identity("00000000-0000-4000-8000-000000000001", "account:source");
    let receiver = identity("00000000-0000-4000-8000-000000000002", "account:receiver");
    let mut record = record(&source);
    let op = CentralOperation::Accept {
        envelope: record.envelope.clone(),
        receiver_unit_id: "unit:receiver".into(),
        expected_revision: 1,
        expected_digest: record.digest.clone(),
        confirmed: true,
    };
    record.status = Status::Linked;
    record.receiver = Some(crate::Receiver {
        device_id: receiver.session().device_id.clone(),
        unit_id: "unit:receiver".into(),
        revision: 1,
        digest: record.digest.clone(),
    });
    record.revision = 2;
    record.digest = "b".repeat(64);
    for mutation in 0..4 {
        let mut changed = record.clone();
        let accepted = changed.receiver.as_mut().unwrap();
        match mutation {
            1 => accepted.unit_id = "wrong:unit".into(),
            2 => accepted.revision = 2,
            3 => accepted.digest = "c".repeat(64),
            _ => {}
        }
        let mut response = CentralResponse::Projection {
            view: View {
                record: changed,
                available: true,
                authorized_until_ms: NOW + 30_000,
                peer: None,
            },
        };
        assert_eq!(
            validate(&mut response, &op, &receiver, NOW).is_ok(),
            mutation == 0
        );
    }
}

#[test]
fn server_errors_keep_known_codes_and_hide_unknown_details() {
    assert_eq!(
        server_error(409, br#"{"error":{"code":"projection_revision_conflict"}}"#).code,
        "projection_revision_conflict"
    );
    assert_eq!(
        server_error(500, br#"{"error":{"code":"database_password"}}"#).code,
        "projection_request_failed"
    );
}

#[test]
fn projection_read_rejects_invalid_id_and_tampered_signed_nonce_independently() {
    let source = identity("00000000-0000-4000-8000-000000000003", "account:fixture");
    let original = record(&source);
    let operation = CentralOperation::Read {
        projection_id: original.envelope.projection_id.clone(),
    };
    let check = |record| {
        validate(
            &mut CentralResponse::Projection {
                view: View {
                    record,
                    available: false,
                    authorized_until_ms: NOW,
                    peer: None,
                },
            },
            &operation,
            &source,
            NOW,
        )
    };
    check(original.clone()).expect("valid signed record");

    let mut bad_id = original.clone();
    bad_id.envelope.projection_id = "projection:bad".to_owned();
    assert_eq!(
        check(bad_id).unwrap_err().code,
        "projection_invalid_invitation"
    );

    let mut bad_signature = original;
    let new_digit = if bad_signature.envelope.nonce.starts_with('a') {
        "b"
    } else {
        "a"
    };
    bad_signature.envelope.nonce.replace_range(..1, new_digit);
    assert_eq!(
        check(bad_signature).unwrap_err().code,
        "projection_invalid_invitation"
    );
}
