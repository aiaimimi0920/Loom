"""Generate or check a deterministic, object-heavy Surface store. No user data."""

import json
import sys
from pathlib import Path


def instances():
    for i in range(81):
        key = f"instance:fixture-{i:02}"
        rows = [
            {
                "sequence": j,
                "enabled": j % 3 != 0,
                "sample": f"measurement-{i:02}-{j:03}",
                "unit": "synthetic-unit",
                "reading": (j - 150) / 8,
            }
            for j in range(370)
        ]
        patch = {"measurements": rows}
        record = {
            "descriptor": {
                "instanceId": key,
                "artId": "fixture.publisher/app",
                "artVersion": "1.0.0",
                "packageDigest": "a" * 64,
                "instanceMode": "independent",
                "stateSchemaVersion": 1,
                "persistence": "persistent",
                "resultRevision": int(i < 71),
            },
            "authoritativeState": {"active": True, **patch},
            "createdAtMs": 1,
            "updatedAtMs": 2,
        }
        if i < 71:
            record["latestResult"] = {
                "instanceId": key,
                "requestId": f"request:fixture-{i:02}",
                "generation": 0,
                "resultRevision": 1,
                "outputs": {"series": {"kind": "value", "value": {"rows": rows}}},
                "statePatch": patch,
            }
        yield key, record


def main(mode, filename):
    path = Path(filename)
    if mode == "write":
        with path.open("x", encoding="utf-8", newline="\n") as f:
            json.dump({"schemaVersion": 1, "instances": dict(instances())}, f, indent=2)
        return
    if mode != "verify":
        raise ValueError("expected write or verify")
    with path.open(encoding="utf-8-sig") as f:
        rows = json.load(f)["instances"]
    expected = dict(instances())
    if [r["descriptor"]["instanceId"] for r in rows] != list(expected):
        raise ValueError("missing, reordered or duplicate Surface instance")
    for row in rows:
        record = expected[row["descriptor"]["instanceId"]]
        if row["authoritativeState"] != record["authoritativeState"]:
            raise ValueError("authoritative state changed")
        result = record.get("latestResult")
        actual = row.get("latestResult")
        if result is None and actual is None:
            continue
        if result is None or actual is None or any(actual[k] != v for k, v in result.items()):
            raise ValueError("formal result did not round-trip")


if __name__ == "__main__":
    main(*sys.argv[1:])
