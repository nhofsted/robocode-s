// SPDX-License-Identifier: EPL-2.0

//! The Java runtime for Java robots: a pinned Eclipse Temurin JRE, downloaded on first
//! use and checked against its SHA-256 (design §6.1, O5).

use sha2::{Digest, Sha256};
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use crate::housekeeping::process_running;

/// The pinned release.
pub const RELEASE: &str = "jdk-25.0.5.1+2";

/// The pinned release's Java feature version (its `JAVA_VERSION`'s first number).
pub const FEATURE: u32 = 25;

/// What the pinned release's `release` file says it is (`IMPLEMENTOR_VERSION`).
pub fn pinned_implementor_version() -> String {
    format!("Temurin-{}", RELEASE.trim_start_matches("jdk-"))
}

/// Whether `java` is the pinned Temurin release (ADR 0025): its `release` file, next to
/// `bin/`, names Eclipse Adoptium and the pinned version. The rumble needs every robot to run
/// on the same JVM: another build of the same version (a distribution's OpenJDK) may compile
/// and round differently in ways that change battles.
pub fn check_pinned(java: &Path) -> Result<(), String> {
    let release = release_file(java)?;
    let value = |key: &str| release_value(&release, key);
    let implementor = value("IMPLEMENTOR").unwrap_or_default();
    let version = value("IMPLEMENTOR_VERSION").unwrap_or_default();
    let wanted = pinned_implementor_version();
    if implementor == "Eclipse Adoptium" && version == wanted {
        return Ok(());
    }
    let found = if version.is_empty() {
        value("JAVA_RUNTIME_VERSION").unwrap_or_else(|| "unknown".into())
    } else {
        version
    };
    Err(format!(
        "{} is {} {found}; the rumble runs robots on {wanted} (Eclipse Adoptium) only: leave \
         --java and $ROBOCODES_JAVA unset to use the pinned JRE",
        java.display(),
        if implementor.is_empty() {
            "a Java"
        } else {
            &implementor
        },
    ))
}

/// The `release` file of the Java runtime `java` is in (next to its `bin/`).
fn release_file(java: &Path) -> Result<String, String> {
    let resolved = fs::canonicalize(java).map_err(|e| format!("{}: {e}", java.display()))?;
    let home = resolved
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| format!("{}: not in a Java runtime's bin/", resolved.display()))?;
    fs::read_to_string(home.join("release"))
        .map_err(|e| format!("{}: no release file ({e})", home.display()))
}

/// A key's value in a `release` file (`KEY="value"`), without the quotes.
fn release_value(release: &str, key: &str) -> Option<String> {
    release.lines().find_map(|line| {
        line.strip_prefix(key)
            .and_then(|v| v.strip_prefix('='))
            .map(|v| v.trim().trim_matches('"').to_string())
    })
}

/// The Java feature version of the runtime `java` is in (25 for `JAVA_VERSION="25.0.5.1"`,
/// 8 for `"1.8.0_402"`), from its `release` file; `None` without one.
pub fn feature_version(java: &Path) -> Option<u32> {
    let version = release_value(&release_file(java).ok()?, "JAVA_VERSION")?;
    let mut parts = version.split(['.', '_', '-', '+']);
    match parts.next()?.parse().ok()? {
        1 => parts.next()?.parse().ok(),
        feature => Some(feature),
    }
}

/// One downloadable JRE package.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Package {
    pub file: &'static str,
    pub sha256: &'static str,
}

/// The package for the current platform, if Temurin provides one.
pub fn package() -> Option<Package> {
    let (file, sha256) = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => (
            "OpenJDK25U-jre_x64_linux_hotspot_25.0.5.1_2.tar.gz",
            "2edef9e4f81ec5ee426d023336d4cfbd7b4644e99884e7a73a6a867b70b17acf",
        ),
        ("linux", "aarch64") => (
            "OpenJDK25U-jre_aarch64_linux_hotspot_25.0.5.1_2.tar.gz",
            "c6161dcfb365024fbfbcda265343d562d6f821c78dd8e7aeaeaf294893f6ff8b",
        ),
        ("macos", "x86_64") => (
            "OpenJDK25U-jre_x64_mac_hotspot_25.0.5.1_2.tar.gz",
            "fac7e81bba96b45cfc3381dbc8bbca6ffd129e3e30aed70493245b61dde7d639",
        ),
        ("macos", "aarch64") => (
            "OpenJDK25U-jre_aarch64_mac_hotspot_25.0.5.1_2.tar.gz",
            "70adbb3ce5cf924c8b60dd84272fdd5fba6d021014aa0c1f5cf66a198bd270c5",
        ),
        ("windows", "x86_64") => (
            "OpenJDK25U-jre_x64_windows_hotspot_25.0.5.1_2.zip",
            "3260a1b9899f30ac80d737daafc053042c525249f52d066101fbf81d78d73f25",
        ),
        _ => return None,
    };
    Some(Package { file, sha256 })
}

