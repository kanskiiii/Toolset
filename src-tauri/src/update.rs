//! Updates. Each release has a small file with its version and the SHA-256 of its installer.
//! It is only read when the window opens, and nothing is installed until the user presses the button.
use crate::geo::{Problem, get};
use serde::Deserialize;
use std::fs::{self, OpenOptions};
use std::io::Read;
use std::os::windows::{fs::OpenOptionsExt, process::CommandExt};
use std::path::Path;
use std::process::Command;
use windows::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};

const RELEASES: &str = "https://github.com/kanskiiii/Toolset/releases";
const INSTALLER: &str = "Ultimate-Toolset-setup.exe";
const SHARE_READ: u32 = 1;

#[derive(Deserialize)]
pub struct Latest {
    pub version: String,
    sha256: String,
}

/// The newest version, if it is newer than this one. Copies that weren't installed can't be updated in place.
pub fn find(home: &Path) -> Result<Option<Latest>, String> {
    if !home.join("uninstall.exe").exists() {
        return Ok(None);
    }
    let text = match fetch("latest/download/update.json") {
        Ok(text) => text,
        Err(Problem::Missing) => return Ok(None),
        Err(Problem::Other(e)) => return Err(e),
    };
    let latest: Latest = serde_json::from_slice(&text).map_err(|_| "The update file on GitHub can't be read")?;
    // The version becomes part of an address, so it has to be three plain numbers.
    let theirs = numbers(&latest.version).ok_or("The update file on GitHub has no proper version")?;
    Ok((Some(theirs) > numbers(env!("CARGO_PKG_VERSION"))).then_some(latest))
}

/// Downloads the installer, checks it and starts it over this copy. The app has to close right after.
/// `ready` runs just before that, as the installer ends an app that is still busy closing.
pub fn install(home: &Path, latest: &Latest, ready: impl FnOnce()) -> Result<(), String> {
    let body = fetch(&format!("download/v{}/{INSTALLER}", latest.version)).map_err(|p| match p {
        Problem::Missing => "The new installer isn't on GitHub yet. Try again in a few minutes".into(),
        Problem::Other(e) => e,
    })?;
    if !sha256(&body)?.eq_ignore_ascii_case(&latest.sha256) {
        return Err("The download doesn't match its checksum, so it was not installed".into());
    }
    let failed = |e: std::io::Error| format!("The update could not be started: {e}");
    let file = home.join("data").join("update.exe");
    fs::write(&file, &body).map_err(failed)?;
    // The installer runs as administrator, so from here on nobody may change the file, and it has to be the one that was checked.
    let mut held = OpenOptions::new().read(true).share_mode(SHARE_READ).open(&file).map_err(failed)?;
    let mut written = Vec::with_capacity(body.len());
    held.read_to_end(&mut written).map_err(failed)?;
    if written != body {
        return Err("Something changed the download, so it was not installed".into());
    }
    ready();
    // /P shows only its progress, /UPDATE makes hooks.nsh open the app again. /D has to be last and without quotes.
    Command::new(&file).args(["/P", "/UPDATE"]).raw_arg(format!("/D={}", home.display())).spawn().map_err(failed)?;
    Ok(())
}

/// The installer that brought this version is no longer needed.
pub fn tidy(data: &Path) {
    let _ = fs::remove_file(data.join("update.exe"));
}

fn fetch(path: &str) -> Result<Vec<u8>, Problem> {
    // Test copies can read a folder instead of GitHub.
    #[cfg(debug_assertions)]
    if let Some(dir) = std::env::var_os("TOOLSET_UPDATES") {
        return fs::read(Path::new(&dir).join(path)).map_err(|_| Problem::Missing);
    }
    let mut body = vec![];
    get(&format!("{RELEASES}/{path}"))?.0.read_to_end(&mut body).map_err(|e| Problem::Other(format!("The download did not work: {e}")))?;
    Ok(body)
}

fn numbers(version: &str) -> Option<[u32; 3]> {
    let parts: Option<Vec<u32>> = version.split('.').map(|p| p.bytes().all(|b| b.is_ascii_digit()).then(|| p.parse().ok())?).collect();
    parts?.try_into().ok()
}

fn sha256(data: &[u8]) -> Result<String, String> {
    let mut hash = [0u8; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut hash) }.ok().map_err(|e| format!("Windows could not check the download: {e}"))?;
    Ok(hash.iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_compared_as_numbers() {
        assert!(numbers("0.10.0") > numbers("0.9.9") && numbers("1.0.0") > numbers("0.99.0"));
        assert_eq!(numbers(env!("CARGO_PKG_VERSION")).map(|n| n.len()), Some(3));
        for bad in ["", "1", "1.2", "1.2.3.4", "1.2.x", "1..2", "+1.2.3", "1.2.3/../../evil", "99999999999.0.0"] {
            assert_eq!(numbers(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_checksum_is_the_usual_one() {
        assert_eq!(sha256(b"abc").unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    #[ignore = "downloads the first release from GitHub"]
    fn live() {
        let body = fetch("download/v0.1.0/Ultimate-Toolset-setup.exe").ok().unwrap();
        assert_eq!(sha256(&body).unwrap(), "b618b3e89abf53f11ceeab0cd38a1cacc52b985d3128df938295ac5d867798ad");
        assert!(matches!(fetch("download/v0.1.0/update.json"), Err(Problem::Missing)));
    }
}
