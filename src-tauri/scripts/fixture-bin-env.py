#!/usr/bin/env python3
"""Export the fixture binaries' real paths to nextest, from Cargo's own JSON.

Usage: fixture-bin-env.py <cargo --message-format=json output file>

Cargo 1.100 moved intermediate build artifacts into a new directory layout and
documents that tools must not rely on it: they should read the `executable`
field of the `compiler-artifact` messages instead (Cargo 1.100 changelog,
"Changed", #17335). Lib unit tests used to find a fixture by taking
`current_exe()` and walking up to `target/<profile>/`, which stopped working
there.

For each fixture `[[bin]]` found, this writes `TUIC_FIXTURE_BIN_<NAME>=<path>`
(NAME upper-cased, `-` becoming `_`) to the file named by `$NEXTEST_ENV`, which
nextest applies to every test of the run. `test_support::fixture_bin` reads it.
Outside nextest (`NEXTEST_ENV` unset) the paths are only checked, not exported.

A missing fixture is a hard error: it means the build did not include the
`test-fixtures` feature, and the tests would otherwise fail one by one with
"was not built".
"""

import json
import os
import sys

FIXTURES = ("tuic-acp-fixture-agent", "tuic-mcp-fixture-server")


def env_name(fixture):
    """Name of the variable `test_support::fixture_bin` reads for `fixture`."""
    return "TUIC_FIXTURE_BIN_" + fixture.upper().replace("-", "_")


def executables(lines):
    """Map fixture name to the path Cargo reports for its (non-test) binary."""
    found = {}
    for line in lines:
        if not line.startswith("{"):
            continue
        try:
            message = json.loads(line)
        except ValueError:
            continue
        if message.get("reason") != "compiler-artifact":
            continue
        target = message.get("target", {})
        name = target.get("name")
        if name not in FIXTURES or "bin" not in target.get("kind", []):
            continue
        if message.get("profile", {}).get("test"):
            continue
        executable = message.get("executable")
        if executable and os.path.isfile(executable):
            found[name] = executable
    return found


def main():
    with open(sys.argv[1], encoding="utf-8-sig", errors="replace") as handle:
        found = executables(handle)
    missing = [name for name in FIXTURES if name not in found]
    if missing:
        sys.stderr.write(
            "fixture build reported no executable for: " + ", ".join(missing) + "\n"
            "These [[bin]]s have required-features = [\"test-fixtures\"]; "
            "TUIC_FIXTURE_FEATURES must include it.\n"
        )
        return 1
    target = os.environ.get("NEXTEST_ENV")
    if target:
        with open(target, "a", encoding="utf-8") as handle:
            for name in FIXTURES:
                handle.write(f"{env_name(name)}={found[name]}\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
