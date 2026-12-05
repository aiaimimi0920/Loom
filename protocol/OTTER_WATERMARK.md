# Paired Otter export watermark

`neuro.otter.watermark.v1` manages one paired Windows Otter receiver's default
visible export watermark. The receiver only accesses its same-user native
profile. The local Loom Desktop editor remains independent. Neither a client
nor the wire chooses a path, OS user, host, or list of devices.

| Route | Authorization | Contract |
|---|---|---|
| `POST /v1/otter/watermark-report` | Existing bound `Device` session + nonce, including the exact LAN HTTPS route | Up to 8 KiB. Report `protocol`, `receiverId`, `receiverGeneration` (omitted/null on claim), `snapshot` (`mark` and opaque `revision`, or null on profile error), optional `result`. Reply binds `loomId`, registry `deviceId` and generated `receiverGeneration`. Only a later poll on the current generation receives an unexpired request and `validForMs`. |
| `GET /v1/devices/{id}/watermark` | Management administrator; exact approved, enabled, paired ID | Reports `ready`, `unavailable`, `offline`, or `unsupported` and the current generation's bounded receipts. `unsupported` means an active device session without a known watermark receiver, not proof of a specific build version. |
| `POST /v1/devices/{id}/watermark-requests` | Same management administrator and target checks | Submit `requestId`, `receiverGeneration`, `expectedRevision` and desired `mark`. `202` means pending, not applied. The receiver must be active with a matching snapshot; only one request can be pending. |

`mark` is the visible export form (`enabled`, `pattern`, `position`, `angle`,
`step`, `size`, `rgb`, `opacity`), with bounded controls and an allowlist of
template variables. No path, expanded variable values or invisible watermark
fields are reported. The 64-hex revision is local-keyed and receiver-scoped;
equal templates on two devices do not share revisions. The receiver also
compares the current file under the same deny-share writer lock used by the
local editor, then stages, atomically publishes, and reads back the policy.

Only a current receiver can settle an exact `requestId`: `applied` includes
`appliedRevision` matching a read back of the desired settings; failures report
`conflict` or `rejected` without an applied revision. Requests expire in at most
15 seconds. The daemon keeps no persistent write queue, and device revocation
invalidates receiver state. Receiver replacement also invalidates old requests
and revisions; the actual policy reopens from disk. A request delivered before
an observed disconnect can already be in progress: a missing report is an
unknown outcome, not proof of rollback or permission to write locally.
