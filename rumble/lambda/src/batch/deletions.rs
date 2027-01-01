// SPDX-License-Identifier: EPL-2.0

//! The part of `cleanup` that finishes account deletions (spec §7.4, ADR 0038). `POST
//! me/delete` removed the account at once and left a request in `state/deletions/`; for each,
//! this walks the result log from the request's hour back to the account's first, in every
//! engine version's log, and replaces the uid on the account's items. Then the uid leaves the
//! users index and the contributors' daily counters, and the request is deleted. The request
//! file is the cursor: a run that stops resumes there, and every step can be repeated.

use super::plan::USERS_KEY;
use super::{Batch, Pace, READ_RATE, WRITE_RATE, read_units};
use crate::s3::Bucket;
use rumble_core::Config;
use rumble_core::account::{self, DELETIONS_PREFIX, Deletion};
use rumble_core::batch::UserIndex;
use rumble_core::cleanup::previous_hour;
use rumble_core::publish::UserSnapshot;
use rumble_core::store::StoreError;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeletionReport {
    /// Log items made anonymous so far.
    pub items: u64,
    pub next: u32,
    pub finished: bool,
}

/// Hours walked between saves of the cursor.
const SAVE_EVERY: u32 = 100;

/// Works the requests off within half of the job's time budget. The report and the log don't
/// name the accounts.
pub fn run(batch: &Batch, config: &Config, start_ms: u64) -> Result<Vec<DeletionReport>, String> {
    let keys = batch.objects().list(Bucket::State, DELETIONS_PREFIX)?;
    let mut reports = Vec::new();
    if keys.is_empty() {
        return Ok(reports);
    }
    let mut reads = Pace::new(batch, READ_RATE);
    let mut writes = Pace::new(batch, WRITE_RATE);
    for key in keys {
        let Some(mut deletion) = batch.read_json::<Deletion>(Bucket::State, &key)? else {
            continue;
        };
        if !deletion.ready(batch.now_ms()) {
            continue;
        }
        finish_request(batch, config, &deletion)?;
        walk(
            batch,
            config,
            &key,
            &mut deletion,
            start_ms,
            (&mut reads, &mut writes),
        )?;
        if deletion.finished() {
            forget(batch, config, &deletion.uid)?;
            batch.objects().delete(Bucket::State, &key)?;
        }
        println!(
            "cleanup: deleted account: {} log items made anonymous{}",
            deletion.items,
            if deletion.finished() { "" } else { " so far" }
        );
        reports.push(DeletionReport {
            items: deletion.items,
            next: deletion.next,
            finished: deletion.finished(),
        });
    }
    Ok(reports)
}

/// The account of a request whose call failed halfway: deleted now. One made anew since has a
/// later creation time and stays.
fn finish_request(batch: &Batch, config: &Config, deletion: &Deletion) -> Result<(), String> {
    let store = batch.store();
    let requested = deletion.requested_ms / 1000;
    let user = store.get_user(&deletion.uid).map_err(|e| e.to_string())?;
    if let Some(user) = user.filter(|u| u.created < requested) {
        let now_ms = batch.now_ms();
        let log = account::delete(store, config, &user, deletion.bots, None, now_ms)
            .map_err(|e| e.message)?;
        for line in log {
            println!("{line}");
        }
    }
    // Tokens the call didn't get to.
    for token in store
        .list_tokens(&deletion.uid)
        .map_err(|e| e.to_string())?
    {
        if token.created < requested {
            store
                .delete_token(&deletion.uid, &token.hash)
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn walk(
    batch: &Batch,
    config: &Config,
    key: &str,
    deletion: &mut Deletion,
    start_ms: u64,
    (reads, writes): (&mut Pace, &mut Pace),
) -> Result<(), String> {
    let store = batch.store();
    let mut unsaved = 0;
    while !deletion.finished() {
        if batch.now_ms().saturating_sub(start_ms) > batch.budget_ms / 2 {
            break;
        }
        let hour = deletion.next;
        for engine in 1..=config.engine_version {
            let items = store.query_log(engine, hour).map_err(|e| e.to_string())?;
            reads.take(read_units(
                items
                    .iter()
                    .map(|i| i.records.len() + 8 * i.seeds.len() + 100)
                    .sum(),
            ));
            for item in &items {
                if !deletion.covers(item) {
                    continue;
                }
                writes.take(1.0);
                match store.anonymize_log(engine, hour, &item.sort, &deletion.uid) {
                    Ok(()) | Err(StoreError::ConditionFailed) => {}
                    Err(e) => return Err(e.to_string()),
                }
                deletion.items += 1;
            }
        }
        deletion.next = previous_hour(hour);
        unsaved += 1;
        if unsaved == SAVE_EVERY {
            batch.write_state_json(key, deletion)?;
            unsaved = 0;
        }
    }
    batch.write_state_json(key, deletion)
}

/// Takes the uid out of the users index (unless the person has a new account) and of the
/// daily battle counters. The batch jobs run one at a time, so nothing else writes these.
fn forget(batch: &Batch, config: &Config, uid: &str) -> Result<(), String> {
    let back = batch.store().get_user(uid).map_err(|e| e.to_string())?;
    if back.is_none() {
        let mut users: UserIndex = batch
            .read_json(Bucket::State, USERS_KEY)?
            .unwrap_or_default();
        if users.uids.remove(uid) {
            batch.write_state_json(USERS_KEY, &users)?;
        }
    }
    for engine in 1..=config.engine_version {
        let prefix = format!("state/e{engine}/snapshots/users/");
        for key in batch.objects().list(Bucket::State, &prefix)? {
            let Some(mut counters) = batch.read_json::<UserSnapshot>(Bucket::State, &key)? else {
                continue;
            };
            if counters.remove(uid).is_some() {
                batch.write_state_json(&key, &counters)?;
            }
        }
    }
    Ok(())
}
