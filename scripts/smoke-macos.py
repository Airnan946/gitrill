"""Check a packaged build with an isolated config and a disposable installation."""
import json
import platform
import package
import os
import plistlib
from pathlib import Path
import subprocess
import tempfile
import time

def run(*args, **kwargs):
    subprocess.run(args, check=True, timeout=25, **kwargs)

def check(archive, directory):
    install = directory / "Applications"
    app = install / "GitRill.app"
    binary = app / "Contents/MacOS/gitrill"
    config = directory / "preferences"
    config.mkdir()
    prefs = config / "preferences.json"
    env = dict(os.environ, GITRILL_CONFIG_DIR=str(config), HOME=str(directory),
               GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=str(directory / "gitconfig"))
    prefs.write_text(json.dumps({"auto_update_check": False}))
    for phase in ("clean", "upgrade"):
        run("ditto", "-x", "-k", archive, install)
        run("codesign", "--verify", "--deep", "--strict", app)
        info = plistlib.loads((app / "Contents/Info.plist").read_bytes())
        assert info["CFBundleIdentifier"] == "cn.airnan.gitrill"
        assert info["CFBundleName"] == info["CFBundleDisplayName"] == "GitRill"
        assert info["CFBundleExecutable"] == binary.name
        version = subprocess.check_output([binary, "--version"], env=env, text=True, timeout=25)
        assert version.strip() == f"gitrill {info['CFBundleShortVersionString']}"
        if phase == "upgrade":
            prefs.write_text(json.dumps({"language":"zh-CN", "split_diff":True,"auto_update_check":False}))
        repo = directory / ("sample " + phase)
        run("git","init","-q",repo,env=env)
        process = subprocess.Popen([binary],env=env)
        try:
            time.sleep(1)
            assert process.poll() is None, "First instance exited"
            run(binary,repo,env=env)
            for _ in range(100):
                saved = json.loads(prefs.read_text()) if prefs.exists() else {}
                if str(repo.resolve()) in saved.get("recent_repos",[]):
                    break
                time.sleep(0.1)
            else:
                raise RuntimeError("Second launch did not open the repository")
            if phase == "upgrade":
                assert saved["language"]=="zh-CN" and saved["split_diff"]
            print(phase, "passed")
        finally:
            if process.poll() is None:
                process.terminate()
                process.wait(timeout=10)

if __name__ == "__main__":
    if subprocess.run(["pgrep","-x","gitrill"],stdout=subprocess.DEVNULL).returncode == 0:
        raise SystemExit("An existing gitrill instance is running")
    with tempfile.TemporaryDirectory() as tmp:
        target = package.target_id("macos", platform.machine())
        version = package.licenses.check()
        check(package.folder(version, target) / package.filename(version, target, "app.zip"), Path(tmp))
