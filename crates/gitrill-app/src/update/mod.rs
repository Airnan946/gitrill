//! Only a signed release can supply metadata. URLs and installation paths are local decisions.
pub(crate) mod install;
mod transport;
use base64::{Engine, engine::general_purpose::STANDARD};
use gitrill_state::preferences::UpdateRoute;
use ring::{digest, signature};
use serde::Deserialize;
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::SystemTime,
};
pub(crate) use transport::valid_proxy;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const KEY: &str = match option_env!("GITRILL_UPDATE_KEY") {
    Some(v) => v,
    None => "",
};
pub const URL: &str = "https://github.com/Airnan946/gitrill";
const MANIFEST: &str = "gitrill-update.json";
const LIMIT: u64 = 262144;
const INVALID: &str = "update-invalid";
const STORAGE: &str = "update-storage";
const CANCEL: &str = "update-cancelled";
pub type Result<T> = std::result::Result<T, &'static str>;

fn ensure(ok: bool) -> Result<()> {
    ok.then_some(()).ok_or(INVALID)
}
fn version(v: &str) -> Result<[u16; 3]> {
    let mut parts = v.split('.');
    let mut result = [0; 3];
    for n in &mut result {
        let part = parts.next().ok_or(INVALID)?;
        *n = part.parse().map_err(|_| INVALID)?;
        ensure(n.to_string() == part)?;
    }
    ensure(parts.next().is_none())?;
    Ok(result)
}
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
fn hash(data: &[u8]) -> String {
    hex(digest::digest(&digest::SHA256, data).as_ref())
}
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    schema: u8,
    key_id: String,
    payload: String,
    signature: String,
}
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub category: String,
    pub platform: String,
    pub zh: String,
    pub en: String,
}
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Notes {
    pub version: String,
    pub entries: Vec<Entry>,
}
impl Notes {
    fn validate(&self) -> Result<()> {
        version(&self.version)?;
        ensure(
            !self.entries.is_empty()
                && self.entries.iter().all(|e| {
                    matches!(
                        e.category.as_str(),
                        "highlights" | "added" | "improved" | "fixed" | "installation"
                    ) && matches!(e.platform.as_str(), "macos" | "windows" | "linux" | "all")
                        && [&e.zh, &e.en].iter().all(|s| {
                            !s.trim().is_empty()
                                && s.len() <= 8000
                                && !s.chars().any(char::is_control)
                        })
                }),
        )
    }
}
pub fn bundled() -> Vec<Notes> {
    let mut items: Vec<Notes> =
        serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/history.json")))
            .expect("built-in notes");
    sort_notes(&mut items);
    items
}

