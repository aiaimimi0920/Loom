# Official Capability Plugins (`ocr` and `text-translation`)

Loom's optical character recognition, QR/barcode decoding, and paragraph translation features ship as out-of-process, signed Capability Plugins (`loom.capability.runtime.v1`) rather than hardcoded daemon routes or bundled installer weights. Otter invokes them through `loom.extension.v1` after digest-bound resource authorization (`resource.authorization.v1`).

## 1. OCR and code recognition (`neuro.official/ocr`)

Implemented in `apps/ocr-host` and `crates/loom_ocr`. Image inputs pass as bounded host-mediated resource references rather than unbounded inline Base64 strings. While an OCR command executes, the Otter Bridge connection continues serving control frames; closing the connection or stopping the bridge cancels the active invocation and releases staged resources (at most one follow-up command may be deferred per connection).

### Text attachment contract (`neuro.official/ocr.text.v1` / `ocr-text.v1`)

- **Request inputs**:
  - `input.mode` (optional): `auto` (default bounded rescue), `quick` (skips rescue passes for lower latency), or `highAccuracy` (expands rescue budget and enables the contrast-enhanced PP-OCRv5 fallback model). Unknown modes fail validation.
  - `input.region` (optional): `{ left, top, width, height }` in source-image pixels. Empty or out-of-bounds crops fail closed; all output polygons, baselines, and spans are translated back into full-image coordinates.
- **Output structure**: `fullText`, `scaleFactor`, `width`, `height`, and ordered `textBlocks` containing:
  - `text`, `rawText` (retained whenever conservative normalization adjusts `text`), `boxPoints`, `boxScore`, `textScore`, sampled `colorHex` / `bgColorHex` (`128x128` region + perimeter estimate inherited by `text-translation`), and `lineGeometry` (`estimatedFromRapidOcrLineQuad`);
  - `characterSpans` (max 256/block) and `wordSpans` (max 64/block) projected from CTC recognizer timestep intervals (`ctcAlignedFromRecognitionTimesteps`).
- **Conservative post-processing**:
  - merges evidenced same-row detector fragments left-to-right and orders rows top-to-bottom;
  - recovers repeated punctuation and space-backed word boundaries from CTC blank valleys;
  - recovers high-contrast leading `- ` list dashes (omitting CTC spans when a pixel-only prefix is prepended);
  - normalizes OCR-confused shortcut prefixes only when followed by `+Key` (e.g., `A1t+2` -> `Alt+2`, `Ctr1+E` -> `Ctrl+E`), leaving standalone prose tokens untouched;
  - supports `copy-full-text` (reading-order `fullText`) and `copy-layout-text` (geometry-reconstructed indentation, spacing, and paragraph breaks without re-running inference).

### QR and barcode attachment (`neuro.official/ocr.codes.v1`)

- Triggered alongside text OCR (`Ctrl+4` runs both against the staged image; `Alt+4` toggles both overlays).
- Caps inputs at 16 MiB and 50 megapixels, returning up to 32 decoded codes (16 KiB per payload, 16 geometry points, 240 KiB total attachment) while suppressing noisy text blocks centered inside decoded QR/barcode bounds.
- Code markers offer **Copy** and—only for credential-free `https://` URLs when both package and command declare `hook.external.open` and consume a direct user gesture—**Open** (`external.openUrl`).

### Golden quality evaluation and packaging

Small human-reviewable fixtures live under `resources/ocr/fixtures/golden/` (no model weights or private screenshots). `loom_ocr` computes `characterErrorRate` (bounded to 4,096 chars / 4,194,304 edit cells), `punctuationRecall`, `blockBoxIou`, `readingOrderAccuracy`, `dimensionsMatch`, and cold/warm latency:

```powershell
cargo test --locked -p loom_ocr
cargo run --locked -p loom_ocr --example measure_quality --quiet

.\scripts\Build-LoomOcrCapabilityPackage.ps1 -OutputRoot <OCR_OUTPUT> -SigningKeyPath <KEY> -SigningPublisherId neuro.official
.\scripts\Build-LoomOcrCapabilityCatalog.ps1 -PackageRoot <OCR_OUTPUT> -BaseUrl https://downloads.example/capabilities/ocr/ -SigningKeyPath <KEY> -SigningPublisherId neuro.official
.\scripts\tests\Test-OcrCapabilityPackageContract.ps1 -ArtifactRoot <OCR_OUTPUT>
```

## 2. Hybrid paragraph translation (`neuro.official/text-translation`)

Implemented in `apps/text-translation-host` with model routing brokered inside `crates/loom_capability_runtime`. The capability child process never receives upstream Gateway or local-model URLs or bearer tokens.

### Broker modes and configuration

Configure `LOOM_TRANSLATION_MODE` in `loom-daemon`:

- `gateway`: sends `POST /v1/chat/completions` to the configured Global AI Gateway (`LOOM_GATEWAY_*`). `/v1/ai/*` is Loom's own management API, not this upstream path.
- `local`: routes strictly to an IP-loopback OpenAI-compatible `/v1/chat/completions` endpoint; failures fail closed without sending OCR text to Gateway (`local` is the strict offline/privacy mode).
- `auto`: validates a configured local origin and model before routing. Invalid configuration stops the request without uploading text. If no local service is configured, or the valid local call fails (up to 35 s), Gateway may be called once (up to 25 s). `auto` is not an offline privacy boundary.

When `LOOM_TRANSLATION_MODE` is unset, Loom uses `auto` if `LOOM_LOCAL_TRANSLATION_BASE_URL` is configured and `gateway` otherwise. Explicit `local` or `gateway` choices in Otter override the daemon default, whereas Otter's default `auto` defers to the daemon's configured mode.

```powershell
$env:LOOM_TRANSLATION_MODE = "auto"
$env:LOOM_LOCAL_TRANSLATION_BASE_URL = "http://127.0.0.1:11434"
$env:LOOM_LOCAL_TRANSLATION_MODEL = "translation-local"
# Optional daemon-held bearer token (never passed to the plugin process):
$env:LOOM_LOCAL_TRANSLATION_TOKEN = "<optional-local-token>"
```

### Local endpoint and paragraph grouping invariants

- **Strict loopback origin**: `LOOM_LOCAL_TRANSLATION_BASE_URL` accepts only `http://` or `https://` literal IP loopback origins without paths, query strings, fragments, credentials, or system proxies. Local-only requests allow up to 60 s per paragraph within a shared 65 s command deadline.
- **Paragraph grouping & structured schema**: compatible OCR fragments are grouped into visual lines and paragraphs by font scale, sampled foreground/background colors, alignment, line spacing, list boundaries, and intervening regions (keeping columns, headings, timestamps, and stacked UI controls separate). Each paragraph issues one `response_format.json_schema` broker call keyed to its first source block ID; schemas with `$ref`, regexes, combinators, or missing/empty items are rejected without overwriting the original OCR attachment.
- **Attachment preservation**: output `textBlocks` emit translated paragraphs whose union geometry, `sourceBlockIndices`, `originalText`, source dimensions, and attachment digest/revision map cleanly back to `ocr-text.v1`, rendered inside each paragraph box (`1.2em` line height, font size capped by original line typography). Translation model runtimes are installed independently rather than bundled into the base Loom installer.
