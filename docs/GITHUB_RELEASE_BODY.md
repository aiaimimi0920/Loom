## Loom V0.3.7

This release adds controls for Otter image editing and device privacy, improves model catalog refreshes, and reduces copying of large images and canvas data.

### Highlights

- **Otter controls**: configure freeze shortcuts and per-device privacy, authorize image editing through an API gateway, and cancel running image tasks.
- **AI Model Center**: choose an optional model for prompt polishing. Refreshing a gateway now picks up reordered model lists and displays up to 1,024 models per channel.
- **Performance and reliability**: share canvas and media data, stream workflow restores, and return a retryable HTTP 503 instead of resetting accepted connections when shutdown races the first read.

### Downloads and compatibility

- **Optional frameworks and plugins**: Desktop does not bundle `process`, `cloud_api`, `mcp`, or `workflow`. Install only the frameworks your Arts need, using Loom's framework manager. Optional business Arts, MCP servers and capabilities are maintained in `loom-plugin` for separate distribution. Existing installations are preserved.

- **Windows Desktop**: download `Loom-V0.3.7-windows-x64.zip`, verify against `.zip.sha256`, extract, and launch `Loom.exe`.
- **Plugin & Art SDK**: download `Loom-Plugin-SDK-V0.3.7-windows-x64.zip` (with `.zip.sha256`) for `loom-plugin`, public v1 JSON Schemas, templates, and documentation.
- **Corresponding source**: download `Loom-V0.3.7-corresponding-source.tar.gz` and its `.sha256` from the assets below for source, original license notices and build instructions. The combined Windows desktop distribution is offered under GPL-3.0; individual components retain their own licenses.

Loom enforces canonical-only wire protocols and publisher-qualified package layouts; retired legacy aliases are not accepted. Optional capabilities such as `neuro.official/ocr` and `text-translation` remain separately installed and permission-approved, and local translation models are configured independently rather than bundled into the base installer.

**Full Changelog**: [V0.3.6...V0.3.7](https://github.com/aiaimimi0920/Loom/compare/V0.3.6...V0.3.7)
