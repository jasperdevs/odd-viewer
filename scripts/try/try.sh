#!/usr/bin/env bash
# Installs the packaged OddViewer as somebody new would, opens files with it, updates it, and removes it.
# This changes the computer it runs on, so it only runs on the clean machines of GitHub Actions.
#
#   scripts/try/try.sh <packages> <packages of an older version> <folder for the pictures>
set -uo pipefail
[ "${GITHUB_ACTIONS:-}" = true ] || { echo "This installs things, so it only runs on GitHub Actions." >&2; exit 1; }
new=$(cd "$1" && pwd) old=$(cd "$2" && pwd)
mkdir -p "$3"
out=$(cd "$3" && pwd)
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
home=$(cygpath "$LOCALAPPDATA")/JasperDevs.OddViewer
app=$home/current/OddViewer.exe command=$home/current/command/oddviewer.exe
failed=0
check() { # what, command...
    local what=$1; shift
    if "$@"; then echo "ok    $what"; else echo "WRONG $what"; failed=1; fi
}
not() { ! "$@"; }
is_version() { for _ in $(seq 60); do grep -q "<version>$1</version>" "$home/current/sq.version" 2>/dev/null && return 0; sleep 1; done; return 1; }
gone() { for _ in $(seq 30); do [ -e "$app" ] || return 0; sleep 1; done; return 1; }
known() { reg query 'HKCU\Software\RegisteredApplications' -v OddViewer > /dev/null 2>&1; }

echo "== Install the older version"
"$old/App-OddViewer-Setup-x64.exe" --silent
check "it is installed" is_version 0.0.1
check "the start menu has it" test -e "$(cygpath "$APPDATA")/Microsoft/Windows/Start Menu/Programs/OddViewer.lnk"
check "the command answers" "$command" --version
small() { for _ in $(seq 90); do ls "$home"/packages/*-full.nupkg > /dev/null 2>&1 || return 0; sleep 1; done; return 1; }
is_small() { local size; size=$(du -sm "$home" | cut -f1); echo "$size MB on the drive"; [ "$size" -lt 80 ]; }
check "the package is gone" small
check "it is small" is_small
taskkill //F //IM OddViewer.exe > /dev/null 2>&1; sleep 1

echo "== Update it"
# Somebody who has turned on the preview with Space.
mkdir -p "$(cygpath "$APPDATA")/OddViewer"
echo '{"space-preview": "yes"}' > "$(cygpath "$APPDATA")/OddViewer/settings.json"
"$home/Update.exe" --silent apply --norestart --package "$(cygpath -w "$new/OddViewer-Update-$version-win-x64-full.nupkg")"
check "it is the new version" is_version "$version"
check "the package is gone" small
check "it is small" is_small
waits() {
    for _ in $(seq 20); do
        powershell -NoProfile -Command "if (Get-CimInstance Win32_Process -Filter \"name='OddViewer.exe'\" | Where-Object CommandLine -like '*--explorer*') { exit 0 } else { exit 1 }" && return 0
        sleep 1
    done
    return 1
}
check "the preview with Space waits again" waits

echo "== Open files"
cp site/public/assets/site/photos-still.webp picture.webp
python - "$app" "$(cygpath -w "$out")" <<'P'
import pathlib, sys
sys.path.insert(0, "scripts")
import hidden
steps = "ready\nwait 800\nnames\nshot " + sys.argv[2].replace("\\", "/") + "/installed.png"
code, log = hidden.play(steps, pathlib.Path("picture.webp").resolve(), program=sys.argv[1])
print(log)
sys.exit(code != 0 or "as Picture" not in log or "Gallery (G)" not in log)
P
check "a picture opens" test $? = 0
check "the command reads it" bash -c "'$command' info picture.webp --json | grep -q '\"width\":1200'"

echo "== As a screen reader sees it"
"$app" "$(cygpath -w "$PWD/picture.webp")" &
sleep 6
powershell -NoProfile -Command "
  Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes,System.Windows.Forms,System.Drawing
  \$b=New-Object Drawing.Bitmap 1024,768; try { [Drawing.Graphics]::FromImage(\$b).CopyFromScreen(0,0,0,0,\$b.Size); \$b.Save('$(cygpath -w "$out/screen.png")') } catch {}
  \$p=Get-Process OddViewer | Where-Object MainWindowHandle -ne 0 | Select-Object -First 1
  \$w=[Windows.Automation.AutomationElement]::FromHandle(\$p.MainWindowHandle)
  # The first question tells the app that somebody listens.
  \$w.FindAll('Descendants',[Windows.Automation.Condition]::TrueCondition) | Out-Null; Start-Sleep 1
  \$all=\$w.FindAll('Descendants',[Windows.Automation.Condition]::TrueCondition) | ForEach-Object { \$_.Current.Name }
  \$all; if (-not (\$all -match 'Gallery \(G\)')) { exit 1 }"
check "it can be read" test $? = 0
taskkill //F //IM OddViewer.exe > /dev/null 2>&1; sleep 1

own() {
    reg query 'HKCU\Software\Classes\.geojson\OpenWithProgids' -v OddViewer.geojson > /dev/null 2>&1 && return 0
    reg query 'HKCR\.geojson' -s
    return 1
}
check "a file that nothing opened is its own" own
# Programs start scripts by what Windows knows about their ending.
echo 'WScript.Echo("it runs")' > try.js
check "scripts still run" bash -c "cscript //nologo try.js | grep -q 'it runs'"
check "scripts are still those of Windows" bash -c "reg query 'HKCR\\.js' -ve | grep -q JSFile"
echo "== Remove it"
"$home/Update.exe" --uninstall --silent
check "the app is gone" gone
check "Windows does not know it any more" not known

exit $failed
