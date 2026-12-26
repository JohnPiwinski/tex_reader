//! The file menu: a simple folder browser for Markdown files, and the
//! little bit of state that survives a restart (the last file opened).

use std::path::{Path, PathBuf};

/// One row of the file menu.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
}

/// File types the menu shows.
pub fn is_markdown(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .as_deref(),
        Some("md" | "markdown" | "mdown" | "mkd" | "txt")
    )
}

/// Folders first, then Markdown files, each alphabetical; hidden entries
/// skipped. Errors (no permission, gone) come back as Err.
pub fn list(dir: &Path) -> std::io::Result<Vec<Entry>> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir)? {
        let Ok(e) = e else { continue };
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let path = e.path();
        // Follow symlinks (Android's /sdcard is one).
        let is_dir = std::fs::metadata(&path).map(|m| m.is_dir()).unwrap_or(false);
        if is_dir || is_markdown(&path) {
            out.push(Entry { name, path, is_dir });
        }
    }
    out.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(out)
}

/// Where the menu opens the first time.
pub fn home_dir() -> PathBuf {
    #[cfg(target_os = "android")]
    {
        // Shared storage: what the tablet's own file manager shows.
        PathBuf::from("/storage/emulated/0")
    }
    #[cfg(target_os = "ios")]
    {
        // The app's Documents folder, which the Files app shows under
        // "On My iPhone/iPad > TeX Reader".
        let d = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default()
            .join("Documents");
        let _ = std::fs::create_dir_all(&d);
        d
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"))
    }
}

/// A folder the app may keep its own small files in.
fn state_dir() -> Option<PathBuf> {
    #[cfg(target_os = "android")]
    {
        crate::platform::internal_data_path()
    }
    #[cfg(target_os = "ios")]
    {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library"))
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
        Some(base.join("tex-reader"))
    }
}

/// The file opened last, if it still exists.
pub fn last_file() -> Option<PathBuf> {
    let p = PathBuf::from(std::fs::read_to_string(state_dir()?.join("last-file")).ok()?.trim());
    p.is_file().then_some(p)
}

pub fn remember_last_file(path: &Path) {
    if let Some(d) = state_dir() {
        let _ = std::fs::create_dir_all(&d);
        let _ = std::fs::write(d.join("last-file"), path.to_string_lossy().as_bytes());
    }
}

/// Read a Markdown file, replacing invalid UTF-8; returns (text, title).
pub fn read(path: &Path) -> std::io::Result<(String, String)> {
    let bytes = std::fs::read(path)?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let title = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok((text, title))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_folders_then_markdown_files() {
        let dir = std::env::temp_dir().join(format!("tex-reader-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Notes")).unwrap();
        std::fs::create_dir_all(dir.join(".hidden")).unwrap();
        for f in ["b.md", "A.markdown", "photo.jpg", "c.TXT"] {
            std::fs::write(dir.join(f), "# x").unwrap();
        }
        let names: Vec<_> = list(&dir).unwrap().into_iter().map(|e| e.name).collect();
        assert_eq!(names, ["Notes", "A.markdown", "b.md", "c.TXT"]);
        let (text, title) = read(&dir.join("b.md")).unwrap();
        assert_eq!((text.as_str(), title.as_str()), ("# x", "b"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
