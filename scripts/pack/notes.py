"""Writes the notes of the current version, from CHANGELOG.md, into the file that is named."""
import pathlib
import re
import sys

root = pathlib.Path(__file__).resolve().parents[2]
version = re.search(r'^version = "(.*?)"', (root / "Cargo.toml").read_text("utf-8"), re.M).group(1)
part = re.search(rf"^## {re.escape(version)}\s*\n(.*?)(?=^## |\Z)", (root / "CHANGELOG.md").read_text("utf-8"), re.S | re.M)
if not part:
    sys.exit(f"CHANGELOG.md says nothing about {version}.")
pathlib.Path(sys.argv[1]).write_text(part.group(1).strip() + "\n", "utf-8")
