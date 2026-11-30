"""Capture the actual Go reference's timezone build inputs before Cargo runs."""
import hashlib
import json
import os
import re
from pathlib import Path, PurePosixPath, PureWindowsPath

MANIFEST = Path(__file__).with_name("history-timezone") / "go-source-identity.json"
ROOT = Path(__file__).resolve().parents[2]
MODULE = ROOT / "go.mod"
CAPTURE_NAME = "history-go-build-environment"
CAPTURE_ENV = ("GOROOT", "GOVERSION", "GOFLAGS", "GOENV", "GOTOOLCHAIN", "GOEXPERIMENT")
CAPTURE_ARGV = ("go", "env", "-json", *CAPTURE_ENV)
IDENTITY_FIELDS = frozenset(("schema", "installed_goroot", "compiled_goroot",
    "GOVERSION", "GOFLAGS", "GOENV", "GOTOOLCHAIN", "GOEXPERIMENT", "sources",
    "zoneinfo_zip_sha256", "shared_sources"))

SOURCES = (
    "src/time/zoneinfo.go", "src/time/zoneinfo_read.go", "src/time/zoneinfo_unix.go",
    "src/time/zoneinfo_windows.go", "src/time/zoneinfo_abbrs_windows.go",
    "src/time/format.go", "src/internal/syscall/windows/registry/key.go",
    "src/internal/syscall/windows/registry/value.go", "LICENSE",
)


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def is_digest(value):
    return isinstance(value, str) and re.fullmatch(r"[0-9a-f]{64}", value) is not None


def shared_source_identity(root=ROOT):
    """Bind all history controllers and foreign-host proofs to one shared source tree."""
    directory = root / "rust/go-timezone-rs"
    if directory.is_symlink() or any(path.is_symlink() for path in directory.rglob("*")):
        raise ValueError("Go timezone shared source tree contains a symlink")
    required = [directory / name for name in ("Cargo.toml", "Cargo.lock", "build.rs", "LICENSE", "NOTICES.md")]
    sources = sorted((directory / "src").rglob("*.rs"))
    if not sources or not (directory / "src/lib.rs").is_file():
        raise ValueError("Go timezone shared production sources are absent")
    return {path.relative_to(root).as_posix(): digest(path) for path in required + sources}


def expected_identity():
    """Read the public reviewed contract, never a private worker checkpoint."""
    value = json.loads(MANIFEST.read_text(encoding="utf-8"))
    if (not isinstance(value, dict) or set(value) != {"schema", "go_version", "sources"}
            or type(value["schema"]) is not int or value["schema"] != 1
            or not isinstance(value["go_version"], str)
            or re.fullmatch(r"go[0-9]+\.[0-9]+\.[0-9]+", value["go_version"]) is None
            or not isinstance(value["sources"], dict) or set(value["sources"]) != set(SOURCES)
            or not all(is_digest(item) for item in value["sources"].values())):
        raise ValueError("malformed public Go timezone source identity manifest")
    if re.findall(r"(?m)^toolchain\s+(\S+)\s*$", MODULE.read_text(encoding="utf-8")) != [value["go_version"]]:
        raise ValueError("public Go timezone source identity differs from go.mod toolchain")
    return value


def validate_environment(value, expected):
    if value["GOVERSION"] != expected["go_version"]:
        raise ValueError(f"Go timezone reference requires {expected['go_version']}; "
                         f"local launcher reported {value['GOVERSION']!r}; provision the pinned compiler first")
    if value["GOTOOLCHAIN"] != "local":
        raise ValueError("Go timezone capture requires GOTOOLCHAIN=local; compiler fetching is disabled")
    # These effective values include persisted GOENV settings. Even flags that
    # appear harmless require an audit before changing the linked-root model.
    for key in ("GOFLAGS", "GOEXPERIMENT"):
        if value[key] != "":
            raise ValueError(f"unsupported effective {key} for Go timezone reference: {value[key]!r}")


def validate_identity(value):
    """Validate foreign-host receipts without consulting their local paths."""
    if (not isinstance(value, dict) or set(value) != IDENTITY_FIELDS
            or type(value["schema"]) is not int or value["schema"] != 2
            or not all(isinstance(value[key], str) for key in CAPTURE_ENV if key != "GOROOT")):
        raise ValueError("malformed Go timezone build identity schema")
    expected = expected_identity()
    validate_environment(value, expected)
    root = value["installed_goroot"]
    if (not isinstance(root, str) or not root
            or not (PurePosixPath(root).is_absolute() or PureWindowsPath(root).is_absolute())
            or value["compiled_goroot"] != root):
        raise ValueError("Go timezone installed/compiled GOROOT identity differs from the supported build")
    if value["sources"] != expected["sources"]:
        raise ValueError("Go timezone reference source hashes differ from the public reviewed manifest")
    if value["shared_sources"] != shared_source_identity():
        raise ValueError("Go timezone shared source identity differs from this extraction")
    archive = value["zoneinfo_zip_sha256"]
    if archive is not None and not is_digest(archive):
        raise ValueError("malformed Go timezone archive identity")
    return value


def capture(command, environment):
    if environment.get("GOTOOLCHAIN") != "local":
        raise ValueError("Go timezone capture requires GOTOOLCHAIN=local; compiler fetching is disabled")
    captured = json.loads(command(CAPTURE_NAME, list(CAPTURE_ARGV)))
    if (not isinstance(captured, dict) or set(captured) != set(CAPTURE_ENV)
            or not all(isinstance(value, str) for value in captured.values())):
        raise ValueError("malformed actual Go environment capture")
    validate_environment(captured, expected_identity())
    root = captured["GOROOT"]
    if not isinstance(root, str) or not root or not Path(root).is_dir():
        raise ValueError("actual Go reference GOROOT must name its installed source root")
    identity = {key: value for key, value in captured.items() if key != "GOROOT"}
    identity.update(schema=2, installed_goroot=root, compiled_goroot=root)
    identity["shared_sources"] = shared_source_identity()
    identity["sources"] = {name: digest(Path(root) / name) for name in SOURCES}
    archive = Path(root) / "lib/time/zoneinfo.zip"
    identity["zoneinfo_zip_sha256"] = digest(archive) if archive.is_file() else None
    validate_identity(identity)
    # Empty effective flags preserve Go's installed root as its linked default.
    # Mutate only after every pinned input has passed validation.
    environment["GOROOT"] = identity["compiled_goroot"]
    return identity


def oracle(command, environment, directory):
    directory.mkdir(parents=True, exist_ok=True)
    binary = (directory / ("cron-person-timezone-go-reference.exe" if os.name == "nt"
                           else "cron-person-timezone-go-reference")).resolve()
    command("build-history-timezone-go-reference", [
        "go", "build", "-o", binary, "./rust/reference/history-timezone"], timeout=900)
    environment["HISTORY_TIMEZONE_GO_REFERENCE"] = str(binary)
    command("history-timezone-go-tests", ["go", "test", "./rust/reference/history-timezone"],
            timeout=300)
    return {"path": str(binary), "sha256": digest(binary),
            "build_info": command("history-timezone-go-build-info", [
                "go", "version", "-m", binary]).decode("utf-8")}
