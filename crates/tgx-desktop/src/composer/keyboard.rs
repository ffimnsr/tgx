//! Composer keyboard resolution: send behavior, multiline, IME guard, and
//! escape-to-cancel banner.

use crate::shortcuts::{Key, KeyChord, SendBehavior};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComposerKeyOutcome {
    Send,
    Newline,
    Escape,
    Ignore,
}

pub fn resolve_composer_key(
    behavior: SendBehavior,
    chord: KeyChord,
    ime_composing: bool,
) -> ComposerKeyOutcome {
    if ime_composing && chord.key == Key::Enter {
        // Enter confirms an active IME composition; it must never send.
        return ComposerKeyOutcome::Ignore;
    }
    match chord.key {
        Key::Escape => ComposerKeyOutcome::Escape,
        Key::Enter if chord.shift => ComposerKeyOutcome::Newline,
        Key::Enter => match behavior {
            SendBehavior::EnterSends if chord.primary() => ComposerKeyOutcome::Newline,
            SendBehavior::EnterSends => ComposerKeyOutcome::Send,
            SendBehavior::CtrlEnterSends if chord.primary() => ComposerKeyOutcome::Send,
            SendBehavior::CtrlEnterSends => ComposerKeyOutcome::Newline,
        },
        _ => ComposerKeyOutcome::Ignore,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enter_and_ctrl_enter_follow_send_behavior_and_multiline() {
        assert_eq!(
            resolve_composer_key(SendBehavior::EnterSends, KeyChord::plain(Key::Enter), false),
            ComposerKeyOutcome::Send
        );
        assert_eq!(
            resolve_composer_key(
                SendBehavior::EnterSends,
                KeyChord::ctrl_or_cmd(Key::Enter),
                false
            ),
            ComposerKeyOutcome::Newline
        );
        assert_eq!(
            resolve_composer_key(
                SendBehavior::CtrlEnterSends,
                KeyChord::plain(Key::Enter),
                false
            ),
            ComposerKeyOutcome::Newline
        );
        assert_eq!(
            resolve_composer_key(
                SendBehavior::CtrlEnterSends,
                KeyChord::ctrl_or_cmd(Key::Enter),
                false
            ),
            ComposerKeyOutcome::Send
        );
        assert_eq!(
            resolve_composer_key(
                SendBehavior::EnterSends,
                KeyChord::new(false, false, true, Key::Enter),
                false
            ),
            ComposerKeyOutcome::Newline
        );
        assert_eq!(
            resolve_composer_key(
                SendBehavior::EnterSends,
                KeyChord::plain(Key::Escape),
                false
            ),
            ComposerKeyOutcome::Escape
        );
    }

    #[test]
    fn ime_composition_enter_is_ignored_and_never_sends() {
        assert_eq!(
            resolve_composer_key(SendBehavior::EnterSends, KeyChord::plain(Key::Enter), true),
            ComposerKeyOutcome::Ignore
        );
        assert_eq!(
            resolve_composer_key(
                SendBehavior::CtrlEnterSends,
                KeyChord::ctrl_or_cmd(Key::Enter),
                true
            ),
            ComposerKeyOutcome::Ignore
        );
    }
}
