"""Materialize the pinned Servo source and apply Nautilus's desktop changes."""
import hashlib
import io
from pathlib import Path
import shutil
import subprocess
import tarfile
from tempfile import TemporaryDirectory
from urllib.request import urlopen

ROOT = Path(__file__).resolve().parents[1]
ENGINE = ROOT / "engine"
REVISION = "d3c09dcb1e33f1106af961a2bb2e9db953b1edf8"
STYLO = "stylo-0.25.0"
STYLO_SHA256 = "3b42955722cdfe8a394830450cb4087403e9e2fa00ec6148f8de599d56499fb3"


def git(*args):
    return subprocess.check_output(["git", "-C", str(ENGINE), *args], text=True).strip()


def prepare_stylo():
    """Use a private copy of Servo's locked CSS dependency, including our :dir() patch."""
    dest = ENGINE / "nautilus-stylo"
    patch = ROOT / "browser/stylo.patch"
    fingerprint = STYLO_SHA256 + hashlib.sha256(patch.read_bytes()).hexdigest()
    stamp = dest / ".nautilus-source"
    if stamp.is_file() and stamp.read_text() == fingerprint:
        return
    if dest.exists() and not stamp.is_file():
        raise SystemExit(f"Unexpected source directory: {dest}")
    with urlopen(f"https://static.crates.io/crates/stylo/{STYLO}.crate", timeout=90) as response:
        archive = response.read()
    if hashlib.sha256(archive).hexdigest() != STYLO_SHA256:
        raise SystemExit("Unexpected Stylo source checksum")
    with TemporaryDirectory(dir=ENGINE) as tmp:
        with tarfile.open(fileobj=io.BytesIO(archive)) as source:
            source.extractall(tmp, filter="data")
        tree = Path(tmp) / STYLO
        relative = tree.relative_to(ENGINE).as_posix()
        git("apply", "--no-index", f"--directory={relative}", str(patch))
        (tree / stamp.name).write_text(fingerprint)
        if dest.exists():
            dest.rename(Path(tmp) / "previous")
        tree.rename(dest)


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
prepare_stylo()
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
