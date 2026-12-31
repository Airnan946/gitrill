"""Exercise a signed 0.1.0 -> 0.1.1 handoff in disposable source trees on macOS."""
import base64
import http.server
import json
import os
from pathlib import Path
import platform
import re
import shutil
import ssl
import subprocess
import tempfile
import threading
import time
from unittest.mock import patch

import release


def replace(path, old, new):
    text = path.read_text()
    if old not in text:
        raise ValueError(f"Update the isolated test instrumentation in {path.name}")
    path.write_text(text.replace(old, new))


def build(work, port, key, version):
    root = work / version
    root.mkdir(exist_ok=True)
    for name in ("crates", "scripts", "releases"):
        shutil.copytree(release.licenses.ROOT / name, root / name, dirs_exist_ok=True)
    for name in ("Cargo.toml", "Cargo.lock", "logo.png", *release.licenses.DISTRIBUTION_FILES):
        shutil.copyfile(release.licenses.ROOT / name, root / name)
    app = root / "crates/gitrill-app/src"
    replace(app / "app.rs", "cn.airnan.gitrill", "cn.airnan.gitrill.test" + str(port))
    transport = app / "update/transport.rs"
    shutil.copyfile(work / "root.der", transport.parent / "root.der")
    replace(transport, "let tls = ureq::tls::TlsConfig::builder()", '''let tls = ureq::tls::TlsConfig::builder()
        .root_certs(ureq::tls::RootCerts::new_with_certs(&[ureq::tls::Certificate::from_der(include_bytes!("root.der"))]))''')
    replace(transport, 'let mut url = format!("{URL}/releases/{path}");',
            'let mut url = format!("https://127.0.0.1:' + str(port) + '/releases/{path}");')
    replace(transport, "uri.port_u16().unwrap_or(443) == 443", f"uri.port_u16() == Some({port})")
    replace(transport, 'Ok(vec!["", "https://gh-proxy.com"])', 'Ok(vec![""])')
    replace(transport, "!public(a.ip())", "!a.ip().is_loopback()")
    # Synthesize just the two clicks. Checking, callbacks, signature validation,
    # installation and first-frame acknowledgement use the ordinary application.
    replace(app / "app/updates.rs", "if clicked {", '''if bar && offer.is_some() {ui.request_repaint_after(Duration::from_millis(250));}
        if clicked || (bar && offer.is_some() && u.job.is_none() && u.notice.is_some_and(|n|matches!(n,"update-available"|"update-ready"))) {''')
    replace(app / "app/updates.rs", "self.updates.notice = notice;", '''eprintln!("test status {:?}",notice);
            self.updates.notice = notice;''')
    replace(app / "app/updates.rs", "if job.task == Task::Check {\n                        self.updates.checked",
            '''if job.task == Task::Check && !o.release.newer() {
                std::fs::write(crate::update::cache().unwrap().join("current"), crate::update::VERSION).unwrap();
                std::thread::sleep(std::time::Duration::from_secs(1));
                ui.quit();
            }
            if job.task == Task::Check {
                        self.updates.checked''')
    replace(app / "lib.rs", "    let restart = match update::install::resume() {", """    if std::env::var_os("GITRILL_TEST_ROLLBACK").is_some(){
        if update::VERSION=="0.1.1"{return ExitCode::FAILURE}
        if update::cache().unwrap().join("failed").exists(){
            std::fs::write(update::cache().unwrap().join("rolled-back"),update::VERSION).unwrap();
            return ExitCode::SUCCESS;
        }
    }
    let restart = match update::install::resume() {""")
    if version != "0.1.0":
        replace(root / "Cargo.toml", 'version = "0.1.0"', 'version = "' + version + '"')
        lock = root / "Cargo.lock"
        lock.write_text(re.sub(r'(name = "gitrill-[a-z]+"\nversion = ")0\.1\.0"', r'\g<1>' + version + '"', lock.read_text()))
        note = json.loads((root / "releases/v0.1.0.json").read_bytes())
        note["version"] = version
        (root / "releases/v0.1.1.json").write_bytes(release.encode(note))
    env = dict(os.environ, GITRILL_UPDATE_KEY=key, CARGO_TARGET_DIR=str(root / "target"),
               CARGO_PROFILE_RELEASE_LTO="false", CARGO_PROFILE_RELEASE_CODEGEN_UNITS="16")
    for name in ("SIGN_IDENTITY", "NOTARY_PROFILE"):
        env.pop(name, None)
    subprocess.run(["scripts/package-macos.sh"], cwd=root, env=env, check=True)
    return root


