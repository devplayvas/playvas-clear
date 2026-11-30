#!/usr/bin/env python3
"""Writes the licenses of everything the Windows binary contains.

Usage: python3 scripts/third-party-notices.py > THIRD-PARTY-NOTICES.txt
"""
import json
import os
import subprocess

TARGET = "x86_64-pc-windows-msvc"
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def run(*command):
    return subprocess.check_output(command, cwd=ROOT, text=True)


def texts(folder):
    names = sorted(
        n for n in os.listdir(folder)
        if n.upper().startswith(("LICEN", "COPYING", "NOTICE", "UNLICENSE")) and os.path.isfile(os.path.join(folder, n))
    )
    return [open(os.path.join(folder, n), encoding="utf-8", errors="replace").read().strip() for n in names]


def entries():
    tree = run("cargo", "tree", "--locked", "-p", "playvas-clear", "--target", TARGET, "-e", "normal", "--prefix", "none", "-f", "{p}")
    used = {tuple(line.split()[:2]) for line in tree.splitlines() if line.strip()}
    packages = json.loads(run("cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", TARGET))["packages"]
    for p in packages:
        if (p["name"], "v" + p["version"]) in used and p["source"]:
            yield p["name"], p["version"], p["license"], p["repository"], p["authors"], texts(os.path.dirname(p["manifest_path"]))
    for name in ("react", "react-dom", "scheduler", "@tauri-apps/api", "@tauri-apps/plugin-opener"):
        folder = os.path.join(ROOT, "node_modules", name)
        if not os.path.isdir(folder):
            # pnpm keeps indirect dependencies next to the package that needs them.
            folder = os.path.join(os.path.realpath(os.path.join(ROOT, "node_modules", "react-dom")), "..", name)
        p = json.load(open(os.path.join(folder, "package.json"), encoding="utf-8"))
        repository = p.get("repository")
        yield name, p["version"], p["license"], repository["url"] if isinstance(repository, dict) else repository, [], texts(folder)


# Components whose packages come without their license text.
EXTRA = {
    "webview2-com, webview2-com-macros, webview2-com-sys": "webview2-com.txt",
    "Microsoft Edge WebView2 loader (linked by webview2-com-sys)": "webview2-loader.txt",
    "NSIS (installer)": "nsis.txt",
}

print("PlayvasClear contains the following third-party components.\n")
bodies = {}
for name, version, license_, url, authors, found in sorted(entries()):
    print(f"{name} {version} | {license_} | {url or ''}" + (f" | {', '.join(authors)}" if authors else ""))
    for body in found:
        bodies.setdefault(body, []).append(f"{name} {version}")
for body, names in bodies.items():
    print("\n" + "=" * 78 + "\n" + ", ".join(names) + "\n" + "-" * 78 + "\n" + body)
for name, file in EXTRA.items():
    text = open(os.path.join(ROOT, "docs", "licenses", file), encoding="utf-8-sig").read().strip()
    print("\n" + "=" * 78 + "\n" + name + "\n" + "-" * 78 + "\n" + text)
