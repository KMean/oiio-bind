#!/usr/bin/env python3
"""Compare the public API of both crates with the lists kept in the repository.

A change to what a crate exports then shows in the diff of the commit that
makes it, additions included. The lists are contrib/public-api/*.txt.

Usage:
  public_api.py           fail if a list does not match the source
  public_api.py --update  write the lists again

Needs cargo-public-api and the compiler that CI uses, both at the versions the
"Public API" job of ci.yml names: the compiler writes the description that the
tool reads, and the two have to agree on its format. OpenImageIO is not needed.
"""

import difflib
import os
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
LISTS = ROOT / "contrib" / "public-api"
TARGET = ROOT / "target" / "public-api"
CRATES = ["oiio", "oiio-sys"]

# Send and Sync are promises to a caller. The compiler works these out for
# every type too, and nobody relies on them here.
NOISE = re.compile(
    r"^impl.* !?core::(marker::(Freeze|Unpin|UnsafeUnpin|StructuralPartialEq)"
    r"|panic::unwind_safe::(UnwindSafe|RefUnwindSafe)) for "
)


def run(command, **variables):
    result = subprocess.run(
        command,
        cwd=ROOT,
        env={**os.environ, **variables},
        stdout=subprocess.PIPE,
        encoding="utf-8",
    )
    if result.returncode != 0:
        sys.exit(f"{' '.join(command)} failed")
    return result.stdout


def exported(crate):
    """The lines that describe what the crate exports."""
    # RUSTC_BOOTSTRAP lets the release compiler write the description, which is
    # otherwise for nightly ones. DOCS_RS builds without OpenImageIO.
    run(
        ["cargo", "rustdoc", "--quiet", "--locked", "--lib", "-p", crate]
        + ["--target-dir", str(TARGET)]
        + ["--", "-Z", "unstable-options", "--output-format", "json"],
        RUSTC_BOOTSTRAP="1",
        DOCS_RS="1",
    )
    description = TARGET / "doc" / f"{crate.replace('-', '_')}.json"
    listing = run(
        ["cargo", "public-api", "--color=never", "-s"]
        + ["--rustdoc-json", str(description)]
    )
    lines = [line for line in listing.splitlines() if not NOISE.match(line)]
    if not lines:
        sys.exit(f"{crate}: the list came out empty")
    return lines


def main():
    if sys.argv[1:] not in ([], ["--update"]):
        sys.exit(__doc__)
    update = bool(sys.argv[1:])
    changed = False
    for crate in CRATES:
        path = LISTS / f"{crate}.txt"
        new = exported(crate)
        old = path.read_text(encoding="utf-8").splitlines() if path.exists() else []
        diff = list(difflib.unified_diff(old, new, "listed", "exported", "", "", 0, ""))
        changed = changed or bool(diff)
        if update:
            LISTS.mkdir(exist_ok=True)
            with open(path, "w", encoding="utf-8", newline="\n") as file:
                file.write("\n".join(new) + "\n")
        print(f"{crate}: {len(new)} lines, {'changed' if diff else 'no change'}")
        print("\n".join(diff), end="\n" if diff else "")
    if changed and not update:
        sys.exit(
            "\nThe public API changed. If that is intended, run\n"
            "  python .github/ci/public_api.py --update\n"
            "and commit the lists with the change."
        )


if __name__ == "__main__":
    main()
