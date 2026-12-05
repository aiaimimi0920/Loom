# Paired Otter export watermark

`neuro.otter.watermark.v1` manages one paired Windows Otter receiver's default
visible export watermark. The receiver only accesses its same-user native
profile. Neither the client nor the wire can select a path, OS user, or arbitrary
host. Each request is scoped to one registered device ID.

Loom's **All** setting broadcasts an explicit save by submitting one request
per eligible paired device that needs a change, with that device's own
snapshot and generation. Already matching devices are re-read; unreadable or
unconfirmed devices are not reported as successes. A changed paired-device
list requires a reload before saving. There is no local profile fallback.
The shared Otter settings picker and **All** use enabled, approved paired
device IDs only, regardless of how the device connected. The synthetic Loom
host is not an Otter settings target. Matching names do not merge device IDs.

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
compares the current file under its native deny-share writer lock, then stages,
atomically publishes, and reads back the policy.

Only a current receiver can settle an exact `requestId`: `applied` includes
`appliedRevision` matching a read back of the desired settings; failures report
`conflict` or `rejected` without an applied revision. Requests expire in at most
15 seconds. The daemon keeps no persistent write queue, and device revocation
invalidates receiver state. Receiver replacement also invalidates old requests
and revisions; the actual policy reopens from disk. A request delivered before
an observed disconnect can already be in progress: a missing report is an
unknown outcome, not proof of rollback or permission to write locally.
