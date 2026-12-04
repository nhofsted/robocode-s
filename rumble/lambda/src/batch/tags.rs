// SPDX-License-Identifier: EPL-2.0

//! `tags` (daily, after `map`): the behaviour tags of the 1v1 bots (ADR 0030,
//! `rumble_core::tags`) at `data/v1/tags/1v1.json`.
//!
//! The bots are the general 1v1 rumble's ranked versions. Each is judged by up to 40 of its
//! recorded rounds ([`pick`]), found in its recordings index (`data/v1/rec/1v1/<bot>.json`,
//! which gives its robot index in each track). A track never changes, so the features of
//! both robots of each track read are cached (`state/e<E>/tags/1v1.json`) and a run reads
//! only tracks it hasn't seen: the first run about 25,000, later ones the new recordings'.
//! Reads stop at the time budget; the next run reads the rest.
//!
//! Reads: no table reads; the ranked bots' index files and the tracks, both by parallel GETs.

use super::{Batch, json_bytes};
use crate::s3::{Bucket, Fetched};
use robocode_s_replay::decode;
use robocode_s_replay::style::{self, FEATURES_VERSION, Features, Profile};
use rumble_core::Config;
use rumble_core::data::Rankings;
use rumble_core::ids::Division;
use rumble_core::publish::{DATA_CACHE, DATA_PREFIX, rankings_key};
use rumble_core::recordings::{OneVsOneFile, index_key};
use rumble_core::store::rfc3339;
use rumble_core::tags::{FeatureCache, Pick, StyleTag, StyleTags, cache_key, pick, tags_key};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Tracks fetched and measured per step (the time budget is checked between steps).
const STEP: usize = 512;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagsReport {
    /// Ranked bots of the general 1v1 rumble.
    pub bots: usize,
    /// Bots with enough measured rounds for tags.
    pub profiled: usize,
    /// Bots with at least one tag.
    pub tagged: usize,
    /// Tracks the bots are judged by.
    pub tracks: usize,
    /// Of those, read this run.
    pub tracks_read: usize,
    /// Left for the next run (time budget).
    pub tracks_pending: usize,
    pub millis: u64,
}

pub fn run(batch: &Batch, config: &Config) -> Result<TagsReport, String> {
    let engine = config.engine_version;
    let start_ms = batch.now_ms();
    let division = Division::OneVsOne;
    let mut report = TagsReport::default();

    let rankings: Option<Rankings> =
        batch.read_json(Bucket::Site, &rankings_key(division.as_str()))?;
    let Some(rankings) = rankings.filter(|r| r.engine_version == engine) else {
        return Ok(report);
    };
    report.bots = rankings.bots.len();

    // The ranked versions' rounds to judge them by.
    let index_keys: Vec<String> = rankings
        .bots
        .iter()
        .map(|row| index_key(division, &row.id))
        .collect();
    let mut picks: BTreeMap<String, Vec<Pick>> = BTreeMap::new();
    for (row, fetched) in rankings
        .bots
        .iter()
        .zip(batch.objects().get_many(Bucket::Site, &index_keys))
    {
        let Fetched::Found { bytes, .. } = fetched? else {
            continue;
        };
        let file: OneVsOneFile = serde_json::from_slice(&bytes)
            .map_err(|e| format!("{}: {e}", index_key(division, &row.id)))?;
        if file.engine == engine && file.version == row.version {
            picks.insert(row.id.clone(), pick(&file));
        }
    }
    let wanted: BTreeSet<&str> = picks.values().flatten().map(|p| p.key.as_str()).collect();
    report.tracks = wanted.len();

    // Features of the tracks: cached, or read now.
    let key = cache_key(engine, division);
    let mut cache: FeatureCache = batch
        .read_json(Bucket::State, &key)?
        .filter(|c: &FeatureCache| c.features_version == FEATURES_VERSION)
        .unwrap_or_default();
    cache.features_version = FEATURES_VERSION;
    cache.tracks.retain(|k, _| wanted.contains(k.as_str()));
    let missing: Vec<String> = wanted
        .iter()
        .filter(|k| !cache.tracks.contains_key(**k))
        .map(|k| k.to_string())
        .collect();
    for step in missing.chunks(STEP) {
        if batch.now_ms() - start_ms > batch.budget_ms {
            report.tracks_pending += step.len();
            continue;
        }
        for (k, fetched) in step
            .iter()
            .zip(batch.objects().get_many(Bucket::Jars, step))
        {
            let rows = match fetched? {
                Fetched::Found { bytes, .. } => measure(&bytes),
                _ => [None, None],
            };
            cache.tracks.insert(k.clone(), rows);
            report.tracks_read += 1;
        }
    }

    // Each bot's profile and tags.
    let mut bots = BTreeMap::new();
    for (bot, picks) in &picks {
        let rounds: Vec<Features> = picks
            .iter()
            .filter_map(|p| cache.tracks.get(&p.key)?[p.me as usize].as_ref())
            .filter_map(|row| Features::from_array(row))
            .collect();
        let Some(profile) = Profile::of(&rounds) else {
            continue;
        };
        report.profiled += 1;
        let tags = style::tags(&profile);
        if !tags.is_empty() {
            bots.insert(bot.clone(), tags.iter().map(|t| t.to_string()).collect());
        }
    }
    report.tagged = bots.len();
    let file = StyleTags {
        schema: 1,
        division: division.as_str().to_string(),
        generated_at: rfc3339(start_ms / 1000),
        tags: style::TAGS
            .iter()
            .map(|t| StyleTag {
                id: t.id.into(),
                name: t.name.into(),
                description: t.description.into(),
            })
            .collect(),
        bots,
    };
    batch.write_state_json(&key, &cache)?;
    batch.objects().put(
        Bucket::Site,
        &tags_key(division),
        &json_bytes(&file),
        "application/json",
        Some(DATA_CACHE),
    )?;
    batch.services.cdn.invalidate(
        &[format!("/{DATA_PREFIX}/tags/*")],
        &format!("tags-{start_ms}"),
    )?;
    report.millis = batch.now_ms() - start_ms;
    Ok(report)
}

/// Both robots' features of a track, rounded to 4 decimals (the cache stays small);
/// `None` for a robot the round gives none for.
fn measure(bytes: &[u8]) -> [Option<Vec<f64>>; 2] {
    let Ok(track) = decode(bytes) else {
        return [None, None];
    };
    [0, 1].map(|me| {
        style::features(&track, me).map(|f| {
            f.to_array()
                .into_iter()
                .map(|v| (v * 1e4).round() / 1e4)
                .collect()
        })
    })
}
