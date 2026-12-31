"""Assemble the x86 resource tree on a Windows build host."""

import argparse
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

from core import AETHER_NOTICES, install_tor
from windows_packages import TARGETS, digest, expected_core, pe, require

ROOT = Path(__file__).resolve().parents[1]
AETHER_COMMIT = "88393a60b4976f334446ce59f125fa7426fa4ec7"
TARGET = TARGETS["x86"]


def install_go(src, dest):
    """Check the intermediate artifact against digests passed independently."""
    manifest = src / "SHA256SUMS"
    require(
        digest(manifest) == os.environ.get("VELOCE_X86_GO_MANIFEST"),
        "Unexpected Win32 Go build manifest",
    )
    checksums = {}
    for line in manifest.read_text(encoding="ascii").splitlines():
        value, name = line.split("  ", 1)
        checksums[name] = value
    expected = {"hiddify-core.dll", "pt/psiphon-tunnel-core.exe"}
    expected.update("aether-licenses/" + Path(n).name for n in AETHER_NOTICES[2:])
    require(expected.issubset(checksums), "Incomplete Go build")
    require(checksums["hiddify-core.dll"] == expected_core("x86"), "Wrong DLL pin")
    for name in sorted(expected):
        path = src / name
        require(digest(path) == checksums[name], f"Bad x86 artifact {name}")
        if path.suffix in (".exe", ".dll"):
            with path.open("rb") as f:
                pe(f, "x86", name)
        (dest / name).parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(path, dest / name)


def install_aether(source, dest):
    commit = subprocess.check_output(
        ["git", "rev-parse", "HEAD"], cwd=source, text=True
    ).strip()
    require(commit == AETHER_COMMIT, "Expected Aether v2.5.0")
    subprocess.run(["git", "diff", "--exit-code", "HEAD"], cwd=source, check=True)
    env = os.environ.copy()
    # Use a short target directory for CMake. Never reuse Veloce's target.
    env["CARGO_TARGET_DIR"] = str(source / "target")
    env["CARGO_TARGET_I686_PC_WINDOWS_MSVC_RUSTFLAGS"] = "-C target-feature=+crt-static"
    env["CARGO_PROFILE_RELEASE_LTO"] = "false"
    env["CARGO_PROFILE_RELEASE_CODEGEN_UNITS"] = "16"
    opts = ["--target", TARGET, "--features", "tor"]
    subprocess.run(
        ["cargo", "build", "--release", "--locked", "--bin", "aether", *opts],
        cwd=source / "aether",
        env=env,
        check=True,
    )
    exe = source / "target" / TARGET / "release/aether.exe"
    with exe.open("rb") as f:
        pe(f, "x86", exe.name)
    shutil.copyfile(exe, dest / "aether.exe")
    notices = dest / "aether-licenses"
    shutil.copyfile(source / "LICENSE", notices / "aether-LICENSE.txt")
    subprocess.run(
        [
            sys.executable,
            "../third-party-notices.py",
            *opts,
            "--output",
            str(notices / "THIRD-PARTY-NOTICES.txt"),
        ],
        cwd=source / "aether",
        env=env,
        check=True,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("go_build", type=Path)
    parser.add_argument("aether_source", type=Path)
    args = parser.parse_args()
    target = Path(
        os.environ.get("CARGO_TARGET_DIR", ROOT / "src-tauri/target")
    ).resolve()
    target.mkdir(parents=True, exist_ok=True)
    output = target / "windows-x86-cores"
    with tempfile.TemporaryDirectory(dir=target) as tmp:
        stage = Path(tmp) / "resources"
        install_go(args.go_build.resolve(), stage)
        install_tor(stage, "Windows-x86")
        install_aether(args.aether_source.resolve(), stage)
        if output.exists():
            shutil.rmtree(output)
        stage.rename(output)
    print("Installed Windows x86 cores in", output)


if __name__ == "__main__":
    main()
