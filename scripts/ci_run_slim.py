"""Build and run the selected Rust slim suite on Windows or Linux."""

import os
import re
import subprocess
import sys
import time


def slim_commands(package_list, test_filter):
    if not test_filter.strip():
        raise ValueError("Slim test tier requires a non-empty Nextest filter.")
    packages = package_list.split()
    if not all(re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9_-]*", package) for package in packages):
        raise ValueError("Invalid Cargo package name in slim selection.")
    scope = [arg for package in packages for arg in ("-p", package)] if packages else ["--workspace"]
    return (
        ("Check production targets", ["cargo", "check", "--locked", *scope, "--lib", "--bins"]),
        (
            "Build and run Nextest",
            ["cargo", "nextest", "run", "--locked", *scope, "--config-file", ".config/nextest.toml",
             "--profile", "ci", "--no-tests=fail", "-E", test_filter],
        ),
    )


def run_slim(package_list, test_filter):
    commands = slim_commands(package_list, test_filter)
    print(f"Rust slim build scope: {package_list or 'workspace'}", flush=True)
    for label, command in commands:
        start = time.perf_counter()
        try:
            status = subprocess.run(command, check=False).returncode
        finally:
            print(f"{label}: {time.perf_counter() - start:.1f}s", flush=True)
        if status:
            return status if status > 0 else 128 - status
    return 0


if __name__ == "__main__":
    try:
        sys.exit(run_slim(os.getenv("LOOM_SLIM_PACKAGES", ""), os.getenv("LOOM_NEXTEST_FILTER", "")))
    except (OSError, ValueError) as error:
        sys.exit(str(error))
