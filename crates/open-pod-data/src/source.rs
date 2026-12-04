// SPDX-License-Identifier: GPL-3.0-or-later
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// A tree of game assets addressed by `/`-separated paths relative to `DATA`. The game also writes
/// a few files there.
pub trait AssetSource {
    /// Reads a whole file.
    fn read(&self, path: &str) -> io::Result<Vec<u8>>;

    /// Lists the file names (not paths) directly inside a directory, sorted.
    fn list(&self, dir: &str) -> io::Result<Vec<String>>;

    /// Deletes a file. Sources that cannot write refuse.
    fn remove(&self, path: &str) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            format!("`{path}`: this source does not write"),
        ))
    }

    /// Writes a whole file, creating its folders. Sources that cannot write refuse.
    fn write(&self, path: &str, _bytes: &[u8]) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            format!("`{path}`: this source does not write"),
        ))
    }
}

/// An asset source backed by a directory on disk.
///
/// Path components are matched case-insensitively, so `binary/voitures/alien.bv3` finds
/// `BINARY/VOITURES/ALIEN.BV3`.
#[derive(Clone, Debug)]
pub struct DirSource {
    root: PathBuf,
}

impl DirSource {
    /// Serves the files below `root` (the game's `DATA` directory).
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// The directory being served.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The file a path names, found whatever its case.
    pub fn resolve(&self, path: &str) -> io::Result<PathBuf> {
        let mut current = self.root.clone();
        for component in path.split('/').filter(|c| !c.is_empty()) {
            let exact = current.join(component);
            current = if exact.exists() {
                exact
            } else {
                find_case_insensitive(&current, component)?
            };
        }
        Ok(current)
    }
}

fn find_case_insensitive(dir: &Path, name: &str) -> io::Result<PathBuf> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry
            .file_name()
            .to_string_lossy()
            .eq_ignore_ascii_case(name)
        {
            return Ok(entry.path());
        }
    }
    Err(io::Error::new(
        io::ErrorKind::NotFound,
        format!("`{name}` not found in {}", dir.display()),
    ))
}

impl AssetSource for DirSource {
    fn read(&self, path: &str) -> io::Result<Vec<u8>> {
        fs::read(self.resolve(path)?)
    }

    /// Existing folders and files are found whatever their case; missing ones are created as
    /// named.
    fn write(&self, path: &str, bytes: &[u8]) -> io::Result<()> {
        let mut current = self.root.clone();
        let components: Vec<&str> = path.split('/').filter(|c| !c.is_empty()).collect();
        for (k, component) in components.iter().enumerate() {
            current = match find_case_insensitive(&current, component) {
                Ok(found) => found,
                Err(_) => current.join(component),
            };
            if k + 1 < components.len() && !current.exists() {
                fs::create_dir(&current)?;
            }
        }
        fs::write(current, bytes)
    }

    fn remove(&self, path: &str) -> io::Result<()> {
        fs::remove_file(self.resolve(path)?)
    }

    fn list(&self, dir: &str) -> io::Result<Vec<String>> {
        let mut names = Vec::new();
        for entry in fs::read_dir(self.resolve(dir)?)? {
            let entry = entry?;
            if entry.file_type()?.is_file() {
                names.push(entry.file_name().to_string_lossy().into_owned());
            }
        }
        names.sort();
        Ok(names)
    }
}

/// An in-memory asset source, mainly for tests.
#[derive(Clone, Debug, Default)]
pub struct MemorySource {
    files: BTreeMap<String, Vec<u8>>,
}

impl MemorySource {
    /// Creates an empty source.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds (or replaces) a file. Paths are stored upper-case, like on the CD.
    pub fn insert(&mut self, path: &str, bytes: Vec<u8>) {
        self.files.insert(normalize(path), bytes);
    }
}

fn normalize(path: &str) -> String {
    path.trim_matches('/').to_ascii_uppercase()
}

fn not_found(path: &str) -> io::Error {
    io::Error::new(io::ErrorKind::NotFound, format!("`{path}` not found"))
}

impl AssetSource for MemorySource {
    fn read(&self, path: &str) -> io::Result<Vec<u8>> {
        self.files
            .get(&normalize(path))
            .cloned()
            .ok_or_else(|| not_found(path))
    }

    fn list(&self, dir: &str) -> io::Result<Vec<String>> {
        let prefix = format!("{}/", normalize(dir));
        let names: Vec<String> = self
            .files
            .keys()
            .filter_map(|p| p.strip_prefix(&prefix))
            .filter(|rest| !rest.contains('/'))
            .map(str::to_owned)
            .collect();
        if names.is_empty() {
            Err(not_found(dir))
        } else {
            Ok(names)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dir_source_writes_into_existing_folders_whatever_their_case() {
        let root = std::env::temp_dir().join(format!("open-pod-data-write-{}", std::process::id()));
        fs::create_dir_all(root.join("PARAMS")).unwrap();
        let source = DirSource::new(&root);
        source.write("Params/gamma.prb", b"one").unwrap();
        source.write("New/Deep/file.bin", b"two").unwrap();
        assert_eq!(fs::read(root.join("PARAMS/gamma.prb")).unwrap(), b"one");
        assert_eq!(source.read("new/deep/FILE.BIN").unwrap(), b"two");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn memory_source_is_case_insensitive_and_lists_one_level() {
        let mut src = MemorySource::new();
        src.insert("BINARY/VOITURES/ALIEN.BV3", vec![1]);
        src.insert("BINARY/VOITURES/sub/X.BV3", vec![2]);
        assert_eq!(src.read("binary/voitures/alien.bv3").unwrap(), vec![1]);
        assert_eq!(src.list("binary/voitures").unwrap(), vec!["ALIEN.BV3"]);
        assert_eq!(
            src.read("nope").unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
    }

    #[test]
    fn dir_source_resolves_case_insensitively() {
        let root = std::env::temp_dir().join(format!("open-pod-data-test-{}", std::process::id()));
        let dir = root.join("BINARY").join("VOITURES");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("ALIEN.BV3"), b"car").unwrap();

        let src = DirSource::new(&root);
        assert_eq!(src.read("binary/Voitures/alien.bv3").unwrap(), b"car");
        assert_eq!(src.list("BINARY/VOITURES").unwrap(), vec!["ALIEN.BV3"]);
        assert!(src.read("BINARY/VOITURES/MISSING.BV3").is_err());

        fs::remove_dir_all(&root).unwrap();
    }
}
