"""Windows: exercise one Otter libtest against a private Loom and a six-operation PNG oracle."""
import argparse
import base64
import http.client
import json
import os
import re
import secrets
import struct
import subprocess
import sys
import tempfile
import threading
import time
import zlib
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

SCRATCH = Path("C:/Users/Public/nas_home/AI/GameEditor/linshi")
HOST = "127.0.0.1"
MODEL = "otter-local-image-fixture-v1"
TEST = "loom_image_task::probe::isolated_daemon"
OPS = ["edit", "mask", "reference", "extract", "layers", "extractAndFill"]
WIRE = OPS[:-1] + ["extract_and_fill"]
PNG = b"\x89PNG\r\n\x1a\n"
HEADER = struct.pack(">IIBBBBB", 16, 16, 8, 6, 0, 0, 0)
RED, BLUE, GREEN, YELLOW = (bytes.fromhex(c + "ff") for c in ("ff0000", "0000ff", "00ff00", "ffff00"))
CLEAR = bytes(4)


class Failure(Exception):
    """Only fixed, non-sensitive diagnostic labels may leave this process."""


def require(condition, label):
    if not condition:
        raise Failure(label)


def raster(inside, outside, start=3, stop=7):
    return b"".join(inside if start <= x < stop and 2 <= y < 8 else outside
                    for y in range(16) for x in range(16))


def encode(pixels):
    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))
    rows = b"".join(b"\0" + pixels[i:i + 64] for i in range(0, 1024, 64))
    data = PNG + chunk(b"IHDR", HEADER) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b"")
    return base64.b64encode(data).decode("ascii")


def verify_png(upload, pixels):
    require(set(upload) == {"base64", "mime_type"} and upload["mime_type"] == "image/png", "PNG upload schema")
    data = base64.b64decode(upload["base64"], validate=True)
    require(data.startswith(PNG), "PNG signature")
    offset, tags, compressed = 8, [], bytearray()
    while offset < len(data):
        size, tag = struct.unpack_from(">I4s", data, offset)
        end = offset + 8 + size
        blob = data[offset + 8:end]
        require(zlib.crc32(tag + blob) == struct.unpack_from(">I", data, end)[0], "PNG checksum")
        if tag == b"IHDR":
            require(blob == HEADER, "PNG canvas")
        if tag == b"IDAT":
            compressed.extend(blob)
        tags.append(tag)
        offset = end + 4
    require(tags == [b"IHDR"] + [b"IDAT"] * (len(tags) - 2) + [b"IEND"], "PNG hidden metadata")
    decoder = zlib.decompressobj()
    rows = decoder.decompress(compressed, 1041)
    require(len(rows) == 1040 and decoder.eof and not decoder.unused_data, "PNG decoded size")
    # Check the residuals against the known fixture, independent of the encoder's PNG filter choice.
    for i, value in enumerate(pixels):
        a = pixels[i - 4] if i % 64 >= 4 else 0
        b = pixels[i - 64] if i >= 64 else 0
        c = pixels[i - 68] if i >= 64 and i % 64 >= 4 else 0
        paeth = min((a, b, c), key=lambda x: abs(a + b - c - x))
        line = i // 64 * 65
        predict = (0, a, b, (a + b) // 2, paeth)[rows[line]]
        require(rows[line + 1 + i % 64] == (value - predict) % 256, "PNG pixel contract")


def edit(body, op):
    fields = {"model", "prompt", "image_operation", "response_format", "images"}
    require(set(body) == (fields | {"mask"} if op == "mask" else fields), "image request fields")
    require(body["model"] == MODEL and body["image_operation"] == op, "model or operation order")
    require(body["prompt"] == "Synthetic local contract" and body["response_format"] == "b64_json", "prompt or format")
    expected = [raster(RED, BLUE)]
    if op == "reference":
        expected += [GREEN * 256, YELLOW * 256]
    require(len(body["images"]) == len(expected), "reference count")
    for upload, pixels in zip(body["images"], expected):
        verify_png(upload, pixels)
    if op == "mask":
        verify_png(body["mask"], raster(CLEAR, b"\0\0\0\xff"))
    obj = ("object", raster(RED, CLEAR))
    bg = ("background", BLUE * 256)
    outputs = {
        "edit": [("edited", raster(GREEN, BLUE))],
        # Deliberately change the outside: Otter must restore it, not just echo a good provider.
        "mask": [("edited", raster(YELLOW, GREEN))],
        "reference": [("edited", raster(GREEN, YELLOW))],
        "extract": [obj],
        "layers": [bg, ("foreground", raster(RED, CLEAR, 3, 5)), ("foreground", raster(RED, CLEAR, 5, 7))],
        "extract_and_fill": [bg, obj],
    }[op]
    return {"model": MODEL, "image_operation": op, "data": [
        {"mime_type": "image/png", "role": role, "order": i, "offset_x": 0, "offset_y": 0,
         "b64_json": encode(pixels)} for i, (role, pixels) in enumerate(outputs)]}


class Gateway(BaseHTTPRequestHandler):
    timeout = 5

    def log_message(self, *_):
        pass

    def handle_call(self):
        server = self.server
        try:
            require(self.headers.get_all("Authorization") == ["Bearer " + server.token], "gateway authorization")
            if self.command == "GET":
                require(self.path == "/v1/models", "model route")
                server.probes += 1
                result = {"data": [{"id": MODEL}]}
            else:
                require(self.path == "/v1/images/edits" and server.calls < len(WIRE), "extra or wrong image route")
                size = int(self.headers["Content-Length"])
                require(0 < size <= 65536 and not self.headers.get("Transfer-Encoding"), "fixture body size")
                require(self.headers.get_content_type() == "application/json", "fixture content type")
                result = edit(json.loads(self.rfile.read(size)), WIRE[server.calls])
                server.calls += 1
            data = json.dumps(result).encode()
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)
        except Exception as exc:
            server.failure = str(exc) if isinstance(exc, Failure) else "malformed fixture exchange"
            self.close_connection = True

    do_GET = do_POST = handle_call


