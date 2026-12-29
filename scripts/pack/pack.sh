#!/usr/bin/env bash
# Builds OddViewer and makes what people download, and the files that updates use.
#
#   scripts/pack/pack.sh [folder for the result] [version]
#
# Runs on Windows, in Git Bash. Needs Rust, Python, and "dotnet tool install -g vpk --version 0.0.1298".
# It deletes nothing: every run works in a new folder, and only what is finished is moved to the result.
# With the "-full.nupkg" of the last release in the result folder, it also makes a small update from that version.
# To sign, set WINDOWS_SIGN_PARAMS to what signtool needs.
set -euo pipefail
cd "$(dirname "$0")/../.."
out=${1:-dist}
version=${2:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)}
python=$(command -v python3 || command -v python)

scripts/get-libs.sh
mkdir -p "$out" target
work=$(mktemp -d target/pack-XXXXXX)
app=$work/app made=$work/made
mkdir -p "$app/command" "$made"
for last in "$out"/*-full.nupkg; do
    [ ! -e "$last" ] || cp "$last" "$made/"
done

cargo build --release --locked
cp target/release/OddViewer.exe libs/libmpv-2.dll libs/pdfium.dll LICENSE "$app/"
# What people type in a terminal. In a folder of its own, because Windows takes its name for that of the app.
cp target/release/command.exe "$app/command/oddviewer.exe"
"$python" scripts/notices.py "$app/LICENSES.txt"
"$python" scripts/pack/notes.py "$work/notes.md"

options=(--packId JasperDevs.OddViewer --packVersion "$version" --packTitle OddViewer --packAuthors jasperdevs
    --channel win-x64 --runtime win-x64 --releaseNotes "$work/notes.md" --outputDir "$made"
    --packDir "$app" --mainExe OddViewer.exe --icon assets/oddviewer.ico)
[ -z "${WINDOWS_SIGN_PARAMS:-}" ] || options+=(--signParams "$WINDOWS_SIGN_PARAMS")
vpk pack "${options[@]}"

mv "$made"/*-Setup.exe "$out/App-OddViewer-Setup-x64.exe"
mv "$made"/*-Portable.zip "$out/App-OddViewer-Portable-x64.zip"
list=$(cat "$made/releases.win-x64.json")
for kind in full delta; do
    for package in "$made"/*"$version"*-"$kind".nupkg; do
        [ -e "$package" ] || continue
        name=OddViewer-Update-$version-win-x64-$kind.nupkg
        list=${list//"$(basename "$package")"/$name}
        mv "$package" "$out/$name"
    done
done
printf '%s\n' "$list" > "$out/releases.win-x64.json"
cp "$work/notes.md" "$out/notes.md"
ls -l "$out"
