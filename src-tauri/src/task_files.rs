use cap_std::ambient_authority;
use cap_std::fs::{Dir, OpenOptions};
use serde::Serialize;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use uuid::Uuid;

const MAX_TEXT_BYTES: usize = 8_192;
const MAX_ENTRIES: usize = 64;

pub struct Folder {
    dir: Dir,
}

#[derive(Serialize)]
pub struct Listing {
    entries: Vec<Entry>,
    truncated: bool,
}

#[derive(Serialize)]
struct Entry {
    name: String,
    directory: bool,
}

impl Folder {
    pub fn open(user_selected: &Path) -> io::Result<Self> {
        let dir = Dir::open_ambient_dir(user_selected, ambient_authority())?;
        Ok(Self { dir })
    }

    pub fn list(&self, path: &str) -> io::Result<Listing> {
        let path = if path.is_empty() {
            PathBuf::from(".")
        } else {
            relative_path(path)?
        };
        let mut entries = Vec::new();
        for (index, entry) in self.dir.read_dir(path)?.enumerate() {
            if index >= MAX_ENTRIES {
                return Ok(Listing {
                    entries,
                    truncated: true,
                });
            }
            let entry = entry?;
            let kind = entry.file_type()?;
            if let Ok(name) = entry.file_name().into_string() {
                if (kind.is_dir() || kind.is_file()) && relative_path(&name).is_ok() {
                    entries.push(Entry {
                        name,
                        directory: kind.is_dir(),
                    });
                }
            }
        }
        entries.sort_by(|left, right| left.name.cmp(&right.name));
        Ok(Listing {
            entries,
            truncated: false,
        })
    }

    pub fn read(&self, path: &str) -> io::Result<String> {
        read_text(&self.dir, &relative_path(path)?)
    }

    pub fn write(
        &self,
        path: &str,
        text: &str,
        replace: bool,
        allowed: &dyn Fn() -> bool,
    ) -> io::Result<bool> {
        if text.len() > MAX_TEXT_BYTES {
            return Err(invalid("The document exceeds the 8 KiB text limit."));
        }
        let target = relative_path(path)?;
        let name = target
            .file_name()
            .ok_or_else(|| invalid("Provide a file name."))?;
        let parent = target
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let directory = self.dir.open_dir(parent)?;
        if replace && !directory.symlink_metadata(name)?.is_file() {
            return Err(invalid("Only an existing regular file can be replaced."));
        }
        let temporary = format!(".lynn-{}.tmp", Uuid::new_v4());
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use cap_std::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = directory.open_with(&temporary, &options)?;
        let result = (|| {
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
            drop(file);
            if !allowed() {
                return Err(io::Error::new(
                    io::ErrorKind::Interrupted,
                    "Folder access ended.",
                ));
            }
            if replace {
                directory.rename(&temporary, &directory, name)?;
            } else {
                directory.hard_link(&temporary, &directory, name)?;
            }
            // The rename or link happened. A failed observation must not be retried as a failed write.
            Ok(read_text(&directory, Path::new(name)).is_ok_and(|written| written == text))
        })();
        let _ = directory.remove_file(temporary);
        result
    }
}

fn relative_path(text: &str) -> io::Result<PathBuf> {
    if text.len() > 1_024
        || text.split('/').any(|part| {
            part.is_empty()
                || matches!(part, "." | "..")
                || part.ends_with(['.', ' '])
                || windows_device_name(part)
                || part.chars().any(|character| {
                    character.is_control()
                        || matches!(character, '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
                })
        })
    {
        return Err(invalid("Use a relative path inside the selected folder."));
    }
    let path = PathBuf::from(text);
    if path
        .components()
        .any(|part| !matches!(part, std::path::Component::Normal(_)))
    {
        return Err(invalid("Use a relative path inside the selected folder."));
    }
    Ok(path)
}

fn windows_device_name(part: &str) -> bool {
    if !cfg!(windows) {
        return false;
    }
    let name = part
        .split('.')
        .next()
        .unwrap_or(part)
        .trim_end()
        .to_ascii_uppercase();
    matches!(
        name.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].into_iter().any(|prefix| {
        name.strip_prefix(prefix).is_some_and(|suffix| {
            matches!(
                suffix,
                "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    })
}

fn read_text(directory: &Dir, path: &Path) -> io::Result<String> {
    if !directory.symlink_metadata(path)?.is_file() {
        return Err(invalid("Choose a regular text file."));
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use cap_std::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
    }
    let file = directory.open_with(path, &options)?;
    if !file.metadata()?.is_file() {
        return Err(invalid("Choose a regular text file."));
    }
    let mut bytes = Vec::new();
    file.take(MAX_TEXT_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_TEXT_BYTES {
        return Err(invalid("The document exceeds the 8 KiB text limit."));
    }
    String::from_utf8(bytes).map_err(|_| invalid("Lynn can read UTF-8 text files."))
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn writes_and_verifies_documents_without_clobbering() {
        let root = tempfile::tempdir().unwrap();
        let folder = Folder::open(root.path()).unwrap();
        fs::create_dir(root.path().join("notes")).unwrap();
        assert!(folder
            .write("notes/today.md", "first", false, &|| true)
            .unwrap());
        assert!(folder
            .write("notes/today.md", "second", false, &|| true)
            .is_err());
        assert_eq!(folder.read("notes/today.md").unwrap(), "first");
        assert!(folder
            .write("notes/today.md", "second", true, &|| true)
            .unwrap());
        assert_eq!(folder.read("notes/today.md").unwrap(), "second");
        assert_eq!(folder.list("notes").unwrap().entries[0].name, "today.md");
        assert!(folder
            .write("notes/stopped.md", "stopped", false, &|| false)
            .is_err());
        assert_eq!(folder.list("notes").unwrap().entries.len(), 1);
        assert!(folder.read("../outside").is_err());
        assert!(folder
            .write("C:/notes/file", "outside", false, &|| true)
            .is_err());
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_files_and_parent_directories_cannot_escape_the_folder() {
        use std::os::unix::fs::symlink;

        let selected = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let protected = outside.path().join("private");
        fs::write(&protected, "private").unwrap();
        symlink(&protected, selected.path().join("private")).unwrap();
        symlink(outside.path(), selected.path().join("outside")).unwrap();
        let folder = Folder::open(selected.path()).unwrap();
        assert!(folder.read("private").is_err());
        assert!(folder.read("outside/private").is_err());
        assert!(folder.list("outside").is_err());
        assert!(folder
            .write("outside/private", "updated", true, &|| true)
            .is_err());
        assert!(folder
            .write("outside/new", "updated", false, &|| true)
            .is_err());
        assert_eq!(fs::read_to_string(protected).unwrap(), "private");
        assert!(!outside.path().join("new").exists());
    }
}
