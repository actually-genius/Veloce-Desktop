"""Platform packaging for Windows x86/x64, Linux and macOS.

Stages the built binary, the bundled cores, geo data, licenses and
docs, then produces the Windows portable ZIP and NSIS installer, the
Linux AppImage/.deb/.rpm/.tar.gz set, or the macOS universal .dmg/.zip,
depending on the platform argument. Run by the release workflow only.
"""

import hashlib
import json
import os
import plistlib
import shutil
import subprocess
import tarfile
import tempfile
import urllib.request
import zipfile
from pathlib import Path

from windows_packages import TARGETS, filenames, verify_portable, verify_setup

root = Path(__file__).resolve().parents[1]
src = root / "src-tauri"
out = Path(os.environ.get("OUT", root / "out")).resolve()
out.mkdir(parents=True, exist_ok=True)
target = Path(os.environ.get("CARGO_TARGET_DIR", src / "target"))
version = json.loads((root / "package.json").read_text())["version"]
resource = Path(os.environ.get("CORE_DIR", src / "resources"))


def run(*a, **kw):
    """Echo and run one packaging command, failing on any error."""
    print(str(a[0]), flush=True)
    subprocess.run([str(x) for x in a], check=True, **kw)


def copy(a, b):
    """Copy one file, creating the destination directory first."""
    b.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(a, b)


def files(a, b):
    """Copy a whole directory tree into the staging area."""
    shutil.copytree(a, b, dirs_exist_ok=True)


def docs(path):
    """Stage the license, license notices and docs beside the binary."""
    copy(root / "LICENSE", path / "LICENSE")
    files(root / "licenses", path / "licenses")


def core(dst, system, arch=None):
    """Stage the bundled cores, geo data and notices for one platform."""
    files(src / "resources/geo", dst / "geo")
    source = resource
    if arch == "x86":
        source = Path(os.environ.get("CORE_DIR", target / "windows-x86-cores"))
    files(source / "aether-licenses", dst / "aether-licenses")
    binaries = ["hiddify-core.so", "aether"]
    if system == "win":
        binaries = ["hiddify-core.dll", "aether.exe"]
        if arch == "x64":
            binaries.append("libcronet.dll")
    for f in binaries:
        copy(source / f, dst / f)
        if f == "aether":
            (dst / f).chmod(0o755)
    # Official Psiphon tunnel core, where Aether looks for it.
    psiphon = (
        "pt/psiphon-tunnel-core.exe" if system == "win" else "pt/psiphon-tunnel-core"
    )
    copy(source / psiphon, dst / psiphon)
    (dst / psiphon).chmod(0o755)
    # Bundled Tor daemon (expert bundle) with libraries, geoip data
    # and the lyrebird pluggable transport.
    files(source / "tor", dst / "tor")
    for binary in [
        dst / "tor/tor",
        dst / "tor/tor.exe",
        dst / "tor/pluggable_transports/lyrebird",
        dst / "tor/pluggable_transports/lyrebird.exe",
    ]:
        if binary.is_file():
            binary.chmod(0o755)


def windows(stage, arch="x64"):
    """Build the Windows portable ZIP from the staged release build."""
    portable, _ = filenames(arch)
    # Keep the pre-existing native x64 layout for local builds.
    triple = os.getenv("WIN_TARGET", TARGETS[arch] if arch == "x86" else "")
    if triple and triple not in (TARGETS[arch], TARGETS[arch].replace("-msvc", "-gnu")):
        raise ValueError(f"{triple} is not the selected {arch} target")
    rel = Path(os.getenv("WIN_RELEASE", target / triple / "release"))
    launcher_dir = Path(os.getenv("CARGO_TARGET_DIR", src / "tor-launcher/target"))
    launcher = launcher_dir / triple / "release/veloce-tor.exe"
    copy(rel / "veloce.exe", stage / "Veloce.exe")
    if (rel / "WebView2Loader.dll").exists():
        copy(rel / "WebView2Loader.dll", stage / "WebView2Loader.dll")
    core(stage / "resources", "win", arch)
    # GUI-subsystem Tor launcher: the core execs this instead of
    # tor.exe so no Tor console window appears (see
    # src-tauri/tor-launcher/src/main.rs). It must sit beside tor.exe,
    # and it is copied after core() stages resources/tor so a stale
    # launcher in the resources tree can never overwrite the release
    # build (that is how a console-subsystem debug launcher shipped
    # in 0.3.11 and the Tor window came back).
    copy(launcher, stage / "resources/tor/veloce-tor.exe")
    docs(stage)
    with zipfile.ZipFile(
        out / portable, "w", zipfile.ZIP_DEFLATED, compresslevel=7
    ) as z:
        for f in sorted(stage.rglob("*")):
            if f.is_file():
                z.write(f, f.relative_to(stage))
        z.writestr("portable.flag", "Veloce-Data\n")
    verify_portable(out / portable, arch)


def nsis(stage, arch="x64"):
    """Build the Windows NSIS installer from the portable staging tree."""
    portable, setup = filenames(arch)
    hashes = verify_portable(out / portable, arch)
    with zipfile.ZipFile(out / portable) as archive:
        archive.extractall(stage)
    (stage / "portable.flag").unlink()
    run(
        "makensis",
        "-V2",
        "-DVERSION=" + version,
        "-DARCH=" + arch,
        "-DSTAGE=" + str(stage),
        "-DOUTPUT=" + str(out / setup),
        "-DICON=" + str(src / "icons/icon.ico"),
        root / "packaging/installer.nsi",
    )
    verify_setup(out / setup, hashes)


