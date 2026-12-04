// SPDX-License-Identifier: EPL-2.0

//! The batch `tags` mode: tracks found through the recordings index files, features cached
//! per track, the time budget, and the published file.

use robocode_s_replay::{POS_SCALE, RobotFrame, RobotState, Track, encode};
use rumble_core::store::MemStore;
use rumble_core::tags::{FeatureCache, StyleTags};
use rumble_lambda::batch::tags::TagsReport;
use rumble_lambda::batch::{Batch, Mode, Services};
use rumble_lambda::cloudfront::MemCdn;
use rumble_lambda::fetch::MemFetcher;
use rumble_lambda::s3::{Bucket, Fetched, MemObjects, Objects};
use serde_json::json;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// A 300-turn round: robot 0 sits still at the left, robot 1 drives up and down at the right.
fn track() -> Vec<u8> {
    let frames = (0..300)
        .map(|t: i64| {
            let y = 100 + (t % 80) * 8;
            vec![
                RobotFrame {
                    x: 100 * POS_SCALE,
                    y: 300 * POS_SCALE,
                    energy: 100,
                    ..Default::default()
                },
                RobotFrame {
                    state: RobotState::Active,
                    x: 700 * POS_SCALE,
                    y: y * POS_SCALE,
                    energy: 100,
                    ..Default::default()
                },
            ]
        })
        .collect();
    encode(&Track {
        engine_version: 1,
        width: 800,
        height: 600,
        gun_cooling_milli: 100,
        frames,
        bullets: vec![],
    })
}

struct World {
    objects: Arc<MemObjects>,
    clock: Arc<AtomicU64>,
    tick: Arc<AtomicU64>,
}

impl World {
    fn batch(&self, budget_ms: u64) -> Batch {
        let clock = self.clock.clone();
        let tick = self.tick.clone();
        let mut batch = Batch::new(Services {
            store: Box::new(Arc::new(MemStore::new())),
            objects: Box::new(self.objects.clone()),
            cdn: Box::new(Arc::new(MemCdn::new())),
            fetcher: Box::new(Arc::new(MemFetcher::new())),
            clock: Box::new(move || clock.fetch_add(tick.load(Ordering::SeqCst), Ordering::SeqCst)),
            sleep: Box::new(|_| {}),
            random: Box::new(|| [0; 32]),
        });
        batch.budget_ms = budget_ms;
        batch
    }

    fn run(&self, budget_ms: u64) -> TagsReport {
        serde_json::from_value(self.batch(budget_ms).run(Mode::Tags).expect("tags")).unwrap()
    }

    fn json<T: serde::de::DeserializeOwned>(&self, bucket: Bucket, key: &str) -> T {
        match self.objects.get(bucket, key, None).unwrap() {
            Fetched::Found { bytes, .. } => serde_json::from_slice(&bytes).unwrap(),
            other => panic!("{key}: {other:?}"),
        }
    }
}

fn row(id: &str, rank: u32) -> serde_json::Value {
    json!({"id": id, "version": "1.0", "author": "a", "country": null, "rank": rank,
        "pairings": 1, "battles": 1, "rankWeekAgo": null, "aps": 50.0, "pwin": 50.0,
        "survival": 50.0, "glicko": 1500.0, "glickoRd": 50.0, "anpp": 50.0, "vote": 0.0})
}

fn put(objects: &MemObjects, bucket: Bucket, key: &str, bytes: &[u8]) {
    objects
        .put(bucket, key, bytes, "application/octet-stream", None)
        .unwrap();
}

/// Two ranked bots, a.Sitter and b.Mover, with 10 recorded rounds of each other; a.Sitter
/// is robot 0 of every track.
fn world() -> World {
    let objects = Arc::new(MemObjects::new());
    let rankings = json!({"schema": 1, "rumble": "1v1", "generatedAt": "2026-12-04T00:00:00Z",
        "engineVersion": 1, "bots": [row("a.Sitter", 1), row("b.Mover", 2)]});
    put(
        &objects,
        Bucket::Site,
        "data/v1/rankings/1v1.json",
        &serde_json::to_vec(&rankings).unwrap(),
    );
    let rounds = |me: u8| -> Vec<serde_json::Value> {
        (0..10)
            .map(|i| json!([format!("a-{i}"), i, "1", 100, me]))
            .collect()
    };
    for (bot, sha, opp, opp_sha, me) in [
        ("a.Sitter", "aaaa", "b.Mover", "bbbb", 0),
        ("b.Mover", "bbbb", "a.Sitter", "aaaa", 1),
    ] {
        let index = json!({"schema": 1, "engine": 1, "bot": bot, "version": "1.0", "sha16": sha,
            "pairs": [{"opp": opp, "oppVersion": "1.0", "oppSha16": opp_sha, "rounds": rounds(me)}]});
        put(
            &objects,
            Bucket::Site,
            &format!("data/v1/rec/1v1/{bot}.json"),
            &serde_json::to_vec(&index).unwrap(),
        );
    }
    let track = track();
    for i in 0..10 {
        put(
            &objects,
            Bucket::Jars,
            &format!("rec/e1/1v1/a.Sitter_aaaa/b.Mover_bbbb/a-{i}.track"),
            &track,
        );
    }
    World {
        objects,
        clock: Arc::new(AtomicU64::new(1_796_000_000_000)),
        tick: Arc::new(AtomicU64::new(0)),
    }
}

