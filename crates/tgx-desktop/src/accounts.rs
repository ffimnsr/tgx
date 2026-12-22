//! Desktop multi-account switcher state, ordering, and add/remove flows.

use tgx_core::model::AccountId;
use tgx_store::accounts::AccountRecord;

use crate::i18n::MessageKey;

pub const MAX_DESKTOP_ACCOUNTS: usize = 6;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountRow {
    pub account_id: AccountId,
    pub label: String,
    pub phone_masked: Option<String>,
    pub active: bool,
    pub can_move_up: bool,
    pub can_move_down: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AccountSwitcherState {
    pub accounts: Vec<AccountRecord>,
    pub active: Option<AccountId>,
    pub adding: bool,
    pub pending_remove: Option<AccountId>,
    pub error: Option<MessageKey>,
}

impl AccountSwitcherState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn sync(&mut self, mut records: Vec<AccountRecord>, active: Option<AccountId>) {
        records.sort_by(|a, b| {
            a.sort_order
                .cmp(&b.sort_order)
                .then_with(|| a.account_id.cmp(&b.account_id))
        });
        self.accounts = records;
        let active_exists = active.as_ref().is_some_and(|id| {
            self.accounts
                .iter()
                .any(|record| record.account_id.to_string() == id.0)
        });
        self.active = if active_exists {
            active
        } else {
            self.accounts
                .iter()
                .find(|record| record.is_active)
                .or_else(|| self.accounts.first())
                .map(|record| AccountId(record.account_id.to_string()))
        };
        self.error = None;
    }

    pub fn len(&self) -> usize {
        self.accounts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.accounts.is_empty()
    }

    pub fn can_add(&self) -> bool {
        self.accounts.len() < MAX_DESKTOP_ACCOUNTS
    }

    pub fn rows(&self) -> Vec<AccountRow> {
        let len = self.accounts.len();
        self.accounts
            .iter()
            .enumerate()
            .map(|(index, record)| {
                let id = AccountId(record.account_id.to_string());
                AccountRow {
                    active: self.active.as_ref() == Some(&id),
                    account_id: id,
                    label: record.label.clone(),
                    phone_masked: record.phone.as_deref().map(mask_phone),
                    can_move_up: index > 0,
                    can_move_down: index + 1 < len,
                }
            })
            .collect()
    }

    pub fn active_label(&self) -> Option<&str> {
        let active = self.active.as_ref()?;
        self.accounts
            .iter()
            .find(|record| record.account_id.to_string() == active.0)
            .map(|record| record.label.as_str())
    }

    pub fn move_account(&mut self, account_id: &AccountId, up: bool) -> bool {
        let Some(index) = self
            .accounts
            .iter()
            .position(|record| record.account_id.to_string() == account_id.0)
        else {
            return false;
        };
        let target = if up {
            index.checked_sub(1)
        } else if index + 1 < self.accounts.len() {
            Some(index + 1)
        } else {
            None
        };
        let Some(target) = target else {
            return false;
        };
        self.accounts.swap(index, target);
        for (order, record) in self.accounts.iter_mut().enumerate() {
            record.sort_order = order as i64;
        }
        true
    }

    pub fn ordered_ids(&self) -> Vec<i64> {
        self.accounts
            .iter()
            .map(|record| record.account_id)
            .collect()
    }

    pub fn begin_add(&mut self) -> bool {
        if !self.can_add() {
            self.error = Some(MessageKey::MainErrorTitle);
            return false;
        }
        self.adding = true;
        self.error = None;
        true
    }

    pub fn cancel_add(&mut self) {
        self.adding = false;
    }

    pub fn begin_remove(&mut self, account_id: AccountId) -> bool {
        if self.accounts.len() <= 1 {
            self.error = Some(MessageKey::MainErrorTitle);
            return false;
        }
        self.pending_remove = Some(account_id);
        self.error = None;
        true
    }

    pub fn cancel_remove(&mut self) {
        self.pending_remove = None;
    }

    pub fn take_pending_remove(&mut self) -> Option<AccountId> {
        self.pending_remove.take()
    }

    pub fn replace_accounts(&mut self, records: Vec<AccountRecord>) {
        let active = self.active.clone();
        self.sync(records, active);
    }
}

/// Mask all but the last two digits of a phone number for display.
pub fn mask_phone(phone: &str) -> String {
    let digits: Vec<char> = phone.chars().filter(|ch| ch.is_ascii_digit()).collect();
    if digits.is_empty() {
        return "•••".to_string();
    }
    let tail: String = digits
        .iter()
        .rev()
        .take(2)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("•••{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(id: i64, order: i64) -> AccountRecord {
        AccountRecord {
            account_id: id,
            label: format!("Account {id}"),
            phone: Some(format!("+1555000{:04}", id)),
            user_id: None,
            is_active: id == 1,
            sort_order: order,
        }
    }

    #[test]
    fn switcher_syncs_order_masks_phone_and_moves_rows() {
        let mut state = AccountSwitcherState::new();
        state.sync(
            vec![account(2, 2), account(1, 1), account(3, 3)],
            Some(AccountId("1".into())),
        );
        assert_eq!(
            state
                .rows()
                .iter()
                .map(|row| row.account_id.0.as_str())
                .collect::<Vec<_>>(),
            vec!["1", "2", "3"]
        );
        assert_eq!(state.active_label(), Some("Account 1"));
        let rows = state.rows();
        assert_eq!(rows[0].phone_masked.as_deref(), Some("•••01"));
        assert!(!rows[0].can_move_up && rows[0].can_move_down);
        assert!(state.move_account(&AccountId("3".into()), true));
        assert_eq!(state.ordered_ids(), vec![1, 3, 2]);
        assert_eq!(state.accounts[1].sort_order, 1);
        assert!(!state.move_account(&AccountId("1".into()), true));
    }

    #[test]
    fn add_limit_and_remove_confirmation_are_enforced() {
        let mut state = AccountSwitcherState::new();
        state.sync(
            (1..=MAX_DESKTOP_ACCOUNTS as i64)
                .map(|id| account(id, id))
                .collect(),
            None,
        );
        assert!(!state.can_add());
        assert!(!state.begin_add());
        state.cancel_add();
        assert!(state.begin_remove(AccountId("2".into())));
        assert_eq!(state.take_pending_remove(), Some(AccountId("2".into())));
        state.sync(vec![account(1, 1)], None);
        assert!(!state.begin_remove(AccountId("1".into())));
    }
}
