## Loom V0.3.8

This release reduces the work Loom does when navigating large Otter canvases, refreshing previews, and searching the Art registry.

### Highlights

- **Large canvases**: zoom and pan with fewer offscreen updates. The overview groups connections for drawing, while detail views retain individual port and selection effects.
- **Previews and refreshes**: reuse image buffers and thumbnails, avoid duplicate reads, and refresh the minimap incrementally as nodes move.
- **Art registry**: reuse framework and MCP dependency lookups when filtering tools and searching the registry.

### Downloads and compatibility

- **Optional frameworks and plugins**: Desktop does not bundle `process`, `cloud_api`, `mcp`, or `workflow`. Install only the frameworks your Arts need, using Loom's framework manager. Optional business Arts, MCP servers and capabilities are maintained in `loom-plugin` for separate distribution. Existing installations are preserved.

- **Windows Desktop**: download `Loom-V0.3.8-windows-x64.zip`, verify against `.zip.sha256`, extract, and launch `Loom.exe`.
- **Plugin & Art SDK**: download `Loom-Plugin-SDK-V0.3.8-windows-x64.zip` (with `.zip.sha256`) for `loom-plugin`, public v1 JSON Schemas, templates, and documentation.
- **Corresponding source**: download `Loom-V0.3.8-corresponding-source.tar.gz` and its `.sha256` from the assets below for source, original license notices and build instructions. The combined Windows desktop distribution is offered under GPL-3.0; individual components retain their own licenses.

Loom enforces canonical-only wire protocols and publisher-qualified package layouts; retired legacy aliases are not accepted. Optional capabilities such as `neuro.official/ocr` and `text-translation` remain separately installed and permission-approved, and local translation models are configured independently rather than bundled into the base installer.

**Full Changelog**: [V0.3.7...V0.3.8](https://github.com/aiaimimi0920/Loom/compare/V0.3.7...V0.3.8)
