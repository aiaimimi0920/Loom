# Optional plugins and framework examples

[loom-plugin](https://github.com/aiaimimi0920/loom-plugin) is the source repository for optional business packages. On a fresh Loom Desktop, neither the runtime frameworks (`process`, `cloud_api`, `mcp`, `workflow`) nor the Arts, MCP servers and capabilities are installed. Install the framework required by your Art first. Frameworks are built separately from this Loom repository; moving business package source does not publish or sign a store package.

| Family | Available source | Installation dependency |
|---|---|---|
| MCP and Art | Image Search | Install `neuro.official/neuro-image-search` before the `custom-image-search` Art. Configure Brave credentials on the server. |
| MCP and Art | Stock API and Stock Monitor | The server works alone. Install `neuro.official/stock-api` `=2.9.0` before the monitor. |
| Art | Image Compress | Standalone image compression Art. |
| Art | Color Transfer, Remove Background | Color Transfer uses the process framework and live shader input. Remove Background is a local framework demo, not a cloud removal service. |
| Capability | Otter OCR, Text Translation | Separate signed packages with explicit permissions. Translation uses the host model broker; OCR models are not part of the base installer. |

In **Art → Frameworks**, select a missing framework to install it from the connected daemon's configured source. For a `loom-art-store` instance, set `LOOM_ART_STORE_URL` on the daemon and serve the framework at `/frameworks/<id>.zip`. If no source is configured, use **Install framework from ZIP** with the independently supplied package. Check the publisher and checksum before importing; the daemon's authorization and trust policies still apply. Administrators may import an MCP archive through **MCP Hub → Import ZIP**. Art uploads use `POST /v1/arts/install`; see [plugin development](plugin-development.md). Existing installations are not an uninstall list.

Maintainers running cross-repository acceptance tests can use a sibling `loom-plugin` checkout or set `LOOM_PLUGIN_SOURCE_ROOT` to its absolute path. Optional fixtures must be installed explicitly into a test profile, never into a user's running instance.