fn url(package: &Package) -> String {
    format!(
        "https://github.com/adoptium/temurin25-binaries/releases/download/{}/{}",
        RELEASE.replace('+', "%2B"),
        package.file
    )
}

/// The `java` executable to run robots with: `$ROBOCODES_JAVA` if set, else the pinned
/// JRE in `data_dir`, downloaded first if needed.
pub fn java(data_dir: &Path) -> io::Result<PathBuf> {
    if let Some(java) = std::env::var_os("ROBOCODES_JAVA") {
        return Ok(PathBuf::from(java));
    }
    let package = package().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::Unsupported,
            "no pinned JRE for this platform; set ROBOCODES_JAVA",
        )
    })?;
    let dir = data_dir.join("jre").join(RELEASE);
    if let Some(java) = find_java(&dir) {
        return Ok(java);
    }
    // One download per process: the GUI lists robots and starts the rumble at the same time.
    static INSTALLING: Mutex<()> = Mutex::new(());
    let _installing = INSTALLING.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(java) = find_java(&dir) {
        return Ok(java);
    }
    let bytes = download(&url(&package))?;
    verify(&bytes, package.sha256)?;
    install(&dir, |staging| {
        if package.file.ends_with(".zip") {
            zip::ZipArchive::new(io::Cursor::new(bytes))
                .and_then(|mut z| z.extract(staging))
                .map_err(io::Error::other)
        } else {
            tar::Archive::new(flate2::read::GzDecoder::new(bytes.as_slice())).unpack(staging)
        }
    })
}

