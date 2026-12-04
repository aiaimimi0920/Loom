# Loom Dependency Security

This document is Loom's operational policy for disclosed vulnerabilities,
unmaintained dependencies, and suspected malicious packages. The goal is a
repeatable control loop: inventory, detect, assess, contain, remediate, verify,
and publish new evidence. A green scan is a release gate, not a claim that the
software has no unknown vulnerability.

## 1. Deployed controls

Loom combines controls that cover different boundaries:

- Dependabot checks Cargo, npm, GitHub Actions, and Docker weekly. Version-update
  pull requests are cooled down, grouped where the review boundary is coherent,
  and capped per ecosystem by `.github/dependabot.yml`; security updates remain
  prompt and are not hidden by those version-update limits.
- OSV-Scanner 2.5.1 scans the exact committed lockfiles on pull requests,
  pushes to `main`, a weekly schedule, manual dispatch, and tag publication.
- Branch and pull request scans publish the validated SARIF to Code Scanning
  with `security-events: write`. Release scans retain JSON and SARIF as workflow
  evidence without assigning the release scan to the caller's branch analysis.
- CodeQL uses extended queries and no-build extraction for Rust,
  JavaScript/TypeScript, and GitHub Actions. `main`, weekly and manual runs
  always analyze all three. PRs run full queries for the selected languages;
  shared, workflow and unknown inputs select all three. Only known prose may
  select none. `CodeQL gate summary` requires successful scope classification
  and every selected analysis. Scanned languages keep their SARIF categories.
- The dependency policy contract and report guards run before OSV in the same
  job. Any preflight failure still fails `Scan committed dependency locks`.
- `security/dependency-security-policy.json` pins both the reusable workflow and
  underlying scanner Action commits, local Windows binary URL and SHA-256, scan
  inventory, and exception lifetime.
- `security/osv-scanner.toml` contains only advisory-specific, expiring
  exceptions. Broad package overrides are forbidden.
- Release packaging continues to generate CycloneDX and SPDX SBOMs, checksums,
  and provenance. Container CI loads an ephemeral, non-published scan image
  without incompatible manifest attestations, then uses the SHA-pinned Trivy
  v0.36.0 Action as a separate image/runtime-layer gate. It uploads SARIF before
  enforcing the result and fails for fixed critical or high-severity findings.

The tag workflow resolves the tag once and scans the same immutable commit
that it checks out for packaging. A successful scan of another branch or an
earlier commit does not authorize publication.

## 2. Machine-authoritative inventory

The OSV gate scans these committed resolution files:

1. `Cargo.lock` for the root Rust workspace.
2. `apps/desktop/src-tauri/Cargo.lock` for the detached Tauri wrapper.
3. `framework-packages/runtime-host/Cargo.lock` for the detached runtime host.
4. `apps/desktop/package-lock.json` for the desktop frontend.

The list in `security/dependency-security-policy.json` is authoritative, and
its `maximumExceptionDays` field is the machine-enforced exception ceiling. When a
new package manager, detached manifest, or lockfile is introduced, update the
policy, GitHub workflow, Dependabot configuration, contract, and this document
in the same pull request.

The optional packages in the separate `loom-plugin` repository are outside
this host lockfile scan. Verify their lockfiles, vendored source provenance
and runtime checksums separately.

## 3. Local scan

