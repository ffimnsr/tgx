//! Modal/layer stack with focus trapping and Esc close.
//!
//! Overlays are kept in one stack owned by the main shell. Closing always pops
//! the top overlay in LIFO order and restores focus to the control that opened
//! it.

use crate::i18n::MessageKey;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OverlayKind {
    ConfirmLogout,
    ConfirmClearCache,
    ErrorDetails,
    AccountSwitcher,
    ProfileEditor,
    About,
    ImageViewer,
    FilePickerBridge,
    PasscodeSetup,
}

impl OverlayKind {
    pub fn title_key(self) -> MessageKey {
        match self {
            Self::ConfirmLogout => MessageKey::LogoutConfirm,
            Self::ConfirmClearCache => MessageKey::MainClearCacheTitle,
            Self::ErrorDetails => MessageKey::MainErrorTitle,
            Self::AccountSwitcher => MessageKey::MainMenuAccounts,
            Self::ProfileEditor => MessageKey::MainMenuProfile,
            Self::About => MessageKey::MainMenuAbout,
            Self::ImageViewer => MessageKey::MainImageViewerTitle,
            Self::FilePickerBridge => MessageKey::MainFilePickerTitle,
            Self::PasscodeSetup => MessageKey::SettingsRowPasscode,
        }
    }

    /// Focusable targets inside this overlay, in tab order.
    pub fn focusables(self) -> &'static [OverlayFocus] {
        match self {
            Self::ConfirmLogout | Self::ConfirmClearCache => {
                &[OverlayFocus::Confirm, OverlayFocus::Cancel]
            }
            Self::AccountSwitcher => &[OverlayFocus::List, OverlayFocus::Close],
            Self::ProfileEditor => &[
                OverlayFocus::Field(0),
                OverlayFocus::Field(1),
                OverlayFocus::Confirm,
                OverlayFocus::Cancel,
            ],
            Self::ImageViewer => &[OverlayFocus::Content, OverlayFocus::Close],
            Self::FilePickerBridge => &[OverlayFocus::Confirm, OverlayFocus::Cancel],
            Self::ErrorDetails => &[OverlayFocus::Confirm, OverlayFocus::Close],
            Self::About => &[OverlayFocus::Close],
            Self::PasscodeSetup => &[
                OverlayFocus::Field(0),
                OverlayFocus::Confirm,
                OverlayFocus::Cancel,
            ],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OverlayFocus {
    Confirm,
    Cancel,
    Close,
    List,
    Content,
    Search,
    Field(u8),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverlayEntry {
    pub id: u64,
    pub kind: OverlayKind,
    pub opener_focus: OverlayFocus,
    pub focused: OverlayFocus,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OverlayStack {
    entries: Vec<OverlayEntry>,
    next_id: u64,
}

impl OverlayStack {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn top(&self) -> Option<&OverlayEntry> {
        self.entries.last()
    }

    /// Push an overlay and move focus into it.
    pub fn push(&mut self, kind: OverlayKind, opener_focus: OverlayFocus) -> u64 {
        self.next_id += 1;
        let focused = kind
            .focusables()
            .first()
            .copied()
            .unwrap_or(OverlayFocus::Close);
        self.entries.push(OverlayEntry {
            id: self.next_id,
            kind,
            opener_focus,
            focused,
        });
        self.next_id
    }

    /// Focus of the active overlay; background controls are unreachable while
    /// an overlay is open.
    pub fn focused(&self) -> Option<OverlayFocus> {
        self.top().map(|entry| entry.focused)
    }

    pub fn focus_trapped(&self) -> bool {
        !self.entries.is_empty()
    }

    /// Cycle focus within the top overlay (Tab / Shift+Tab).
    pub fn cycle_focus(&mut self, backwards: bool) -> Option<OverlayFocus> {
        let entry = self.entries.last_mut()?;
        let focusables = entry.kind.focusables();
        if focusables.is_empty() {
            return None;
        }
        let index = focusables
            .iter()
            .position(|focus| *focus == entry.focused)
            .unwrap_or(0);
        let next = if backwards {
            (index + focusables.len() - 1) % focusables.len()
        } else {
            (index + 1) % focusables.len()
        };
        entry.focused = focusables[next];
        Some(entry.focused)
    }

    pub fn focus_on(&mut self, focus: OverlayFocus) -> bool {
        let Some(entry) = self.entries.last_mut() else {
            return false;
        };
        if entry.kind.focusables().contains(&focus) {
            entry.focused = focus;
            true
        } else {
            false
        }
    }

    /// Close the top overlay (Esc or explicit close). Returns the closed entry
    /// so the caller can restore `entry.opener_focus`.
    pub fn close_top(&mut self) -> Option<OverlayEntry> {
        self.entries.pop()
    }

    pub fn close_all(&mut self) -> Vec<OverlayEntry> {
        std::mem::take(&mut self.entries)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_overlays_close_in_order_and_restore_focus() {
        let mut stack = OverlayStack::new();
        stack.push(OverlayKind::AccountSwitcher, OverlayFocus::List);
        stack.push(OverlayKind::ProfileEditor, OverlayFocus::Confirm);
        assert_eq!(stack.len(), 2);
        assert_eq!(stack.focused(), Some(OverlayFocus::Field(0)));
        assert!(stack.focus_trapped());

        let closed = stack.close_top().expect("top overlay");
        assert_eq!(closed.kind, OverlayKind::ProfileEditor);
        assert_eq!(closed.opener_focus, OverlayFocus::Confirm);
        assert_eq!(stack.focused(), Some(OverlayFocus::List));

        let closed = stack.close_top().expect("first overlay");
        assert_eq!(closed.kind, OverlayKind::AccountSwitcher);
        assert_eq!(closed.opener_focus, OverlayFocus::List);
        assert!(stack.is_empty());
        assert!(!stack.focus_trapped());
        assert!(stack.close_top().is_none());
    }

    #[test]
    fn tab_cycles_inside_top_overlay_only() {
        let mut stack = OverlayStack::new();
        stack.push(OverlayKind::ConfirmLogout, OverlayFocus::List);
        assert_eq!(stack.focused(), Some(OverlayFocus::Confirm));
        assert_eq!(stack.cycle_focus(false), Some(OverlayFocus::Cancel));
        assert_eq!(stack.cycle_focus(false), Some(OverlayFocus::Confirm));
        assert_eq!(stack.cycle_focus(true), Some(OverlayFocus::Cancel));
        assert!(!stack.focus_on(OverlayFocus::List));
        assert_eq!(stack.focused(), Some(OverlayFocus::Cancel));
    }
}
