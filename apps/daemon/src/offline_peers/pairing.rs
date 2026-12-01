//! Signed IP-reachable / invite-code peer pairing, pending approval queue, and live bridge status.
use super::*;
use catalog::CatalogProof;
use handshake::{Challenge, ProbeGuard};
use pairing_wire::*;
use trust::{peer_id, PendingPeer};

impl OfflinePeers {
    fn local_identity_snapshot(
        registry: &SharedDeviceRegistryStore,
    ) -> PeerResult<(String, Value)> {
        let store = registry
            .lock()
            .map_err(|_| failure(503, "peer_unavailable"))?;
        let raw_name = store.connection_info().name;
        let name = if raw_name.trim().is_empty() {
            "Loom".to_owned()
        } else {
            raw_name.trim().chars().take(64).collect()
        };
        Ok((name, store.lan.public_trust()))
    }

    pub(super) fn accept_pair_request(
        &self,
        body: &str,
        registry: &SharedDeviceRegistryStore,
    ) -> PeerResult<Value> {
        let req: PairRequest = parse(body)?;
        let now = unix_time_millis();
        if req.nonce.len() != 32
            || !req.nonce.bytes().all(|b| b.is_ascii_hexdigit())
            || req.signature.len() != 88
            || now.abs_diff(req.timestamp_ms) > PAIR_CLOCK_WINDOW_MS
        {
            return Err(failure(400, "peer_invalid_proof"));
        }
        let (local_name, local_conn) = Self::local_identity_snapshot(registry)?;
        let mut state = self
            .state
            .lock()
            .map_err(|_| failure(503, "peer_unavailable"))?;
        let local_id = state.document.identity.key_id.clone();
        let candidate = Peer {
            peer_id: req.card.peer_id.clone(),
            name: req.card.name.trim().to_owned(),
            origin: req.card.origin.clone(),
            public_key: req.card.public_key.clone(),
            certificate: req.card.certificate.clone(),
            enabled: true,
        };
        candidate.validate(&local_id)?;
        loom_plugin_security::verify_message(
            &candidate.public_key,
            &pair_request_message(&req.card, &req.nonce, req.timestamp_ms),
            &req.signature,
        )
        .map_err(|_| failure(403, "peer_invalid_proof"))?;

        state.nonces.retain(|_, expires| *expires >= now);
        let nonce_key = format!("pair:{}:{}", candidate.peer_id, req.nonce);
        if state.nonces.contains_key(&nonce_key) {
            return Err(failure(409, "peer_replayed"));
        }
        if state.nonces.len() >= 128 {
            return Err(failure(429, "peer_busy"));
        }
        state.nonces.insert(
            nonce_key,
            req.timestamp_ms.saturating_add(PAIR_CLOCK_WINDOW_MS),
        );

        let local_origin = local_conn["origin"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| {
                candidate
                    .origin
                    .starts_with("http://127.0.0.1:")
                    .then(|| "http://127.0.0.1:8765".to_owned())
            })
            .ok_or_else(|| failure(503, "peer_local_lan_disabled"))?;
        let local_cert = local_conn["certificate"].as_str().map(str::to_owned);

        let already_trusted = state.document.peers.contains_key(&candidate.peer_id);
        let mut next = state.document.clone();
        next.pending
            .retain(|_, p| now.saturating_sub(p.requested_at_ms) < PENDING_TTL_MS);
        let status = if already_trusted {
            "trusted"
        } else {
            if next.pending.len() >= trust::MAX_PEERS
                && !next.pending.contains_key(&candidate.peer_id)
            {
                return Err(failure(429, "peer_limit_reached"));
            }
            next.pending.insert(
                candidate.peer_id.clone(),
                PendingPeer {
                    peer_id: candidate.peer_id,
                    name: candidate.name,
                    origin: candidate.origin,
                    public_key: candidate.public_key,
                    certificate: candidate.certificate,
                    requested_at_ms: now,
                },
            );
            trust::commit(&self.path, &mut state, next)?;
            "pending"
        };

        let self_card = PairCard {
            peer_id: state.document.identity.key_id.clone(),
            name: local_name,
            origin: local_origin,
            public_key: state.document.identity.public_key.clone(),
            certificate: local_cert,
        };
        let ts = unix_time_millis();
        let signature = sign_message(
            &state.document.identity,
            &pair_response_message(&self_card, &req.nonce, ts),
        )
        .map_err(|_| failure(503, "peer_unavailable"))?;
        serde_json::to_value(PairResponse {
            status: status.to_owned(),
            card: self_card,
            request_nonce: req.nonce,
            timestamp_ms: ts,
            signature,
        })
        .map_err(|_| failure(503, "peer_unavailable"))
    }

