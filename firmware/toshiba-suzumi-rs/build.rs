//! Build script. **No-op sur host** (tests/clippy/fmt sans `--features esp32`) :
//! n'appelle `embuild` que si la feature `esp32` est active (sinon la crate
//! `embuild` n'est même pas compilée, cf. Cargo.toml `[build-dependencies]`).
//!
//! Côté ESP32, fournit aussi `FW_BUILD` (`<hash git court>[-dirty]@<epoch UTC>`),
//! publié par le firmware sur `<base>/firmware` pour vérifier une OTA par MQTT.

#[cfg(feature = "esp32")]
fn main() {
    embuild::espidf::sysenv::output();

    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
    };
    let hash = git(&["rev-parse", "--short", "HEAD"]).unwrap_or_else(|| "nogit".into());
    let dirty = git(&["status", "--porcelain", "--untracked-files=no", "--", "."])
        .map(|s| if s.is_empty() { "" } else { "-dirty" })
        .unwrap_or("");
    let epoch = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    println!("cargo:rustc-env=FW_BUILD={hash}{dirty}@{epoch}");
}

#[cfg(not(feature = "esp32"))]
fn main() {}