def linux(temp):
    """Build the Linux AppImage, .deb, .rpm and .tar.gz packages."""
    app = temp / "Veloce"
    usr = app / "usr"
    binary = usr / "bin/veloce"
    copy(target / "release/veloce", binary)
    run("strip", "--strip-unneeded", binary)
    core(usr / "lib/veloce/resources", "linux")
    docs(usr / "share/doc/veloce")
    desktop = usr / "share/applications/Veloce.desktop"
    icon = usr / "share/icons/hicolor/256x256/apps/veloce.png"
    copy(root / "packaging/Veloce.desktop", desktop)
    copy(src / "icons/128x128@2x.png", icon)
    control = app / "DEBIAN/control"
    control.parent.mkdir()
    control.write_text(f"""Package: veloce
Version: {version}
Architecture: amd64
Maintainer: Hossein Pira <h3dev.pira@gmail.com>
Section: net
Priority: optional
Depends: libwebkit2gtk-4.1-0, libgtk-3-0 | libgtk-3-0t64, libayatana-appindicator3-1, gsettings-desktop-schemas, pkexec | policykit-1, nftables | iptables
Recommends: iputils-ping
Description: Veloce desktop network client with embedded sing-box (Hiddify), Aether and Psiphon cores
""")
    run(
        "dpkg-deb",
        "--root-owner-group",
        "-Zxz",
        "-z4",
        "--build",
        app,
        out / "Veloce-linux-x86_64.deb",
    )
    shutil.rmtree(control.parent)
    rpm = temp / "rpm"
    rpm.mkdir()
    run(
        "rpmbuild",
        "-bb",
        "--define",
        "_topdir " + str(rpm),
        "--define",
        "_tmppath " + str(temp),
        "--define",
        "stage " + str(app),
        "--define",
        "appver " + version,
        "--define",
        "_build_id_links none",
        root / "packaging/veloce.spec",
    )
    copy(next((rpm / "RPMS").rglob("*.rpm")), out / "Veloce-linux-x86_64.rpm")
    copy(icon, app / "veloce.png")
    copy(desktop, app / "Veloce.desktop")
    (app / ".DirIcon").symlink_to("veloce.png")
    launcher = app / "AppRun"
    launcher.write_text(
        '#!/bin/sh\nSELF="$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)"\nexec "$SELF/usr/bin/veloce" "$@"\n'
    )
    launcher.chmod(0o755)
    with tarfile.open(out / "Veloce-linux.tar.gz", "w:gz", compresslevel=5) as tar:
        tar.add(app, arcname="Veloce")
    runtime = temp / "runtime"
    if os.getenv("APPIMAGE_RUNTIME"):
        copy(Path(os.environ["APPIMAGE_RUNTIME"]), runtime)
    else:
        urllib.request.urlretrieve(
            "https://github.com/AppImage/type2-runtime/releases/download/continuous/runtime-x86_64",
            runtime,
        )
    if (
        hashlib.sha256(runtime.read_bytes()).hexdigest()
        != "617aa77314d57c8b8e4fae9c3f0b35af7b30d5529cb69e98f64f92510ed98a46"
    ):
        raise ValueError(
            "AppImage runtime changed. Review the new release before changing the pin."
        )
    squash = temp / "app.sqfs"
    run(
        "mksquashfs",
        app,
        squash,
        "-noappend",
        "-all-root",
        "-no-progress",
        "-comp",
        "zstd",
        "-Xcompression-level",
        "12",
    )
    image = out / "Veloce-linux-x86_64.AppImage"
    with image.open("wb") as f, squash.open("rb") as s:
        f.write(runtime.read_bytes())
        shutil.copyfileobj(s, f)
    image.chmod(0o755)
    run(usr / "bin/veloce", "--core-version")


def macos(temp):
    """Build the macOS universal .dmg and .zip packages."""
    app = temp / "Veloce.app"
    built = target / "universal-apple-darwin/release/bundle/macos/Veloce.app"
    run("ditto", built, app)
    dest = app / "Contents/Resources"
    docs(dest)
    lib = dest / "resources/hiddify-core.dylib"
    aether = dest / "resources/aether"
    psiphon = dest / "resources/pt/psiphon-tunnel-core"
    binary = (
        app
        / "Contents/MacOS"
        / plistlib.loads((app / "Contents/Info.plist").read_bytes())[
            "CFBundleExecutable"
        ]
    )
    for f in [lib, aether, psiphon, binary]:
        run("lipo", f, "-verify_arch", "arm64", "x86_64")
        run("codesign", "--force", "--sign", "-", f)
    run("codesign", "--force", "--sign", "-", app)
    run("codesign", "--verify", "--deep", "--strict", app)
    run(binary, "--core-version")
    (temp / "Applications").symlink_to("/Applications")
    run(
        "hdiutil",
        "create",
        "-ov",
        "-format",
        "UDZO",
        "-volname",
        "Veloce",
        "-srcfolder",
        temp,
        out / "Veloce-macos-universal.dmg",
    )
    (temp / "Applications").unlink()
    (temp / "Veloce.portable").touch()
    run(
        "ditto", "-c", "-k", "--sequesterRsrc", temp, out / "Veloce-macos-universal.zip"
    )


if __name__ == "__main__":
    import argparse

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("format", choices=("windows", "nsis", "linux", "macos"))
    parser.add_argument("--arch", choices=TARGETS)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as t:
        stage = Path(t).resolve()
        if args.format in ("windows", "nsis"):
            {"windows": windows, "nsis": nsis}[args.format](stage, args.arch or "x64")
        elif args.arch:
            parser.error("--arch applies only to windows or nsis")
        else:
            {"linux": linux, "macos": macos}[args.format](stage)