/// Unpacks a JRE into `dir` and returns its `java`. It is unpacked next to `dir`, in a folder
/// of this process's own, and renamed when complete. Another process may install the same JRE
/// meanwhile: then that one is used. A `dir` without a `java` (a damaged install) is replaced.
fn install(dir: &Path, unpack: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<PathBuf> {
    let partial = format!("{}.partial", dir.file_name().unwrap().to_string_lossy());
    let staging = dir.with_file_name(format!("{partial}-{}", std::process::id()));
    remove_stale_partials(dir.parent().unwrap(), &partial);
    let _ = fs::remove_dir_all(&staging);
    let installed = fs::create_dir_all(&staging)
        .and_then(|()| unpack(&staging))
        .and_then(|()| {
            if find_java(dir).is_none() && dir.exists() {
                fs::remove_dir_all(dir)?;
            }
            fs::rename(&staging, dir)
        });
    if installed.is_err() {
        let _ = fs::remove_dir_all(&staging);
    }
    match (find_java(dir), installed) {
        (Some(java), _) => Ok(java),
        (None, Err(e)) => Err(e),
        (None, Ok(())) => Err(io::Error::new(
            io::ErrorKind::NotFound,
            "no java in the downloaded JRE",
        )),
    }
}

/// Removes the folders `<partial>-<pid>` in `parent` that a killed process left behind.
fn remove_stale_partials(parent: &Path, partial: &str) {
    for entry in fs::read_dir(parent).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let pid = name
            .to_str()
            .and_then(|n| n.strip_prefix(partial)?.strip_prefix('-')?.parse().ok());
        if pid.is_some_and(|pid| !process_running(pid)) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

fn download(url: &str) -> io::Result<Vec<u8>> {
    let mut response = ureq::get(url).call().map_err(io::Error::other)?;
    let mut bytes = Vec::new();
    response
        .body_mut()
        .with_config()
        .limit(512 * 1024 * 1024)
        .reader()
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Fails unless the bytes have the expected SHA-256 (hex).
pub fn verify(bytes: &[u8], sha256: &str) -> io::Result<()> {
    let actual: String = Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if actual == sha256 {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("checksum mismatch: expected {sha256}, got {actual}"),
        ))
    }
}

/// The `java` executable inside an unpacked JRE (`<top>/bin/java` or, on macOS,
/// `<top>/Contents/Home/bin/java`).
fn find_java(dir: &Path) -> Option<PathBuf> {
    let exe = if cfg!(windows) { "java.exe" } else { "java" };
    for top in fs::read_dir(dir).ok()?.flatten() {
        for candidate in [
            top.path().join("bin").join(exe),
            top.path().join("Contents/Home/bin").join(exe),
        ] {
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fake Java runtime: `bin/java` and a `release` file with `lines`.
    fn fake_java(name: &str, lines: &str) -> PathBuf {
        let home =
            std::env::temp_dir().join(format!("robocode-s-jre-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        fs::create_dir_all(home.join("bin")).unwrap();
        fs::write(home.join("bin").join("java"), "").unwrap();
        fs::write(home.join("release"), lines).unwrap();
        home.join("bin").join("java")
    }

    #[test]
    fn only_the_pinned_temurin_is_accepted() {
        let pinned = fake_java(
            "pinned",
            &format!(
                "IMPLEMENTOR=\"Eclipse Adoptium\"\nIMPLEMENTOR_VERSION=\"{}\"\n",
                pinned_implementor_version()
            ),
        );
        assert_eq!(pinned_implementor_version(), "Temurin-25.0.5.1+2");
        assert_eq!(check_pinned(&pinned), Ok(()));
        // The same version of another build (a distribution's OpenJDK).
        let ubuntu = fake_java(
            "ubuntu",
            "IMPLEMENTOR=\"Ubuntu\"\nJAVA_RUNTIME_VERSION=\"25.0.5.1+2-1-26.04.1-Ubuntu\"\n",
        );
        let why = check_pinned(&ubuntu).unwrap_err();
        assert!(
            why.contains("Ubuntu 25.0.5.1+2-1-26.04.1-Ubuntu")
                && why.contains("Temurin-25.0.5.1+2"),
            "{why}"
        );
        // Another Temurin release.
        let older = fake_java(
            "older",
            "IMPLEMENTOR=\"Eclipse Adoptium\"\nIMPLEMENTOR_VERSION=\"Temurin-21.0.12.1+1\"\n",
        );
        assert!(check_pinned(&older).is_err());
        assert!(check_pinned(Path::new("/no/such/java")).is_err());
    }

    #[test]
    fn feature_versions_come_from_the_release_file() {
        assert!(RELEASE.starts_with(&format!("jdk-{FEATURE}.")));
        for (version, feature) in [
            ("25.0.5.1", Some(25)),
            ("21.0.12.1", Some(21)),
            ("24", Some(24)),
            ("1.8.0_402", Some(8)),
            ("x", None),
        ] {
            let java = fake_java(
                &format!("feature-{version}"),
                &format!("JAVA_VERSION=\"{version}\"\n"),
            );
            assert_eq!(feature_version(&java), feature, "{version}");
        }
        assert_eq!(feature_version(Path::new("/no/such/java")), None);
    }

    /// Unpacks a fake JRE whose `java` has `content`.
    fn unpack_fake(staging: &Path, content: &str) -> io::Result<()> {
        let bin = staging.join("jdk-jre").join("bin");
        fs::create_dir_all(&bin)?;
        fs::write(
            bin.join(if cfg!(windows) { "java.exe" } else { "java" }),
            content,
        )
    }

    #[test]
    fn installing_copes_with_what_is_there() {
        let parent =
            std::env::temp_dir().join(format!("robocode-s-jre-install-{}", std::process::id()));
        let _ = fs::remove_dir_all(&parent);
        let dir = parent.join("jdk-25");
        let read = |java: PathBuf| fs::read_to_string(java).unwrap();
        // A damaged install (no java) is replaced.
        fs::create_dir_all(dir.join("jdk-jre").join("lib")).unwrap();
        let java = install(&dir, |s| unpack_fake(s, "first")).unwrap();
        assert_eq!(read(java), "first");
        assert!(!dir.join("jdk-jre").join("lib").exists());
        // Another process installs it while this one unpacks: that one stays.
        fs::remove_dir_all(&dir).unwrap();
        let java = install(&dir, |s| {
            unpack_fake(&dir, "theirs")?;
            unpack_fake(s, "ours")
        })
        .unwrap();
        assert_eq!(read(java), "theirs");
        // A failed unpack says why, and nothing partial stays behind.
        fs::remove_dir_all(&dir).unwrap();
        let e = install(&dir, |_| Err(io::Error::other("disk full"))).unwrap_err();
        assert_eq!(e.to_string(), "disk full");
        assert_eq!(fs::read_dir(&parent).unwrap().count(), 0);
        fs::remove_dir_all(&parent).unwrap();
    }

    #[test]
    fn verify_checks_sha256() {
        // SHA-256 of "abc".
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(verify(b"abc", abc).is_ok());
        assert!(verify(b"abd", abc).is_err());
    }

    #[test]
    fn this_platform_has_a_pinned_package() {
        let p = package().expect("CI platforms have a pinned JRE");
        assert_eq!(p.sha256.len(), 64);
        assert!(url(&p).contains("jdk-25.0.5.1%2B2"));
    }

    /// Downloads the real JRE; only with ROBOCODES_TEST_DOWNLOAD set (about 50 MB).
    #[test]
    fn downloads_and_unpacks_the_jre() {
        if std::env::var_os("ROBOCODES_TEST_DOWNLOAD").is_none() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("robocodes-jre-test-{}", std::process::id()));
        let java = java(&dir).unwrap();
        let output = std::process::Command::new(&java)
            .arg("-version")
            .output()
            .unwrap();
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("25.0.5"),
            "{output:?}"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
