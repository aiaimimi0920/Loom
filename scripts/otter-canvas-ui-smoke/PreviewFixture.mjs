// Deterministic, distinct HD raster fixtures. No screenshots, external assets or image tools.
import { createHash } from "node:crypto";
import fs from "node:fs/promises";
import path from "node:path";
import { crc32, deflateSync } from "node:zlib";

const root = path.resolve(process.argv[2]);
const sessionDir = path.join(root, "appdata", "com.yamiyu.hook");
const dir = path.join(sessionDir, "images");
await fs.mkdir(dir, { recursive: true });

function chunk(name, data) {
  const tag = Buffer.from(name);
  const head = Buffer.alloc(4), tail = Buffer.alloc(4);
  head.writeUInt32BE(data.length);
  tail.writeUInt32BE(crc32(data, crc32(tag)));
  return Buffer.concat([head, tag, data, tail]);
}

function image(id, width, height) {
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width);
  header.writeUInt32BE(height, 4);
  header[8] = 8;
  header[9] = 2;
  const stride = 1 + width * 3;
  const raw = Buffer.alloc(stride * height);
  let state = id + 12345;
  for (let y = 0; y < height; y++) {
    const start = y * stride + 1;
    for (let i = 0; i < width * 3; i++) {
      state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
      raw[start + i] = y < 150 ? state >>> 24 : (id * 17 + (y >> 5) + (i >> 7)) & 255;
    }
  }
  return Buffer.concat([Buffer.from("89504e470d0a1a0a", "hex"), chunk("IHDR", header),
    chunk("IDAT", deflateSync(raw)), chunk("IEND", Buffer.alloc(0))]);
}

const preview = [], stickers = [];
for (let i = 0; i < 12; i++) {
  const failed = i % 3 === 2;
  const id = `hd-${i}`, width = 1920 + i, height = 1080;
  const bytes = image(i, width, height);
  await fs.writeFile(path.join(dir, `${id}.png`), bytes, { flag: "wx" });
  preview.push({ id, width, height, failed, bytes: bytes.length, sha256: createHash("sha256").update(bytes).digest("hex") });
  stickers.push({ id, type: failed ? "art" : "sticker", src: `images/${id}.png`,
    ...(failed ? { artId: "test.publisher/fixture-art", status: "error", errorMessage: "HD fixture failed" } : {}),
    x: (i % 4) * 260, y: Math.floor(i / 4) * 155, w: 245, h: 140 });
}
await fs.writeFile(path.join(root, "hd-images.json"), JSON.stringify(preview), { flag: "wx" });
for (const [file, nodes] of [["session.json", []], ["hd-session.json", stickers]]) {
  await fs.writeFile(path.join(sessionDir, file), JSON.stringify({ workflowId: "hook-live", stickers: nodes, links: [] }), { flag: "wx" });
}
