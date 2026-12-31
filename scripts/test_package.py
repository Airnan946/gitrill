"""Distribution checks run without any platform-specific build tools."""
import hashlib
import io
from pathlib import Path
import shutil
import tarfile
import tempfile
import unittest
from unittest.mock import patch
import zipfile

import licenses
import package


class PackageTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.source = {n: (licenses.ROOT / n).read_bytes() for n in licenses.DISTRIBUTION_FILES}
        self.assertEqual(set(self.source), {
            "NOTICE", "LICENSE-APACHE", "THIRD-PARTY-LICENSES.md", "LICENSE-THIRD-PARTY.txt",
        })

        self.files = {package.NOTICE: licenses.distribution()}

    def test_six_targets_have_sixteen_outputs(self):
        self.assertEqual(len(set(package.TARGETS)), 6)
        self.assertEqual(sum(len(package.FORMATS[t.split("-")[0]]) for t in package.TARGETS), 16)
        with self.assertRaisesRegex(ValueError, "missing package"):
            package.check_set(self.root, "0.1.0", ["macos-arm64"])
        self.assertEqual(package.target_id("macOS", "x86_64"), "macos-x64")
        self.assertEqual(package.target_id("linux", "aarch64"), "linux-arm64")
        path = self.root / "macos-arm64/gitrill-v0.1.0-macos-arm64-installer.dmg"
        path.parent.mkdir()
        path.write_bytes(b"changed")
        path.with_suffix(".dmg.sha256").write_text("invalid")
        with self.assertRaisesRegex(ValueError, "Checksum mismatch"):
            package.check_set(self.root, "0.1.0", ["macos-arm64"])

    def archive(self, platform, files):
        if platform == "linux":
            name = "gitrill-v0.1.0-linux-arm64-portable"
            path = self.root / (name + ".tar.gz")
            with tarfile.open(path, "w:gz") as bundle:
                for key, data in [(name + "/bin/gitrill", b"exe")] + [
                    (name + "/share/doc/gitrill/" + n, v) for n, v in files.items()
                ]:
                    entry = tarfile.TarInfo(key)
                    entry.size = len(data)
                    bundle.addfile(entry, io.BytesIO(data))
        else:
            path = self.root / (platform + ".zip")
            mac = platform == "macos"
            with zipfile.ZipFile(path, "w") as bundle:
                bundle.writestr("GitRill.app/Contents/MacOS/gitrill" if mac else "gitrill.exe", b"exe")
                for name, data in files.items():
                    bundle.writestr(("GitRill.app/Contents/Resources/" if mac else "resources/") + name, data)
        return path

    def test_every_notice_is_required_in_all_three_archives(self):
        for platform in ("linux", "macos", "windows"):
            package.verify(self.archive(platform, self.files), platform)
            for key in self.files:
                with self.subTest(platform=platform, missing=key):
                    files = self.files.copy()
                    del files[key]
                    with self.assertRaisesRegex(ValueError, "Missing"):
                        package.verify(self.archive(platform, files), platform)

    def test_rejects_stale_contents_and_old_project_license(self):
        for platform in ("linux", "macos", "windows"):
            with self.subTest(platform=platform):
                changed = {package.NOTICE: b"x" * len(self.files[package.NOTICE])}
                with self.assertRaisesRegex(ValueError, "Stale"):
                    package.verify(self.archive(platform, changed), platform)
                legacy = {**self.files, "LICENSE-MIT": b"obsolete"}
                with self.assertRaisesRegex(ValueError, "Obsolete"):
                    package.verify(self.archive(platform, legacy), platform)

    def test_rejects_duplicate_or_linked_notice(self):
        path = self.archive("windows", self.files)
        with zipfile.ZipFile(path, "a") as bundle, self.assertWarns(UserWarning):
            bundle.writestr("resources/Notices.txt", self.files[package.NOTICE])
        with self.assertRaisesRegex(ValueError, "duplicate"):
            package.verify(path, "windows")
        path = self.archive("windows", {k: v for k, v in self.files.items() if k != package.NOTICE})
        with zipfile.ZipFile(path, "a") as bundle:
            link = zipfile.ZipInfo("resources/Notices.txt")
            link.create_system = 3
            link.external_attr = 0o120777 << 16
            bundle.writestr(link, self.files[package.NOTICE])
        with self.assertRaisesRegex(ValueError, "Invalid"):
            package.verify(path, "windows")

    def test_upstream_credit_and_permission_must_survive_edits(self):
        for name in self.source:
            shutil.copyfile(licenses.ROOT / name, self.root / name)
        licenses.check_notices(self.root)
        name = "THIRD-PARTY-LICENSES.md"
        for token in (b"Copyright (c) 2026 sourcegit", b"Permission is hereby granted"):
            (self.root / name).write_bytes(self.source[name].replace(token, b""))
            with self.assertRaisesRegex(ValueError, "SourceGit"):
                licenses.check_notices(self.root)

    @patch("licenses.check", return_value="0.1.0")
    def test_windows_arm64_is_detected_from_payload(self, _check):
        binary = self.root / "gitrill.exe"
        header = b"MZ" + bytes(58) + (64).to_bytes(4, "little") + b"PE\0\0"
        binary.write_bytes(header + b"\x64\xaa")
        self.assertEqual(package.windows_arch(binary), "aarch64")
        binary.write_bytes(header + b"\x4c\x01")
        with self.assertRaisesRegex(ValueError, "64-bit"):
            package.windows_installer(binary, self.root)
        binary.write_bytes(header + b"\x00\x00")
        with self.assertRaisesRegex(ValueError, "Unknown"):
            package.windows_arch(binary)

    @patch("licenses.check", return_value="0.1.0")
    def test_windows_package_includes_executable_and_checksum(self, _check):
        binary = self.root / "gitrill.exe"
        binary.write_bytes(b"MZ" + bytes(58) + (64).to_bytes(4, "little") + b"PE\0\0\x64\x86")
        path = package.windows(binary, self.root / "package")
        self.assertEqual(path.name, "gitrill-v0.1.0-windows-x64-portable.zip")
        with zipfile.ZipFile(path) as bundle:
            self.assertEqual(bundle.read(binary.name), binary.read_bytes())
            self.assertEqual(bundle.read("gitrill.portable"), b"1\n")
        expected = hashlib.sha256(path.read_bytes()).hexdigest() + "  " + path.name + "\n"
        self.assertEqual(path.with_suffix(".zip.sha256").read_text(), expected)
        with patch("package.verify", side_effect=ValueError("bad notices")):
            original = path.read_bytes()
            with self.assertRaisesRegex(ValueError, "bad notices"):
                package.windows(binary, path.parent)
            self.assertEqual(path.read_bytes(), original)


if __name__ == "__main__":
    unittest.main()
