## Loom V0.3.2

This patch fixes a crash when opening Otter settings and improves Windows build and validation reliability.

### Highlights

- **Otter settings**: fixes the black screen after switching from Loom to Otter. The export watermark help now displays literal placeholders such as `{date}` in both English and Simplified Chinese.
- **Art Store and Surface validation**: shortens the Art Store publication lock critical section and makes Surface timeout and recovery tests wait for action acknowledgements rather than relying on timing.
- **CI and packaging**: scopes pull request build and CodeQL jobs to changed areas while keeping the dependency scan and verified tagged release workflow.

### Downloads and compatibility

- **Optional frameworks and plugins**: Desktop does not bundle `process`, `cloud_api`, `mcp`, or `workflow`. Install only the frameworks your Arts need, using Loom's framework manager. Optional business Arts, MCP servers and capabilities are maintained in `loom-plugin` for separate distribution. Existing installations are preserved.

- **Windows Desktop**: download `Loom-V0.3.2-windows-x64.zip`, verify against `.zip.sha256`, extract, and launch `Loom.exe`.
- **Plugin & Art SDK**: download `Loom-Plugin-SDK-V0.3.2-windows-x64.zip` (with `.zip.sha256`) for `loom-plugin`, public v1 JSON Schemas, templates, and documentation.
- **Corresponding source**: download `Loom-V0.3.2-corresponding-source.tar.gz` and its `.sha256` from the assets below for source, original license notices and build instructions. The combined Windows desktop distribution is offered under GPL-3.0; individual components retain their own licenses.

Loom enforces canonical-only wire protocols and publisher-qualified package layouts; retired legacy aliases are not accepted. Optional capabilities such as `neuro.official/ocr` and `text-translation` remain separately installed and permission-approved, and local translation models are configured independently rather than bundled into the base installer.

**Full Changelog**: [V0.3.1...V0.3.2](https://github.com/aiaimimi0920/Loom/compare/V0.3.1...V0.3.2)
