//! The clipboard history on the disk.

use crate::clipboard::{lock, unlock, Copied};
use rutova_core::search::clips::{Clip, ClipKind, Clips};
use rutova_core::{Error, Json, Result};
use rutova_win::imaging::{still_from_png, Still};
use std::path::PathBuf;

const MOST: u64 = 64 * 1024 * 1024;

#[derive(Clone)]
pub struct Vault {
    folder: PathBuf,
}

impl Vault {
    pub fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    fn list(&self) -> PathBuf {
        self.folder.join("clipboard.dat")
    }

    fn damaged(&self) -> PathBuf {
        self.folder.join("clipboard.bad.dat")
    }

    pub fn has_picture(&self, id: u64) -> bool {
        self.picture(id).exists()
    }

    fn picture(&self, id: u64) -> PathBuf {
        self.folder.join("clips").join(format!("{id}.dat"))
    }

    /// A history that cannot be read is put aside and a new one started.
    pub fn load(&self) -> Clips {
        let path = self.list();
        if !path.exists() {
            return Clips::default();
        }
        let read = || -> Result<Clips> {
            let mut bytes = read(&path);
            for _ in 0..10 {
                if bytes.is_ok() || std::fs::File::open(&path).is_ok() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
                bytes = read(&path);
            }
            let text = String::from_utf8(bytes?).map_err(|_| Error::new("encoding"))?;
            Clips::parse(&Json::parse(&text).map_err(Error::new)?)
        };
        read().unwrap_or_else(|_| {
            let _ = std::fs::rename(&path, self.damaged());
            Clips::default()
        })
    }

    /// Saves the list and deletes pictures that are no longer in it.
    pub fn save(&self, list: &str, pictures: &[u64], empty: bool) -> Result<()> {
        write(&self.list(), list.as_bytes())?;
        if empty {
            let _ = std::fs::remove_file(self.damaged());
        }
        for file in std::fs::read_dir(self.folder.join("clips")).into_iter().flatten().flatten() {
            let path = file.path();
            let ours = path.extension().is_some_and(|end| end == "dat");
            let id = path.file_stem().and_then(|name| name.to_str()?.parse::<u64>().ok());
            if ours && id.is_some_and(|id| !pictures.contains(&id)) {
                let _ = std::fs::remove_file(path);
            }
        }
        Ok(())
    }

    pub fn keep_picture(&self, id: u64, png: &[u8]) -> Result<()> {
        std::fs::create_dir_all(self.folder.join("clips")).map_err(|_| Error::new("folder"))?;
        write(&self.picture(id), png)
    }

    pub fn preview(&self, id: u64, width: u32, height: u32) -> Option<Still> {
        still_from_png(&read(&self.picture(id)).ok()?, width, height).ok()
    }

    /// What goes back on the clipboard for an entry.
    pub fn copied(&self, clip: &Clip) -> Result<Copied> {
        Ok(match clip.kind {
            ClipKind::Image => {
                let png = read(&self.picture(clip.id)).map_err(|_| Error::new("This picture is no longer there."))?;
                Copied::Image { png, width: clip.width, height: clip.height }
            }
            ClipKind::Files => Copied::Files(clip.text.lines().map(String::from).collect()),
            _ => Copied::Text { text: clip.text.clone(), html: clip.html.clone().map(String::into_bytes) },
        })
    }
}

impl Vault {
    /// The user's calendars, as text.
    pub fn calendars(&self) -> String {
        read(&self.folder.join("calendars.dat")).ok().and_then(|bytes| String::from_utf8(bytes).ok()).unwrap_or_default()
    }

    pub fn save_calendars(&self, text: &str) -> Result<()> {
        write(&self.folder.join("calendars.dat"), text.as_bytes())
    }
}

/// List as text and the ids of its pictures, ready for `save`.
pub fn packed(clips: &Clips) -> (String, Vec<u64>) {
    let pictures = clips.list.iter().filter(|clip| clip.kind == ClipKind::Image).map(|clip| clip.id);
    (clips.json().dump(), pictures.collect())
}

fn read(path: &std::path::Path) -> Result<Vec<u8>> {
    let size = std::fs::metadata(path).map_err(|_| Error::new("missing"))?.len();
    if size > MOST {
        return Err(Error::new("too big"));
    }
    unlock(&std::fs::read(path).map_err(|_| Error::new("cannot read"))?)
}

fn write(path: &std::path::Path, bytes: &[u8]) -> Result<()> {
    let pending = path.with_extension("new");
    std::fs::write(&pending, lock(bytes)?).map_err(|_| Error::new("cannot save"))?;
    rutova_win::fileio::publish_file(&pending, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_history_is_locked_and_comes_back() {
        let folder = std::env::temp_dir().join(format!("rutova-vault-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let vault = Vault::new(folder.clone());
        assert!(vault.load().list.is_empty());
        let mut clips = Clips::default();
        clips.add(Clip::text("very secret words".into(), None, String::new(), 1));
        let picture = clips.add(Clip::image(b"png", 1, 1, String::new(), 2));
        vault.keep_picture(picture, b"png").unwrap();
        vault.keep_picture(99, b"old").unwrap();
        let (list, pictures) = packed(&clips);
        vault.save(&list, &pictures, false).unwrap();
        assert_eq!(vault.load(), clips);
        assert!(vault.picture(picture).exists() && !vault.picture(99).exists());
        let raw = std::fs::read(vault.list()).unwrap();
        assert!(!raw.windows(6).any(|part| part == b"secret"));
        std::fs::write(vault.list(), b"broken").unwrap();
        assert!(vault.load().list.is_empty() && folder.join("clipboard.bad.dat").exists());
        vault.save("{}", &[], true).unwrap();
        assert!(!folder.join("clipboard.bad.dat").exists());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
