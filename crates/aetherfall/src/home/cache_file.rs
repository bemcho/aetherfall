//! Bounded, replaceable Home caches. A failed read is a cache miss.
//! Keep the camera and surveyor locks separate so neither delays the other.
use bevy::asset::AssetServer;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read as _, Write as _},
    path::{Path, PathBuf},
};

pub(super) fn folder(server: &AssetServer) -> Option<PathBuf> {
    // Tests supply their own folders. Asset watching can change inputs mid-load.
    if cfg!(test) || server.watching_for_changes() {
        return None;
    }
    gt_settings::data_folder(crate::GAME_ID)
        .ok()
        .map(|dir| dir.join("cache"))
}

pub(super) fn read(path: &Path, max_bytes: usize) -> Option<Vec<u8>> {
    let mut file = File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > max_bytes as u64 {
        return None;
    }
    let mut checksum = [0; 32];
    file.read_exact(&mut checksum).ok()?;
    let mut payload = Vec::with_capacity((meta.len() as usize).checked_sub(checksum.len())?);
    file.take((max_bytes.checked_sub(checksum.len())? + 1) as u64)
        .read_to_end(&mut payload)
        .ok()?;
    (payload.len() + checksum.len() <= max_bytes && Sha256::digest(&payload)[..] == checksum)
        .then_some(payload)
}

pub(super) fn store(path: &Path, group: &str, payload: &[u8]) -> io::Result<()> {
    // A killed writer releases the lock. Its unfinished file can be discarded
    // by the next writer, while concurrent readers still see a complete file.
    let folder = path.parent().expect("a file inside the cache folder");
    fs::create_dir_all(folder)?;
    let lock = File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(folder.join(format!("{group}.lock")))?;
    lock.try_lock()?;
    let temp = folder.join(format!("{group}.tmp"));
    if let Err(error) = fs::remove_file(&temp)
        && error.kind() != io::ErrorKind::NotFound
    {
        return Err(error);
    }
    let mut file = File::create_new(&temp)?;
    let write = || {
        file.write_all(&Sha256::digest(payload))?;
        file.write_all(payload)?;
        drop(file);
        fs::rename(&temp, path)
    };
    let result = write();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}
