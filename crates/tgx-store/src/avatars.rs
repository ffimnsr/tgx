//! Persistent peer-avatar disk cache indexing.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Avatar cache directory under the shared media cache root.
pub fn avatar_cache_dir(media_cache_root: &Path) -> PathBuf {
    media_cache_root.join("avatars")
}

/// Parse a `peer_<id>_<photo_id>.jpg` avatar cache filename.
pub fn peer_id_from_avatar_filename(name: &str) -> Option<i64> {
    let rest = name.strip_prefix("peer_")?.strip_suffix(".jpg")?;
    let (peer, photo) = rest.split_once('_')?;
    if photo.is_empty() || !photo.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    peer.parse::<i64>().ok()
}

/// Scan cached avatar files once and return the newest usable path per peer.
pub fn scan_cached_avatars(media_cache_root: &Path) -> HashMap<i64, String> {
    scan_cached_avatars_in_dir(&avatar_cache_dir(media_cache_root))
}

/// Scan an explicit avatar cache directory, returning the newest usable path
/// per peer.
pub fn scan_cached_avatars_in_dir(dir: &Path) -> HashMap<i64, String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return HashMap::new();
    };
    let mut best: HashMap<i64, (SystemTime, String)> = HashMap::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let Some(peer_id) = peer_id_from_avatar_filename(name) else {
            continue;
        };
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() || meta.len() == 0 {
            continue;
        }
        let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        let path = path.to_string_lossy().into_owned();
        match best.get(&peer_id) {
            Some((existing_time, existing_path))
                if *existing_time > modified
                    || (*existing_time == modified && *existing_path >= path) => {}
            _ => {
                best.insert(peer_id, (modified, path));
            }
        }
    }
    best.into_iter()
        .map(|(peer_id, (_, path))| (peer_id, path))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_avatar_names_and_selects_non_empty_files() {
        assert_eq!(peer_id_from_avatar_filename("peer_42_999.jpg"), Some(42));
        assert_eq!(peer_id_from_avatar_filename("peer_42_999.png"), None);
        assert_eq!(peer_id_from_avatar_filename("peer_42_abc.jpg"), None);
        assert_eq!(peer_id_from_avatar_filename("other.jpg"), None);

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let avatars = avatar_cache_dir(root);
        std::fs::create_dir_all(&avatars).unwrap();
        std::fs::write(avatars.join("peer_42_1.jpg"), b"").unwrap();
        assert!(scan_cached_avatars(root).is_empty());
        std::fs::write(avatars.join("peer_42_2.jpg"), b"jpeg").unwrap();
        let index = scan_cached_avatars(root);
        assert!(index
            .get(&42)
            .is_some_and(|path| path.ends_with("peer_42_2.jpg")));
    }
}
