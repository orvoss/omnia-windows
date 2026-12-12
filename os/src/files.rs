//! Private folders for files omnia hands to other apps (a message's file opened with its app, shown in Quick Look or
//! the share sheet, a notification's picture).
//!
//! Never the shared temporary folder (`/tmp`): anyone on the machine can make `/tmp/omnia-open` first, or a link by
//! that name, and read or swap what omnia writes there. These live in the user's own cache folder
//! (`~/.cache/omnia/tmp` on Linux, `~/Library/Caches/omnia/tmp` on macOS, `%LOCALAPPDATA%\omnia\tmp` on Windows), made
//! readable only by the user (`0700` on Unix) and checked to be a real folder they own, not a link.
//!
//! Each file gets its own new folder ([`unique_subdir`]), so two previews open at once don't remove each other's
//! files; only entries older than [`STALE_AFTER`] are cleaned up ([`prune_stale`]).

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// How long a file handed to another app is kept: long enough for it to be read (or still be open in it).
pub const STALE_AFTER: Duration = Duration::from_secs(60 * 60);

/// The private folder `name` under the user's cache folder, made if it's missing.
pub fn private_dir(name: &str) -> io::Result<PathBuf> {
    let base = dirs::cache_dir().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no cache folder"))?;
    private_dir_in(&base.join("omnia").join("tmp"), name)
}

/// The private folder `name` in `base` (made, with any missing parents, readable only by the user), after checking
/// it's a real folder of the user's.
pub fn private_dir_in(base: &Path, name: &str) -> io::Result<PathBuf> {
    let dir = base.join(name);
    make_private_dir(&dir, true)?;
    check_private_dir(&dir)?;
    Ok(dir)
}

fn make_private_dir(dir: &Path, recursive: bool) -> io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(recursive);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir)
}

/// Refuses a link or a folder someone else owns, and makes an existing folder of the user's private.
fn check_private_dir(dir: &Path) -> io::Result<()> {
    let meta = std::fs::symlink_metadata(dir)?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(io::Error::other(format!("{} isn't a folder", dir.display())));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        // SAFETY: plain syscall with no arguments.
        if meta.uid() != unsafe { libc::geteuid() } {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, format!("{} belongs to another user", dir.display())));
        }
        if meta.mode() & 0o077 != 0 {
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
        }
    }
    Ok(())
}

static SEQ: AtomicU64 = AtomicU64::new(0);

/// A name no other call (in this or another omnia) has used: the process, the time and a counter.
pub fn unique_name() -> String {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    format!("{}-{nanos:x}-{}", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed))
}

/// A new, empty private folder in `root` for one file.
pub fn unique_subdir(root: &Path) -> io::Result<PathBuf> {
    loop {
        let dir = root.join(unique_name());
        match make_private_dir(&dir, false) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
}

/// Removes what's in `root` and was last changed more than `max_age` ago (files still open elsewhere stay, where the
/// system won't let them go). Links are removed, never followed.
pub fn prune_stale(root: &Path, max_age: Duration) {
    let Ok(entries) = std::fs::read_dir(root) else { return };
    let now = SystemTime::now();
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else { continue };
        let modified = meta.modified().unwrap_or(UNIX_EPOCH);
        if now.duration_since(modified).unwrap_or_default() < max_age {
            continue;
        }
        let _ = if meta.is_dir() { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_base() -> PathBuf {
        std::env::temp_dir().join(format!("omnia-private-test-{}", unique_name()))
    }

    #[test]
    fn private_dirs_are_made_private() {
        let base = temp_base();
        let dir = private_dir_in(&base, "open").unwrap();
        assert!(dir.is_dir());
        // Made again: the same folder.
        assert_eq!(private_dir_in(&base, "open").unwrap(), dir);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
            // An existing one that's open to others is closed.
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o777)).unwrap();
            private_dir_in(&base, "open").unwrap();
            assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
            let sub = unique_subdir(&dir).unwrap();
            assert_eq!(std::fs::metadata(&sub).unwrap().permissions().mode() & 0o777, 0o700);
        }
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_link_in_its_place_is_refused() {
        let base = temp_base();
        let elsewhere = base.join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::os::unix::fs::symlink(&elsewhere, base.join("open")).unwrap();
        assert!(private_dir_in(&base, "open").is_err());
        // A file in its place too.
        std::fs::write(base.join("toast"), b"x").unwrap();
        assert!(private_dir_in(&base, "toast").is_err());
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn opens_keep_each_others_files_and_only_stale_ones_go() {
        let base = temp_base();
        let root = private_dir_in(&base, "open").unwrap();
        let first = unique_subdir(&root).unwrap();
        let second = unique_subdir(&root).unwrap();
        assert_ne!(first, second);
        std::fs::write(first.join("a.pdf"), b"a").unwrap();
        std::fs::write(second.join("a.pdf"), b"b").unwrap();

        // Nothing is stale yet: both previews keep their files.
        prune_stale(&root, STALE_AFTER);
        assert_eq!(std::fs::read(first.join("a.pdf")).unwrap(), b"a");
        assert_eq!(std::fs::read(second.join("a.pdf")).unwrap(), b"b");

        // Old enough: removed, along with stray files.
        std::thread::sleep(Duration::from_millis(30));
        std::fs::write(root.join("stray"), b"x").unwrap();
        std::thread::sleep(Duration::from_millis(30));
        let third = unique_subdir(&root).unwrap();
        prune_stale(&root, Duration::from_millis(20));
        assert!(!first.exists() && !second.exists() && !root.join("stray").exists());
        assert!(third.exists());
        std::fs::remove_dir_all(&base).unwrap();
    }
}
