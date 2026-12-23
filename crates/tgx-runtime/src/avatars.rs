//! Peer profile photo cache and bounded background avatar downloader.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use grammers_client::media::ChatPhoto;
use grammers_client::peer::{Peer as GrammersPeer, User as GrammersUser};
use grammers_client::Client;
use grammers_session::types::PeerRef;
use tokio::sync::{mpsc, Semaphore};

use tgx_core::model::{Peer, PeerId};

use crate::backend::{BackendUpdate, UpdateEnvelope};

const MAX_CONCURRENT_AVATAR_DOWNLOADS: usize = 2;

pub(crate) struct AvatarDownloadJob {
    pub(crate) peer: Peer,
    pub(crate) photo: ChatPhoto,
    pub(crate) target: PathBuf,
}

pub(crate) fn avatar_cache_dir() -> PathBuf {
    tgx_store::paths::media_cache_dir()
        .map(|dir| dir.join("avatars"))
        .unwrap_or_else(|_| std::env::temp_dir().join("tgx-avatars"))
}

pub(crate) fn peer_photo_id(peer: &GrammersPeer) -> Option<i64> {
    match peer {
        GrammersPeer::User(user) => user.photo().map(|p| p.photo_id),
        GrammersPeer::Group(group) => group.photo().map(|p| p.photo_id),
        GrammersPeer::Channel(channel) => channel.photo().map(|p| p.photo_id),
        GrammersPeer::Community(community) => community.photo().map(|p| p.photo_id),
    }
}

pub(crate) fn user_photo_id(user: &GrammersUser) -> Option<i64> {
    user.photo().map(|p| p.photo_id)
}

/// Build an avatar download location from the dialog's existing peer ref so
/// dialog loading never needs an extra session lookup per row.
pub(crate) fn chat_photo_for_ref(peer_ref: PeerRef, photo_id: i64, big: bool) -> ChatPhoto {
    let peer: grammers_client::tl::enums::InputPeer = peer_ref.into();
    ChatPhoto {
        raw: grammers_client::tl::enums::InputFileLocation::InputPeerPhotoFileLocation(
            grammers_client::tl::types::InputPeerPhotoFileLocation {
                big,
                peer,
                photo_id,
            },
        ),
    }
}

pub(crate) fn avatar_file_path(cache_dir: &Path, peer_id: PeerId, photo_id: i64) -> PathBuf {
    cache_dir.join(format!("peer_{}_{}.jpg", peer_id.0, photo_id))
}

pub(crate) fn scan_cached_avatar_files(cache_dir: &Path) -> HashSet<PathBuf> {
    let mut files = HashSet::new();
    let Ok(entries) = std::fs::read_dir(cache_dir) else {
        return files;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() && entry.metadata().is_ok_and(|meta| meta.len() > 0) {
            files.insert(path);
        }
    }
    files
}

pub(crate) fn cached_avatar_path(
    cache_dir: &Path,
    peer_id: PeerId,
    photo_id: Option<i64>,
) -> Option<String> {
    let photo_id = photo_id?;
    let path = avatar_file_path(cache_dir, peer_id, photo_id);
    if path.is_file() && std::fs::metadata(&path).is_ok_and(|meta| meta.len() > 0) {
        Some(path.to_string_lossy().into_owned())
    } else {
        None
    }
}

pub(crate) fn spawn_avatar_downloads(
    client: Client,
    tx: mpsc::Sender<UpdateEnvelope>,
    in_flight: Arc<Mutex<HashSet<PathBuf>>>,
    jobs: Vec<AvatarDownloadJob>,
) {
    if jobs.is_empty() {
        return;
    }
    let semaphore = Arc::new(Semaphore::new(MAX_CONCURRENT_AVATAR_DOWNLOADS));
    for job in jobs {
        {
            let mut guard = in_flight.lock().unwrap_or_else(|error| error.into_inner());
            if !guard.insert(job.target.clone()) {
                continue;
            }
        }
        let client = client.clone();
        let tx = tx.clone();
        let semaphore = Arc::clone(&semaphore);
        let in_flight = Arc::clone(&in_flight);
        tokio::spawn(async move {
            let _in_flight = AvatarInFlightGuard {
                target: job.target.clone(),
                in_flight,
            };
            let Ok(_permit) = semaphore.acquire_owned().await else {
                return;
            };
            if let Some(parent) = job.target.parent() {
                if tokio::fs::create_dir_all(parent).await.is_err() {
                    return;
                }
            }
            let already_cached = tokio::fs::metadata(&job.target)
                .await
                .is_ok_and(|meta| meta.len() > 0);
            if !already_cached {
                let part = job.target.with_extension("jpg.part");
                if client.download_media(&job.photo, &part).await.is_err() {
                    let _ = tokio::fs::remove_file(&part).await;
                    return;
                }
                let non_empty = tokio::fs::metadata(&part)
                    .await
                    .is_ok_and(|meta| meta.len() > 0);
                if !non_empty {
                    let _ = tokio::fs::remove_file(&part).await;
                    return;
                }
                if tokio::fs::rename(&part, &job.target).await.is_err() {
                    let _ = tokio::fs::remove_file(&part).await;
                    return;
                }
            }
            let mut updated = job.peer;
            updated.avatar_ref = Some(job.target.to_string_lossy().into_owned());
            let _ = tx
                .send(UpdateEnvelope {
                    cursor: None,
                    payload: BackendUpdate::PeerUpdated(updated),
                })
                .await;
        });
    }
}

struct AvatarInFlightGuard {
    target: PathBuf,
    in_flight: Arc<Mutex<HashSet<PathBuf>>>,
}

impl Drop for AvatarInFlightGuard {
    fn drop(&mut self) {
        self.in_flight
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .remove(&self.target);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_avatar_path_requires_non_empty_file() {
        let dir = tempfile::tempdir().unwrap();
        let peer_id = PeerId(42);
        let photo_id = 999;
        assert_eq!(
            cached_avatar_path(dir.path(), peer_id, Some(photo_id)),
            None
        );

        let path = avatar_file_path(dir.path(), peer_id, photo_id);
        std::fs::write(&path, b"").unwrap();
        assert_eq!(
            cached_avatar_path(dir.path(), peer_id, Some(photo_id)),
            None
        );

        std::fs::write(&path, b"jpeg-bytes").unwrap();
        assert_eq!(
            cached_avatar_path(dir.path(), peer_id, Some(photo_id)),
            Some(path.to_string_lossy().into_owned())
        );
    }
}
