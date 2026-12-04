## Loom V0.3.1

This release expands Loom's Otter and AssetLibrary integrations, moves optional plugins out of the base desktop package, and hardens Windows packaging and dependency checks.

### Highlights

- **Otter and displays**: updates the live Otter canvas and unified virtual-display controls. Configure Otter's local export watermark in Loom Desktop settings.
- **AssetLibrary and accounts**: connects the Trove catalog and hosted-account settings to the updated NAccount integration. Loom downloads and verifies packages before installing them.
- **Smaller base package**: keeps optional business plugins and runtime frameworks out of the desktop archive and reduces idle and surface memory overhead.
- **Release and security checks**: includes CodeQL fixes, pinned workflow dependencies, and Windows candidate packaging and smoke checks.

### Downloads and compatibility

- **Optional frameworks and plugins**: Desktop does not bundle `process`, `cloud_api`, `mcp`, or `workflow`. Install only the frameworks your Arts need, using Loom's framework manager. Optional business Arts, MCP servers and capabilities are maintained in `loom-plugin` for separate distribution. Existing installations are preserved.

- **Windows Desktop**: download `Loom-V0.3.1-windows-x64.zip`, verify against `.zip.sha256`, extract, and launch `Loom.exe`.
- **Plugin & Art SDK**: download `Loom-Plugin-SDK-V0.3.1-windows-x64.zip` (with `.zip.sha256`) for `loom-plugin`, public v1 JSON Schemas, templates, and documentation.
- **Corresponding source**: download `Loom-V0.3.1-corresponding-source.tar.gz` and its `.sha256` from the assets below for source, original license notices and build instructions. The combined Windows desktop distribution is offered under GPL-3.0; individual components retain their own licenses.

Loom enforces canonical-only wire protocols and publisher-qualified package layouts; retired legacy aliases are not accepted. Optional capabilities such as `neuro.official/ocr` and `text-translation` remain separately installed and permission-approved, and local translation models are configured independently rather than bundled into the base installer.

**Full Changelog**: [V0.2.2...V0.3.1](https://github.com/aiaimimi0920/Loom/compare/V0.2.2...V0.3.1)
