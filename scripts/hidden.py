"""Runs OddViewer on a desktop of its own that nobody sees, with a script that uses it. Nothing can be seen or heard.

    python scripts/hidden.py steps.txt [file to open]
"""
import ctypes as C, os, pathlib, sys, tempfile
from ctypes import wintypes as W

ROOT = pathlib.Path(__file__).resolve().parent.parent
u, k = C.WinDLL("user32", use_last_error=True), C.WinDLL("kernel32", use_last_error=True)


class Startup(C.Structure):
    _fields_ = [("cb", W.DWORD), ("r", W.LPWSTR), ("desktop", W.LPWSTR), ("title", W.LPWSTR)] + [
        (n, W.DWORD) for n in ("x", "y", "w", "h", "cx", "cy", "fill", "flags")
    ] + [("show", W.WORD), ("r2", W.WORD), ("r3", C.c_void_p), ("i", W.HANDLE), ("o", W.HANDLE), ("e", W.HANDLE)]


class Process(C.Structure):
    _fields_ = [("process", W.HANDLE), ("thread", W.HANDLE), ("pid", W.DWORD), ("tid", W.DWORD)]


def run(command, wait=120, data=None):
    """Says how it ended: its exit code, or None when it had to be stopped."""
    u.CreateDesktopW.restype = W.HANDLE
    name = f"oddviewer-test-{os.getpid()}"
    desktop = u.CreateDesktopW(name, None, None, 0, 0x10000000, None)
    if not desktop:
        raise C.WinError(C.get_last_error())
    os.environ["ODDVIEWER_DATA"] = str(data or tempfile.mkdtemp(prefix="oddviewer"))
    s, p = Startup(), Process()
    s.cb, s.desktop = C.sizeof(s), name
    line = C.create_unicode_buffer(" ".join(f'"{c}"' for c in command))
    if not k.CreateProcessW(None, line, None, None, False, 0, None, None, C.byref(s), C.byref(p)):
        raise C.WinError(C.get_last_error())
    code = None
    if k.WaitForSingleObject(p.process, int(wait * 1000)) == 0:
        c = W.DWORD()
        k.GetExitCodeProcess(p.process, C.byref(c))
        code = c.value
    else:
        k.TerminateProcess(p.process, 9)
    k.CloseHandle(p.process), k.CloseHandle(p.thread)
    u.CloseDesktop(W.HANDLE(desktop))
    return code


def exe():
    for way in ("trial", "release"):
        p = ROOT / "target" / way / "OddViewer.exe"
        if p.exists():
            return p


def play(steps, file=None, wait=120, program=None, data=None):
    folder = pathlib.Path(tempfile.mkdtemp(prefix="oddviewer"))
    script = folder / "steps.txt"
    script.write_text(steps.strip() + "\nquit\n", "utf-8")
    code = run([program or exe(), "--test", script] + ([file] if file else []), wait, data or folder)
    log = script.with_suffix(".log")
    return code, log.read_text("utf-8") if log.exists() else ""


if __name__ == "__main__":
    code, log = play(pathlib.Path(sys.argv[1]).read_text("utf-8"), sys.argv[2] if len(sys.argv) > 2 else None)
    print(log, "exit code", code)