pub(crate) fn sort_notes(items: &mut Vec<Notes>) {
    items.sort_by_key(|n| std::cmp::Reverse(version(&n.version).ok()));
    items.dedup_by(|a, b| a.version == b.version);
}
#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct FileInfo {
    pub name: String,
    pub size: u64,
    sha256: String,
}
impl FileInfo {
    fn validate(&self, name: &str, max: u64) -> Result<()> {
        ensure(
            self.name == name
                && (1..=max).contains(&self.size)
                && self.sha256.len() == 64
                && self
                    .sha256
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
        )
    }
}
#[derive(Deserialize, Clone, Debug)]
pub struct Asset {
    platform: String,
    arch: String,
    pub kind: String,
    minimum: String,
    #[serde(flatten)]
    pub file: FileInfo,
}
#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Release {
    schema: u8,
    product: String,
    repo: String,
    channel: String,
    pub tag: String,
    pub version: String,
    commit: String,
    timestamp: u64,
    assets: Vec<Asset>,
    pub notes: Notes,
    history: FileInfo,
    checksums: FileInfo,
    #[serde(skip)]
    fingerprint: String,
}
const TARGETS: [(&str, &[&str]); 3] = [
    ("windows", &["setup.exe", "portable.zip"]),
    ("macos", &["installer.dmg", "app.zip"]),
    (
        "linux",
        &[
            "portable.AppImage",
            "package.deb",
            "package.rpm",
            "portable.tar.gz",
        ],
    ),
];
pub fn arch() -> &'static str {
    match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "x64",
        _ => "unsupported",
    }
}
impl Release {
    fn parse(bytes: &[u8], key: &str, clock: u64) -> Result<Self> {
        ensure(bytes.len() as u64 <= LIMIT)?;
        let key = STANDARD.decode(key).map_err(|_| INVALID)?;
        let e: Envelope = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
        ensure(key.len() == 32 && e.schema == 1 && e.key_id == hash(&key))?;
        let data = STANDARD.decode(e.payload).map_err(|_| INVALID)?;
        let sig = STANDARD.decode(e.signature).map_err(|_| INVALID)?;
        signature::UnparsedPublicKey::new(&signature::ED25519, key)
            .verify(
                &[b"GitRill stable update v1\0".as_slice(), data.as_slice()].concat(),
                &sig,
            )
            .map_err(|_| INVALID)?;
        let mut r: Self = serde_json::from_slice(&data).map_err(|_| INVALID)?;
        r.fingerprint = hash(&data);
        ensure(
            r.schema == 1
                && r.channel == "stable"
                && r.product == "GitRill"
                && r.repo == "Airnan946/gitrill"
                && r.tag == format!("v{}", r.version)
                && r.notes.version == r.version
                && r.commit.len() == 40
                && r.commit.bytes().all(|b| b.is_ascii_hexdigit())
                && r.timestamp <= clock.saturating_add(86400),
        )?;
        r.notes.validate()?;
        r.history.validate("gitrill-history.json", 4194304)?;
        r.checksums.validate("SHA256SUMS", 65536)?;
        ensure(r.assets.len() == 16)?;
        for (platform, kinds) in TARGETS {
            for arch in ["arm64", "x64"] {
                for kind in kinds {
                    let a = r
                        .assets
                        .iter()
                        .find(|a| a.platform == platform && a.arch == arch && a.kind == *kind)
                        .ok_or(INVALID)?;
                    a.file.validate(
                        &format!("gitrill-{}-{platform}-{arch}-{kind}", r.tag),
                        1024 * 1024 * 1024,
                    )?;
                    ensure(
                        a.minimum
                            == match platform {
                                "windows" => "10",
                                "macos" => "11",
                                _ => "glibc-2.35",
                            },
                    )?;
                }
            }
        }
        Ok(r)
    }
    fn supersedes(&self, old: &Self) -> Result<()> {
        ensure(
            version(&self.version)? > version(&old.version)? || self.fingerprint == old.fingerprint,
        )
    }
    pub fn newer(&self) -> bool {
        version(&self.version).ok() > version(VERSION).ok()
    }
    pub fn asset(&self, kind: &str) -> Result<&Asset> {
        self.assets
            .iter()
            .find(|a| a.platform == std::env::consts::OS && a.arch == arch() && a.kind == kind)
            .ok_or("update-platform")
    }
    fn history(&self, bytes: &[u8]) -> Result<Vec<Notes>> {
        ensure(bytes.len() as u64 == self.history.size && hash(bytes) == self.history.sha256)?;
        let notes: Vec<Notes> = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
        ensure(notes.first() == Some(&self.notes))?;
        let mut last = None;
        for item in &notes {
            item.validate()?;
            let v = version(&item.version)?;
            ensure(last.is_none_or(|p| v < p))?;
            last = Some(v);
        }
        Ok(notes)
    }
}
fn read(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let mut buf = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take(limit + 1).read_to_end(&mut buf))
        .map_err(|_| STORAGE)?;
    ensure(buf.len() as u64 <= limit)?;
    Ok(buf)
}
fn store(dir: &Path, name: &str, data: &[u8]) -> Result<()> {
    let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|_| STORAGE)?;
    tmp.write_all(data)
        .and_then(|_| tmp.as_file().sync_all())
        .map_err(|_| STORAGE)?;
    tmp.persist(dir.join(name)).map_err(|_| STORAGE)?;
    Ok(())
}
pub fn cache() -> Result<PathBuf> {
    let dir = gitrill_state::config_dir().ok_or(STORAGE)?.join("updates");
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.recursive(true).create(&dir).map_err(|_| STORAGE)?;
    if dir.is_symlink() {
        return Err(STORAGE);
    }
    Ok(dir)
}
fn cached(dir: &Path) -> Result<Release> {
    Release::parse(&read(&dir.join(MANIFEST), LIMIT)?, KEY, now())
}
pub struct Client {
    pub mode: UpdateRoute,
    pub proxy: String,
}
pub struct Offer {
    pub release: Release,
    pub kind: &'static str,
    pub ready: Option<PathBuf>,
    pub source: String,
    pub checked: Option<u64>,
    pub recovery: bool,
}
impl Client {
    pub fn check(&self, cancel: &AtomicBool, offline: bool) -> Result<Offer> {
        if KEY.is_empty() {
            return Err("update-unconfigured");
        }
        let dir = cache()?;
        let old = if dir.join(MANIFEST).try_exists().map_err(|_| STORAGE)? {
            Some(cached(&dir)?)
        } else {
            None
        };
        let (release, source) = if offline {
            (old.ok_or("update-missing")?, String::new())
        } else {
            self.fetch(
                "latest/download/gitrill-update.json",
                false,
                cancel,
                |reader, source| {
                    let mut bytes = vec![];
                    reader
                        .take(LIMIT + 1)
                        .read_to_end(&mut bytes)
                        .map_err(|_| "update-offline")?;
                    let r = Release::parse(&bytes, KEY, now())?;
                    if let Some(o) = &old {
                        r.supersedes(o)?;
                    }
                    if cancel.load(Ordering::Relaxed) {
                        return Err(CANCEL);
                    }
                    store(&dir, MANIFEST, &bytes)?;
                    Ok((r, source))
                },
            )?
        };
        let checked = if offline {
            read(&dir.join("checked"), 8)
                .ok()
                .and_then(|b| b.try_into().ok())
                .map(u64::from_le_bytes)
        } else {
            let time = now();
            store(&dir, "checked", &time.to_le_bytes())?;
            Some(time)
        };
        let kind = install::kind();
        let asset = release.asset(kind)?;
        let path = dir.join(&asset.file.name);
        let ready = (release.newer()
            && path.is_file()
            && verify_file(&path, &asset.file).is_ok()
            && install::inspect(&path, &release, kind).is_ok())
        .then_some(path);
        let recovery = dir.join("failed").exists() || dir.join("recovery.json").exists();
        Ok(Offer {
            recovery,
            checked,
            release,
            kind,
            ready,
            source,
        })
    }
    pub fn history(&self, r: &Release, cancel: &AtomicBool) -> Result<Vec<Notes>> {
        let dir = cache()?;
        if let Ok(data) = read(&dir.join(&r.history.name), r.history.size)
            && let Ok(items) = r.history(&data)
        {
            return Ok(items);
        }
        self.fetch(
            &format!("download/{}/{}", r.tag, r.history.name),
            false,
            cancel,
            |reader, _| {
                let mut bytes = vec![];
                reader
                    .take(r.history.size + 1)
                    .read_to_end(&mut bytes)
                    .map_err(|_| "update-offline")?;
                let items = r.history(&bytes)?;
                store(&dir, &r.history.name, &bytes)?;
                Ok(items)
            },
        )
    }
    pub fn download(
        &self,
        r: &Release,
        kind: &str,
        cancel: &AtomicBool,
        progress: &dyn Fn(u8),
    ) -> Result<PathBuf> {
        ensure(r.newer())?;
        let dir = cache()?;
        let file = &r.asset(kind)?.file;
        install::compatible()?;
        ensure(cached(&dir)?.fingerprint == r.fingerprint)?;
        let path = dir.join(&file.name);
        self.fetch(
            &format!("download/{}/{}", r.tag, file.name),
            true,
            cancel,
            |reader, _| {
                let mut temp = tempfile::Builder::new()
                    .suffix(".part")
                    .tempfile_in(&dir)
                    .map_err(|_| STORAGE)?;
                stream(reader, &mut temp, file, cancel, progress)?;
                temp.as_file().sync_all().map_err(|_| STORAGE)?;
                install::inspect(temp.path(), r, kind)?;
                if cancel.load(Ordering::Relaxed) {
                    return Err(CANCEL);
                }
                temp.persist(&path).map_err(|_| STORAGE)?;
                Ok(path.clone())
            },
        )
    }
}
fn verify_file(path: &Path, file: &FileInfo) -> Result<()> {
    ensure(!path.is_symlink())?;
    stream(
        fs::File::open(path).map_err(|_| STORAGE)?,
        std::io::sink(),
        file,
        &AtomicBool::new(false),
        &|_| {},
    )
}
fn stream(
    mut input: impl Read,
    mut output: impl Write,
    file: &FileInfo,
    cancel: &AtomicBool,
    progress: &dyn Fn(u8),
) -> Result<()> {
    let mut buf = [0; 65536];
    let mut h = digest::Context::new(&digest::SHA256);
    let mut total = 0;
    let mut percent = 0;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(CANCEL);
        }
        let n = input.read(&mut buf).map_err(|_| "update-offline")?;
        if n == 0 {
            break;
        }
        total += n as u64;
        ensure(total <= file.size)?;
        output.write_all(&buf[..n]).map_err(|_| STORAGE)?;
        h.update(&buf[..n]);
        let p = (total * 100 / file.size) as u8;
        if percent != p {
            progress(p);
            percent = p;
        }
    }
    ensure(total == file.size && hex(h.finish().as_ref()) == file.sha256)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::{
        rand::SystemRandom,
        signature::{Ed25519KeyPair, KeyPair},
    };
    use serde_json::json;

    fn payload(v: &str) -> serde_json::Value {
        let tag = format!("v{v}");
        let mut assets = vec![];
        for (platform, kinds) in TARGETS {
            for arch in ["arm64", "x64"] {
                for kind in kinds {
                    assets.push(json!({"kind":kind,"arch":arch,"platform":platform,"minimum":match platform{"macos"=>"11","windows"=>"10",_=>"glibc-2.35"},
                        "name":format!("gitrill-{tag}-{platform}-{arch}-{kind}"),"sha256":hash(b"x"),"size":1}));
                }
            }
        }
        let notes = json!({"version":v,"entries":[{"category":"fixed","platform":"all","zh":"修复","en":"Fix"}]});
        let history = serde_json::to_vec(std::slice::from_ref(&notes)).unwrap();
        json!({"tag":tag,"version":v,"schema":1,"product":"GitRill","channel":"stable","repo":"Airnan946/gitrill","timestamp":1,"commit":"a".repeat(40),
            "assets":assets,"notes":notes,"history":{"name":"gitrill-history.json","size":history.len(),"sha256":hash(&history)},
            "checksums":{"name":"SHA256SUMS","size":1,"sha256":hash(b"x")}})
    }
    fn signed(payload: &serde_json::Value) -> (Vec<u8>, String) {
        let doc = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
        let pair = Ed25519KeyPair::from_pkcs8(doc.as_ref()).unwrap();
        let key = pair.public_key().as_ref();
        let data = serde_json::to_vec(payload).unwrap();
        let sig = pair.sign(&[b"GitRill stable update v1\0".as_slice(), &data].concat());
        (serde_json::to_vec(&json!({"schema":1,"key_id":hash(key),"payload":STANDARD.encode(&data),"signature":STANDARD.encode(sig.as_ref())})).unwrap(),STANDARD.encode(key))
    }
    fn parse(value: &serde_json::Value) -> Result<Release> {
        let (bytes, key) = signed(value);
        Release::parse(&bytes, &key, 1)
    }
    #[test]
    fn strict_stable_versions_and_signed_history() {
        for invalid in [
            "1.2",
            "1.2.3.4",
            "1.2.03",
            "1.0.0-beta",
            "1.0.0+dev",
            "+1.0.0",
            "1.0.65536",
        ] {
            assert!(version(invalid).is_err());
        }
        let data = payload("0.1.10");
        let new = parse(&data).unwrap();
        let old = parse(&payload("0.1.9")).unwrap();
        assert!(new.supersedes(&old).is_ok());
        assert!(old.supersedes(&new).is_err());
        let mut changed = data.clone();
        changed["assets"][0]["size"] = json!(2);
        assert!(parse(&changed).unwrap().supersedes(&new).is_err());
        assert!(
            new.history(&serde_json::to_vec(&[&data["notes"]]).unwrap())
                .is_ok()
        );
        assert!(new.history(b"[]").is_err());
        assert!(!parse(&payload(VERSION)).unwrap().newer());
        for row in bundled() {
            row.validate().unwrap();
        }
    }
    #[test]
    fn refuse_corruption_and_wrong_targets() {
        let mut data = payload("0.1.1");
        let (mut bytes, key) = signed(&data);
        assert!(Release::parse(&bytes, "", 1).is_err());
        let at = bytes.len() - 8;
        bytes[at] ^= 1;
        assert!(Release::parse(&bytes, &key, 1).is_err());
        assert!(Release::parse(&vec![0; LIMIT as usize + 1], &key, 1).is_err());
        data["assets"][0] = data["assets"][1].clone();
        assert!(parse(&data).is_err());
        for field in ["tag", "repo", "channel", "product"] {
            let mut data = payload("0.1.1");
            data[field] = json!("invalid");
            assert!(parse(&data).is_err());
        }
    }
    #[test]
    fn exact_length_digest_and_cancel() {
        let file = FileInfo {
            name: "test".into(),
            size: 3,
            sha256: hash(b"abc"),
        };
        let check =
            |data: &[u8], stop| stream(data, Vec::new(), &file, &AtomicBool::new(stop), &|_| {});
        assert!(check(b"abc", false).is_ok());
        assert_eq!(check(b"abc", true), Err(CANCEL));
        for bad in [b"ab".as_slice(), b"abcd", b"abb"] {
            assert!(check(bad, false).is_err())
        }
    }
}
