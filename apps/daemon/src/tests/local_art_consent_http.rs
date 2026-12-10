// Real administrator HTTP requests; inspecting package scope does not create an approval.
mod consent_tests {
    use super::*;
    const PREVIEW: &str = "/v1/art/local/approvals/preview";
    const CHANGE: &str = "/v1/art/local/approvals/change";
    const ART: &str = "publisher.test/local-counter";

    fn preview(f: &Fixture) -> (u16, Value) {
        admin(f.port, "POST", PREVIEW, Some(json!({"artId":ART})))
    }

    fn change_body(f: &Fixture, decision: &str, revision: u64) -> Value {
        json!({
            "artId": ART, "artVersion": f.request["binding"]["artVersion"],
            "packageDigest": f.request["binding"]["packageDigest"],
            "deviceId": f.device, "expectedRevision": revision, "decision": decision,
            "expectedDevicePublicKey": BASE64.encode(f.key.verifying_key().as_bytes())
        })
    }

    fn change(f: &Fixture, body: Value) -> (u16, Value) {
        admin(f.port, "POST", CHANGE, Some(body))
    }

    #[test]
    fn local_art_consent_requires_admin_and_pinned_publisher() {
        let f = Fixture::new(); // Existing developer path accepts this unsigned fixture.
        let input = json!({"artId": ART});
        assert!(matches!(
            public(f.port, "POST", PREVIEW, Some(input.clone())).0,
            401 | 403
        ));
        assert_eq!(
            device(f.port, &f.token, "POST", PREVIEW, Some(input)).0,
            403
        );
        assert_eq!(
            device(
                f.port,
                &f.token,
                "POST",
                CHANGE,
                Some(change_body(&f, "allow_until_revoked", 0))
            )
            .0,
            403
        );
        assert_eq!(preview(&f).0, 409);
        assert_eq!(change(&f, change_body(&f, "allow", 0)).0, 409);
        assert_eq!(f.prepare(f.request.clone()).0, 403);
    }

