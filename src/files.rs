//! Is a file safe to run or read as root: can nobody but root change it, or swap a folder above it?

use std::fs;
use std::io::Write;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;

pub fn only_root_changes(path: &Path) -> Result<(), String> {
    let real = path.canonicalize().map_err(|e| format!("{}: {e}", path.display()))?;
    for start in [path, real.as_path()] {
        for part in start.ancestors() {
            let about = fs::symlink_metadata(part).map_err(|e| format!("{}: {e}", part.display()))?;
            // A link's own mode is always 777 and means nothing.
            let open = !about.file_type().is_symlink() && about.mode() & 0o022 != 0;
            if about.uid() != 0 || open {
                return Err(format!("{}: someone other than root can change it", part.display()));
            }
        }
    }
    Ok(())
}

/// Written next to it first and then moved over it, so that it is never half there. Only root can read it.
pub fn replace(path: &Path, text: &str) -> Result<(), String> {
    let new = path.with_extension("new");
    let write = || -> std::io::Result<()> {
        let _ = fs::remove_file(&new);
        let mut file = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&new)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        fs::rename(&new, path)
    };
    write().map_err(|e| format!("{}: {e}", path.display()))
}
