"""Offline release and failure rehearsal. No real GitHub connection."""
import base64
import json
import io
import tarfile
import zipfile
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import package
import publish
import release as r


class ReleaseTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)

    def test_stable_only(self):
        for bad in ("v0.1.01", "v0.1.0-rc", "0.1.0", "v65536.1.0", "v1.2.3\n"):
            with self.assertRaises(ValueError):
                r.version(bad)
        self.assertGreater(r.version("v0.1.10"), r.version("v0.1.9"))

    def test_public_urls(self):
        (self.root / r.MANIFEST).write_bytes(b"manifest")
        (self.root / r.SUMS).write_bytes(b"checksums")
        urls = []

        def download(link, timeout):
            urls.append(link)
            return (self.root / link.split("/")[-1]).open("rb")

        with patch.object(publish, "urlopen", download):
            publish.public_check(self.root, "v0.1.0")
        self.assertCountEqual(urls, [
            f"{r.URL}/releases/latest/download/{r.MANIFEST}",
            f"{r.URL}/releases/download/v0.1.0/{r.MANIFEST}",
            f"{r.URL}/releases/download/v0.1.0/{r.SUMS}",
        ])

    def test_remote_conflicts_stop_before_upload(self):
        commit = "a" * 40
        tag = "v0.1.10"
        prior = dict(tag_name="v0.1.9", draft=False, prerelease=False)
        draft = dict(tag_name=tag, target_commitish=commit, id=31, draft=True, prerelease=False)
        rows = [prior, draft]
        latest = prior["tag_name"]

        def api(method, path):
            self.assertEqual(method, "GET")
            return {
                "commits/" + tag: {"sha": commit},
                "releases?per_page=100&page=1": rows,
                "releases/latest": {"tag_name": latest},
            }[path]

        with patch.object(publish, "history", return_value=[{"version": "0.1.10"}, {"version": "0.1.9"}]):
            self.assertEqual(publish.check_remote(api, tag, commit), 31)
            with self.assertRaisesRegex(ValueError, "Tag moved"):
                publish.check_remote(api, tag, "b" * 40)
            latest = "v0.1.8"
            with self.assertRaisesRegex(ValueError, "Latest changed"):
                publish.check_remote(api, tag, commit)
            latest = prior["tag_name"]
            draft["target_commitish"] = "c" * 40
            with self.assertRaisesRegex(ValueError, "different source"):
                publish.check_remote(api, tag, commit)
            rows.append(dict(tag_name="v0.2.0", draft=False, prerelease=False))
            with self.assertRaisesRegex(ValueError, "history changed"):
                publish.check_remote(api, tag, commit)

    def test_notes(self):
        tag = "v" + r.licenses.check()
        items = r.history(tag)
        text = r.body(items, [])
        self.assertIn("## English", text)
        self.assertIn("## 简体中文", text)
        with patch.object(r.licenses, "ROOT", self.root):
            (self.root / "releases").mkdir()
            del items[0]["entries"][0]["zh"]
            (self.root / "releases" / (tag + ".json")).write_bytes(r.encode(items[0]))
            with self.assertRaises(ValueError):
                r.history(tag)

    def test_sign_and_replay_draft(self):
        tag = "v" + r.licenses.check()
        commit = "a" * 40
        output = self.root / "assets"
        root = self.root / "sets"
        notices = r.licenses.distribution()
        for target in package.TARGETS:
            directory = root / target
            directory.mkdir(parents=True)
            system, arch = target.split("-")
            for kind in package.FORMATS[system]:
                path = directory / package.filename(tag[1:], target, kind)
                if kind == "portable.zip":
                    machine = b"\x64\x86" if arch == "x64" else b"\x64\xaa"
                    exe = b"MZ" + bytes(58) + (64).to_bytes(4, "little") + b"PE\0\0" + machine
                    with zipfile.ZipFile(path, "w") as bundle:
                        bundle.writestr("gitrill.exe", exe)
                        bundle.writestr("gitrill.portable", b"1\n")
                        bundle.writestr("resources/Notices.txt", notices)
                elif kind == "app.zip":
                    with zipfile.ZipFile(path, "w") as bundle:
                        bundle.writestr("GitRill.app/Contents/MacOS/gitrill", b"fixture")
                        bundle.writestr("GitRill.app/Contents/Resources/Notices.txt", notices)
                elif kind == "portable.tar.gz":
                    with tarfile.open(path, "w:gz") as bundle:
                        for name, data in [("bin/gitrill", b"fixture"), ("share/doc/gitrill/Notices.txt", notices)]:
                            item = tarfile.TarInfo(path.name.removesuffix(".tar.gz") + "/" + name)
                            item.size = len(data)
                            bundle.addfile(item, io.BytesIO(data))
                else:
                    path.write_bytes(kind.encode())
                checksum = r.descriptor(path)["sha256"]
                (directory / (path.name + ".sha256")).write_text(f"{checksum}  {path.name}\n")
        payload, body = r.prepare(root, output, tag, commit, 1)
        extra = root / "windows-x64" / "unrelated.zip"
        extra.write_bytes(b"stale")
        with self.assertRaisesRegex(ValueError, "Unexpected files"):
            package.check_set(root, tag[1:], package.TARGETS)
        extra.unlink()
        private = r.openssl("genpkey", "-algorithm", "Ed25519")
        raw = subprocess.check_output([r.OPENSSL, "pkey", "-pubout", "-outform", "DER"], input=private)
        key = base64.b64encode(raw[-32:]).decode()
        envelope = r.sign(payload, key, private)
        self.assertEqual(r.verify(envelope, key), payload)
        tampered = dict(json.loads(envelope), payload="YQ==")
        with self.assertRaises(subprocess.CalledProcessError):
            r.verify(r.encode(tampered), key)
        (output / r.MANIFEST).write_bytes(envelope)
        assets, rows = [], []
        interrupted = True

        def api(method, path, data=None):
            if method == "GET":
                if path.startswith("commits/"):
                    return {"sha": commit}
                return assets if "/assets" in path else rows
            if method == "PATCH":
                self.assertEqual(len(assets), 19)
                self.assertEqual(data["make_latest"], "true")
                rows[0].update(data)
                return rows[0]
            if path == "releases":
                rows.append(dict(data, id=1, prerelease=False))
                return rows[0]
            if interrupted and len(assets) == 2:
                raise OSError("connection lost")
            name = path.split("=")[1]
            d = r.descriptor(output / name)
            assets.append(dict(d, digest="sha256:" + d["sha256"], state="uploaded"))

        with patch.object(publish, "history", return_value=[{"version": tag[1:]}]):
            with self.assertRaises(OSError):
                publish.publish(api, output, tag, commit, body)
            self.assertTrue(rows[0]["draft"])
            interrupted = False
            publish.publish(api, output, tag, commit, body)
            with self.assertRaises(ValueError):
                publish.publish(api, output, tag, commit, body)


if __name__ == "__main__":
    unittest.main()
