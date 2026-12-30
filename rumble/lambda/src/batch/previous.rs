// SPDX-License-Identifier: EPL-2.0

//! The move from the previous engine version (ADR 0036). Results of different engine
//! versions are stored apart, but a new one starts with the previous one's averages, which
//! fade as pairings are fought again (`rumble_core::state::State::view`). Until the new
//! engine has its own, the batch jobs also take the previous one's snapshots, caches and
//! recordings.

use super::Batch;
use super::plan::state_key;
use crate::s3::{Bucket, Fetched};
use rumble_core::ids::Division;
use rumble_core::state::State;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// `state/e<E>/moved.json`: the divisions in which every pairing of ranked bots was fought
/// on engine `E`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Moved {
    pub finished: BTreeSet<String>,
}

pub fn moved_key(engine: u32) -> String {
    format!("state/e{engine}/moved.json")
}

/// The engine version before `engine`; none before the first.
pub fn previous_engine(engine: u32) -> Option<u32> {
    engine.checked_sub(1).filter(|&e| e > 0)
}

/// `engine` and the one before it.
pub fn engines(engine: u32) -> impl Iterator<Item = u32> {
    [Some(engine), previous_engine(engine)]
        .into_iter()
        .flatten()
}

pub fn read_moved(batch: &Batch, engine: u32) -> Result<Moved, String> {
    Ok(batch
        .read_json(Bucket::State, &moved_key(engine))?
        .unwrap_or_default())
}

/// The previous engine version's state of a division, if there is one.
pub fn load(batch: &Batch, engine: u32, division: Division) -> Result<Option<State>, String> {
    let Some(previous) = previous_engine(engine) else {
        return Ok(None);
    };
    let key = state_key(previous, division);
    let Fetched::Found { bytes, .. } = batch.objects().get(Bucket::State, &key, None)? else {
        return Ok(None);
    };
    let state = State::from_bytes(&bytes)?;
    if state.engine != previous || state.division != division {
        return Err(format!(
            "{key} holds engine {} {}",
            state.engine, state.division
        ));
    }
    Ok(Some(state))
}

/// Puts the previous engine version's state under `state`, if there is one.
pub fn attach(batch: &Batch, state: &mut State) -> Result<(), String> {
    if let Some(base) = load(batch, state.engine, state.division)? {
        let moved = read_moved(batch, state.engine)?;
        state.set_base(base, moved.finished.contains(state.division.as_str()));
    }
    Ok(())
}

/// The state bucket's JSON at `key(engine)`, else at the previous engine version's key.
pub fn read_json<T: DeserializeOwned>(
    batch: &Batch,
    engine: u32,
    key: impl Fn(u32) -> String,
) -> Result<Option<T>, String> {
    for engine in engines(engine) {
        if let Some(value) = batch.read_json(Bucket::State, &key(engine))? {
            return Ok(Some(value));
        }
    }
    Ok(None)
}