@contextmanager
def fixture():
    with HTTPServer((HOST, 0), Gateway) as server:
        server.probes = server.calls = 0
        server.failure = None
        server.token = secrets.token_hex(32)
        server.handle_error = lambda *_: setattr(server, "failure", "fixture socket error")
        worker = threading.Thread(target=server.serve_forever, daemon=True)
        worker.start()
        try:
            yield server
        finally:
            server.shutdown()
            worker.join(timeout=6)


def endpoint(port):
    require(1024 <= port <= 65535 and port not in (4200, 8765), "non-isolated port")
    return f"http://{HOST}:{port}"


def configure(port, token, gateway):
    def request(method, body=None):
        connection = http.client.HTTPConnection(HOST, port, timeout=20)
        try:
            connection.request(method, "/v1/ai/images/config", json.dumps(body) if body else None,
                               {"Authorization": "Bearer " + token, "Content-Type": "application/json"})
            response = connection.getresponse()
            require(response.status == 200, "daemon image configuration HTTP status")
            return json.loads(response.read(65536))
        finally:
            connection.close()

    status = request("GET")
    require(status["baseUrl"] == gateway and status["hasToken"] and not status["granted"], "unexpected initial grant")
    grant = dict(enabled=True, channel="gateway1", model=MODEL, timeoutSeconds=20,
                 allowLocalAdmin=True, allowedDeviceIds=[], operations=OPS)
    saved = request("PUT", dict(grant, expectedConfigId=status["configId"]))
    require(all(saved[k] == v for k, v in grant.items()) and saved["baseUrl"] == gateway
            and saved["verification"] == "unverified", "daemon grant readback")


def isolated_env(root):
    env = {k: os.environ[k] for k in ("SystemRoot", "windir", "SystemDrive", "OS", "PROCESSOR_ARCHITECTURE",
                                     "NUMBER_OF_PROCESSORS") if k in os.environ}
    env["PATH"] = str(Path(env["SystemRoot"]) / "System32")
    env.update(dict.fromkeys(("USERPROFILE", "APPDATA", "LOCALAPPDATA", "HOME", "TEMP", "TMP"), str(root)))
    return env


