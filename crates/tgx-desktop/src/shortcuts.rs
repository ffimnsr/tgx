//! Keyboard shortcuts for the main shell and composer send behavior.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Key {
    Char(char),
    Enter,
    Escape,
    Tab,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeyChord {
    pub ctrl: bool,
    pub meta: bool,
    pub shift: bool,
    pub key: Key,
}

impl KeyChord {
    pub fn new(ctrl: bool, meta: bool, shift: bool, key: Key) -> Self {
        Self {
            ctrl,
            meta,
            shift,
            key,
        }
    }

    pub fn ctrl_or_cmd(key: Key) -> Self {
        Self {
            ctrl: true,
            meta: false,
            shift: false,
            key,
        }
    }

    pub fn plain(key: Key) -> Self {
        Self {
            ctrl: false,
            meta: false,
            shift: false,
            key,
        }
    }

    pub fn primary(&self) -> bool {
        self.ctrl || self.meta
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shortcut {
    FocusSearch,
    OpenSettings,
    NextChat,
    PreviousChat,
    CloseOverlay,
    Send,
    Newline,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SendBehavior {
    #[default]
    EnterSends,
    CtrlEnterSends,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ShortcutMap {
    pub send_behavior: SendBehavior,
}

impl ShortcutMap {
    pub fn new(send_behavior: SendBehavior) -> Self {
        Self { send_behavior }
    }

    pub fn resolve(&self, chord: KeyChord) -> Option<Shortcut> {
        match chord.key {
            Key::Char('k') if chord.primary() && !chord.shift => Some(Shortcut::FocusSearch),
            Key::Char(',') if chord.primary() && !chord.shift => Some(Shortcut::OpenSettings),
            Key::Tab if chord.primary() => {
                if chord.shift {
                    Some(Shortcut::PreviousChat)
                } else {
                    Some(Shortcut::NextChat)
                }
            }
            Key::Escape if !chord.primary() && !chord.shift => Some(Shortcut::CloseOverlay),
            Key::Enter if !chord.shift => {
                let primary = chord.primary();
                match self.send_behavior {
                    SendBehavior::EnterSends if primary => Some(Shortcut::Newline),
                    SendBehavior::EnterSends => Some(Shortcut::Send),
                    SendBehavior::CtrlEnterSends if primary => Some(Shortcut::Send),
                    SendBehavior::CtrlEnterSends => Some(Shortcut::Newline),
                }
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_settings_navigation_and_overlay_shortcuts() {
        let map = ShortcutMap::default();
        assert_eq!(
            map.resolve(KeyChord::ctrl_or_cmd(Key::Char('k'))),
            Some(Shortcut::FocusSearch)
        );
        assert_eq!(
            map.resolve(KeyChord::ctrl_or_cmd(Key::Char(','))),
            Some(Shortcut::OpenSettings)
        );
        assert_eq!(
            map.resolve(KeyChord::new(true, false, false, Key::Tab)),
            Some(Shortcut::NextChat)
        );
        assert_eq!(
            map.resolve(KeyChord::new(true, false, true, Key::Tab)),
            Some(Shortcut::PreviousChat)
        );
        assert_eq!(
            map.resolve(KeyChord::plain(Key::Escape)),
            Some(Shortcut::CloseOverlay)
        );
    }

    #[test]
    fn send_behavior_toggles_enter_and_ctrl_enter() {
        let enter_sends = ShortcutMap::default();
        assert_eq!(
            enter_sends.resolve(KeyChord::plain(Key::Enter)),
            Some(Shortcut::Send)
        );
        assert_eq!(
            enter_sends.resolve(KeyChord::ctrl_or_cmd(Key::Enter)),
            Some(Shortcut::Newline)
        );

        let ctrl_enter_sends = ShortcutMap::new(SendBehavior::CtrlEnterSends);
        assert_eq!(
            ctrl_enter_sends.resolve(KeyChord::plain(Key::Enter)),
            Some(Shortcut::Newline)
        );
        assert_eq!(
            ctrl_enter_sends.resolve(KeyChord::ctrl_or_cmd(Key::Enter)),
            Some(Shortcut::Send)
        );
    }
}
