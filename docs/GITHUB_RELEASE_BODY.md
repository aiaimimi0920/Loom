## Loom V0.3.6

This release expands Otter integration, improves Art dependency installation and consent, and updates dependency security and runtime regression coverage.

### Highlights

- **Otter integration**: configure pin interactions in Loom settings and receive explicitly shared visual contexts through scoped MCP leases.
- **Art installation and consent**: resolve framework and capability dependencies, verify official publisher trust, and support persistent execution approval with revocation.
- **Security and reliability**: update locked dependencies, strengthen package installation and cleanup, and align Windows runtime fixtures with the pinned plugin contracts.

### Downloads and compatibility

- **Optional frameworks and plugins**: Desktop does not bundle `process`, `cloud_api`, `mcp`, or `workflow`. Install only the frameworks your Arts need, using Loom's framework manager. Optional business Arts, MCP servers and capabilities are maintained in `loom-plugin` for separate distribution. Existing installations are preserved.

- **Windows Desktop**: download `Loom-V0.3.6-windows-x64.zip`, verify against `.zip.sha256`, extract, and launch `Loom.exe`.
- **Plugin & Art SDK**: download `Loom-Plugin-SDK-V0.3.6-windows-x64.zip` (with `.zip.sha256`) for `loom-plugin`, public v1 JSON Schemas, templates, and documentation.
- **Corresponding source**: download `Loom-V0.3.6-corresponding-source.tar.gz` and its `.sha256` from the assets below for source, original license notices and build instructions. The combined Windows desktop distribution is offered under GPL-3.0; individual components retain their own licenses.

Loom enforces canonical-only wire protocols and publisher-qualified package layouts; retired legacy aliases are not accepted. Optional capabilities such as `neuro.official/ocr` and `text-translation` remain separately installed and permission-approved, and local translation models are configured independently rather than bundled into the base installer.

**Full Changelog**: [V0.3.5...V0.3.6](https://github.com/aiaimimi0920/Loom/compare/V0.3.5...V0.3.6)
