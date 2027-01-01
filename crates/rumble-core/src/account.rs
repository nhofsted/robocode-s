// SPDX-License-Identifier: EPL-2.0

//! Account deletion (spec §7.4, ADR 0038). [`delete`] is what `POST me/delete` does at once:
//! the user's bots, tokens and user item go. What needs a walk over the result log is left to
//! the daily `cleanup`, which reads a [`Deletion`] from the state bucket and replaces the uid
//! on the user's log items with [`DELETED_UID`].

use crate::api::{ApiError, DeletedBots, ErrorCode};
use crate::bots;
use crate::config::Config;
use crate::store::{
    DAY, LOG_TTL, LogItem, Reputation, Store, StoreResult, User, UserState, hour_key,
};
use serde::{Deserialize, Serialize};

pub use crate::store::DELETED_UID;

/// Where the requests wait for `cleanup`, in the state bucket.
pub const DELETIONS_PREFIX: &str = "state/deletions/";

/// A deletion is finished by `cleanup` only when it is at least this old, so that requests
/// in flight (at most 25 s) have ended.
pub const SETTLE_MS: u64 = 10 * 60_000;

/// The state file of one deletion: the request and how far `cleanup` got with the log. The
/// file is deleted when the work is done.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Deletion {
    pub uid: String,
    pub requested_ms: u64,
    pub bots: DeletedBots,
    /// The next hourly log partition to read (walked backwards).
    pub next: u32,
    /// The last partition to read: the account's first hour, or the log's 400 days.
    pub stop: u32,
    /// Log items made anonymous so far.
    #[serde(default)]
    pub items: u64,
}

impl Deletion {
    pub fn new(user: &User, bots: DeletedBots, now_ms: u64) -> Deletion {
        let now = now_ms / 1000;
        let first = user.created.max(now.saturating_sub(LOG_TTL + DAY));
        Deletion {
            uid: user.uid.clone(),
            requested_ms: now_ms,
            bots,
            // A post in flight when the request came may land in the next hour.
            next: hour_key(now + SETTLE_MS / 1000),
            stop: hour_key(first),
            items: 0,
        }
    }

    /// The state file's key. It has the time in it, so that a second deletion (after a new
    /// sign-in) never touches one that is being worked off.
    pub fn key(&self) -> String {
        format!("{DELETIONS_PREFIX}{}-{}.json", self.uid, self.requested_ms)
    }

    pub fn ready(&self, now_ms: u64) -> bool {
        now_ms >= self.requested_ms + SETTLE_MS
    }

    pub fn finished(&self) -> bool {
        self.next < self.stop
    }

    /// Whether a log item belongs to the deleted account: the uid's, unless it was posted
    /// after the request, by an account the person made anew.
    pub fn covers(&self, item: &LogItem) -> bool {
        item.uid == self.uid
            && item
                .sort
                .split('#')
                .next()
                .and_then(|ms| ms.parse::<u64>().ok())
                .is_none_or(|ms| ms <= self.requested_ms + 60_000)
    }
}

/// What stays of the reputation of a user under a penalty, with its expiry: deleting the
/// account and signing in again must not lift a quarantine or forget mismatches that count
/// towards a ban (§11.3). `None` for everyone else.
fn hold(config: &Config, reputation: &Reputation, now: u64) -> Option<(Reputation, u64)> {
    let window = u64::from(config.rep.ban_window_days) * DAY;
    let times: Vec<u64> = reputation
        .mismatch_times
        .iter()
        .copied()
        .filter(|time| time + window > now)
        .collect();
    (reputation.state != UserState::New || !times.is_empty()).then(|| {
        (
            Reputation {
                state: reputation.state,
                mismatches: times.len() as u64,
                mismatch_times: times,
                ..Reputation::default()
            },
            now + window,
        )
    })
}

/// Deletes the account: first the bots (taken down, or kept without an owner), then the
/// tokens and sessions made up to `now`, then the user item. Every step can be repeated, so
/// a request that fails halfway is simply sent again; `keep_token` (the caller's) is
/// deleted last to allow that. Returns the log lines of the bots taken down.
pub fn delete<S: Store + ?Sized>(
    store: &S,
    config: &Config,
    user: &User,
    bots: DeletedBots,
    keep_token: Option<&str>,
    now_ms: u64,
) -> Result<Vec<String>, ApiError> {
    let now = now_ms / 1000;
    let mut log = Vec::new();
    for id in &user.bots {
        let Some(mut bot) = store.get_bot(id)? else {
            continue;
        };
        if bot.owner.as_deref() != Some(user.uid.as_str()) {
            continue;
        }
        if bots == DeletedBots::Remove {
            match bots::remove(store, id, "the owner deleted their account", now_ms) {
                Ok(removed) => {
                    log.push(removed.log);
                    bot = removed.bot;
                }
                Err(e) if e.code == ErrorCode::NotFound => continue,
                Err(e) => return Err(e),
            }
        }
        bot.owner = None;
        store.put_bot(&bot)?;
    }
    let tokens = store.list_tokens(&user.uid)?;
    for token in tokens
        .iter()
        .filter(|t| t.created <= now && Some(t.hash.as_str()) != keep_token)
    {
        store.delete_token(&user.uid, &token.hash)?;
    }
    if let Some((reputation, ttl)) = hold(config, &user.reputation, now) {
        store.put_hold(&user.uid, &reputation, ttl)?;
    }
    store.delete_user(&user.uid)?;
    if let Some(hash) = keep_token {
        store.delete_token(&user.uid, hash)?;
    }
    Ok(log)
}

