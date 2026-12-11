"""Materialize the pinned Servo source and apply Nautilus's desktop changes."""
from pathlib import Path
import shutil
import subprocess

ROOT = Path(__file__).resolve().parents[1]
ENGINE = ROOT / "engine"
REVISION = "d3c09dcb1e33f1106af961a2bb2e9db953b1edf8"


def git(*args):
    return subprocess.check_output(["git", "-C", str(ENGINE), *args], text=True).strip()


if not ENGINE.exists():
    ENGINE.mkdir()
    git("init")
    git("remote", "add", "origin", "https://github.com/servo/servo.git")
    git("sparse-checkout", "set", "components", "ffi", "ports", "resources", "etc",
        "support", "python", "tests/unit", "tests/capi", "tests/wpt/tests/tools", "third_party", ".cargo")
    git("fetch", "--filter=blob:none", "--depth=1", "origin", REVISION)
    git("checkout", "--detach", "FETCH_HEAD")
if git("rev-parse", "HEAD") != REVISION:
    raise SystemExit(f"Expected Servo {REVISION} in {ENGINE}. Move the previous engine checkout aside and run again.")
patch = ROOT / "browser/desktop.patch"
# Git applies against normalized index blobs so Windows checkout EOL settings
# cannot change patch context. --index also rejects unrelated worktree edits.
data = patch.read_bytes().replace(b"\r\n", b"\n")
cmd = ["git", "-C", str(ENGINE), "apply", "--index", "--whitespace=nowarn"]
stamp = Path(git("rev-parse", "--path-format=absolute", "--git-path", "nautilus-applied.patch"))
previous = stamp.read_bytes() if stamp.is_file() else None
already_applied = subprocess.run(cmd + ["--reverse", "--check"], input=data, capture_output=True)
if already_applied.returncode:
    if previous and previous != data:
        subprocess.run(cmd + ["--reverse"], input=previous, check=True)
    try:
        subprocess.run(cmd, input=data, check=True)
    except subprocess.CalledProcessError:
        if previous and previous != data:
            subprocess.run(cmd, input=previous, check=True)
        raise
stamp.write_bytes(data)
for path in (ROOT / "browser/files").rglob("*"):
    if path.is_file():
        dest = ENGINE / path.relative_to(ROOT / "browser/files")
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(path, dest)
