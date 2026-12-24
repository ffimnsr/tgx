//! Profile editor state. The runtime API supports first name, last name, and
//! bio; username editing is hidden because the current raw TL boundary has no
//! username update command.

use tgx_core::api::Command;
use tgx_core::model::Peer;

use crate::i18n::MessageKey;

pub const MAX_NAME_LEN: usize = 64;
pub const MAX_BIO_LEN: usize = 70;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProfileEditorState {
    pub first_name: String,
    pub last_name: String,
    pub bio: String,
    pub original_first_name: String,
    pub original_last_name: String,
    pub original_bio: String,
    pub saving: bool,
    pub saved: bool,
    pub error: Option<MessageKey>,
}

impl ProfileEditorState {
    pub fn from_peer(peer: &Peer) -> Self {
        let display = peer.display_name.trim();
        let (first_name, last_name) = display
            .split_once(' ')
            .map(|(first, last)| (first.to_string(), last.to_string()))
            .unwrap_or_else(|| (display.to_string(), String::new()));
        Self {
            original_first_name: first_name.clone(),
            original_last_name: last_name.clone(),
            first_name,
            last_name,
            ..Self::default()
        }
    }

    pub fn username_supported(&self) -> bool {
        false
    }

    pub fn set_first_name(&mut self, value: impl Into<String>) {
        self.first_name = value.into();
        self.saved = false;
        self.error = None;
    }

    pub fn set_last_name(&mut self, value: impl Into<String>) {
        self.last_name = value.into();
        self.saved = false;
        self.error = None;
    }

    pub fn set_bio(&mut self, value: impl Into<String>) {
        self.bio = value.into();
        self.saved = false;
        self.error = None;
    }

    pub fn is_dirty(&self) -> bool {
        self.first_name != self.original_first_name
            || self.last_name != self.original_last_name
            || self.bio != self.original_bio
    }

    pub fn validate(&self) -> Result<(), MessageKey> {
        let first = self.first_name.trim();
        let last = self.last_name.trim();
        let bio = self.bio.trim();
        if first.is_empty() || first.chars().count() > MAX_NAME_LEN {
            return Err(MessageKey::SettingsProfileError);
        }
        if last.chars().count() > MAX_NAME_LEN || bio.chars().count() > MAX_BIO_LEN {
            return Err(MessageKey::SettingsProfileError);
        }
        if first.contains('\0') || last.contains('\0') || bio.contains('\0') {
            return Err(MessageKey::SettingsProfileError);
        }
        Ok(())
    }

    pub fn command(&self) -> Result<Command, MessageKey> {
        self.validate()?;
        let first = self.first_name.trim();
        let last = self.last_name.trim();
        let bio = self.bio.trim();
        Ok(Command::UpdateProfile {
            first_name: Some(first.to_string()),
            last_name: (!last.is_empty()).then(|| last.to_string()),
            bio: (!bio.is_empty()).then(|| bio.to_string()),
        })
    }

    pub fn mark_saving(&mut self) {
        self.saving = true;
        self.saved = false;
        self.error = None;
    }

    pub fn mark_saved(&mut self, peer: Option<&Peer>) {
        self.saving = false;
        self.saved = true;
        self.error = None;
        if let Some(peer) = peer {
            let updated = Self::from_peer(peer);
            self.first_name = updated.first_name;
            self.last_name = updated.last_name;
            self.original_first_name = updated.original_first_name;
            self.original_last_name = updated.original_last_name;
            self.original_bio = self.bio.clone();
        } else {
            self.original_first_name = self.first_name.trim().to_string();
            self.original_last_name = self.last_name.trim().to_string();
            self.original_bio = self.bio.trim().to_string();
        }
    }

    pub fn mark_error(&mut self, key: MessageKey) {
        self.saving = false;
        self.saved = false;
        self.error = Some(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tgx_core::model::{PeerId, PeerKind};

    fn peer() -> Peer {
        Peer {
            id: PeerId(1),
            kind: PeerKind::User,
            username: Some("alice".into()),
            display_name: "Alice Smith".into(),
            phone: None,
            avatar_ref: None,
            send_permissions: None,
        }
    }

    #[test]
    fn profile_editor_validates_updates_and_hides_username() {
        let mut editor = ProfileEditorState::from_peer(&peer());
        assert!(!editor.username_supported());
        assert_eq!(editor.first_name, "Alice");
        assert_eq!(editor.last_name, "Smith");
        assert!(!editor.is_dirty());
        editor.set_bio("Hello");
        assert!(editor.is_dirty());
        assert_eq!(
            editor.command().unwrap(),
            Command::UpdateProfile {
                first_name: Some("Alice".into()),
                last_name: Some("Smith".into()),
                bio: Some("Hello".into()),
            }
        );
        editor.set_first_name("   ");
        assert_eq!(editor.validate(), Err(MessageKey::SettingsProfileError));
        editor.set_first_name("Bob");
        editor.set_last_name("x".repeat(MAX_NAME_LEN + 1));
        assert!(editor.command().is_err());
        editor.mark_saving();
        assert!(editor.saving);
        editor.mark_error(MessageKey::MainErrorTitle);
        assert!(!editor.saving);
        assert!(editor.error.is_some());
        editor.set_last_name("Jones");
        editor.mark_saved(Some(&Peer {
            display_name: "Bob Jones".into(),
            ..peer()
        }));
        assert!(editor.saved);
        assert_eq!(editor.first_name, "Bob");
        assert_eq!(editor.last_name, "Jones");
    }
}