/// The uid to put on a log item written for `uid` now: [`DELETED_UID`] if the account is
/// gone (a held result released after its owner left).
pub fn log_uid<S: Store + ?Sized>(store: &S, uid: &str) -> StoreResult<String> {
    Ok(match store.get_user(uid)? {
        Some(_) => uid.to_string(),
        None => DELETED_UID.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::{GithubProfile, issue_token, upsert_user};
    use crate::store::{BotItem, BotSource, BotState, MemStore, TokenKind, UserPatch};

    const NOW: u64 = 1_792_843_200;

    fn bot(id: &str, owner: &str) -> BotItem {
        BotItem {
            id: id.into(),
            author: "Ann".into(),
            owner: Some(owner.into()),
            homepage: None,
            description: None,
            divisions: vec![],
            versions: vec![],
            current: None,
            state: BotState::Active,
            created: NOW,
            source: BotSource::Submit,
        }
    }

    fn profile() -> GithubProfile {
        GithubProfile {
            id: 1,
            login: "ann".into(),
            name: Some("Ann".into()),
            created_at: Some(1_300_000_000),
        }
    }

    fn setup() -> (MemStore, User) {
        let store = MemStore::new();
        upsert_user(&store, &profile(), NOW).unwrap();
        store.put_bot(&bot("a.Mine", "g1")).unwrap();
        // Claimed by someone else since: not touched.
        store.put_bot(&bot("a.Other", "g2")).unwrap();
        let patch = UserPatch {
            bots: Some(vec!["a.Mine".into(), "a.Other".into(), "a.Gone".into()]),
            ..UserPatch::default()
        };
        store.patch_user("g1", &patch).unwrap();
        for n in 1..=3 {
            issue_token(&store, "g1", TokenKind::Upload, "x", &[n; 32], NOW).unwrap();
        }
        let user = store.get_user("g1").unwrap().unwrap();
        (store, user)
    }

    #[test]
    fn deletes_the_user_and_keeps_or_removes_the_bots() {
        for bots in [DeletedBots::Keep, DeletedBots::Remove] {
            let (store, user) = setup();
            let current = store.list_tokens("g1").unwrap()[0].hash.clone();
            let config = Config::default();
            let log = delete(&store, &config, &user, bots, Some(&current), NOW * 1000).unwrap();
            assert_eq!(store.get_user("g1").unwrap(), None);
            assert!(store.list_tokens("g1").unwrap().is_empty());
            let mine = store.get_bot("a.Mine").unwrap().unwrap();
            assert_eq!(mine.owner, None);
            let removed = bots == DeletedBots::Remove;
            assert_eq!(mine.state == BotState::Removed, removed);
            assert_eq!(log.len(), usize::from(removed));
            let other = store.get_bot("a.Other").unwrap().unwrap();
            assert_eq!(other.owner.as_deref(), Some("g2"));
            assert_eq!(other.state, BotState::Active);
            // Again: no error. No penalty, so nothing is held.
            delete(&store, &config, &user, bots, None, NOW * 1000).unwrap();
            assert_eq!(store.get_hold("g1").unwrap(), None);
            let back = upsert_user(&store, &profile(), NOW + 60).unwrap();
            assert_eq!((back.created, back.bots.len()), (NOW + 60, 0));
        }
    }

    #[test]
    fn a_penalty_survives_until_its_window_ends() {
        let (store, mut user) = setup();
        let config = Config::default();
        let window = u64::from(config.rep.ban_window_days) * DAY;
        user.reputation = Reputation {
            rep: 70,
            state: UserState::Quarantined,
            mismatch_times: vec![NOW - window - 1, NOW - 5],
            mismatches: 2,
            ..Reputation::default()
        };
        delete(&store, &config, &user, DeletedBots::Keep, None, NOW * 1000).unwrap();
        let back = upsert_user(&store, &profile(), NOW + 60).unwrap();
        assert_eq!(back.reputation.state, UserState::Quarantined);
        assert_eq!(back.reputation.mismatch_times, [NOW - 5]);
        assert_eq!(back.reputation.rep, 0);
        // After the window (the TTL may not have deleted the item yet).
        store.delete_user("g1").unwrap();
        let back = upsert_user(&store, &profile(), NOW + window).unwrap();
        assert_eq!(back.reputation, Reputation::default());
    }

    #[test]
    fn covers_only_what_was_posted_before() {
        let (_, user) = setup();
        let deletion = Deletion::new(&user, DeletedBots::Keep, NOW * 1000);
        let item = |uid: &str, ms: u64| LogItem {
            engine: 1,
            hour: 0,
            sort: format!("{ms:013}#b"),
            uid: uid.into(),
            records: vec![],
            seeds: vec![],
            battles: 0,
            held: false,
            ttl: 0,
        };
        assert!(deletion.covers(&item("g1", NOW * 1000 - 5)));
        assert!(!deletion.covers(&item("g1", NOW * 1000 + SETTLE_MS)));
        assert!(!deletion.covers(&item("g2", NOW * 1000 - 5)));
        assert!(!deletion.ready(NOW * 1000) && deletion.ready(NOW * 1000 + SETTLE_MS));
        assert!(!deletion.finished());
    }
}
