// Signal the first completed Web build without making Cargo watch Tauri's dist or node_modules.
import { writeFile } from "node:fs/promises";

process.env.LOOM_UI_TARGET = "web";
const { createRsbuild } = await import("@rsbuild/core");
const { default: rsbuildConfig } = await import("../rsbuild.config.ts");
const builder = await createRsbuild({ rsbuildConfig });
await builder.build();
await writeFile(new URL(".built", import.meta.url), "");