def exercise(work):
    public = work / "web"
    public.mkdir(exist_ok=True)
    def handler(*args, **kwargs):
        return http.server.SimpleHTTPRequestHandler(*args, directory=str(public), **kwargs)
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler)
    port = server.server_port
    def openssl(*args):
        subprocess.run([release.OPENSSL, *args], cwd=work, check=True, stderr=subprocess.PIPE)
    openssl("req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1", "-nodes",
            "-keyout", "ca.key", "-out", "ca.pem", "-days", "1", "-subj", "/CN=Temporary GitRill Test CA")
    openssl("x509", "-in", "ca.pem", "-outform", "DER", "-out", "root.der")
    openssl("req", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1", "-nodes",
            "-keyout", "tls.key", "-out", "tls.csr", "-subj", "/CN=localhost")
    (work / "tls.ext").write_text("subjectAltName=IP:127.0.0.1\nextendedKeyUsage=serverAuth\n")
    openssl("x509", "-req", "-in", "tls.csr", "-CA", "ca.pem", "-CAkey", "ca.key",
            "-out", "tls.pem", "-days", "1", "-extfile", "tls.ext")
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(work / "tls.pem", work / "tls.key")
    server.socket = context.wrap_socket(server.socket, server_side=True)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    private = release.openssl("genpkey", "-algorithm", "Ed25519")
    raw = subprocess.check_output([release.OPENSSL, "pkey", "-pubout", "-outform", "DER"], input=private)
    key = base64.b64encode(raw[-32:]).decode()
    old, new = [build(work, port, key, v) for v in ("0.1.0", "0.1.1")]
    source = new / "target/package/v0.1.1"
    for target in release.package.TARGETS:
        directory = source / target
        if directory.exists():
            continue
        directory.mkdir()
        for kind in release.package.FORMATS[target.split("-")[0]]:
            (directory / release.package.filename("0.1.1", target, kind)).write_bytes(kind.encode())
    dest = public / "releases/download/v0.1.1"
    with patch.object(release.licenses, "ROOT", new), patch.object(release.package, "check_set"):
        data, _ = release.prepare(source, dest, "v0.1.1", "a"*40, int(time.time()))
    latest = public / "releases/latest/download"
    latest.mkdir(parents=True)
    (latest / release.MANIFEST).write_bytes(release.sign(data, key, private))
    packages = old / "target/package/v0.1.0"
    for mode in ("zip", "dmg", "rollback"):
        home = work / mode
        home.mkdir()
        app = home / "GitRill.app"
        if mode != "dmg":
            subprocess.run(["ditto", "-x", "-k", next(packages.glob("*/*.zip")), home], check=True)
        else:
            disk = home / "disk"
            disk.mkdir()
            subprocess.run(["hdiutil","attach","-readonly","-nobrowse","-mountpoint",disk,next(packages.glob("*/*.dmg"))],check=True)
            try:
                subprocess.run(["ditto",disk/"GitRill.app",app],check=True)
            finally:
                subprocess.run(["hdiutil","detach",disk],check=True)
        exe = app / "Contents/MacOS/gitrill"
        config = home / "preferences"
        config.mkdir()
        (config/"preferences.json").write_text('{"language":"zh-CN","split_diff":true}')
        env = dict(os.environ, HOME=str(home), GITRILL_CONFIG_DIR=str(config),
                   GIT_CONFIG_GLOBAL=str(home/"gitconfig"), GIT_CONFIG_NOSYSTEM="1")
        if mode == "rollback":
            env["GITRILL_TEST_ROLLBACK"]="1"
        repo = home / "仓库 sample"
        subprocess.run(["git","init","-q",repo],env=env,check=True)
        (repo/"draft").write_bytes(b"preserve")
        subprocess.run(["git","-C",repo,"add","draft"],env=env,check=True)
        before=[(repo/".git"/name).read_bytes() for name in ("HEAD","index")]
        assert subprocess.check_output([exe,"--version"],env=env).strip()==b"gitrill 0.1.0"
        with subprocess.Popen([exe,repo],env=env) as process:
            try:
                process.wait(timeout=45)
            finally:
                if process.poll() is None:
                    process.terminate()
        for _ in range(300):
            cache=config/"updates"
            if mode == "rollback" and (cache/"rolled-back").exists():
                break
            if (cache/"current").exists() and not (cache/"restart.json").exists():
                break
            time.sleep(0.1)
        # A successful receipt can precede the test window closing. Wait for
        # that exact executable before the next case reuses this test app ID.
        for _ in range(100):
            running = subprocess.check_output(["ps", "-axo", "comm="], text=True)
            if str(exe) not in running.splitlines():
                break
            time.sleep(0.1)
        else:
            raise RuntimeError("Previous test window did not exit")
        assert before == [(repo/".git"/name).read_bytes() for name in ("HEAD","index")]
        if mode=="rollback":
            assert (cache/"rolled-back").read_text()=="0.1.0"
            assert subprocess.check_output([exe,"--version"],env=env).strip()==b"gitrill 0.1.0"
            print("failed first launch restored 0.1.0")
            continue
        assert (cache/"current").read_text()=="0.1.1"
        assert not (cache/"failed").exists()
        assert subprocess.check_output([exe,"--version"],env=env).strip()==b"gitrill 0.1.1"
        subprocess.run(["codesign","--verify","--deep","--strict",app],check=True)
        prefs=json.loads((config/"preferences.json").read_text())
        assert prefs["language"]=="zh-CN" and prefs["split_diff"] and (repo/"draft").read_bytes()==b"preserve"
        print(mode, "signed upgrade and next check passed")
    server.shutdown()


if __name__ == "__main__":
    if platform.system() != "Darwin":
        raise SystemExit("Requires a macOS desktop and OpenSSL 3+")
    with tempfile.TemporaryDirectory() as tmp:
        exercise(Path(tmp).resolve())
