"""Offline release regression checks using small synthetic PE headers."""

import hashlib
import io
import os
import shutil
import struct
import subprocess
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts"))
import windows_packages as win
from core import AETHER_NOTICES, TOR_ASSETS
from release_notes import GROUPS
from win32_cores import install_go


def image(arch="x86", dll=False, gui=False):
    data = bytearray(512)
    data[:2] = b"MZ"
    struct.pack_into("<I", data, 60, 128)
    machine, width, size = (332, 267, 224) if arch == "x86" else (34404, 523, 240)
    struct.pack_into("<4sH", data, 128, b"PE\0\0", machine)
    struct.pack_into("<HHH", data, 148, size, 0x2002 if dll else 2, width)
    struct.pack_into("<H", data, 220, 2 if gui else 3)
    return bytes(data)


def sha(data):
    return hashlib.sha256(data).hexdigest()


class Packages(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.pin = sha(image(dll=True))
        env = patch.dict(os.environ, {"VELOCE_X86_CORE_SHA256": self.pin})
        env.start()
        self.addCleanup(env.stop)

    def portable(self, arch, changes=None):
        entries = {
            n: image(arch, n.endswith(".dll"), n in win.GUI) for n in win.BINARIES
        }
        if arch == "x64":
            entries["resources/libcronet.dll"] = image(arch, dll=True)
        entries["Veloce.exe"] += sha(entries[win.CORE]).encode("ascii")
        entries["resources/aether.exe"] += bytes(10_000_000)
        for name in AETHER_NOTICES:
            entries["resources/aether-licenses/" + Path(name).name] = b"notice"
        entries["LICENSE"] = entries["resources/tor/geoip"] = b"file"
        entries["resources/tor/geoip6"] = b"file"
        entries["portable.flag"] = b"Veloce-Data\n"
        entries.update(changes or {})
        path = self.root / win.filenames(arch)[0]
        with zipfile.ZipFile(
            path, "w", zipfile.ZIP_DEFLATED, compresslevel=1
        ) as archive:
            for name, body in entries.items():
                if body is not None:
                    archive.writestr(name, body)
        return path

    def test_release_links_and_names(self):
        assets = [item[-1] for _, group in GROUPS for item in group]
        self.assertEqual(len(set(assets)), 10)
        self.assertEqual(
            win.filenames("x64"),
            ("Veloce-windows-portable.zip", "Veloce-windows-setup.exe"),
        )
        for arch in win.TARGETS:
            for name in win.filenames(arch):
                self.assertEqual(assets.count(name), 1)
        self.assertIn("-i686-", TOR_ASSETS["Windows-x86"][0][0])
        self.assertNotEqual(
            TOR_ASSETS["Windows"][0][1], TOR_ASSETS["Windows-x86"][0][1]
        )

    def test_header_machine_magic_dll_and_gui(self):
        for arch in win.TARGETS:
            win.pe(io.BytesIO(image(arch, gui=True)), arch, "app.exe", gui=True)
            win.pe(io.BytesIO(image(arch, dll=True)), arch, "core.dll")
        bad_width = bytearray(image())
        struct.pack_into("<H", bad_width, 152, 523)
        for data in (b"MZ", image()[:140], image("x64"), image(dll=True), bad_width):
            with self.assertRaises(ValueError):
                win.pe(io.BytesIO(data), "x86", "test.exe")
        with self.assertRaisesRegex(ValueError, "GUI"):
            win.pe(io.BytesIO(image()), "x86", "test.exe", gui=True)

    def test_both_portable_layouts(self):
        with patch.object(win, "X64_CORE", sha(image("x64", dll=True))):
            for arch in win.TARGETS:
                hashes = win.verify_portable(self.portable(arch), arch)
                self.assertNotIn("portable.flag", hashes)
                self.assertEqual(hashes[win.CORE], win.expected_core(arch))
                self.assertEqual("resources/libcronet.dll" in hashes, arch == "x64")

    def test_detect_mixed_architecture_including_loader_and_transport(self):
        for name in (
            "WebView2Loader.dll",
            "resources/tor/pluggable_transports/lyrebird.exe",
            "resources/pt/psiphon-tunnel-core.exe",
            win.CORE,
        ):
            with (
                self.subTest(name=name),
                self.assertRaisesRegex(ValueError, "Expected x86"),
            ):
                path = self.portable("x86", {name: image("x64", name.endswith(".dll"))})
                win.verify_portable(path, "x86")

    def test_reject_tampering_and_missing_inputs(self):
        for changes, error in [
            ({win.CORE: image(dll=True) + b"bad"}, "digest"),
            ({"Veloce.exe": image(gui=True)}, "digest"),
            ({"portable.flag": None}, "Missing"),
            ({"resources/tor/tor.exe": None}, "Missing"),
            ({"resources/tor/veloce-tor.exe": image()}, "GUI"),
            ({"resources/aether-licenses/aether-LICENSE.txt": None}, "Missing"),
            ({"../outside": b"data"}, "Unsafe"),
        ]:
            with self.subTest(error=error), self.assertRaisesRegex(ValueError, error):
                win.verify_portable(self.portable("x86", changes), "x86")

    def test_independent_go_artifact_digests(self):
        src = self.root / "go"
        blobs = {
            "hiddify-core.dll": image(dll=True),
            "pt/psiphon-tunnel-core.exe": image(),
        }
        for name in AETHER_NOTICES[2:]:
            blobs["aether-licenses/" + Path(name).name] = b"notice"
        for name, body in blobs.items():
            (src / name).parent.mkdir(exist_ok=True, parents=True)
            (src / name).write_bytes(body)
        manifest = src / "SHA256SUMS"
        manifest.write_text(
            "".join(f"{sha(v)}  {k}\n" for k, v in blobs.items()), encoding="ascii"
        )
        with patch.dict(os.environ, {"VELOCE_X86_GO_MANIFEST": win.digest(manifest)}):
            install_go(src, self.root / "valid")
            (src / "pt/psiphon-tunnel-core.exe").write_bytes(image("x64"))
            with self.assertRaisesRegex(ValueError, "Bad x86 artifact"):
                install_go(src, self.root / "bad")
            manifest.write_bytes(b"")
            with self.assertRaisesRegex(ValueError, "manifest"):
                install_go(src, self.root / "bad")

    @unittest.skipUnless(
        sys.platform == "linux" and shutil.which("makensis") and shutil.which("7z"),
        "Needs Linux with NSIS and 7-Zip",
    )
    def test_nsis_roundtrip_and_changed_payload(self):
        for arch in win.TARGETS:
            stage = self.root / arch
            stage.mkdir()
            (stage / "Veloce.exe").write_bytes(image(arch, gui=True))
            (stage / "resources").mkdir()
            (stage / win.CORE).write_bytes(image(arch, dll=True))
            hashes = {
                name: win.digest(stage / name) for name in ("Veloce.exe", win.CORE)
            }
            setup = self.root / win.filenames(arch)[1]
            subprocess.run(
                [
                    "makensis",
                    "-V1",
                    "-DVERSION=0.3.30",
                    f"-DARCH={arch}",
                    f"-DSTAGE={stage}",
                    f"-DOUTPUT={setup}",
                    f"-DICON={ROOT / 'src-tauri/icons/icon.ico'}",
                    str(ROOT / "packaging/installer.nsi"),
                ],
                check=True,
            )
            win.verify_setup(setup, hashes)
            hashes[win.CORE] = sha(b"different core")
            with self.assertRaisesRegex(ValueError, "differs from portable"):
                win.verify_setup(setup, hashes)

    def test_cannot_use_x64_pin_as_implicit_x86_default(self):
        with patch.dict(os.environ, {"VELOCE_X86_CORE_SHA256": ""}):
            self.assertEqual(win.expected_core("x64"), win.X64_CORE)
            with self.assertRaisesRegex(ValueError, "VELOCE_X86"):
                win.expected_core("x86")


if __name__ == "__main__":
    unittest.main()