#[test]
fn tags_from_recordings_cached_per_track() {
    let world = world();
    // Only 2 of the picked rounds per opponent are read.
    let first = world.run(u64::MAX);
    assert_eq!(
        (
            first.bots,
            first.tracks,
            first.tracks_read,
            first.tracks_pending
        ),
        (2, 2, 2, 0)
    );
    // Too few rounds for a profile (6 needed).
    assert_eq!(first.profiled, 0);
    let file: StyleTags = world.json(Bucket::Site, "data/v1/tags/1v1.json");
    assert_eq!(file.tags[0].id, "rammer");
    assert!(file.bots.is_empty());
    let cache: FeatureCache = world.json(Bucket::State, "state/e1/tags/1v1.json");
    assert_eq!(cache.tracks.len(), 2);
    assert!(
        cache
            .tracks
            .values()
            .all(|r| r[0].is_some() && r[1].is_some())
    );

    // A second run reads nothing new.
    assert_eq!(world.run(u64::MAX).tracks_read, 0);
}

#[test]
fn tags_need_enough_rounds_and_respect_the_budget() {
    let world = world();
    // Five opponents' worth of rounds for each bot: more tracks of the same pair under other
    // opponent names (the index lists them as separate opponents).
    let track = track();
    for bot in ["a.Sitter", "b.Mover"] {
        let me = if bot == "a.Sitter" { 0 } else { 1 };
        let pairs: Vec<serde_json::Value> = (0..5)
            .map(|k| {
                let (opp, sha) = if bot == "a.Sitter" {
                    (format!("b.Mover{k}"), "bbbb")
                } else {
                    (format!("a.Sitter{k}"), "aaaa")
                };
                let rounds: Vec<serde_json::Value> = (0..2)
                    .map(|i| json!([format!("a-{i}"), i, "1", 100, me]))
                    .collect();
                json!({"opp": opp, "oppVersion": "1.0", "oppSha16": sha, "rounds": rounds})
            })
            .collect();
        let sha = if bot == "a.Sitter" { "aaaa" } else { "bbbb" };
        let index = json!({"schema": 1, "engine": 1, "bot": bot, "version": "1.0",
            "sha16": sha, "pairs": pairs});
        put(
            &world.objects,
            Bucket::Site,
            &format!("data/v1/rec/1v1/{bot}.json"),
            &serde_json::to_vec(&index).unwrap(),
        );
        for k in 0..5 {
            for i in 0..2 {
                let key = if bot == "a.Sitter" {
                    format!("rec/e1/1v1/a.Sitter_aaaa/b.Mover{k}_bbbb/a-{i}.track")
                } else {
                    format!("rec/e1/1v1/a.Sitter{k}_aaaa/b.Mover_bbbb/a-{i}.track")
                };
                put(&world.objects, Bucket::Jars, &key, &track);
            }
        }
    }
    // Out of time before the first step: nothing read, all pending.
    world.tick.store(10, Ordering::SeqCst);
    let starved = world.run(5);
    assert_eq!((starved.tracks_read, starved.tracks_pending), (0, 20));
    world.tick.store(0, Ordering::SeqCst);

    let report = world.run(u64::MAX);
    assert_eq!((report.tracks_read, report.profiled), (20, 2));
    let file: StyleTags = world.json(Bucket::Site, "data/v1/tags/1v1.json");
    assert_eq!(
        file.bots.get("a.Sitter").map(Vec::as_slice),
        Some(&["stationary".to_string()][..])
    );
    assert!(
        !file
            .bots
            .get("b.Mover")
            .is_some_and(|t| t.contains(&"stationary".to_string()))
    );
}
