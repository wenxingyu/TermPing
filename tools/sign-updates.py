"""Sign verified desktop release assets and build the Tauri static update manifest."""

import argparse
import base64
import json
import os
from pathlib import Path
import re
import subprocess

ROOT = Path(__file__).resolve().parents[1]
TARGETS = {
    "windows-x86_64": "windows-x64-setup.exe",
    "linux-x86_64": "linux-x64.AppImage",
    "darwin-aarch64": "macos-arm64.app.tar.gz",
}


def sign_assets(folder, version, pubkey):
    if not re.fullmatch(r"\d+\.\d+\.\d+", version):
        raise ValueError("Expected a stable version")
    key_id = base64.b64decode(base64.b64decode(pubkey).splitlines()[1])[2:10]
    platforms = {}
    for target, suffix in TARGETS.items():
        asset = folder / f"termping-{version}-{suffix}"
        if not asset.is_file() or asset.is_symlink() or not asset.stat().st_size:
            raise ValueError(f"Missing release asset {asset.name}")
        subprocess.run([
            "node", str(ROOT / "node_modules/@tauri-apps/cli/tauri.js"),
            "signer", "sign", "--app-version", version, str(asset.resolve()),
        ], check=True, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL)
        signature = Path(f"{asset}.sig").read_text(encoding="ascii").strip()
        lines = base64.b64decode(signature).splitlines()
        if base64.b64decode(lines[1])[2:10] != key_id or f"version:{version}".encode() not in lines[2].split(b"\t"):
            raise ValueError(f"Wrong signing key or version for {asset.name}")
        platforms[target] = {
            "signature": signature,
            "url": f"https://github.com/wenxingyu/TermPing/releases/download/v{version}/{asset.name}",
        }
    manifest = {"version": version, "platforms": platforms}
    (folder / "latest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("folder", type=Path)
    args = parser.parse_args()
    config = json.loads((ROOT / "src-tauri/tauri.conf.json").read_text(encoding="utf8"))
    if os.environ.get("GITHUB_REF_NAME") != "v" + config["version"]:
        raise ValueError("Only sign the matching release tag")
    sign_assets(args.folder, config["version"], config["plugins"]["updater"]["pubkey"])
