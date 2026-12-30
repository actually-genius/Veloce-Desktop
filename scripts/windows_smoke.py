"""Run the actual packaged programs on an ephemeral Windows runner."""

import argparse
import os
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

from windows_packages import TARGETS, filenames, require, verify_portable


def exercise(folder, portable):
    app = folder / "Veloce.exe"
    resources = folder / "resources"
    require((folder / "portable.flag").exists() == portable, "Wrong portable mode")
    require(
        (folder / "Uninstall.exe").exists() != portable, "Wrong installation layout"
    )
    for name, flag, expected in [
        ("aether.exe", "--version", b"2.5.0"),
        ("pt/psiphon-tunnel-core.exe", "--version", b"Psiphon Console Client"),
        ("tor/tor.exe", "--version", b"Tor version"),
        ("tor/veloce-tor.exe", "--version", b"Tor version"),
    ]:
        output = subprocess.check_output(
            [str(resources / name), flag],
            cwd=folder,
            stdin=subprocess.DEVNULL,
            stderr=subprocess.STDOUT,
            timeout=30,
        )
        require(expected in output, f"{name} returned {output[:200]!r}")
        print("Started", name, flush=True)
    # This invokes the packaged worker twice, including a real HTTP request
    # through the embedded proxy to a private loopback endpoint.
    subprocess.run(
        [sys.executable, str(Path(__file__).with_name("smoke.py").resolve()), str(app)],
        cwd=folder,
        check=True,
        timeout=90,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument("arch", choices=TARGETS)
    parser.add_argument("kind", choices=("portable", "setup"))
    args = parser.parse_args()
    require(sys.platform == "win32", "Windows required")
    portable, setup = filenames(args.arch)
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp).resolve() / "VeloceTest"
        if args.kind == "portable":
            verify_portable(args.out / portable, args.arch)
            with zipfile.ZipFile(args.out / portable) as archive:
                archive.extractall(folder)
            exercise(folder, True)
            return
        # The real NSIS install touches per-user keys and shortcuts.
        require(
            os.getenv("RUNNER_ENVIRONMENT") == "github-hosted",
            "Run the setup test only on a fresh GitHub-hosted Windows runner",
        )
        subprocess.run(
            [str((args.out / setup).resolve()), "/S", f"/D={folder}"],
            check=True,
            timeout=180,
        )
        try:
            exercise(folder, False)
        finally:
            # _?= runs in place and waits for the uninstaller to finish.
            subprocess.run(
                [str(folder / "Uninstall.exe"), "/S", f"_?={folder}"],
                check=True,
                timeout=120,
            )
            for name in (
                "Veloce.exe",
                "resources/hiddify-core.dll",
                "resources/aether.exe",
                "resources/tor",
                "resources/pt",
            ):
                require(not (folder / name).exists(), f"Uninstall left behind {name}")


if __name__ == "__main__":
    main()
