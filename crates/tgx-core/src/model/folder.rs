use serde::{Deserialize, Serialize};

use super::dialog::Dialog;
use super::ids::FolderId;
use super::peer::{Peer, PeerKind};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderRule {
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub include: bool,
}

/// Protocol-independent folder/chat filter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Folder {
    pub id: FolderId,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emoticon: Option<String>,
    #[serde(default)]
    pub order: i32,
    #[serde(default)]
    pub rules: Vec<FolderRule>,
}

/// Archive folder id used by Telegram dialog filters.
pub const ARCHIVE_FOLDER_ID: FolderId = FolderId(1);

pub fn is_archive_folder(folder_id: FolderId) -> bool {
    folder_id == ARCHIVE_FOLDER_ID
}

fn flag_enabled(folder: &Folder, kind: &str) -> bool {
    folder
        .rules
        .iter()
        .any(|rule| rule.kind == kind && rule.include && rule.value == "true")
}

/// Return whether a dialog belongs to a folder filter.
///
/// Mirrors Telegram Desktop's chat filter rules: explicit includes always win
/// (except for explicit excludes), while type flags and exclusion modifiers
/// apply to every dialog that has peer metadata.
pub fn dialog_matches_folder(dialog: &Dialog, peer: Option<&Peer>, folder: &Folder) -> bool {
    let peer_id = dialog.peer_id.0.to_string();
    let mut included = false;
    let mut excluded = false;
    for rule in &folder.rules {
        if rule.kind != "peer" || rule.value != peer_id {
            continue;
        }
        if rule.include {
            included = true;
        } else {
            excluded = true;
        }
    }
    if excluded {
        return false;
    }
    if included {
        return true;
    }

    let contacts = flag_enabled(folder, "contacts");
    let non_contacts = flag_enabled(folder, "non_contacts");
    let groups = flag_enabled(folder, "groups");
    let broadcasts = flag_enabled(folder, "broadcasts");
    let bots = flag_enabled(folder, "bots");
    let type_matches = match peer.map(|peer| peer.kind) {
        Some(PeerKind::Bot) => bots,
        Some(PeerKind::User) => contacts || non_contacts,
        Some(PeerKind::Group | PeerKind::Supergroup) => groups,
        Some(PeerKind::Channel) => broadcasts,
        _ => false,
    };
    if !type_matches {
        return false;
    }

    if flag_enabled(folder, "exclude_muted") {
        let now = crate::session::unix_timestamp() as i64;
        let muted = dialog
            .mute_until
            .is_some_and(|until| until > now || until == i64::MAX);
        if muted {
            return false;
        }
    }
    if flag_enabled(folder, "exclude_read") && dialog.unread_count == 0 {
        return false;
    }
    if flag_enabled(folder, "exclude_archived") && dialog.folder_id == Some(ARCHIVE_FOLDER_ID) {
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{MessageId, PeerId};

    fn dialog(peer_id: i64, unread: u32) -> Dialog {
        Dialog {
            peer_id: PeerId(peer_id),
            folder_id: None,
            pinned: false,
            unread_count: unread,
            read_inbox_max_id: 0,
            read_outbox_max_id: 0,
            last_message_id: Some(MessageId(1)),
            last_message_date: Some(10),
            mute_until: None,
            sort_key: 10,
        }
    }

    fn peer(id: i64, kind: PeerKind) -> Peer {
        Peer {
            id: PeerId(id),
            kind,
            username: None,
            display_name: "Peer".to_string(),
            phone: None,
            avatar_ref: None,
            send_permissions: None,
        }
    }

    fn folder(kind: &str) -> Folder {
        Folder {
            id: FolderId(2),
            title: "Filter".to_string(),
            emoticon: None,
            order: 0,
            rules: vec![FolderRule {
                kind: kind.to_string(),
                value: "true".to_string(),
                include: true,
            }],
        }
    }

    #[test]
    fn type_flags_match_groups_and_broadcasts() {
        let groups = folder("groups");
        let broadcasts = folder("broadcasts");
        let group = peer(10, PeerKind::Group);
        let supergroup = peer(11, PeerKind::Supergroup);
        let channel = peer(12, PeerKind::Channel);
        let user = peer(13, PeerKind::User);

        assert!(dialog_matches_folder(&dialog(10, 0), Some(&group), &groups));
        assert!(dialog_matches_folder(
            &dialog(11, 0),
            Some(&supergroup),
            &groups
        ));
        assert!(!dialog_matches_folder(
            &dialog(12, 0),
            Some(&channel),
            &groups
        ));
        assert!(!dialog_matches_folder(&dialog(13, 0), Some(&user), &groups));
        assert!(dialog_matches_folder(
            &dialog(12, 0),
            Some(&channel),
            &broadcasts
        ));
        assert!(!dialog_matches_folder(
            &dialog(10, 0),
            Some(&group),
            &broadcasts
        ));
    }

    #[test]
    fn explicit_includes_and_modifiers_apply() {
        let includes = Folder {
            id: FolderId(2),
            title: "Custom".to_string(),
            emoticon: None,
            order: 0,
            rules: vec![
                FolderRule {
                    kind: "peer".to_string(),
                    value: "12".to_string(),
                    include: true,
                },
                FolderRule {
                    kind: "exclude_read".to_string(),
                    value: "true".to_string(),
                    include: true,
                },
            ],
        };
        let channel = peer(12, PeerKind::Channel);
        assert!(dialog_matches_folder(
            &dialog(12, 0),
            Some(&channel),
            &includes
        ));

        let unread_only = folder("groups");
        let group = peer(10, PeerKind::Group);
        let read = dialog(10, 0);
        let unread = dialog(10, 1);
        let mut filtered = unread_only;
        filtered.rules.push(FolderRule {
            kind: "exclude_read".to_string(),
            value: "true".to_string(),
            include: true,
        });
        assert!(!dialog_matches_folder(&read, Some(&group), &filtered));
        assert!(dialog_matches_folder(&unread, Some(&group), &filtered));
    }
}
