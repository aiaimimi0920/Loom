## Loom V0.3.3

This release adds per-device Otter export watermark settings and a model center with dual Gateway routing.

### Highlights

- **Otter settings**: choose a paired device or apply watermark settings to all paired devices. Loom distinguishes the local host from paired Otter receivers.
- **Model center**: manage local AI routing and a secondary Gateway while preserving saved settings after a failed probe.
- **Virtual screens and Linux**: fixes splitting a cropped virtual screen, scopes image uploads to the daemon, and keeps Linux model workers alive across requests.
- **Windows builds**: improves candidate packaging and validation. The separate tagged release retains its verified build and publication process.

### Downloads and compatibility

- **Optional frameworks and plugins**: Desktop does not bundle `process`, `cloud_api`, `mcp`, or `workflow`. Install only the frameworks your Arts need, using Loom's framework manager. Optional business Arts, MCP servers and capabilities are maintained in `loom-plugin` for separate distribution. Existing installations are preserved.

- **Windows Desktop**: download `Loom-V0.3.3-windows-x64.zip`, verify against `.zip.sha256`, extract, and launch `Loom.exe`.
- **Plugin & Art SDK**: download `Loom-Plugin-SDK-V0.3.3-windows-x64.zip` (with `.zip.sha256`) for `loom-plugin`, public v1 JSON Schemas, templates, and documentation.
- **Corresponding source**: download `Loom-V0.3.3-corresponding-source.tar.gz` and its `.sha256` from the assets below for source, original license notices and build instructions. The combined Windows desktop distribution is offered under GPL-3.0; individual components retain their own licenses.

Loom enforces canonical-only wire protocols and publisher-qualified package layouts; retired legacy aliases are not accepted. Optional capabilities such as `neuro.official/ocr` and `text-translation` remain separately installed and permission-approved, and local translation models are configured independently rather than bundled into the base installer.

**Full Changelog**: [V0.3.2...V0.3.3](https://github.com/aiaimimi0920/Loom/compare/V0.3.2...V0.3.3)
