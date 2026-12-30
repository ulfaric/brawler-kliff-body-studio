//! Cross-host Windows Steam detection & validation for Crimson Desert (App ID 3321460).
//! Zero hardcoded host-specific paths.

use std::fs;
use std::path::{Path, PathBuf};

#[cfg(windows)]
use winreg::{enums::*, RegKey};

const CRIMSON_DESERT_APP_ID: &str = "3321460";

/// Validates that `raw` points to a Crimson Desert installation directory (or its `0009` subfolder),
/// returning the normalized game root containing `0009/0.pamt` and `0009/0.paz`.
pub fn validate_game_dir(raw: &Path) -> Result<PathBuf, String> {
    if raw.as_os_str().is_empty() {
        return Err("Game directory path is empty.".into());
    }
    if !raw.exists() {
        return Err(format!("Directory does not exist: {}", raw.display()));
    }

    // Direct game root containing 0009/0.pamt
    let paz09 = raw.join("0009");
    if paz09.join("0.pamt").is_file() && paz09.join("0.paz").is_file() {
        return Ok(raw.to_path_buf());
    }

    // User selected the `0009` subfolder directly — normalize up to parent
    if raw.join("0.pamt").is_file() && raw.join("0.paz").is_file() {
        if let Some(parent) = raw.parent() {
            return Ok(parent.to_path_buf());
        }
    }

    Err(format!(
        "Could not find Crimson Desert archive files (0009/0.pamt and 0009/0.paz) under: {}",
        raw.display()
    ))
}

fn unescape_vdf_path(s: &str) -> String {
    s.replace("\\\\", "\\")
}

/// Extracts all `"path"` values from a Steam `libraryfolders.vdf` file.
pub fn parse_library_folders_vdf(content: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        let lower = trimmed.to_ascii_lowercase();
        if let Some(rest) = lower.strip_prefix("\"path\"") {
            let offset = trimmed.len() - rest.len();
            let orig_rest = trimmed[offset..].trim();
            if let Some(after_open) = orig_rest.strip_prefix('"') {
                if let Some(end_quote) = after_open.find('"') {
                    let raw = unescape_vdf_path(&after_open[..end_quote]);
                    if !raw.is_empty() {
                        out.push(PathBuf::from(raw));
                    }
                }
            }
        }
    }
    out
}

/// Extracts `"installdir"` from a Steam `appmanifest_<appid>.acf` file.
pub fn parse_appmanifest_installdir(content: &str) -> Option<String> {
    for line in content.lines() {
        let trimmed = line.trim();
        let lower = trimmed.to_ascii_lowercase();
        if let Some(rest) = lower.strip_prefix("\"installdir\"") {
            let offset = trimmed.len() - rest.len();
            let orig_rest = trimmed[offset..].trim();
            if let Some(after_open) = orig_rest.strip_prefix('"') {
                if let Some(end_quote) = after_open.find('"') {
                    let dir = orig_rest[1..1 + end_quote].trim();
                    if !dir.is_empty() {
                        return Some(dir.to_string());
                    }
                }
            }
        }
    }
    None
}

#[cfg(windows)]
fn get_steam_roots_from_registry() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok(key) = hkcu.open_subkey("Software\\Valve\\Steam") {
        if let Ok(p) = key.get_value::<String, _>("SteamPath") {
            let pb = PathBuf::from(p.replace('/', "\\"));
            if !roots.contains(&pb) {
                roots.push(pb);
            }
        }
    }
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    for sub in [
        "SOFTWARE\\WOW6432Node\\Valve\\Steam",
        "SOFTWARE\\Valve\\Steam",
    ] {
        if let Ok(key) = hklm.open_subkey(sub) {
            if let Ok(p) = key.get_value::<String, _>("InstallPath") {
                let pb = PathBuf::from(p.replace('/', "\\"));
                if !roots.contains(&pb) {
                    roots.push(pb);
                }
            }
        }
    }
    roots
}

#[cfg(not(windows))]
fn get_steam_roots_from_registry() -> Vec<PathBuf> {
    Vec::new()
}

/// Auto-detects the Crimson Desert installation directory on any Windows host.
pub fn detect_game_path() -> Option<PathBuf> {
    let mut libraries = Vec::new();

    for steam_root in get_steam_roots_from_registry() {
        if !libraries.contains(&steam_root) {
            libraries.push(steam_root.clone());
        }
        let vdf = steam_root.join("steamapps").join("libraryfolders.vdf");
        if let Ok(txt) = fs::read_to_string(&vdf) {
            for lib in parse_library_folders_vdf(&txt) {
                if !libraries.contains(&lib) {
                    libraries.push(lib);
                }
            }
        }
    }

    // Check Steam libraries via appmanifest_3321460.acf and standard folder name
    for lib in &libraries {
        let manifest = lib
            .join("steamapps")
            .join(format!("appmanifest_{CRIMSON_DESERT_APP_ID}.acf"));
        if let Ok(txt) = fs::read_to_string(&manifest) {
            if let Some(install_dir) = parse_appmanifest_installdir(&txt) {
                let candidate = lib.join("steamapps").join("common").join(install_dir);
                if let Ok(valid) = validate_game_dir(&candidate) {
                    return Some(valid);
                }
            }
        }
        let direct = lib.join("steamapps").join("common").join("Crimson Desert");
        if let Ok(valid) = validate_game_dir(&direct) {
            return Some(valid);
        }
    }

    // Fallback scan across drives C:..Z:
    #[cfg(windows)]
    {
        for drive in b'C'..=b'Z' {
            let root = format!("{}:\\", drive as char);
            let root_path = Path::new(&root);
            if !root_path.exists() {
                continue;
            }
            for rel in [
                "SteamLibrary\\steamapps\\common\\Crimson Desert",
                "Program Files (x86)\\Steam\\steamapps\\common\\Crimson Desert",
                "Program Files\\Steam\\steamapps\\common\\Crimson Desert",
                "Steam\\steamapps\\common\\Crimson Desert",
                "Games\\Crimson Desert",
            ] {
                let candidate = root_path.join(rel);
                if let Ok(valid) = validate_game_dir(&candidate) {
                    return Some(valid);
                }
            }
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_library_folders_vdf() {
        let sample = r#"
"libraryfolders"
{
    "0"
    {
        "path"		"C:\\Program Files (x86)\\Steam"
    }
    "1"
    {
        "path"		"D:\\Games\\SteamLib"
    }
}
"#;
        let libs = parse_library_folders_vdf(sample);
        assert_eq!(
            libs,
            vec![
                PathBuf::from(r"C:\Program Files (x86)\Steam"),
                PathBuf::from(r"D:\Games\SteamLib"),
            ]
        );
    }

    #[test]
    fn test_parse_appmanifest_installdir() {
        let acf = r#"
"AppState"
{
    "appid" "3321460"
    "installdir" "Crimson Desert"
}
"#;
        assert_eq!(
            parse_appmanifest_installdir(acf),
            Some("Crimson Desert".to_string())
        );
    }
}
