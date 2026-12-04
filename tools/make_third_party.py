"""Write THIRD-PARTY-NOTICES.txt: the licences of the crates built into rsolar.

Usage: python tools/make_third_party.py

The crate list depends on the platform, so run it on the one being packaged.
"""
import json
import re
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "THIRD-PARTY-NOTICES.txt"
LICENSE_NAME = re.compile(r"^(licen[cs]e|copying|notice|unlicense|copyright)", re.I)


def run(*args):
    return subprocess.run(
        args, cwd=ROOT, check=True, capture_output=True, encoding="utf-8"
    ).stdout


def linked_packages():
    """Packages reachable from rsolar through normal (not dev or build) dependencies."""
    host = re.search(r"^host: (.+)$", run("rustc", "-vV"), re.M).group(1)
    meta = json.loads(
        run("cargo", "metadata", "--format-version", "1", "--locked",
            "--filter-platform", host)
    )
    packages = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    todo = [i for i in meta["workspace_members"] if packages[i]["name"] == "rsolar"]
    seen = set()
    while todo:
        i = todo.pop()
        if i in seen:
            continue
        seen.add(i)
        todo += [
            d["pkg"] for d in nodes[i]["deps"]
            if any(k["kind"] is None for k in d["dep_kinds"])
        ]
    own = set(meta["workspace_members"])
    return sorted(
        (packages[i] for i in seen - own), key=lambda p: (p["name"], p["version"])
    )


def license_files(package):
    root = Path(package["manifest_path"]).parent
    found = {f for f in root.iterdir() if f.is_file() and LICENSE_NAME.match(f.name)}
    if package.get("license_file"):
        found.add(root / package["license_file"])
    # The fonts embedded by egui carry their own licences next to them.
    if package["name"] == "epaint_default_fonts":
        found.update((root / "fonts").glob("*.txt"))
    return sorted(found)


def main():
    parts = [
        "RSolar is distributed under GPL-3.0-or-later (see LICENSE). It includes the\n"
        "third-party components below, under their own licences.\n"
    ]
    missing = []
    apache_text = None
    packages = linked_packages()
    for p in packages:
        parts.append(
            f"\n{'=' * 78}\n{p['name']} {p['version']}\n"
            f"Licence: {p['license'] or 'see below'}\n"
            f"Source: {p['repository'] or 'https://crates.io/crates/' + p['name']}\n"
        )
        files = license_files(p)
        if not files:
            missing.append(f"{p['name']} {p['version']} ({p['license']})")
            parts.append("The published crate has no licence file.\n")
        for f in files:
            text = f.read_text(encoding="utf-8", errors="replace").strip()
            if apache_text is None and f.name == "LICENSE-APACHE":
                apache_text = text
            parts.append(f"\n--- {f.name} ---\n{text}\n")
    if missing and apache_text:
        parts.append(
            f"\n{'=' * 78}\nApache License 2.0\n"
            "Used for the components above that publish no licence file and offer\n"
            f"Apache-2.0.\n\n{apache_text}\n"
        )
    OUT.write_text("".join(parts), encoding="utf-8")
    print(f"{OUT.name}: {len(packages)} crates, {len(missing)} without a licence file")
    for m in missing:
        print(f"  {m}")


if __name__ == "__main__":
    main()