    pub(super) fn connect_peer(
        &self,
        body: &str,
        registry: &SharedDeviceRegistryStore,
    ) -> PeerResult<Value> {
        let input: ConnectInput = parse(body)?;
        let (target_origin, pinned_card) = parse_target(&input.target)?;
        let (local_name, local_conn) = Self::local_identity_snapshot(registry)?;
        let local_origin = local_conn["origin"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| {
                input.local_origin.filter(|origin| {
                    target_origin.starts_with("http://127.0.0.1:")
                        && origin.starts_with("http://127.0.0.1:")
                })
            })
            .ok_or_else(|| failure(400, "peer_local_lan_disabled"))?;
        let local_cert = local_conn["certificate"].as_str().map(str::to_owned);

        let identity = self
            .state
            .lock()
            .map_err(|_| failure(503, "peer_unavailable"))?
            .document
            .identity
            .clone();
        if let Some(card) = &pinned_card {
            if card.peer_id == identity.key_id || card.peer_id != peer_id(&card.public_key)? {
                return Err(failure(400, "peer_invalid_invite_code"));
            }
        }

        let target_cert = resolve_target_certificate(&target_origin, pinned_card.as_ref())?;
        let self_card = PairCard {
            peer_id: identity.key_id.clone(),
            name: local_name,
            origin: local_origin,
            public_key: identity.public_key.clone(),
            certificate: local_cert,
        };
        let nonce = Uuid::new_v4().simple().to_string();
        let timestamp_ms = unix_time_millis();
        let signature = sign_message(
            &identity,
            &pair_request_message(&self_card, &nonce, timestamp_ms),
        )
        .map_err(|_| failure(503, "peer_unavailable"))?;

        let temp_peer = Peer {
            peer_id: pinned_card
                .as_ref()
                .map(|c| c.peer_id.clone())
                .unwrap_or_else(|| format!("loom-{}", "0".repeat(64))),
            name: "probe".to_owned(),
            origin: target_origin.clone(),
            public_key: identity.public_key.clone(),
            certificate: target_cert.clone(),
            enabled: true,
        };
        let reply: PairResponse = transport::request(
            &temp_peer,
            "pair-request",
            &PairRequest {
                card: self_card,
                nonce: nonce.clone(),
                timestamp_ms,
                signature,
            },
            16 * 1024,
            4,
        )?;
        if reply.request_nonce != nonce
            || unix_time_millis().abs_diff(reply.timestamp_ms) > PAIR_CLOCK_WINDOW_MS
            || reply.signature.len() != 88
        {
            return Err(failure(502, "peer_invalid_response"));
        }
        if let Some(pinned) = &pinned_card {
            if reply.card.peer_id != pinned.peer_id || reply.card.public_key != pinned.public_key {
                return Err(failure(502, "peer_identity_mismatch"));
            }
        }
        if reply.card.certificate != target_cert {
            return Err(failure(502, "peer_invalid_certificate"));
        }
        let remote_peer = Peer {
            peer_id: reply.card.peer_id.clone(),
            name: reply.card.name.trim().to_owned(),
            origin: target_origin,
            public_key: reply.card.public_key.clone(),
            certificate: target_cert,
            enabled: true,
        };
        remote_peer.validate(&identity.key_id)?;
        loom_plugin_security::verify_message(
            &remote_peer.public_key,
            &pair_response_message(&reply.card, &nonce, reply.timestamp_ms),
            &reply.signature,
        )
        .map_err(|_| failure(502, "peer_invalid_proof"))?;

        {
            let mut state = self
                .state
                .lock()
                .map_err(|_| failure(503, "peer_unavailable"))?;
            let mut next = state.document.clone();
            if next.peers.len() >= trust::MAX_PEERS
                && !next.peers.contains_key(&remote_peer.peer_id)
            {
                return Err(failure(429, "peer_limit_reached"));
            }
            next.pending.remove(&remote_peer.peer_id);
            next.peers.insert(remote_peer.peer_id.clone(), remote_peer);
            trust::commit(&self.path, &mut state, next)?;
        }
        self.bridge_view(registry)
    }

