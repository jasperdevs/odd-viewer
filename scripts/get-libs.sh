#!/usr/bin/env bash
# Gets the two libraries that play and draw what Rust alone can't: libmpv for video and sound, PDFium for PDFs.
# They are kept in a release of this repository, so that every build gets the same ones. THIRD-PARTY-NOTICES.md says
# where they come from.
set -euo pipefail
cd "$(dirname "$0")/.."
from=https://github.com/jasperdevs/odd-viewer/releases/download/libs-1
mkdir -p libs
get() {
    if ! echo "$2 *libs/$1" | sha256sum -c --status 2>/dev/null; then
        curl -sSfL --retry 3 -o "libs/$1.new" "$from/$1"
        echo "$2 *libs/$1.new" | sha256sum -c --quiet
        mv "libs/$1.new" "libs/$1"
    fi
}
get libmpv-2.dll 6dcb58879f271f1b8f9052406a6d20b0b57dcc0e7f7d4f6eb69d79b620473940
get pdfium.dll 1e87882fd4e480fc1ced12d6fb5c1b39f0d920f00a228832422cc8bbc128cb8f
echo "The libraries are in libs/."
