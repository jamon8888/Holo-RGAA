//! Followed client accounts per calendar month (O-7).
//!
//! A *followed account* is a client account, prospect or mandate that had at
//! least one pass in the calendar month (`GLOSSARY.md`). The first `cap` distinct
//! accounts of the month are included in the plan; every further one is
//! *resold watch* (veille revendue, O-9). Resold accounts are **counted, never
//! blocked**: nothing in this module refuses a request.
//!
//! The counter is local state, like the daily quota: it is not a security
//! boundary and bills nobody by itself.

use std::path::PathBuf;
use std::sync::Mutex;

use chrono::{DateTime, Datelike, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::cache::{load_toml, store_toml};
use crate::error::LicenseError;
use crate::usage::lock_usage_file;

pub const FOLLOWED_FILE: &str = "followed.toml";
/// Plan ceiling of followed accounts per month: a hypothesis (PRD O-7, N = 30),
/// overridable through [`crate::GateConfig::followed_accounts_cap`].
pub const DEFAULT_FOLLOWED_ACCOUNTS_CAP: u32 = 30;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FollowedFile {
    /// First day of the calendar month (UTC) the list belongs to.
    pub month: NaiveDate,
    /// Opaque account ids in order of first pass; position `>= cap` is resold.
    pub accounts: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FollowedOutcome {
    Included,
    /// Beyond the cap: counted as resold watch, still served.
    Resold,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FollowedAccount {
    pub outcome: FollowedOutcome,
    /// Distinct followed accounts this month, this one included.
    pub followed: u32,
    /// Of those, how many are resold watch.
    pub resold: u32,
    pub cap: u32,
}

pub struct FollowedAccounts {
    state: Mutex<FollowedFile>,
    persist: Option<PathBuf>,
}

fn month_start(at: DateTime<Utc>) -> NaiveDate {
    at.date_naive().with_day(1).unwrap_or(NaiveDate::MIN)
}

impl FollowedAccounts {
    pub fn in_memory() -> Self {
        Self {
            state: Mutex::new(FollowedFile {
                month: NaiveDate::MIN,
                accounts: Vec::new(),
            }),
            persist: None,
        }
    }

    /// Loads `followed.toml` if present; an unreadable file is logged and replaced.
    pub fn persistent(path: PathBuf) -> Self {
        let initial = load_toml(&path).unwrap_or_else(|e| {
            tracing::warn!(error = %e, "ignoring unreadable followed accounts file");
            None
        });
        let mut counter = Self::in_memory();
        if let Some(file) = initial {
            counter.state = Mutex::new(file);
        }
        counter.persist = Some(path);
        counter
    }

    /// Records a pass for `account` in the month of `now`. Idempotent within the
    /// month. An error means only that the count could not be saved; the
    /// caller must still serve the account.
    pub fn track(
        &self,
        account: &str,
        cap: u32,
        now: DateTime<Utc>,
    ) -> Result<FollowedAccount, LicenseError> {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        let _file_lock = match &self.persist {
            Some(path) => {
                Some(lock_usage_file(path).map_err(|e| LicenseError::UsageStorage(e.to_string()))?)
            }
            None => None,
        };
        if let Some(path) = &self.persist {
            match load_toml::<FollowedFile>(path) {
                Ok(Some(latest)) => *state = latest,
                Ok(None) => {}
                Err(e) => tracing::warn!(error = %e, "ignoring unreadable followed accounts file"),
            }
        }
        let month = month_start(now).max(state.month);
        let previous = state.clone();
        if month > state.month {
            *state = FollowedFile {
                month,
                accounts: Vec::new(),
            };
        }
        if !state.accounts.iter().any(|a| a == account) {
            state.accounts.push(account.to_owned());
            if let Some(path) = &self.persist {
                if let Err(e) = store_toml(path, &*state) {
                    *state = previous;
                    return Err(LicenseError::UsageStorage(e.to_string()));
                }
            }
        }
        let followed = state.accounts.len() as u32;
        let rank = state
            .accounts
            .iter()
            .position(|a| a == account)
            .unwrap_or(0) as u32;
        Ok(FollowedAccount {
            outcome: if rank < cap {
                FollowedOutcome::Included
            } else {
                FollowedOutcome::Resold
            },
            followed,
            resold: followed.saturating_sub(cap),
            cap,
        })
    }
}
