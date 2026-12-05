# Official Capability Plugins (`ocr` and `text-translation`)

Loom's optical character recognition, QR/barcode decoding, and paragraph translation features ship as out-of-process, signed Capability Plugins (`loom.capability.runtime.v1`) rather than hardcoded daemon routes or bundled installer weights. Otter invokes them through `loom.extension.v1` after digest-bound resource authorization (`resource.authorization.v1`).

## 1. OCR and code recognition (`neuro.official/ocr`)

Implemented in [loom-plugin/capability/ocr](https://github.com/aiaimimi0920/loom-plugin/tree/main/capability/ocr). Image inputs pass as bounded host-mediated resource references rather than unbounded inline Base64 strings. While an OCR command executes, the Otter Bridge connection continues serving control frames; closing the connection or stopping the bridge cancels the active invocation and releases staged resources (at most one follow-up command may be deferred per connection).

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

Run OCR tests from the plugin's own `capability/ocr` workspace with the pinned external resources. Its `resources/ocr/fixtures/golden/` contains the human-reviewable fixture. `loom_ocr` computes `characterErrorRate`, `punctuationRecall`, `blockBoxIou`, `readingOrderAccuracy`, `dimensionsMatch`, and cold/warm latency:

```powershell
cargo test --locked -p loom_ocr
cargo run --locked -p loom_ocr --example measure_quality --quiet

```

## 2. Hybrid paragraph translation (`neuro.official/text-translation`)

Implemented in [loom-plugin/capability/text-translation](https://github.com/aiaimimi0920/loom-plugin/tree/main/capability/text-translation) with model routing brokered inside Loom's `crates/loom_capability_runtime`. The capability child process never receives upstream Gateway or local-model URLs or bearer tokens.

### Broker modes and configuration

Open Loom **Settings → AI models** to select a default managed GGUF, external
IP-loopback model, or network Gateway, or bind a specific model package directly
on any `model-broker.v1` capability card in **Settings → Capabilities**. The
host binds the verified `pluginId` at capability spawn so per-capability model
selections apply without a package change, plugin self-assertion, or daemon
restart. Explicit `local` or `gateway` choices in Otter still override the
daemon default; Otter's default `auto` follows it, and global `local` mode
never sends capability traffic to a network Gateway. See
[Loom model routing](GATEWAY_INTEGRATION.md) for the legacy environment fallback
and model installation.

### Local endpoint and paragraph grouping invariants

- **Strict loopback origin**: the external local backend accepts only `http://` or `https://` literal IP loopback origins without paths, query strings, fragments, credentials, or system proxies. Local-only requests allow up to 60 s per paragraph within a shared 65 s command deadline.
- **Paragraph grouping & structured schema**: compatible OCR fragments are grouped into visual lines and paragraphs by font scale, sampled foreground/background colors, alignment, line spacing, list boundaries, and intervening regions (keeping columns, headings, timestamps, and stacked UI controls separate). Each paragraph issues one `response_format.json_schema` broker call keyed to its first source block ID; schemas with `$ref`, regexes, combinators, or missing/empty items are rejected without overwriting the original OCR attachment.
- **Attachment preservation**: output `textBlocks` emit translated paragraphs whose union geometry, `sourceBlockIndices`, `originalText`, source dimensions, and attachment digest/revision map cleanly back to `ocr-text.v1`, rendered inside each paragraph box (`1.2em` line height, font size capped by original line typography). Translation model runtimes are installed independently rather than bundled into the base Loom installer.
