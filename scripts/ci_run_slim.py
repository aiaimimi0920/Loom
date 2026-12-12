"""Build and run the selected Rust slim suite on Windows or Linux."""

import os
import re
import subprocess
import sys
import time


def slim_commands(package_list, test_filter, *, local=False):
    if not test_filter.strip():
        raise ValueError("Slim test tier requires a non-empty Nextest filter.")
    packages = package_list.split()
    if not all(re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9_-]*", package) for package in packages):
        raise ValueError("Invalid Cargo package name in slim selection.")
    scope = [arg for package in packages for arg in ("-p", package)] if packages else ["--workspace"]
    profile = [] if local else ["--profile", "ci"]
    nextest = ("Build and run Nextest", [
        "cargo", "nextest", "run", "--locked", *scope, "--config-file", ".config/nextest.toml",
        *profile, "--no-tests=fail", "-E", test_filter,
    ])
    if local:
        return (nextest,)
    check = ("Check production targets", ["cargo", "check", "--locked", *scope, "--lib", "--bins"])
    return check, nextest


def run_slim(package_list, test_filter, *, local=False):
    commands = slim_commands(package_list, test_filter, local=local)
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
        if sys.argv[1:2] == ["--local"] and len(sys.argv) >= 3:
            sys.exit(run_slim(" ".join(sys.argv[3:]), sys.argv[2], local=True))
        if len(sys.argv) != 1:
            sys.exit("Expected --local FILTER [PACKAGE ...] or no arguments for hosted CI.")
        sys.exit(run_slim(os.getenv("LOOM_SLIM_PACKAGES", ""), os.getenv("LOOM_NEXTEST_FILTER", "")))
    except (OSError, ValueError) as error:
        sys.exit(str(error))
