//! Settings > General > "Clear Cache": removes files the app downloads or
//! extracts and can always fetch again. Collections, environments, settings,
//! plugins, themes and the cloud collection copies are never touched.

use std::fs;
use std::path::{Path, PathBuf};

/// temp folder prefixes left behind by downloads that were interrupted
/// (each is suffixed with the pid of the process that made it)
const TEMP_PREFIXES: &[&str] = &[".rustrest-remote-agent-fetch-", "rustrest-plugin-gallery-"];
/// same, for update downloads, which live next to the executable
const UPDATE_PREFIX: &str = ".rustrest-update-";

/// remote agent binaries downloaded for SSH hosts, refetched on next connect
fn remote_agents_dir() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join(crate::APP_NAME)
        .join("remote_agents")
}

/// every path the cache consists of right now
fn cache_paths() -> Vec<PathBuf> {
    let mut paths = vec![remote_agents_dir()];
    // a folder ending in our own pid belongs to a download still running
    let own_suffix = format!("-{}", std::process::id());
    let mut leftovers = |dir: &Path, prefixes: &[&str]| {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if prefixes.iter().any(|p| name.starts_with(p)) && !name.contains(&own_suffix) {
                paths.push(entry.path());
            }
        }
    };
    leftovers(&std::env::temp_dir(), TEMP_PREFIXES);
    if let Some(install_dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
    {
        leftovers(&install_dir, &[UPDATE_PREFIX]);
    }
    paths.into_iter().filter(|p| p.exists()).collect()
}

fn size_of(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if !meta.is_dir() {
        return meta.len();
    }
    fs::read_dir(path)
        .map(|entries| entries.flatten().map(|e| size_of(&e.path())).sum())
        .unwrap_or(0)
}

/// Deletes the cache, returning how many bytes were freed. Paths that can't
/// be removed (e.g. a file in use) are skipped, the rest is still cleared.
pub fn clear() -> Result<u64, String> {
    let mut freed = 0;
    let mut failed = Vec::new();
    for path in cache_paths() {
        let size = size_of(&path);
        let result = if path.is_dir() {
            fs::remove_dir_all(&path)
        } else {
            fs::remove_file(&path)
        };
        match result {
            Ok(()) => freed += size,
            Err(e) => failed.push(format!("{}: {e}", path.display())),
        }
    }
    if failed.is_empty() || freed > 0 {
        Ok(freed)
    } else {
        Err(failed.join("; "))
    }
}

/// `1536` -> `"1.5 KB"`
pub fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut size = bytes as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit < UNITS.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{size:.1} {}", UNITS[unit])
    }
}
