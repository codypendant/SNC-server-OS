//! Where AUDIT NAME writes: the directory --audit-dir named at start, and nothing outside it (AFR-S-2,
//! docs/LISTENER_EXPOSURE.md).

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

/// Held open, so renaming the path later does not move it.
pub struct AuditDir(File);

impl AuditDir {
    pub fn open(path: &Path, data_dir: Option<&Path>, links: Option<&Path>) -> Result<AuditDir, String> {
        let shown = path.display();
        // "/." opens nothing but a directory.
        let dir = AuditDir(
            File::open(path.join(".")).map_err(|e| format!("snc_server: --audit-dir {shown}: {}", reason(&e)))?,
        );
        if let Some(data) = data_dir
            && dir.within(data)
        {
            return Err(format!(
                "snc_server: --audit-dir {shown} is the data directory {} or inside it: AUDIT NAME could replace the \
                 node's own files",
                data.display()
            ));
        }
        if let Some(links) = links {
            // Where a link leads, if it is one.
            let real = fs::canonicalize(links).unwrap_or_else(|_| links.into());
            let parent = real.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
            let is = |p: &Path| fs::metadata(p).ok().map(|m| (m.dev(), m.ino()));
            if is(parent).is_some_and(|p| Some(p) == is(&dir.path())) {
                return Err(format!(
                    "snc_server: --audit-dir {shown} holds --links-generation-file {}: AUDIT NAME could replace it",
                    links.display()
                ));
            }
        }
        Ok(dir)
    }

    /// The directory itself, wherever it is now.
    fn path(&self) -> PathBuf {
        format!("/proc/self/fd/{}", self.0.as_raw_fd()).into()
    }

    /// Compared by device and inode on the way up, so no link, mount or odd spelling hides it. A directory that does
    /// not exist yet cannot contain this one.
    fn within(&self, data: &Path) -> bool {
        let is = |p: &Path| fs::metadata(p).map(|m| (m.dev(), m.ino()));
        let Ok(data) = is(data) else { return false };
        let mut at = self.path();
        let mut below = None;
        while let Ok(here) = is(&at) {
            if here == data {
                return true;
            }
            if below == Some(here) {
                break; // the root is its own parent
            }
            below = Some(here);
            at.push("..");
        }
        false
    }

    /// Replaces the file `name`, never what a link of that name points at: a new file is renamed over it.
    pub fn write(&self, name: &str, text: &str) -> Result<(), String> {
        let (dir, to) = (self.path(), self.path().join(name));
        if fs::symlink_metadata(&to).is_ok_and(|m| !m.is_file()) {
            return Err(format!("NO cannot write {name}: not a regular file"));
        }
        let put = || {
            // Its name cannot be guessed and taken in advance, nor given to AUDIT.
            let mut r = [0; 8];
            File::open("/dev/urandom")?.read_exact(&mut r)?;
            let tmp = dir.join(format!(".audit-{:016x}", u64::from_ne_bytes(r)));
            let mut f = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
            let done = f.write_all(text.as_bytes()).and_then(|_| fs::rename(&tmp, &to));
            if done.is_err() {
                let _ = fs::remove_file(&tmp);
            }
            done
        };
        put().map_err(|e| format!("NO cannot write {name}: {}", reason(&e)))
    }
}

/// 1 to 128 of A-Z a-z 0-9 . _ - and no leading '.', so never a path.
pub fn name_ok(name: &str) -> bool {
    (1..=128).contains(&name.len())
        && !name.starts_with('.')
        && name.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'))
}

/// strerror's words.
fn reason(e: &io::Error) -> String {
    let s = e.to_string();
    s.split_once(" (os error").map_or(s.as_str(), |(why, _)| why).to_string()
}
