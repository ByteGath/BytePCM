"""Generate the offline notice index from the locked Windows dependency graph."""
import argparse
import hashlib
import http.client
import json
from contextlib import closing
import re
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
EXTRA = ROOT / "scripts" / "notices"
TARGET = "x86_64-pc-windows-msvc"
NAMES = ("license", "licence", "copyright", "copying", "notice", "unlicense")


def cargo(*args):
    return subprocess.check_output(
        ["cargo", args[0], "--locked", "--offline", *args[1:]], cwd=ROOT,
        encoding="utf-8"
    )


def read(path):
    return path.read_text(encoding="utf-8-sig").strip()



def checked_notice(info, *, fetch=False):
    """Use only the pinned text at packaging time. Never fetch from the app."""
    if "file" in info:
        path = EXTRA / info["file"]
        if path.resolve() != path or path.parent != EXTRA or path.suffix != ".txt":
            raise ValueError("Invalid bundled notice location")
        return path
    digest = info["sha256"]
    if not re.fullmatch(r"[a-f0-9]{64}", digest):
        raise ValueError("Invalid notice digest")
    url = info["url"]
    if not re.fullmatch(
        r"https://api\.github\.com/repos/[\w.-]+/[\w.-]+/git/blobs/[a-f0-9]{40}", url
    ):
        raise ValueError("Unexpected license source")
    path = ROOT / ".local" / "notices" / f"{digest}.txt"
    if path.resolve() != path:
        raise ValueError("Linked notice cache path")
    if path.is_file():
        content = path.read_bytes()
    elif fetch:
        with closing(http.client.HTTPSConnection("api.github.com", timeout=25)) as connection:
            connection.request("GET", url.removeprefix("https://api.github.com"),
                               headers={"Accept": "application/vnd.github.raw+json",
                                        "User-Agent": "BytePCM-build-notices"})
            response = connection.getresponse()
            if response.status != 200:
                raise ValueError(f"Unable to prepare license text, HTTP {response.status}")
            content = response.read(64 * 1024)
    else:
        raise FileNotFoundError("Prepare license texts with python -B scripts/notices.py --prepare")
    if hashlib.sha256(content).hexdigest() != digest:
        raise ValueError(f"Notice failed verification for {url}")
    if not path.is_file():
        path.parent.mkdir(parents=True, exist_ok=True)
        with path.open("xb") as out:
            out.write(content)
    return path


def prepare():
    entries = json.loads(read(EXTRA / "upstream.json"))
    for entry in entries.values():
        checked_notice(entry, fetch=True)
    print("Verified supplemental license texts. Packaging can run offline.")


def generate():
    graph = cargo(
        "tree", "-p", "bytepcm", "--target", TARGET, "--edges", "normal",
        "--prefix", "none", "--format", "{p}"
    )
    active = {tuple(m) for m in re.findall(r"^([^ ]+) v([^ \n]+)", graph, re.M)}
    meta = json.loads(cargo("metadata", "--format-version", "1", "--filter-platform", TARGET))
    packages = {(p["name"], p["version"]): p for p in meta["packages"]}
    lock = tomllib.loads(read(ROOT / "Cargo.lock"))
    hashes = {(p["name"], p["version"]): p["checksum"]
              for p in lock["package"] if "checksum" in p}
    fallback = json.loads(read(EXTRA / "upstream.json"))
    mpl = next(Path(p["manifest_path"]).parent / "LICENSE"
               for (name, v), p in packages.items() if name == "cssparser")
    assert "Mozilla Public License Version 2.0" in read(mpl)
    texts = {}

    def register(path):
        body = read(path)
        if not body:
            raise ValueError(f"Empty license file {path.name}")
        return texts.setdefault(body, f"L{len(texts)+1:03d}")

    rows = []
    for key in sorted(active):
        package = packages[key]
        if not package["source"] and package["id"] in meta["workspace_members"]:
            continue
        name, version = key
        label = f"{name}-{version}"
        license_id = package["license"]
        if not package["source"].startswith("registry+") or not license_id:
            raise ValueError(f"Review source and license for {label}")
        folder = Path(package["manifest_path"]).parent
        legal = sorted(f for f in folder.iterdir()
                       if f.is_file() and f.name.lower().startswith(NAMES))
        extra = ""
        if not legal:
            if label in fallback:
                info = fallback[label]
                source = info["url"]
                legal = [checked_notice(info)]
                extra = f"\nLicense file from {source}"
            elif license_id == "MPL-2.0":
                legal = [mpl]
            else:
                raise ValueError(f"Missing license file for {label}")
        refs = ", ".join(register(f) for f in legal)
        rows.append(
            f"{name} {version}   {license_id}   [{refs}]\n"
            f"https://static.crates.io/crates/{name}/{label}.crate\n"
            f"SHA-256 {hashes[key]}{extra}"
        )
    if ("webview2-com-sys", "0.39.1") not in active:
        raise ValueError("Recheck the Microsoft SDK notices for this loader version")
    sdk = register(EXTRA / "MS-LICENSE.txt")
    sdk_notice = register(EXTRA / "MS-NOTICE.txt")
    installer = register(EXTRA / "nsis-3.13.txt")
    header = f"""BytePCM for Windows | Third-party notices

BytePCM is licensed under the GNU Affero General Public License,
version 3 only (AGPL-3.0-only). See LICENSE.txt.
Dependencies retain their respective licenses. Each entry below identifies
the exact unmodified source archive, its SHA-256 and applicable notice text.
The list includes normal Windows dependencies and their procedural macros.
MPL-2.0 components are available in source form under the Mozilla Public
License 2.0 at the corresponding archive URLs. See https://mozilla.org/MPL/2.0/.

SQLite is public domain. The bundled amalgamation is in libsqlite3-sys.
https://sqlite.org/copyright.html

Microsoft.Web.WebView2 SDK 1.0.3800.47, x64 loader   [{sdk}, {sdk_notice}]
https://www.nuget.org/packages/Microsoft.Web.WebView2/1.0.3800.47
The separately installed WebView2 Runtime and Windows Media components are
provided by the operating environment and are not bundled in this package.

NSIS 3.13 (only in the Windows setup executable), zlib compressor   [{installer}]
https://github.com/tauri-apps/binary-releases/releases/tag/nsis-3.13

Windows dependency index ({len(rows)} entries)"""
    bodies = [f"======== {code} ========\n\n{body}" for body, code in texts.items()]
    return "\n\n".join([header, *rows, "LICENSE AND NOTICE TEXTS", *bodies]) + "\n"


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--prepare", action="store_true",
                        help="Fetch missing pinned upstream license texts into .local")
    if parser.parse_args().prepare:
        prepare()
    else:
        sys.stdout.buffer.write(generate().encode("utf-8"))