    #[cfg(windows)]
    fn register_local(port: u16, key: &ed25519_dalek::SigningKey) -> String {
        let public_key = BASE64.encode(key.verifying_key().as_bytes());
        let (status, result) = admin(
            port,
            "POST",
            "/v1/devices",
            Some(json!({
                "name":"Rotatable Otter", "kind":"computer", "address":"otter://local",
                "publicKey":public_key,
            })),
        );
        assert_eq!(status, 200, "{result}");
        result["devices"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["publicKey"] == public_key)
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    #[cfg(windows)]
    #[test]
    fn local_art_online_reprepare_keeps_permanent_consent_online_short_lived_and_revocable() {
        let f = action_fixture();
        assert_eq!(change(&f, change_body(&f, "allow_until_revoked", 0)).0, 200);
        let (status, policy) = admin(f.port, "GET", "/v1/art/local/approvals", None);
        assert_eq!(status, 200);
        assert_eq!(
            policy["approvals"][0]["validUntilMs"],
            9_007_199_254_740_991u64
        );
        assert_eq!(policy["approvals"][0]["offlineTtlMs"], 0);
        let verify = |response: &Value| {
            let key_id = f.issuer["keyId"].as_str().unwrap();
            let public_key = f.issuer["publicKey"].as_str().unwrap();
            let grant = loom_plugin_security::local_art_grant::verify(
                &serde_json::to_vec(&response["grant"]).unwrap(),
                key_id,
                public_key,
            )
            .unwrap();
            let proof = loom_plugin_security::local_art_grant::verify_visibility_package(
                &serde_json::to_vec(&response["package"]).unwrap(),
                key_id,
                public_key,
            )
            .unwrap();
            assert_eq!(grant, proof.package.grant);
            assert!(grant.expires_at_ms > grant.issued_at_ms);
            assert!(grant.expires_at_ms - grant.issued_at_ms <= 300_000);
            assert_eq!(grant.offline_until_ms, 0);
            assert!(proof.package.device_public_key.is_empty());
            proof
        };
        let (status, initial) = f.prepare(f.request.clone());
        assert_eq!(status, 200, "{initial}");
        let before = verify(&initial);
        let mut input = f.request.clone();
        input["knownSourceDigest"] = json!(before.package.grant.source.digest);
        let (status, response) = f.prepare(input.clone());
        assert_eq!(status, 200, "{response}");
        assert!(response.as_object().unwrap().contains_key("source"));
        assert!(response["source"].is_null());
        let after = verify(&response);
        assert_ne!(before.package.grant.grant_id, after.package.grant.grant_id);
        assert!(after.package.grant.issued_at_ms >= before.package.grant.issued_at_ms);
        assert!(after.package.grant.expires_at_ms >= before.package.grant.expires_at_ms);
        let mut expected = before.package.grant;
        expected.grant_id = after.package.grant.grant_id.clone();
        expected.issued_at_ms = after.package.grant.issued_at_ms;
        expected.expires_at_ms = after.package.grant.expires_at_ms;
        assert_eq!(expected, after.package.grant);
        assert_eq!(before.ports, after.ports);
        assert_eq!(before.visibility, after.visibility);
        assert_eq!(before.package.resources, after.package.resources);

        assert_eq!(change(&f, change_body(&f, "revoke", 1)).0, 200);
        let (status, response) = f.prepare(input);
        assert_eq!(status, 403, "{response}");
        assert_eq!(response["error"]["code"], "local_art_not_approved");
        assert!(response.get("grant").is_none());
    }

    #[cfg(windows)]
    #[test]
    fn local_art_consent_grants_only_exact_scope_and_preserves_unrelated_rows() {
        let f = action_fixture();
        let other_key = ed25519_dalek::SigningKey::from_bytes(&loom_security::os_random_bytes());
        let other_id = register_local(f.port, &other_key);
        let (status, before) = preview(&f);
        assert_eq!(status, 200, "{before}");
        assert_eq!(before["revision"], 0);
        assert_eq!(before["supportsPermanentApproval"], true);
        assert_eq!(before["permissions"], f.request["permissions"]);
        assert_eq!(before["services"], f.request["services"]);
        assert_eq!(before["approvals"], json!([]));
        assert!(before.get("grant").is_none());
        assert!(!f.root.join("settings/local-art-approvals.json").exists());
        assert_eq!(f.prepare(f.request.clone()).0, 403);

        for (field, value, expected_status) in [
            ("packageDigest", json!("1".repeat(64)), 409),
            ("deviceId", json!("unpaired"), 403),
            ("expectedDevicePublicKey", json!("different-key"), 409),
            ("permissions", json!(["workspace_result"]), 400),
            ("offlineTtlMs", json!(1000), 400),
        ] {
            let mut input = change_body(&f, "allow_until_revoked", 0);
            input[field] = value;
            assert_eq!(change(&f, input).0, expected_status, "{field}");
        }
        let mut other = change_body(&f, "allow_until_revoked", 0);
        other["deviceId"] = json!(other_id);
        other["expectedDevicePublicKey"] =
            json!(BASE64.encode(other_key.verifying_key().as_bytes()));
        assert_eq!(change(&f, other.clone()).0, 200);
        assert_eq!(change(&f, change_body(&f, "allow", 0)).0, 409);
        let time = unix_time_millis();
        assert_eq!(change(&f, change_body(&f, "allow", 1)).0, 200);
        let (status, active) = preview(&f);
        assert_eq!(status, 200, "{active}");
        let rows = active["approvals"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        let own = rows.iter().find(|row| row["deviceId"] == f.device).unwrap();
        assert_eq!(own["permissions"], before["permissions"]);
        assert_eq!(own["services"], before["services"]);
        assert_eq!(
            own["devicePublicKey"],
            BASE64.encode(f.key.verifying_key().as_bytes())
        );
        assert_eq!(own["offlineTtlMs"], 0);
        let duration = before["approvalDurationMs"].as_u64().unwrap();
        assert!(own["validUntilMs"].as_u64().unwrap() >= time + duration);
        assert!(own["validUntilMs"].as_u64().unwrap() <= unix_time_millis() + duration);
        assert_eq!(f.prepare(f.request.clone()).0, 200);
        // Local Otter re-pairing deliberately reuses the device ID, but not its pinned Art approval.
        let replacement = ed25519_dalek::SigningKey::from_bytes(&loom_security::os_random_bytes());
        assert_eq!(register_local(f.port, &replacement), other_id);
        other["expectedRevision"] = json!(2);
        assert_eq!(change(&f, other).0, 409);
        let (status, session) = issue_session(f.port, &other_id, &replacement);
        assert_eq!(status, 201, "{session}");
        let new_token = session["token"].as_str().unwrap();
        let (status, response) = device(
            f.port,
            new_token,
            "POST",
            "/v1/art/local/describe",
            Some(json!({"artId":ART})),
        );
        assert_eq!(status, 403, "{response}");
        assert_eq!(response["error"]["code"], "local_art_not_approved");
        let path = f.root.join("plugin-trust.json");
        let mut trust = loom_plugin_security::TrustStore::load(&path).unwrap();
        assert!(trust.revoke("publisher.test", "art-action-test"));
        trust.write_atomic(&path).unwrap();
        assert_eq!(preview(&f).0, 409);
        assert_eq!(change(&f, change_body(&f, "allow", 2)).0, 409);
        assert_eq!(change(&f, change_body(&f, "revoke", 2)).0, 200);
        let (_, remaining) = admin(f.port, "GET", "/v1/art/local/approvals", None);
        assert_eq!(remaining["approvals"].as_array().unwrap().len(), 1);
        assert_eq!(remaining["approvals"][0]["deviceId"], other_id);
        assert_eq!(
            remaining["approvals"][0]["validUntilMs"],
            9_007_199_254_740_991u64
        );
        assert_eq!(f.prepare(f.request.clone()).0, 403);
    }
}