def run(root, daemon, otter, server):
    base = isolated_env(root)
    gateway = endpoint(server.server_port)
    token = secrets.token_hex(32)
    manifest = root / "discovery" / "loom.json"
    env = dict(base, LOOM_DAEMON_HOST=HOST, LOOM_DAEMON_PORT="0", LOOM_DAEMON_TOKEN=token,
               LOOM_CONTROL_PLANE_ROOT=str(root / "control"), LOOM_CONFIGURATION_ROOT=str(root / "configuration"),
               LOOM_RUN_STORE_PATH=str(root / "runs.sqlite3"), LOOM_LOG_DIR=str(root / "logs"),
               LOOM_CAPABILITY_MANIFEST_DIR=str(manifest.parent), LOOM_ENABLE_MANAGEMENT_UI="0",
               LOOM_DISCOVER_LOCAL_DISPLAYS="0", LOOM_GATEWAY_BASE_URL=gateway, LOOM_GATEWAY_TOKEN=server.token)
    options = dict(cwd=root, stdin=subprocess.DEVNULL, creationflags=subprocess.CREATE_NO_WINDOW)
    proc = subprocess.Popen([daemon], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, **options)
    try:
        deadline = time.monotonic() + 30
        while not manifest.is_file():
            require(proc.poll() is None and time.monotonic() < deadline, "daemon exit or manifest timeout")
            time.sleep(0.05)
        info = json.loads(manifest.read_bytes())
        target = info["transport"]
        require(info["pid"] == proc.pid and target["auth"] == "bearer" and target["authToken"] == token, "manifest identity")
        port = int(target["baseUrl"].rsplit(":", 1)[1])
        loom = endpoint(port)
        require(loom == target["baseUrl"] and loom != gateway, "manifest origin")
        configure(port, token, gateway)
        # No daemon environment or Gateway bearer enters Otter; only the private discovery file does.
        env = dict(base, LOOM_MANIFEST_PATH=str(manifest), OTTER_LOOM_IMAGE_PROBE="isolated-fixture",
                   OTTER_FIXTURE_GATEWAY=gateway, OTTER_FIXTURE_LOOM=loom)
        with tempfile.TemporaryFile(dir=root) as output:
            test = subprocess.run([otter, "--exact", TEST, "--ignored", "--nocapture"], timeout=150,
                                  env=env, stdout=output, stderr=subprocess.STDOUT, **options)
            output.seek(0)
            text = output.read(65536).decode("utf-8", "replace")
        require(not server.failure, server.failure)
        require(proc.poll() is None and test.returncode == 0 and "test result: ok. 1 passed;" in text, "Otter test failed or not selected")
        expected = [(op[0].upper() + op[1:], n) for op, n in zip(OPS, "111132")]
        require(re.findall(r"isolated operation=(\w+) validated=true count=(\d+)", text) == expected, "Otter validation receipts")
        require(server.calls == 6 and server.probes >= 6, "incomplete Gateway exchange")
    finally:
        if proc.poll() is None:
            proc.kill()
        proc.wait(timeout=10)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--daemon", required=True, type=Path)
    parser.add_argument("--otter-test", required=True, type=Path)
    args = parser.parse_args()
    require(os.name == "nt" and SCRATCH.resolve(strict=True) == SCRATCH, "local scratch required")
    binaries = []
    for path in (args.daemon, args.otter_test):
        require(path.is_absolute() and path.drive.lower() == "c:", "absolute local C: executable required")
        path = path.resolve(strict=True)
        require(path.drive.lower() == "c:" and path.is_file() and path.suffix.lower() == ".exe", "invalid binary")
        binaries.append(path)
    require(binaries[0].name.lower() == "loom-daemon.exe" and binaries[0] != binaries[1], "incorrect binary roles")
    with tempfile.TemporaryDirectory(prefix="loom-otter-images-", dir=SCRATCH) as tmp, fixture() as server:
        run(Path(tmp), *binaries, server)
    print(json.dumps({"syntheticGateway": True, "otterTests": 1, "operations": OPS, "modelProbes": server.probes,
                      "validated": server.calls, "providerVerified": False}))


if __name__ == "__main__":
    try:
        main()
    except Exception as error:
        print("Isolated image joint failed:", str(error) if isinstance(error, Failure) else type(error).__name__, file=sys.stderr)
        sys.exit(1)
