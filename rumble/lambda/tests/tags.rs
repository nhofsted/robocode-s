// SPDX-License-Identifier: EPL-2.0

//! The batch `tags` mode: tracks found through the recordings index files, features cached
//! per track, the time budget, and the published file.

use robocode_s_replay::style::Duel;
use robocode_s_replay::{
    BulletTrack, ENERGY_SCALE, POS_SCALE, RobotFrame, RobotState, Track, encode,
};
use rumble_core::results::Presigned;
use rumble_core::store::MemStore;
use rumble_core::tags::{DuelCache, FeatureCache, StyleTags};
use rumble_lambda::batch::tags::TagsReport;
use rumble_lambda::batch::{Batch, Mode, Services};
use rumble_lambda::cloudfront::MemCdn;
use rumble_lambda::fetch::MemFetcher;
use rumble_lambda::s3::{Bucket, Fetched, MemObjects, Objects, PutSpec, S3Result};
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

    // Every recording is counted for its pairing.
    assert_eq!((first.duels_read, first.duels_pending), (10, 0));

    // A second run reads nothing new.
    let second = world.run(u64::MAX);
    assert_eq!((second.tracks_read, second.duels_read), (0, 0));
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
    assert_eq!((starved.duels_read, starved.duels_pending), (0, 20));
    world.tick.store(0, Ordering::SeqCst);

    let report = world.run(u64::MAX);
    assert_eq!((report.tracks_read, report.profiled), (20, 2));
    let file: StyleTags = world.json(Bucket::Site, "data/v1/tags/1v1.json");
    assert_eq!(
        file.bots.get("a.Sitter").map(Vec::as_slice),
        Some(&["rarely-fires".to_string(), "stationary".to_string()][..])
    );
    assert!(
        !file
            .bots
            .get("b.Mover")
            .is_some_and(|t| t.contains(&"stationary".to_string()))
    );
}

/// A round in which robot `me` brakes from speed 4 into the left wall every 20 turns and
/// fires 1.59 on the turn of each hit; the other robot stands still.
fn hiding_track(me: usize) -> Vec<u8> {
    let frames = (0..300i64)
        .map(|t| {
            let k = t % 20;
            let gap = if k < 10 { 4 * k } else { (19 - k) * 4 + 2 };
            let hider = RobotFrame {
                state: if t > 0 && k == 0 {
                    RobotState::HitWall
                } else {
                    RobotState::Active
                },
                x: (18 + if k == 0 { 0 } else { gap }) * POS_SCALE,
                y: 300 * POS_SCALE,
                energy: 100,
                ..Default::default()
            };
            let other = RobotFrame {
                x: 700 * POS_SCALE,
                y: 300 * POS_SCALE,
                energy: 100,
                ..Default::default()
            };
            if me == 0 {
                vec![hider, other]
            } else {
                vec![other, hider]
            }
        })
        .collect();
    let bullets = (1..14)
        .map(|i| BulletTrack {
            owner: me as u8,
            born: i * 20,
            x: 18 * POS_SCALE,
            y: 300 * POS_SCALE,
            heading: 0,
            power: 159 * ENERGY_SCALE / 100,
            end: None,
        })
        .collect();
    encode(&Track {
        engine_version: 1,
        width: 800,
        height: 600,
        gun_cooling_milli: 100,
        frames,
        bullets,
    })
}

/// Many opponents, one of which (beyond those the averages come from) the bot hides its shots
/// from, in a round the averages don't sample.
#[test]
fn shots_hidden_from_a_single_opponent_are_found_in_all_recordings() {
    for hider in [0usize, 1] {
        let world = world();
        // m.Hider sorts before its opponents, and is robot `hider` in every track.
        let opponents: Vec<String> = (0..30).map(|i| format!("o.Opp{i:02}")).collect();
        let pairs: Vec<serde_json::Value> = opponents
            .iter()
            .map(|opp| {
                let rounds: Vec<serde_json::Value> = (0..4)
                    .map(|i| json!([format!("b-{i}"), i, "1", 100, hider]))
                    .collect();
                json!({"opp": opp, "oppVersion": "1.0", "oppSha16": "00ff", "rounds": rounds})
            })
            .collect();
        let index = json!({"schema": 1, "engine": 1, "bot": "m.Hider", "version": "1.0",
            "sha16": "cccc", "pairs": pairs});
        let seen = json!({"schema": 1, "engine": 1, "bot": "o.Opp01", "version": "1.0",
            "sha16": "00ff", "pairs": [{"opp": "m.Hider", "oppVersion": "1.0", "oppSha16": "cccc",
            "rounds": (0..4).map(|i| json!([format!("b-{i}"), i, "1", 100, 1 - hider])).collect::<Vec<_>>()}]});
        let rankings = json!({"schema": 1, "rumble": "1v1", "generatedAt": "2026-12-04T00:00:00Z",
            "engineVersion": 1, "bots": [row("m.Hider", 1), row("o.Opp01", 2)]});
        for (key, value) in [
            ("data/v1/rec/1v1/m.Hider.json", &index),
            ("data/v1/rec/1v1/o.Opp01.json", &seen),
            ("data/v1/rankings/1v1.json", &rankings),
        ] {
            let bytes = serde_json::to_vec(value).unwrap();
            put(&world.objects, Bucket::Site, key, &bytes);
        }
        let plain = track();
        let hiding = hiding_track(hider);
        for opp in &opponents {
            for i in 0..4 {
                let key = format!("rec/e1/1v1/m.Hider_cccc/{opp}_00ff/b-{i}.track");
                let hides = opp == "o.Opp01" && i == 3;
                let bytes = if hides { &hiding } else { &plain };
                put(&world.objects, Bucket::Jars, &key, bytes);
            }
        }
        // Both indexes list o.Opp01's rounds; they are read once.
        assert_eq!(world.run(u64::MAX).duels_read, 120);
        let cache: DuelCache = world.json(Bucket::State, "state/e1/tags/1v1-duels.json");
        let duels = &cache.pairings["rec/e1/1v1/m.Hider_cccc/o.Opp01_00ff"];
        assert_eq!(duels.0.len(), 4);
        let [hides, other] = duels
            .1
            .clone()
            .map(|c| Duel::from_array(c.try_into().unwrap()));
        assert_eq!((hides.rounds, hides.fired, hides.hidden), (4, 13, 13));
        assert_eq!((other.rounds, other.fired), (4, 0));
        let file: StyleTags = world.json(Bucket::Site, "data/v1/tags/1v1.json");
        assert!(file.bots["m.Hider"].contains(&"shot-hider".to_string()));
        assert!(
            !file
                .bots
                .get("o.Opp01")
                .is_some_and(|t| t.contains(&"shot-hider".to_string()))
        );
    }
}

