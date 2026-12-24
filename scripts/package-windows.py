r"""Build and package the x64 Windows application with prepared offline dependencies.

Usage: python -B scripts/package-windows.py --makensis C:\path\to\makensis.exe
Only explicitly listed files are allowed into portable and source archives.
"""
import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tomllib
from pathlib import Path
from zipfile import ZipFile, ZIP_DEFLATED

from notices import ROOT, TARGET, generate

DIST = ROOT / "dist" / "AGPL-3.0-only"
APP = DIST / "BytePCM"
SCRIPTS = ROOT / "scripts"
PAYLOAD = ["BytePCM.exe", "BytePCM.portable", "LICENSE.txt", "QUICKSTART.txt",
           "THIRD_PARTY_NOTICES.txt"]


def run(*cmd, **kwargs):
    subprocess.run(cmd, cwd=ROOT, check=True, **kwargs)


def build():
    # Keep absolute developer build paths out of embedded diagnostics.
    rust = subprocess.check_output(["rustc", "--print", "sysroot"], encoding="utf-8").strip()
    cache = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")).resolve()
    prefix = [(ROOT, "BytePCM"), (cache, "cargo"), (rust, "rust")]
    flags = "\x1f".join(f"--remap-path-prefix={p}={alias}" for p, alias in prefix)
    run("node", "node_modules/typescript/bin/tsc", "-p", "ui")
    run("node", "scripts/assemble.mjs")
    files = {p.name for p in (ROOT / "ui/dist").iterdir()}
    allowed = {p.stem + ".js" for p in (ROOT / "ui/src").glob("*.ts")}
    if files != allowed | {"app.css", "index.html"}:
        raise RuntimeError("Review unexpected frontend output before packaging")
    run("cargo", "build", "--release", "--locked", "--offline", "--target", TARGET,
        "-p", "bytepcm", env={**os.environ, "CARGO_ENCODED_RUSTFLAGS": flags})
    target_dir = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
    return target_dir / TARGET / "release" / "bytepcm.exe"


def version_number():
    v = json.loads((ROOT / "package.json").read_text())["version"]
    tauri = json.loads((ROOT / "src-tauri/tauri.conf.json").read_text())["version"]
    cargo = tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]["package"]["version"]
    if not re.fullmatch(r"\d+\.\d+\.\d+", v) or not v == tauri == cargo:
        raise ValueError("Check package, Cargo and Tauri version numbers")
    return v


def check_binary(exe):
    payload = exe.read_bytes()
    for needle in [str(ROOT), str(Path.home()), "windows_webview_checks", "Study.mp3",
                   "bytepcm-test-profile", "WebView test:", "BYTEPCM_FIXTURES"]:
        if any(needle.encode(codec) in payload for codec in ["utf-8", "utf-16-le"]):
            raise ValueError("Test data or a local path is embedded in the application")
    if not payload.startswith(b"MZ") or b"BytePCM.portable" not in payload:
        raise ValueError("Missing the Windows application or portable mode")


def source_files():
    top = ["README.md", "LICENSE", "CLA.md", "CONTRIBUTING.md", ".gitattributes",
           ".github/CODEOWNERS", ".github/PULL_REQUEST_TEMPLATE.md", "Cargo.toml", "Cargo.lock",
           "package.json", "package-lock.json", ".gitignore", ".prettierrc.json"]
    patterns = [
        "crates/*/Cargo.toml", "crates/*/src/*.rs", "crates/*/src/*.sql",
        "crates/*/tests/*.rs", "src-tauri/*.toml", "src-tauri/build.rs",
        "src-tauri/tauri.conf.json", "src-tauri/src/*.rs", "src-tauri/src/desktop_test.js",
        "src-tauri/icons/icon.ico", "src-tauri/icons/icon.png", "ui/src/*.ts",
        "ui/tsconfig.json", "ui/index.html", "ui/app.css", "tests/*.test.mjs", "tests/layout.cjs", "tests/test_*.py",
        "docs/*.md", "docs/images/*.png", "scripts/*.mjs", "scripts/*.nsi",
        "scripts/*.py", "scripts/QUICKSTART.txt", "scripts/notices/*.txt",
        "scripts/notices/upstream.json", "design/concept.html", "design/cover-studies.png",
    ]
    files = [ROOT / f for f in top]
    for pattern in patterns:
        files.extend(sorted(ROOT.glob(pattern)))
    for entry in files:
        if not entry.is_file() or entry.resolve() != entry:
            raise ValueError(f"Missing or linked source entry {entry.name}")
    return files


def archive(dest, items):
    with ZipFile(dest, "w", ZIP_DEFLATED, compresslevel=9) as z:
        for source, name in items:
            z.write(source, name)
    with ZipFile(dest) as z:
        if z.testzip() is not None or set(z.namelist()) != {n for _, n in items}:
            raise ValueError(f"Archive verification failed for {dest.name}")


def package(compiler, with_source):
    v = version_number()
    compiler = compiler.resolve(strict=True)
    info = subprocess.check_output([compiler, "/VERSION"])
    if not info.strip().startswith(b"v3.13"):
        raise ValueError("Use NSIS 3.13 or review and update the installer notices")
    binary = build()
    check_binary(binary)
    base = DIST / f"BytePCM-{v}-windows-x64"
    setup = Path(f"{base}-setup.exe")
    portable = Path(f"{base}-portable.zip")
    source = DIST / f"BytePCM-{v}-source.zip"
    manifest = DIST / "SHA256SUMS.txt"
    outputs = [setup, portable] + ([source] if with_source else [])
    for path in [*(APP / n for n in PAYLOAD), *outputs, manifest]:
        if path.resolve() != path or (path.exists() and path.stat().st_nlink > 1):
            raise ValueError("Refusing to overwrite a linked output")
    APP.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(binary, APP / "BytePCM.exe")
    shutil.copyfile(ROOT / "LICENSE", APP / "LICENSE.txt")
    shutil.copyfile(SCRIPTS / "QUICKSTART.txt", APP / "QUICKSTART.txt")
    (APP / "BytePCM.portable").write_bytes(b"Store the library in BytePCM-data.\r\n")
    (APP / "THIRD_PARTY_NOTICES.txt").write_text(generate(), encoding="utf-8", newline="\n")
    run(compiler, "/V2", "/WX", f"/DVERSION={v}", SCRIPTS / "windows.nsi")
    archive(portable, [(APP / n, f"BytePCM/{n}") for n in PAYLOAD])
    if with_source:
        archive(source, [(p, f"BytePCM-{v}/{p.relative_to(ROOT).as_posix()}")
                         for p in source_files()])
    hashes = [f"{hashlib.sha256(f.read_bytes()).hexdigest()}  {f.name}\n" for f in outputs]
    manifest.write_text("".join(hashes), encoding="ascii", newline="\n")
    print("".join(hashes))


if __name__ == "__main__":
    if sys.platform != "win32":
        raise SystemExit("Use a Windows build host with the x86_64 MSVC toolchain.")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--makensis", required=True, type=Path)
    parser.add_argument("--skip-source", action="store_true", help="Package binaries only")
    args = parser.parse_args()
    package(args.makensis, not args.skip_source)
