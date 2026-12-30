//! Finds newer releases on GitHub, and puts them in place of the running program.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use sha2::{Digest, Sha256};

const LATEST: &str =
    "https://api.github.com/repos/NikolaiMarkalainen/whiteboard-planner/releases/latest";
/// Nothing is downloaded from anywhere else.
const DOWNLOADS: &str =
    "https://github.com/NikolaiMarkalainen/whiteboard-planner/releases/download/";
/// For people, when updating doesn't work.
pub const PAGE: &str = "https://github.com/NikolaiMarkalainen/whiteboard-planner/releases/latest";
/// The one for this computer; empty where there are no builds.
const FILE: &str = if cfg!(all(windows, target_arch = "x86_64")) {
    "whiteboard-planner-windows-x86_64.zip"
} else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    "whiteboard-planner-linux-x86_64.tar.gz"
} else {
    ""
};
const PROGRAM: &str = if cfg!(windows) {
    "whiteboard-planner.exe"
} else {
    "whiteboard-planner"
};
/// Far more than a release takes, to stop at if something is wrong.
const LARGEST: u64 = 200 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version([u32; 3]);

impl Version {
    pub fn current() -> Self {
        Self::parse(env!("CARGO_PKG_VERSION")).unwrap_or(Self([0; 3]))
    }

    /// Reads `1.2.3` or `v1.2.3`.
    fn parse(text: &str) -> Option<Self> {
        let text = text.strip_prefix('v').unwrap_or(text);
        let numbers: Result<Vec<u32>, _> = text.split('.').map(str::parse).collect();
        Some(Self(numbers.ok()?.try_into().ok()?))
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self([major, minor, patch]) = self;
        write!(f, "{major}.{minor}.{patch}")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: Version,
    url: String,
    size: u64,
    sha256: String,
}

/// Where the program is. Asked for at the start, because once the file has been
/// replaced the system no longer gives a useful answer.
pub fn program() -> Option<&'static Path> {
    static PROGRAM: OnceLock<Option<PathBuf>> = OnceLock::new();
    let find = || std::env::current_exe().and_then(|p| p.canonicalize()).ok();
    PROGRAM.get_or_init(find).as_deref()
}

fn get(url: &str, limit: Duration) -> Result<ureq::Body, String> {
    let request = ureq::get(url)
        .config()
        .https_only(true)
        .timeout_global(Some(limit))
        .build()
        .header("User-Agent", "whiteboard-planner");
    let response = request.call();
    let response = response.map_err(|e| format!("Couldn't reach GitHub: {e}"))?;
    Ok(response.into_body())
}

/// The latest release, if it is newer than `current`.
pub fn check(current: Version) -> Result<Option<Release>, String> {
    let mut body = get(LATEST, Duration::from_secs(20))?;
    let text = body.read_to_string();
    let text = text.map_err(|e| format!("Couldn't reach GitHub: {e}"))?;
    let latest = read_release(&text, FILE).ok_or("GitHub gave an answer I can't read")?;
    Ok(Some(latest).filter(|r| r.version > current))
}

fn read_release(json: &str, file: &str) -> Option<Release> {
    let release: serde_json::Value = serde_json::from_str(json).ok()?;
    let assets = release["assets"].as_array()?;
    let asset = assets.iter().find(|a| a["name"] == file)?;
    let url = asset["browser_download_url"].as_str()?;
    let sha256 = asset["digest"].as_str()?.strip_prefix("sha256:")?;
    let size = asset["size"].as_u64()?;
    let release = Release {
        version: Version::parse(release["tag_name"].as_str()?)?,
        url: url.to_owned(),
        size,
        sha256: sha256.to_lowercase(),
    };
    (url.starts_with(DOWNLOADS) && size <= LARGEST).then_some(release)
}

/// Downloads a release and puts it in place of `program`. The new version runs from the
/// next start on. `percent` is kept up to date on the way.
pub fn install(release: &Release, program: &Path, percent: &AtomicU64) -> Result<(), String> {
    let body = get(&release.url, Duration::from_secs(15 * 60))?;
    let mut reader = body.into_reader().take(release.size + 1);
    let mut data = vec![];
    let mut piece = vec![0; 64 << 10];
    loop {
        let count = reader.read(&mut piece);
        let count = count.map_err(|e| format!("The download stopped: {e}"))?;
        if count == 0 {
            break;
        }
        data.extend_from_slice(&piece[..count]);
        let done = data.len() as u64 * 100 / release.size.max(1);
        percent.store(done.min(100), Ordering::Relaxed);
    }
    let new = unpack(release, &data)?;
    replace(program, &new).map_err(|e| format!("Couldn't replace {}: {e}", program.display()))
}

/// The program inside a download, if that is exactly what was published.
fn unpack(release: &Release, data: &[u8]) -> Result<Vec<u8>, String> {
    let sum: String = Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if sum != release.sha256 {
        return Err("The download was damaged, so it wasn't used. Try again".into());
    }
    let found = match release.url.ends_with(".zip") {
        true => from_zip(data),
        false => from_tar(data),
    };
    let found = found.map_err(|e| format!("Couldn't unpack the download: {e}"))?;
    let found = found.filter(|p| !p.is_empty());
    found.ok_or_else(|| "The download has no program in it".into())
}

fn from_zip(data: &[u8]) -> std::io::Result<Option<Vec<u8>>> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(data))?;
    for i in 0..archive.len() {
        let file = archive.by_index(i)?;
        if file.is_file() && file.name()?.rsplit('/').next() == Some(PROGRAM) {
            let mut program = vec![];
            file.take(LARGEST).read_to_end(&mut program)?;
            return Ok(Some(program));
        }
    }
    Ok(None)
}