/// Objects whose track GETs need the Lambda's runtime, as S3's do.
struct NeedsRuntime(Arc<MemObjects>);

impl Objects for NeedsRuntime {
    fn get(&self, bucket: Bucket, key: &str, if_none_match: Option<&str>) -> S3Result<Fetched> {
        self.0.get(bucket, key, if_none_match)
    }
    fn get_many(&self, bucket: Bucket, keys: &[String]) -> Vec<S3Result<Fetched>> {
        self.check();
        self.0.get_many(bucket, keys)
    }
    fn put(
        &self,
        bucket: Bucket,
        key: &str,
        bytes: &[u8],
        content_type: &str,
        cache_control: Option<&str>,
    ) -> S3Result<()> {
        self.0.put(bucket, key, bytes, content_type, cache_control)
    }
    fn put_jar(&self, key: &str, bytes: &[u8], file_name: &str) -> S3Result<()> {
        self.0.put_jar(key, bytes, file_name)
    }
    fn exists(&self, bucket: Bucket, key: &str) -> S3Result<bool> {
        self.0.exists(bucket, key)
    }
    fn head_checksum(&self, bucket: Bucket, key: &str) -> S3Result<Option<Option<String>>> {
        self.0.head_checksum(bucket, key)
    }
    fn delete(&self, bucket: Bucket, key: &str) -> S3Result<()> {
        self.0.delete(bucket, key)
    }
    fn delete_many(&self, bucket: Bucket, keys: &[String]) -> S3Result<()> {
        self.0.delete_many(bucket, keys)
    }
    fn list(&self, bucket: Bucket, prefix: &str) -> S3Result<Vec<String>> {
        self.0.list(bucket, prefix)
    }
    fn list_etags(&self, bucket: Bucket, prefix: &str) -> S3Result<Vec<(String, String)>> {
        self.0.list_etags(bucket, prefix)
    }
    fn presign_put(
        &self,
        bucket: Bucket,
        key: &str,
        spec: &PutSpec,
        expires_in: u64,
        now: u64,
    ) -> S3Result<Presigned> {
        self.0.presign_put(bucket, key, spec, expires_in, now)
    }
}

impl NeedsRuntime {
    fn check(&self) {
        tokio::runtime::Handle::current();
    }
}

/// More tracks than one step downloads, some missing: each is counted once, and the
/// downloading thread is in the runtime.
#[test]
fn many_tracks_are_read_in_overlapping_steps() {
    let world = world();
    let rounds = 1200;
    let track = track();
    for (bot, sha, opp, opp_sha, me) in [
        ("a.Sitter", "aaaa", "b.Mover", "bbbb", 0),
        ("b.Mover", "bbbb", "a.Sitter", "aaaa", 1),
    ] {
        let list: Vec<serde_json::Value> = (0..rounds)
            .map(|i| json!([format!("r-{i}"), i, "1", 100, me]))
            .collect();
        let index = json!({"schema": 1, "engine": 1, "bot": bot, "version": "1.0", "sha16": sha,
            "pairs": [{"opp": opp, "oppVersion": "1.0", "oppSha16": opp_sha, "rounds": list}]});
        let bytes = serde_json::to_vec(&index).unwrap();
        let key = format!("data/v1/rec/1v1/{bot}.json");
        put(&world.objects, Bucket::Site, &key, &bytes);
    }
    for i in (0..rounds).filter(|i| i % 100 != 7) {
        let key = format!("rec/e1/1v1/a.Sitter_aaaa/b.Mover_bbbb/r-{i}.track");
        put(&world.objects, Bucket::Jars, &key, &track);
    }
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let _guard = runtime.enter();
    let mut batch = world.batch(u64::MAX);
    batch.services.objects = Box::new(NeedsRuntime(world.objects.clone()));
    let report: TagsReport = serde_json::from_value(batch.run(Mode::Tags).unwrap()).unwrap();
    assert_eq!((report.duels_read, report.duels_pending), (rounds, 0));
    let cache: DuelCache = world.json(Bucket::State, "state/e1/tags/1v1-duels.json");
    let duels = &cache.pairings["rec/e1/1v1/a.Sitter_aaaa/b.Mover_bbbb"];
    assert_eq!(duels.0.len(), rounds);
    assert_eq!(
        Duel::from_array(duels.1[0].clone().try_into().unwrap()).rounds,
        1188
    );
}
