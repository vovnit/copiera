//! Sync through a plain folder that another tool replicates (Syncthing, Nextcloud/Dropbox
//! clients, iCloud Drive on macOS). Also the reference transport used by tests.

use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use super::Transport;
use crate::blobs::write_atomic;
use crate::error::{Error, Invalid, Result};

pub struct FolderTransport {
    root: PathBuf,
}

impl FolderTransport {
    /// `root` is the parent folder chosen by the user; data lives in `root/Copiera`.
    pub fn new(root: PathBuf) -> Self {
        Self { root: root.join("Copiera") }
    }

    fn resolve(&self, rel: &str) -> Result<PathBuf> {
        let rel = Path::new(rel);
        if rel.components().any(|c| !matches!(c, Component::Normal(_))) {
            return Err(Error::InvalidInput(Invalid::UnsafePath));
        }
        Ok(self.root.join(rel))
    }
}

impl Transport for FolderTransport {
    fn list(&self, dir: &str) -> Result<Vec<String>> {
        match fs::read_dir(self.resolve(dir)?) {
            Ok(entries) => Ok(entries
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| !n.starts_with('.') && !n.contains(".tmp"))
                .collect()),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(e.into()),
        }
    }

    fn read(&self, path: &str) -> Result<Option<Vec<u8>>> {
        match fs::read(self.resolve(path)?) {
            Ok(b) => Ok(Some(b)),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    fn write(&self, path: &str, data: &[u8]) -> Result<()> {
        write_atomic(&self.resolve(path)?, data)
    }

    fn delete(&self, path: &str) -> Result<()> {
        match fs::remove_file(self.resolve(path)?) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }
}