    pub(super) fn decide_pending_peers(
        &self,
        body: &str,
        registry: &SharedDeviceRegistryStore,
    ) -> PeerResult<Value> {
        let input: DecisionsInput = parse(body)?;
        if input.approve_peer_ids.len() > trust::MAX_PEERS
            || input.reject_peer_ids.len() > trust::MAX_PEERS
        {
            return Err(failure(400, "peer_invalid_request"));
        }
        {
            let mut state = self
                .state
                .lock()
                .map_err(|_| failure(503, "peer_unavailable"))?;
            let mut next = state.document.clone();
            let mut changed = false;
            for peer_id in &input.reject_peer_ids {
                if next.pending.remove(peer_id).is_some() {
                    changed = true;
                }
            }
            for peer_id in &input.approve_peer_ids {
                let Some(pending) = next.pending.remove(peer_id) else {
                    continue;
                };
                if next.peers.len() >= trust::MAX_PEERS && !next.peers.contains_key(peer_id) {
                    return Err(failure(429, "peer_limit_reached"));
                }
                next.peers.insert(
                    pending.peer_id.clone(),
                    Peer {
                        peer_id: pending.peer_id,
                        name: pending.name,
                        origin: pending.origin,
                        public_key: pending.public_key,
                        certificate: pending.certificate,
                        enabled: true,
                    },
                );
                changed = true;
            }
            if changed {
                trust::commit(&self.path, &mut state, next)?;
            }
        }
        self.bridge_view(registry)
    }

    pub(super) fn bridge_view(&self, registry: &SharedDeviceRegistryStore) -> PeerResult<Value> {
        let (local_name, local_connection) = Self::local_identity_snapshot(registry)?;
        let document = {
            let mut state = self
                .state
                .lock()
                .map_err(|_| failure(503, "peer_unavailable"))?;
            let now = unix_time_millis();
            if state
                .document
                .pending
                .values()
                .any(|p| now.saturating_sub(p.requested_at_ms) >= PENDING_TTL_MS)
            {
                let mut next = state.document.clone();
                next.pending
                    .retain(|_, p| now.saturating_sub(p.requested_at_ms) < PENDING_TTL_MS);
                let _ = trust::commit(&self.path, &mut state, next);
            }
            state.document.clone()
        };

        let mut live_peers = Vec::new();
        if self
            .catalog_fetching
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            let _guard = ProbeGuard(&self.catalog_fetching);
            live_peers = thread::scope(|scope| {
                let tasks: Vec<_> = document
                    .peers
                    .values()
                    .map(|peer| {
                        let identity = &document.identity;
                        thread::Builder::new()
                            .name("loom-peer-bridge".to_owned())
                            .spawn_scoped(scope, move || {
                                if !peer.enabled {
                                    return json!({"peerId": peer.peer_id, "online": false, "devices": []});
                                }
                                let mut challenge = Challenge {
                                    source_id: identity.key_id.clone(),
                                    target_id: peer.peer_id.clone(),
                                    nonce: Uuid::new_v4().simple().to_string(),
                                    timestamp_ms: unix_time_millis(),
                                    signature: String::new(),
                                };
                                let Ok(sig) =
                                    sign_message(identity, &challenge.message("catalog-request"))
                                else {
                                    return json!({"peerId": peer.peer_id, "online": false, "devices": []});
                                };
                                challenge.signature = sig;
                                match transport::request::<CatalogProof>(
                                    peer,
                                    "catalog",
                                    &challenge,
                                    192 * 1024,
                                    2,
                                ) {
                                    Ok(proof) if proof.verify(peer, &challenge).is_ok() => {
                                        json!({
                                            "peerId": peer.peer_id,
                                            "online": true,
                                            "devices": proof.devices,
                                        })
                                    }
                                    _ => json!({"peerId": peer.peer_id, "online": false, "devices": []}),
                                }
                            })
                    })
                    .collect();
                tasks
                    .into_iter()
                    .filter_map(|t| t.ok().and_then(|h| h.join().ok()))
                    .collect()
            });
        }

        let mut state_view = document.view();
        state_view["localConnection"] = local_connection;
        Ok(json!({
            "state": state_view,
            "localName": local_name,
            "pending": document.pending.values().collect::<Vec<_>>(),
            "livePeers": live_peers,
        }))
    }
}