fn from_tar(data: &[u8]) -> std::io::Result<Option<Vec<u8>>> {
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(data));
    for file in archive.entries()? {
        let file = file?;
        let named = file.path()?.file_name().is_some_and(|n| n == PROGRAM);
        if named && file.header().entry_type().is_file() {
            let mut program = vec![];
            file.take(LARGEST).read_to_end(&mut program)?;
            return Ok(Some(program));
        }
    }
    Ok(None)
}

/// Where the old program waits to be deleted on Windows, which can move a running
/// program but not overwrite it.
fn old(program: &Path) -> PathBuf {
    program.with_extension("old")
}

fn replace(program: &Path, new: &[u8]) -> std::io::Result<()> {
    // Written beside the old one first, so there is a working program at every moment.
    let fresh = program.with_extension("new");
    let write = || {
        std::fs::write(&fresh, new)?;
        std::fs::set_permissions(&fresh, std::fs::metadata(program)?.permissions())?;
        if cfg!(windows) {
            let old = old(program);
            let _ = std::fs::remove_file(&old);
            std::fs::rename(program, &old)?;
            let moved = std::fs::rename(&fresh, program);
            if moved.is_err() {
                std::fs::rename(&old, program)?;
            }
            return moved;
        }
        std::fs::rename(&fresh, program)
    };
    let result = write();
    if result.is_err() {
        let _ = std::fs::remove_file(&fresh);
    }
    result
}

/// Deletes what an earlier update left behind.
pub fn clean_up() {
    if cfg!(windows)
        && let Some(program) = program()
    {
        let _ = std::fs::remove_file(old(program));
    }
}

/// `whiteboard-planner update`: the same from a terminal.
pub fn command() -> Result<String, String> {
    let program = program().ok_or("Couldn't find out where the program is")?;
    match check(Version::current())? {
        None => Ok(format!("{} is the latest version", Version::current())),
        Some(release) => {
            install(&release, program, &AtomicU64::new(0))?;
            Ok(format!("Updated to {}", release.version))
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::io::Write as _;

    pub fn release(version: [u32; 3]) -> Release {
        Release {
            version: Version(version),
            url: format!("{DOWNLOADS}v0/file.tar.gz"),
            size: 10,
            sha256: String::new(),
        }
    }

    #[test]
    fn versions_are_compared_by_number() {
        let v = |text| Version::parse(text).unwrap();
        assert!(v("v0.10.0") > v("0.9.9") && v("1.0.0") > v("0.99.0"));
        assert_eq!(v("v1.2.3").to_string(), "1.2.3");
        for bad in ["", "1.2", "1.2.3.4", "1.2.x", "v1.2.3-beta"] {
            assert_eq!(Version::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn only_our_own_downloads_are_accepted() {
        let json = |url: &str| {
            format!(
                r#"{{"tag_name": "v1.2.3", "assets": [{{"name": "other"}}, {{"name": "it",
                "size": 5, "digest": "sha256:ABC", "browser_download_url": "{url}"}}]}}"#
            )
        };
        let good = read_release(&json(&format!("{DOWNLOADS}v1.2.3/it")), "it").unwrap();
        assert_eq!((good.version, &*good.sha256), (Version([1, 2, 3]), "abc"));
        assert_eq!(read_release(&json("https://example.com/it"), "it"), None);
        assert_eq!(read_release(&json(DOWNLOADS), "missing"), None);
        assert_eq!(read_release("oops", "it"), None);
    }

    #[test]
    fn a_download_is_verified_unpacked_and_put_in_place() {
        let name = format!("folder/{PROGRAM}");
        let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(vec![], Default::default()));
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        for (name, text) in [("folder/README.md", "read me"), (&*name, "new program")] {
            let mut header = tar::Header::new_gnu();
            header.set_size(text.len() as u64);
            tar.append_data(&mut header, name, text.as_bytes()).unwrap();
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        let tar = tar.into_inner().unwrap().finish().unwrap();
        let zip = zip.finish().unwrap().into_inner();
        for (data, ending) in [(tar, "tar.gz"), (zip, "zip")] {
            let mut release = release([1, 0, 0]);
            release.url = format!("{DOWNLOADS}v1/file.{ending}");
            assert!(unpack(&release, &data).unwrap_err().contains("damaged"));
            release.sha256 = Sha256::digest(&data)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            assert_eq!(unpack(&release, &data).unwrap(), b"new program");
        }

        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join(PROGRAM);
        std::fs::write(&program, "old program").unwrap();
        replace(&program, b"new program").unwrap();
        assert_eq!(std::fs::read(&program).unwrap(), b"new program");
        assert!(!program.with_extension("new").exists());
        assert!(replace(&dir.path().join("missing"), b"x").is_err());
        assert!(!dir.path().join("missing.new").exists());
    }

    #[test]
    fn a_running_program_can_be_replaced() {
        let (original, args): (&str, &[&str]) = match cfg!(windows) {
            true => (r"C:\Windows\System32\PING.EXE", &["-n", "20", "127.0.0.1"]),
            false => ("/bin/sleep", &["20"]),
        };
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join(PROGRAM);
        std::fs::copy(original, &program).unwrap();
        let mut command = std::process::Command::new(&program);
        let command = command.args(args).stdout(std::process::Stdio::null());
        let mut running = command.spawn().unwrap();
        let replaced = replace(&program, b"new program");
        let still_running = running.try_wait().unwrap().is_none();
        running.kill().unwrap();
        running.wait().unwrap();
        replaced.unwrap();
        assert!(still_running);
        assert_eq!(std::fs::read(&program).unwrap(), b"new program");
    }
}
