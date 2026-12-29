"""Writes who made what is inside OddViewer: the table in THIRD-PARTY-NOTICES.md, and with a file name all licenses in full.

    python scripts/notices.py [LICENSES.txt]
"""
import json, pathlib, re, subprocess, sys

root = pathlib.Path(__file__).resolve().parents[1]
meta = json.loads(subprocess.run(
    ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", "x86_64-pc-windows-msvc"],
    cwd=root, capture_output=True, check=True).stdout)
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
used, todo = set(), [meta["resolve"]["root"]]
while todo:
    i = todo.pop()
    if i not in used:
        used.add(i)
        # Only what ends up in the program: not what is needed to build or to test it.
        todo += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
crates = sorted((p for p in meta["packages"] if p["id"] in used and p["name"] != "oddviewer"), key=lambda p: p["name"].lower())

rows = [f"| [{p['name']}]({p['repository'] or 'https://crates.io/crates/' + p['name']}) {p['version']} | {(p['license'] or 'see its license file').replace('/', ' or ')} |" for p in crates]
page = root / "THIRD-PARTY-NOTICES.md"
text = page.read_text("utf-8")
text = re.sub(r"(<!-- crates -->\n).*(<!-- end -->)", lambda m: m[1] + "\n| Library | License |\n|---|---|\n" + "\n".join(rows) + "\n\n" + m[2], text, flags=re.S)
page.write_text(text, "utf-8", newline="\n")

if len(sys.argv) > 1:
    same = {}
    for p in crates:
        for f in sorted(pathlib.Path(p["manifest_path"]).parent.iterdir()):
            if f.is_file() and re.match(r"(licen[sc]e|copying|copyright|notice|unlicense)", f.name, re.I):
                same.setdefault(f.read_text("utf-8", "replace").strip().replace("\r\n", "\n"), []).append(f"{p['name']} {p['version']}")
    own = [(root / "assets/licenses" / n) for n in sorted(x.name for x in (root / "assets/licenses").iterdir())]
    parts = [f"{f.stem}\n\n{f.read_text('utf-8').strip()}" for f in own]
    parts += [", ".join(sorted(set(who))) + "\n\n" + words for words, who in same.items()]
    pathlib.Path(sys.argv[1]).write_text(("\n\n" + "=" * 100 + "\n\n").join(parts) + "\n", "utf-8")
print(len(crates), "libraries")
