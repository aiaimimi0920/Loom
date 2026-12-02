# Optional plugins and framework examples

[loom-plugin](https://github.com/aiaimimi0920/loom-plugin) is the source repository for optional packages. Loom Desktop starts with four runtime frameworks (`process`, `cloud_api`, `mcp`, `workflow`), not a catalog of preinstalled Arts, business MCP servers or capabilities. Examples used for framework acceptance are optional too. Moving their source does not publish or sign a store package.

| Family | Available source | Installation dependency |
|---|---|---|
| MCP and Art | Image Search | Install `neuro.official/neuro-image-search` before the `custom-image-search` Art. Configure Brave credentials on the server. |
| MCP and Art | Stock API and Stock Monitor | The server works alone. Install `neuro.official/stock-api` `=2.9.0` before the monitor. |
| Art | Image Blend, Image Compress, Image Blend and Compress | Install both child Arts before the workflow. The children keep their existing publisher-qualified IDs. |
| Art | Color Transfer, Remove Background | Color Transfer uses the process framework and live shader input. Remove Background is a local framework demo, not a cloud removal service. |
| Art | Stock Card, Device Dashboard, Project Form | Surface protocol examples; not the Stock Monitor product. |
| Capability | Otter OCR, Text Translation | Separate signed packages with explicit permissions. Translation uses the host model broker; OCR models are not part of the base installer. |

Users install the packages they need once a compatible artifact is available from their store or publisher. Check the publisher and checksum before importing. Administrators may import an MCP archive through **MCP Hub → Import ZIP**. Art uploads use `POST /v1/arts/install`; see [plugin development](plugin-development.md). Existing installations are not an uninstall list.

Maintainers running cross-repository acceptance tests can use a sibling `loom-plugin` checkout or set `LOOM_PLUGIN_SOURCE_ROOT` to its absolute path. Optional fixtures must be installed explicitly into a test profile, never into a user's running instance.