Run the contract first, then the real online advisory scan:

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\tests\Test-DependencySecurityContract.ps1
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\Invoke-DependencySecurityScan.ps1
```

The first scan downloads the pinned Windows binary into ignored `.tmp`, checks
its SHA-256, checks its reported version, and writes JSON evidence to
`.tmp/dependency-security/osv-results.json`. A custom scanner path is allowed
only for diagnosis and must still match the pinned SHA-256 and reported version.

Run the scan whenever a manifest or lockfile changes, before a formal release,
and while assessing a newly disclosed advisory. Because the OSV database
changes independently of Loom, scheduled CI may fail without a source change;
that is a new security signal, not flaky CI.

## 4. Triage and priority

Do not prioritize from CVSS alone. Record all of the following in the issue or
pull request:

- affected package, locked version, dependency path, and affected Loom target;
- whether vulnerable code is compiled, shipped, reachable, and attacker
  controlled in the actual deployment;
- exploit maturity, known exploitation, integrity of the package source, and
  exposure of credentials or persisted data;
- upstream fixed version or replacement, compatibility cost, and rollback plan;
- artifacts and release IDs that contain the affected dependency.

Use these response targets:

| Priority | Example | Required response |
| --- | --- | --- |
| P0 | Active compromise, malicious package, or applicable known-exploited RCE | Contain immediately; stop releases and rotate exposed secrets |
| P1 | Reachable critical/high-impact flaw with a practical exploit | Patch or mitigate within 24 hours |
| P2 | Applicable high severity with no active exploitation | Patch within 7 days |
| P3 | Applicable medium/low severity | Patch within 30 days |
| P4 | Unmaintained or currently non-applicable transitive package | Remove, replace, or reapprove before the exception expires |

If applicability is uncertain, use the higher priority until runtime evidence
narrows it. A lockfile presence alone does not prove reachability, while an
absence from one target does not make a cross-platform dependency safe for
another target.

## 5. Remediation workflow

1. Reproduce the scanner finding and preserve its JSON evidence.
2. Identify the owning direct dependency with `cargo tree`, `npm explain`, or
   the relevant package-manager graph.
3. Prefer a compatible upgrade. If unavailable, remove the dependency, replace
   the parent, disable the affected feature, or contain the exposed function.
4. Update manifests and lockfiles through the package manager; never hand-edit
   checksums or resolved package metadata.
5. Run focused regression tests, all compile/typecheck gates for affected
   targets, the dependency contract, and the real OSV scan.
6. Regenerate release SBOM, provenance, manifest, and checksums under a new
   release ID. Existing release evidence is immutable.
7. Record the affected and fixed release range, then notify downstream users
   when the issue applies to a published artifact.

Dependency updates are code changes. Review build scripts, feature activation,
install scripts, native binaries, licenses, and behavior changes rather than
merging solely because a bot opened the pull request.

## 6. Temporary exceptions

An exception is allowed only when no safe immediate fix exists and there is
specific evidence that the current release boundary is not affected or that a
time-bounded risk is accepted. Add one `[[IgnoredVulns]]` block per canonical
advisory ID with:

- the exact advisory ID;
- `ignoreUntil` no more than 90 days in the future;
- a concrete applicability or mitigation reason;
- a tracking issue or pull-request discussion identifying the owner and
  independent reviewer.

The config file cannot prove human approval. The reviewing pull request is the
approval record; an automation agent must not invent an owner or approver.
Aliases are covered by OSV's advisory alias mapping and should not be duplicated.

Before approval, run the unconfigured scan as well as the configured scan to
show exactly what the exception suppresses. Expiry renewal requires fresh
reachability, upstream, and release-target evidence. Never renew automatically.
Linux-only exceptions in the current baseline explicitly block a future Linux
desktop publication until those findings are removed or reassessed.

## 7. Suspected malicious dependency incident

Treat unexpected install scripts, package takeover, checksum drift, typosquat,
or compromised maintainer credentials as a P0 supply-chain incident:

1. Stop dependency installation, builds, releases, and artifact promotion.
2. Preserve logs, lockfiles, package archives, hashes, SBOMs, and runner details.
3. Isolate affected runners and developer hosts. Do not execute the package to
   gather more evidence on a trusted machine.
4. Revoke and rotate credentials reachable from the affected environment,
   including CI, signing, registry, GitHub, and application secrets.
5. Remove or pin away from the package using a trusted source, then rebuild on a
   clean host from a reviewed commit.
6. Compare regenerated SBOM/provenance/checksums, notify affected users, and
   revoke or mark compromised releases rather than silently replacing them.

OSV and Dependabot are disclosure controls, not malware detectors. Provenance,
review, least-privilege CI, immutable artifacts, and incident response remain
necessary even when no advisory exists.

## 8. Dependency pull-request control

The version-update budget is four open Cargo pull requests, three npm pull
requests, and two each for GitHub Actions and Docker. Cargo patch/minor updates
for the same dependency are grouped across the root workspace, detached Tauri
wrapper, and detached runtime host. npm patch/minor updates are grouped
separately for production and development dependencies. Major updates remain
separate so migration risk is visible.

Routine version updates use a seven-day default cooldown. Cargo and npm further
use a 21-day major, seven-day minor, and three-day patch cooldown. GitHub
security updates bypass both cooldown and the configured version-update pull
request limits, so these controls reduce noise without delaying a disclosed
vulnerability fix.

`.github/workflows/dependabot-triage.yml` classifies open Dependabot pull
requests after CI or through a manual all-open run. It executes only the
classifier checked out from the trusted default branch and applies orthogonal
scope, update-type, and disposition labels. It does not approve or merge code.
Only an isolated, non-sensitive npm development patch/minor can become a
`dependencies:review-candidate`; runtime, major, grouped, unknown,
supply-chain, native build-tool, workflow, Docker, scanner, and release changes
remain `dependencies:needs-human`.

Existing pull requests are not closed merely because a newer grouping policy
was deployed. Review or supersede them with an evidence-backed grouped update;
never bulk-close a security update or a pull request with human discussion.

## 9. Current baseline and limitations

The deployment baseline was established on 2026-08-24. Directly fixable
findings were removed by updating the locked versions of `anyhow`,
`crossbeam-epoch`, `quinn-proto`, `tar`, `plist`, and `quick-xml`. Remaining
entries in `security/osv-scanner.toml` are time-bounded transitive maintenance
findings or Linux-only GTK/glib findings not shipped in Loom's formal Windows
desktop release.

As of 2026-08-25, the only open GitHub Dependabot alert is `glib` 0.18.x
(RUSTSEC-2024-0429). It is transitive through the GTK3/WebKitGTK Linux path;
`glib` 0.20 cannot be upgraded independently while the current GTK3 parent is
retained. The alert is therefore recorded as a time-bounded, tolerable-risk
exception rather than hidden: Linux desktop publication remains blocked, and
the replacement/reassessment work is tracked in
[#38](https://github.com/aiaimimi0920/Loom/issues/38) before the
2026-10-31 exception expiry. The formal Windows release does not compile or
ship this path.

On 2026-09-30, a fresh scan confirmed that GTK3 maintenance advisories
RUSTSEC-2024-0411 through RUSTSEC-2024-0420 no longer apply after upstream
maintenance resumed. Their advisory records mark them withdrawn, effective
2026-08-14; see the [GTK advisory record](https://github.com/rustsec/advisory-db/blob/main/crates/gtk/RUSTSEC-2024-0415.md).
The ten obsolete exception entries were removed. This does not resolve the
separate, active RUSTSEC-2024-0429 flaw in the locked glib 0.18.5. Its exception
and 2026-10-31 expiry remain unchanged, and Linux publication remains blocked.

The new official GTK3 0.19 bindings use glib 0.22. The coordinated parent-stack
upgrade is tracked by [Tauri #16170](https://github.com/tauri-apps/tauri/pull/16170),
but was still an unreleased draft requiring Git patches at this reassessment.
Do not substitute those development branches for compatible official releases
or treat the resumed maintenance as a fix to the locked vulnerable version.

On 2026-11-26, all directly patchable advisories (`rusqlite`, `libsqlite3-sys`,
`zip`, `tokio`, `quinn-proto`, `quinn-udp`, `rustls-webpki`, `rustix`,
`ctutils`, `url` including detached `runtime-host`, `cookie`, and
`webpki-roots`) were upgraded across the workspace lockfiles, obsolete `unic`
entries no longer present in any lockfile were removed, and the remaining
unmaintained/Linux-desktop-only transitive entries were reassessed and renewed
through 2027-02-20 with maintainer approval. Headless Linux `api`/`web` server
editions do not link Tauri GTK/D-Bus crates; Linux Tauri desktop publication
remains blocked until upstream replaces `glib` 0.18.

On 2026-12-02 the root and detached runtime-host lockfiles converged on
`ed25519-dalek` 3.0.0 and `curve25519-dalek` 5.1.0 to remove RUSTSEC-2026-0620.
The existing Ed25519 wire and key formats are unchanged; the signing regression
checks the RFC 8032 reference bytes rather than only verifying a newly generated signature.

This scheme does not prove source code safety, runtime reachability, absence of
zero-days, or safety of untracked/vendored inputs. It also does not replace Rust
tests, frontend tests, plugin trust enforcement, secret scanning, container
scanning, SBOM verification, or clean-source release requirements.

## Development scan reports and release enforcement

Ordinary pull requests and main scans report validated findings as advisory.
Execution errors, unsupported raw exits, missing lock inventory, invalid SARIF,
and scanner diagnostics remain failures. Every selected lock and package/advisory
identity must agree between the JSON inventory and complete SARIF report.

CI uses the digest-pinned OSV 2.5.1 release image in the machine policy, invoking
the /osv-scanner binary explicitly for JSON and SARIF reports. Both scans
use identical explicit inputs and their raw exits must agree. The upstream workflow pin remains provenance; the container digest is
the CI executable pin. Read-only source mounts and bounded scan processes do not
execute product builds. Existing reviewed exceptions remain unchanged.

The reusable workflow's `fail-on-vuln` input defaults to `true`, so existing
release callers retain enforcement. Tags also enforce findings. A validated
development finding does not grant release clearance. Complete JSON and SARIF
are retained and SARIF processing is awaited before the release finding gate.
Enforcement uses the validated raw scanner status after evidence uploads.

The job summary is a bounded report, not proof that native GitHub security
settings or deduplicated Issue/PR reporting are enabled.
