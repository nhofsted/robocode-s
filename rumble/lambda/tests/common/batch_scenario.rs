// SPDX-License-Identifier: EPL-2.0

//! The `batch` Lambda's scenario, run on the in-memory services (`tests/batch.rs`) and on
//! DynamoDB Local and the S3 mock (`tests/aws_local.rs`): a synthetic 50-bot 1v1 rumble
//! with three hours of result log; plan (fold, plan file, state, probation pass and
//! probation work); publish (data files checked against the core's types and, with Node,
//! against `types.ts`; unchanged bot files not rewritten); a crash between the plan file
//! and the state, rerun, folds nothing twice; a ban writes corrections (resumably, in
//! several runs) that cancel the user's battles; a takedown removes the jar, the
//! recordings and the slot item and invalidates them.

use rumble_core::account::{self, Deletion};
use rumble_core::api::{DeletedBots, UserUpdateRequest};
use rumble_core::bots;
use rumble_core::data::{
    Archive, BotDetails, Contributors, Llm, LlmUse, Rankings, RumbleIndex, VersionDetails,
};
use rumble_core::ids::{Authors, Division, WeightClass};
use rumble_core::map::StyleMap;
use rumble_core::plan::Plan;
use rumble_core::record::{Entry, Record};
use rumble_core::state::State;
use rumble_core::store::{
    BotItem, BotSource, BotState, DELETED_UID, LOG_TTL, LogItem, Reputation, SYSTEM_UID, SlotEntry,
    SlotStatus, Store, User, UserState, VerifyKind, VersionItem, VersionState, hour_key,
};
use rumble_lambda::batch::cleanup::CleanupReport;
use rumble_lambda::batch::map::MapReport;
use rumble_lambda::batch::plan::{PlanReport, state_key};
use rumble_lambda::batch::publish::PublishReport;
use rumble_lambda::batch::{Batch, Mode, Services};
use rumble_lambda::cloudfront::MemCdn;
use rumble_lambda::fetch::MemFetcher;
use rumble_lambda::s3::{Bucket, Fetched, IMMUTABLE, JAR_TYPE, Objects, TRACK_TYPE};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// 2026-10-24T12:05:00Z, when the hourly plan runs.
pub const T0: u64 = 1_792_843_200 + 300;
const HOURS: [u32; 3] = [2026102409, 2026102410, 2026102411];
const BOTS: u32 = 50;

pub struct World {
    pub store: Arc<dyn Store + Send + Sync>,
    pub objects: Arc<dyn Objects>,
    pub cdn: Arc<MemCdn>,
    pub fetcher: Arc<MemFetcher>,
    pub clock: Arc<AtomicU64>,
    /// Milliseconds the clock moves on every reading (for the time budget).
    pub tick: Arc<AtomicU64>,
}

impl World {
    pub fn new(store: Arc<dyn Store + Send + Sync>, objects: Arc<dyn Objects>) -> World {
        World {
            store,
            objects,
            cdn: Arc::new(MemCdn::new()),
            fetcher: Arc::new(MemFetcher::new()),
            clock: Arc::new(AtomicU64::new(T0 * 1000)),
            tick: Arc::new(AtomicU64::new(0)),
        }
    }

    fn set(&self, unix: u64) {
        self.clock.store(unix * 1000, Ordering::SeqCst);
    }

    fn now_ms(&self) -> u64 {
        self.clock.load(Ordering::SeqCst)
    }

    fn batch(&self, budget_ms: u64) -> Batch {
        let clock = self.clock.clone();
        let tick = self.tick.clone();
        let counter = AtomicU64::new(1);
        let mut batch = Batch::new(Services {
            store: Box::new(self.store.clone()),
            objects: Box::new(self.objects.clone()),
            cdn: Box::new(self.cdn.clone()),
            fetcher: Box::new(self.fetcher.clone()),
            clock: Box::new(move || clock.fetch_add(tick.load(Ordering::SeqCst), Ordering::SeqCst)),
            sleep: Box::new(|_| {}),
            random: Box::new(move || {
                Sha256::digest(counter.fetch_add(1, Ordering::SeqCst).to_le_bytes()).into()
            }),
        });
        batch.budget_ms = budget_ms;
        batch
    }

    fn plan(&self) -> PlanReport {
        let value = self.batch(u64::MAX).run(Mode::Plan).expect("plan");
        serde_json::from_value(value).expect("plan report")
    }

    fn publish(&self) -> PublishReport {
        serde_json::from_value(self.batch(u64::MAX).run(Mode::Publish).expect("publish"))
            .expect("publish report")
    }

    fn cleanup(&self, budget_ms: u64) -> CleanupReport {
        serde_json::from_value(self.batch(budget_ms).run(Mode::Cleanup).expect("cleanup"))
            .expect("cleanup report")
    }

    fn get(&self, bucket: Bucket, key: &str) -> Option<Vec<u8>> {
        match self.objects.get(bucket, key, None).unwrap() {
            Fetched::Found { bytes, .. } => Some(bytes),
            _ => None,
        }
    }

    fn json<T: for<'de> serde::Deserialize<'de>>(&self, key: &str) -> T {
        let bytes = self
            .get(Bucket::Site, key)
            .unwrap_or_else(|| panic!("{key} missing"));
        serde_json::from_slice(&bytes).unwrap_or_else(|e| panic!("{key}: {e}"))
    }

    fn state(&self) -> State {
        State::from_bytes(
            &self
                .get(Bucket::State, &state_key(2, Division::OneVsOne))
                .expect("pairings.bin"),
        )
        .unwrap()
    }
}

fn sha(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn class(vid: u32) -> WeightClass {
    [
        WeightClass::Nano,
        WeightClass::Micro,
        WeightClass::Mini,
        WeightClass::Mega,
    ][vid as usize % 4]
}

fn version(vid: u32, bot: u32, version: &str, state: VersionState) -> VersionItem {
    VersionItem {
        vid,
        bot: format!("syn.Bot{bot}"),
        version: version.to_string(),
        sha256: sha(&format!("jar {vid}")),
        size: 1000 + u64::from(vid),
        codesize: Some([200, 700, 1400, 3000][vid as usize % 4]),
        class: class(vid),
        divisions: vec![Division::OneVsOne],
        state,
        probation_battles: 0,
        probation_failures: 0,
        class_name: format!("syn.Bot{bot}"),
        created: T0 - 86_400 + u64::from(vid),
        retired: None,
        url: None,
        colors: None,
        released: None,
        nondeterministic: None,
        disagreements: 0,
        llm: match bot {
            10 => Some(LlmUse::Generated),
            20 => Some(LlmUse::Assisted),
            30 => Some(LlmUse::None),
            _ => None,
        }
        .map(|usage| Llm { usage, model: None }),
        java: None,
    }
}

fn user(uid: &str, country: &str, battles: u64, hidden: bool, created: u64) -> User {
    User {
        uid: uid.to_string(),
        login: format!("login-{uid}"),
        name: String::new(),
        country: country.to_string(),
        github_id: uid[1..].parse().unwrap(),
        github_created: None,
        admin: false,
        trusted: false,
        hidden,
        bots: vec![],
        battles,
        last_post: None,
        first_post: None,
        created,
        reputation: Reputation {
            rep: 60,
            state: UserState::New,
            ..Reputation::default()
        },
    }
}

/// A 1v1 record: the stronger (higher vid) bot scores more.
fn battle(a: u32, b: u32, noise: f32) -> Record {
    let strength = |v: u32| if v > 50 { 25.0 } else { v as f32 };
    let pct = (50.0 + (strength(a) - strength(b)) * 0.8 + noise).clamp(5.0, 95.0);
    let firsts = (35.0 * pct / 100.0).round() as u16;
    Record {
        division: Division::OneVsOne,
        weight: 1,
        uid: String::new(),
        contestants: vec![
            Entry {
                vid: a,
                score: pct * 40.0,
                firsts,
            },
            Entry {
                vid: b,
                score: (100.0 - pct) * 40.0,
                firsts: 35 - firsts,
            },
        ],
        failed: None,
        trusted: true,
    }
}

struct Lcg(u64);

impl Lcg {
    fn next(&mut self, n: u32) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) % u64::from(n)) as u32
    }
}

/// Every record put into the log, with its poster.
struct Posted {
    records: Vec<(String, Record)>,
}

fn post(
    store: &dyn Store,
    posted: &mut Posted,
    hour: u32,
    k: u32,
    uid: &str,
    records: Vec<Record>,
    held: bool,
) {
    let start = rumble_core::batch::hour_start(hour).unwrap();
    let mut bytes = Vec::new();
    for r in &records {
        r.encode(&mut bytes);
    }
    let seeds: Vec<i64> = (0..records.len())
        .map(|i| i64::from(hour) * 1000 + i64::from(k) * 100 + i as i64)
        .collect();
    store
        .append_log(&LogItem {
            engine: 2,
            hour,
            sort: format!("{:013}#b-{uid}-{k}", (start + u64::from(k)) * 1000),
            uid: uid.to_string(),
            records: bytes,
            battles: records.len() as u32,
            seeds,
            held,
            ttl: start + LOG_TTL,
        })
        .unwrap();
    if !held {
        posted
            .records
            .extend(records.into_iter().map(|r| (uid.to_string(), r)));
    }
}

fn setup(world: &World) -> Posted {
    let store = world.store.as_ref();
    for vid in 1..=BOTS {
        assert_eq!(store.next_vid().unwrap(), vid);
        store
            .put_version(&version(vid, vid, "1.0", VersionState::Active))
            .unwrap();
    }
    // syn.Bot1 2.0 has finished its probation battles; syn.Bot2 2.0 has none yet.
    assert_eq!(store.next_vid().unwrap(), 51);
    store
        .put_version(&version(51, 1, "2.0", VersionState::Probation))
        .unwrap();
    assert_eq!(store.next_vid().unwrap(), 52);
    store
        .put_version(&version(52, 2, "2.0", VersionState::Probation))
        .unwrap();
    for bot in 1..=BOTS {
        let versions = match bot {
            1 => vec![51, 1],
            2 => vec![52, 2],
            _ => vec![bot],
        };
        store
            .put_bot(&BotItem {
                id: format!("syn.Bot{bot}"),
                author: format!("Author {bot}"),
                owner: (bot == 3).then(|| "g101".to_string()),
                homepage: Some(format!("https://example.org/{bot}")),
                description: Some("a synthetic bot".into()),
                divisions: vec![Division::OneVsOne],
                versions,
                current: Some(bot),
                state: BotState::Active,
                created: T0 - 86_400,
                source: BotSource::Import,
            })
            .unwrap();
    }
    for u in [
        user("g101", "NL", 400, false, T0 - 30 * 86_400),
        user("g102", "", 180, false, T0 - 6 * 3600),
        user("g103", "be", 50, true, T0 - 30 * 86_400),
        user("g104", "de", 20, false, T0 - 30 * 86_400),
    ] {
        store.create_user(&u).unwrap();
    }
    let quarantined = Reputation {
        state: UserState::Quarantined,
        ..Reputation::default()
    };
    store.set_reputation("g104", 0, &quarantined).unwrap();

    let mut posted = Posted {
        records: Vec::new(),
    };
    let mut rng = Lcg(42);
    let pair = |rng: &mut Lcg| loop {
        let (a, b) = (1 + rng.next(BOTS), 1 + rng.next(BOTS));
        if a != b {
            return (a, b);
        }
    };
    for &hour in &HOURS {
        let mut k = 0;
        for (uid, items) in [("g101", 6), ("g102", 3)] {
            for _ in 0..items {
                let records = (0..20)
                    .map(|_| {
                        let (a, b) = pair(&mut rng);
                        battle(a, b, rng.next(9) as f32 - 4.0)
                    })
                    .collect();
                post(store, &mut posted, hour, k, uid, records, false);
                k += 1;
            }
        }
        // A quarantined user's battles are held: never folded.
        let held = (0..5).map(|_| battle(3, 4, 0.0)).collect();
        post(store, &mut posted, hour, k, "g104", held, true);
        k += 1;
        if hour == HOURS[1] {
            // syn.Bot1 2.0's ten probation battles (a verifier's).
            let records = (0..10).map(|i| battle(51, 20 + i, 0.0)).collect();
            post(store, &mut posted, hour, k, "g101", records, false);
        }
    }
    posted
}

/// The pairing state the folding should produce from `records` (the removed versions
/// dropped; retired ones keep theirs).
fn expected_state(records: &[(String, Record)], dropped: &[u32]) -> State {
    let mut state = State::new(1, Division::OneVsOne, 0);
    for (uid, record) in records {
        state.fold_from(record, 0, uid);
    }
    state.drop_versions(&dropped.iter().copied().collect());
    state
}

fn assert_same_pairings(actual: &State, expected: &State) {
    assert_eq!(actual.battles, expected.battles, "battles");
    let a = actual.sorted_pairings();
    let e = expected.sorted_pairings();
    assert_eq!(a.len(), e.len(), "pairings");
    for ((ka, pa), (ke, pe)) in a.iter().zip(&e) {
        assert_eq!((ka, pa.n), (ke, pe.n));
        assert!((pa.s - pe.s).abs() < 1e-6, "{ka:?}: {} vs {}", pa.s, pe.s);
    }
}

/// Writes the site's data files under `dir` (as /data/v1) and type-checks them with
/// `web/scripts/check-rumble-data.mjs`, if Node and the web dependencies are there.
fn check_with_node(world: &World, keys: &[String], dir: &Path) {
    let web = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web");
    if !web.join("node_modules/typescript").exists() {
        eprintln!("skipping the types.ts check: web/node_modules has no typescript");
        return;
    }
    let _ = std::fs::remove_dir_all(dir);
    for key in keys {
        let path = dir.join(key.strip_prefix("data/v1/").unwrap());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, world.get(Bucket::Site, key).unwrap()).unwrap();
    }
    let output = match std::process::Command::new("node")
        .arg(web.join("scripts/check-rumble-data.mjs"))
        .arg(dir)
        .output()
    {
        Ok(output) => output,
        Err(e) => {
            eprintln!("skipping the types.ts check: no node ({e})");
            return;
        }
    };
    assert!(
        output.status.success(),
        "types.ts check failed:\n{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    eprintln!("{}", String::from_utf8_lossy(&output.stdout).trim());
}

pub fn run(world: &World, data_dir: &Path) {
    let store = world.store.as_ref();
    let posted = setup(world);
    // Counted records per hour (g101 and g102), to build the expected states.
    let per_hour: usize = 9 * 20;
    let first_two: Vec<(String, Record)> = posted.records[..2 * per_hour + 10].to_vec();

    // ---- plan at 12:05: hours 09 and 10 are folded, 11 is not over long enough. ----
    let report = world.plan();
    assert_eq!(report.hours.first(), Some(&2026102311));
    assert_eq!(report.hours.last(), Some(&2026102410));
    let division = &report.divisions[0];
    assert_eq!(division.done, 2026102410);
    assert_eq!(division.last_hour_battles, 190);
    assert_eq!(division.hourly, 285, "1.5 × the last hour's battles");
    let state = world.state();
    assert_same_pairings(&state, &expected_state(&first_two, &[]));
    let plan = Plan::from_bytes(
        &world
            .get(Bucket::State, "state/e2/1v1/plan.json.gz")
            .unwrap(),
    )
    .unwrap();
    assert_eq!(plan.bots.len(), 52, "50 active, 2 on probation");
    assert_eq!(plan.probation, vec![51, 52]);
    assert_eq!(
        plan.pairs.iter().map(|p| p.2).sum::<u32>(),
        plan.hourly,
        "quotas sum to the target"
    );
    assert!(plan.top.is_empty(), "no snapshot yet");
    // syn.Bot1 2.0 passed probation: active, the bot's current, 1.0 retired.
    assert_eq!(
        store.get_version(51).unwrap().unwrap().state,
        VersionState::Active
    );
    let old = store.get_version(1).unwrap().unwrap();
    assert_eq!((old.state, old.retired), (VersionState::Retired, Some(T0)));
    assert_eq!(
        store.get_bot("syn.Bot1").unwrap().unwrap().current,
        Some(51)
    );
    // syn.Bot2 2.0 got its ten probation battles in the queue.
    let queue = store.query_verify(2, None, 100).unwrap();
    assert_eq!(queue.len(), 10);
    assert!(queue.iter().all(|i| i.kind == VerifyKind::Probation
        && i.bots.len() == 2
        && i.bots.contains(&52)
        && !i.bots.contains(&2)));
    assert_eq!(report.probation_items, 10);
    // The queue isn't filled again on the next run.
    world.set(T0 + 120);
    assert_eq!(world.plan().probation_items, 0);
    assert_eq!(store.query_verify(2, None, 100).unwrap().len(), 10);

    // ---- publish at 12:08. ----
    world.set(T0 + 180);
    let report = world.publish();
    assert!(report.plan.hours.is_empty());
    let index: RumbleIndex = world.json("data/v1/rumbles.json");
    let ids: Vec<&str> = index.rumbles.iter().map(|r| r.id.as_str()).collect();
    // Masked ranks the bots of 1v1 (none of its battles ran here).
    assert_eq!(
        ids,
        vec![
            "1v1",
            "1v1-mini",
            "1v1-micro",
            "1v1-nano",
            "1v1-ai",
            "1v1-human",
            "masked",
            "masked-mini",
            "masked-micro",
            "masked-nano",
            "masked-ai",
            "masked-human"
        ]
    );
    assert_eq!(index.rumbles[0].bots, 50);
    assert_eq!(index.rumbles[6].bots, 50);
    assert_eq!(index.rumbles[6].battles, 0);
    // The AI rumble ranks the declared bots by the division's battles.
    assert_eq!(index.rumbles[0].authors, None);
    assert_eq!(index.rumbles[4].authors, Some(Authors::Ai));
    assert_eq!(index.rumbles[5].authors, Some(Authors::Human));
    assert_eq!(index.rumbles[5].bots, 48);
    let auto: Rankings = world.json("data/v1/rankings/1v1-ai.json");
    let mut members: Vec<&str> = auto.bots.iter().map(|r| r.id.as_str()).collect();
    members.sort_unstable();
    assert_eq!(members, vec!["syn.Bot10", "syn.Bot20"]);
    let rankings: Rankings = world.json("data/v1/rankings/1v1.json");
    assert_eq!(rankings.bots.len(), 50);
    assert_eq!(rankings.bots[0].rank, 1);
    assert!(
        rankings.bots[0].id == "syn.Bot50" || rankings.bots[0].id == "syn.Bot49",
        "the strongest bots lead: {}",
        rankings.bots[0].id
    );
    let one: Vec<&str> = rankings
        .bots
        .iter()
        .filter(|r| r.id == "syn.Bot1")
        .map(|r| r.version.as_str())
        .collect();
    assert_eq!(one, vec!["2.0"], "the new version is ranked");
    let nano: Rankings = world.json("data/v1/rankings/1v1-nano.json");
    assert!(nano.bots.len() < 50 && !nano.bots.is_empty());

    // ---- the style maps, from the published rankings. ----
    let mapped: MapReport =
        serde_json::from_value(world.batch(u64::MAX).run(Mode::Map).expect("map")).unwrap();
    assert!(mapped.deferred.is_empty());
    assert!(mapped.maps.iter().any(|m| m.rumble == "1v1"), "{mapped:?}");
    // Human has a map of its own; two AI bots are too few for one.
    assert!(mapped.maps.iter().any(|m| m.rumble == "1v1-human"));
    assert!(mapped.skipped.iter().any(|r| r == "1v1-ai"), "{mapped:?}");
    let human: StyleMap = world.json("data/v1/map/1v1-human.json");
    assert!(human.bots.iter().all(|b| b.id != "syn.Bot10"));
    let map: StyleMap = world.json("data/v1/map/1v1.json");
    assert_eq!(map.engine_version, 2);
    assert_eq!(map.bots.len() + map.unplaced.len(), rankings.bots.len());
    for bot in &map.bots {
        assert!(rankings.bots.iter().any(|r| r.id == bot.id));
        assert!(bot.x.abs() <= 1.0 && bot.y.abs() <= 1.0);
        assert!(
            bot.near
                .iter()
                .all(|&(j, d)| (j as usize) < map.bots.len() && d >= 0.0)
        );
    }
    assert!(
        world.get(Bucket::State, "state/e2/map/1v1.json").is_some(),
        "the model is kept for the next run"
    );
    let again: MapReport =
        serde_json::from_value(world.batch(u64::MAX).run(Mode::Map).expect("map")).unwrap();
    let iterations = |r: &MapReport| {
        r.maps
            .iter()
            .find(|m| m.rumble == "1v1")
            .map(|m| m.iterations)
    };
    assert!(
        iterations(&again).unwrap().0 < iterations(&mapped).unwrap().0,
        "the second run starts from the first's model"
    );
    let bot3: BotDetails = world.json("data/v1/bots/syn.Bot3.json");
    assert_eq!(bot3.author.github.as_deref(), Some("login-g101"));
    assert_eq!(bot3.author.country.as_deref(), Some("nl"));
    assert_eq!(bot3.rumbles["1v1"].history.len(), 1);
    let bot1: BotDetails = world.json("data/v1/bots/syn.Bot1.json");
    let versions: Vec<&str> = bot1.versions.iter().map(|v| v.version.as_str()).collect();
    assert_eq!(versions, vec!["2.0", "1.0"]);
    assert!(bot1.versions[1].retired_at.is_some());
    // The retired 1.0 has a version file: its pairings against today's members.
    let shared = bot1.versions[1].shared["1v1"];
    assert!(shared > 0);
    assert!(bot1.versions[0].shared.is_empty());
    let v1_file: VersionDetails = world.json(&format!(
        "data/v1/versions/syn.Bot1/{}.json",
        &bot1.versions[1].sha256[..16]
    ));
    assert_eq!(
        (v1_file.id.as_str(), v1_file.version.as_str()),
        ("syn.Bot1", "1.0")
    );
    assert_eq!(v1_file.rumbles["1v1"].shared, shared);
    assert!(
        v1_file.rumbles["1v1"]
            .pairings
            .iter()
            .all(|p| p.opponent != "syn.Bot1")
    );
    assert_eq!(report.version_files_written, 1);
    let contributors: Contributors = world.json("data/v1/contributors.json");
    let logins: Vec<&str> = contributors
        .contributors
        .iter()
        .map(|c| c.login.as_str())
        .collect();
    assert_eq!(
        logins,
        vec!["login-g101", "login-g102", "login-g104"],
        "the users that posted"
    );
    assert_eq!(contributors.contributors[0].tier, "verifier");
    assert_eq!(contributors.contributors[2].tier, "quarantined");
    let archive: Archive = world.json("data/v1/archive.json");
    assert_eq!(archive.bots.len(), 50);
    let one = archive.bots.iter().find(|b| b.id == "syn.Bot1").unwrap();
    let listed: Vec<(&str, &str)> = one
        .versions
        .iter()
        .map(|v| (v.version.as_str(), v.state.as_str()))
        .collect();
    assert_eq!(listed, vec![("2.0", "active"), ("1.0", "retired")]);
    assert_eq!(report.bot_files_written, 50);
    assert!(
        world
            .get(Bucket::State, "state/e2/snapshots/1v1/2026-10-24.json")
            .is_some()
    );
    assert!(world.cdn.paths().contains(&"/data/v1/*".to_string()));
    let data_keys = world.objects.list(Bucket::Site, "data/v1/").unwrap();
    check_with_node(world, &data_keys, data_dir);
    // A second run the same day changes no bot file: none is written.
    world.set(T0 + 190);
    let again = world.publish();
    assert_eq!(
        (again.bot_files_written, again.bot_files_unchanged),
        (0, 50)
    );
    assert_eq!(
        (again.version_files_written, again.version_files_unchanged),
        (0, 1)
    );
    // The plan now has `top` from the snapshot.
    world.set(T0 + 200);
    world.plan();
    let plan = Plan::from_bytes(
        &world
            .get(Bucket::State, "state/e2/1v1/plan.json.gz")
            .unwrap(),
    )
    .unwrap();
    assert_eq!(plan.top.len(), 50, "50 bots, all in the top 50");
    // publish wrote the slot pairs of the general 1v1 rumble; the plan carries them.
    let pairs: serde_json::Value = serde_json::from_slice(
        &world
            .get(Bucket::State, "state/e2/1v1/slot-pairs.json")
            .unwrap(),
    )
    .unwrap();
    let pairs = pairs["pairs"].as_array().unwrap();
    assert!(!pairs.is_empty() && pairs.len() <= 50 * 15);
    assert!(pairs.iter().all(|p| p[0].as_u64() < p[1].as_u64()));
    assert_eq!(plan.slot_pairs.len(), pairs.len());

    // ---- a crash after the plan file, before the state: the rerun folds hour 11 once. ----
    world.set(T0 + 3600);
    let before = world
        .get(Bucket::State, &state_key(2, Division::OneVsOne))
        .unwrap();
    let report = world.plan();
    assert_eq!(report.hours, vec![2026102411]);
    let once = world.state();
    world
        .objects
        .put(
            Bucket::State,
            &state_key(2, Division::OneVsOne),
            &before,
            "application/octet-stream",
            None,
        )
        .unwrap();
    assert_eq!(world.plan().hours, vec![2026102411]);
    let rerun = world.state();
    assert_eq!(rerun.done, 2026102411);
    assert_same_pairings(&rerun, &once);
    assert!(world.plan().hours.is_empty(), "nothing left to fold");
    assert_same_pairings(&world.state(), &once);
    assert_same_pairings(&once, &expected_state(&posted.records, &[]));

    // Recordings: of the retired syn.Bot1 1.0, of syn.Bot7 (taken down below), of others.
    let v7 = store.get_version(7).unwrap().unwrap();
    let v9 = store.get_version(9).unwrap().unwrap();
    let v1 = store.get_version(1).unwrap().unwrap();
    let dir = |v: &VersionItem| format!("{}_{}", v.bot, &v.sha256[..16]);
    let rec7 = format!("rec/e2/1v1/{}/{}/a-0.track", dir(&v7), dir(&v9));
    let rec1 = format!("rec/e2/1v1/{}/{}/b-1.track", dir(&v1), dir(&v9));
    let rec_other = format!("rec/e2/1v1/{}/{}/a-0.track", dir(&v9), dir(&v9));
    for key in [&rec7, &rec1, &rec_other] {
        world
            .objects
            .put(Bucket::Jars, key, b"track", TRACK_TYPE, Some(IMMUTABLE))
            .unwrap();
    }

    // ---- a ban: corrections for every counted record of g102, over several runs. ----
    world.set(T0 + 3660);
    bots::update_user(
        store,
        &UserUpdateRequest {
            uid: "g102".into(),
            state: Some("ban".into()),
            ..UserUpdateRequest::default()
        },
        world.now_ms(),
    )
    .unwrap();
    world.tick.store(50, Ordering::SeqCst);
    let mut runs = 0;
    let ban = loop {
        runs += 1;
        let report = world.cleanup(150);
        let ban = report.bans.into_iter().find(|b| b.uid == "g102").unwrap();
        if ban.finished || runs > 40 {
            break ban;
        }
    };
    world.tick.store(0, Ordering::SeqCst);
    assert!(ban.finished && runs > 1, "{runs} runs");
    // The first of those runs cleaned the retired version: its recording is gone, not
    // invalidated (it is no secret).
    assert!(!world.objects.exists(Bucket::Jars, &rec1).unwrap());
    assert!(world.objects.exists(Bucket::Jars, &rec_other).unwrap());
    assert!(world.cdn.paths().iter().all(|p| !p.starts_with("/rec/")));
    assert_eq!(ban.corrected, 3 * 60);
    let correction_hour = hour_key(world.now_ms() / 1000);
    let corrections: Vec<LogItem> = store
        .query_log(2, correction_hour)
        .unwrap()
        .into_iter()
        .filter(|i| i.uid == SYSTEM_UID)
        .collect();
    let sorts: HashSet<&str> = corrections.iter().map(|i| i.sort.as_str()).collect();
    assert_eq!(sorts.len(), corrections.len());
    assert_eq!(
        corrections.iter().map(|i| i.battles).sum::<u32>(),
        180,
        "written once"
    );
    // Another run does nothing more.
    assert!(world.cleanup(u64::MAX).bans.is_empty());
    // Folded (once their hour is over), the corrections remove g102's battles.
    world.set(T0 + 3 * 3600);
    world.plan();
    let without: Vec<(String, Record)> = posted
        .records
        .iter()
        .filter(|(uid, _)| uid != "g102")
        .cloned()
        .collect();
    assert_same_pairings(&world.state(), &expected_state(&without, &[]));

    // ---- a takedown: jar, recordings and slot item go, CloudFront forgets them. ----
    let jar = format!("jars/{}.jar", v7.sha256);
    world
        .objects
        .put(Bucket::Jars, &jar, b"PK jar", JAR_TYPE, Some(IMMUTABLE))
        .unwrap();
    let slot = "1v1.7.9.a.0".to_string();
    store
        .update_slots(
            2,
            Division::OneVsOne,
            "7#9",
            &[(slot.clone(), None)],
            &[(
                slot,
                SlotEntry {
                    status: SlotStatus::Filled,
                    batch: "b-x".into(),
                    index: 0,
                    round: 0,
                    sha256_b64: "x".into(),
                    size: 5,
                    claim_until: 0,
                    seed: 1,
                    order: vec![7, 9],
                },
            )],
            false,
        )
        .unwrap();
    bots::remove(store, "syn.Bot7", "the author asked", world.now_ms()).unwrap();
    let report = world.cleanup(u64::MAX);
    assert_eq!(report.jars_deleted, 1);
    assert_eq!(report.recordings_deleted, 1);
    assert_eq!(report.slot_items_deleted, 1);
    assert_eq!(report.versions_cleaned, vec![7]);
    assert!(!world.objects.exists(Bucket::Jars, &jar).unwrap());
    assert!(!world.objects.exists(Bucket::Jars, &rec7).unwrap());
    assert!(world.objects.exists(Bucket::Jars, &rec_other).unwrap());
    assert!(
        store
            .get_slots(2, Division::OneVsOne, "7#9")
            .unwrap()
            .is_none()
    );
    let paths = world.cdn.paths();
    assert!(paths.contains(&format!("/{jar}")), "{paths:?}");
    assert!(paths.contains(&format!("/{rec7}")), "{paths:?}");
    assert!(!paths.contains(&format!("/{rec1}")), "retired: not secret");
    // Done once: the next run has nothing to clean.
    let again = world.cleanup(u64::MAX);
    assert!(again.versions_cleaned.is_empty() && again.invalidated.is_empty());
    // The next publish drops the bot and its file.
    world.set(T0 + 3 * 3600 + 600);
    let report = world.publish();
    assert_eq!(report.bot_files_deleted, 1);
    assert!(
        world
            .get(Bucket::Site, "data/v1/bots/syn.Bot7.json")
            .is_none()
    );
    let rankings: Rankings = world.json("data/v1/rankings/1v1.json");
    assert!(rankings.bots.iter().all(|r| r.id != "syn.Bot7"));
    let archive: Archive = world.json("data/v1/archive.json");
    assert!(archive.bots.iter().all(|b| b.id != "syn.Bot7"));
    let contributors: Contributors = world.json("data/v1/contributors.json");
    assert!(
        contributors
            .contributors
            .iter()
            .all(|c| c.login != "login-g102"),
        "banned"
    );

    // ---- a purge: every counted battle of one version, up to the last hour, is cancelled. ----
    let purged = posted
        .records
        .iter()
        .flat_map(|(uid, r)| r.contestants.iter().map(move |e| (uid, e.vid)))
        .find(|(uid, vid)| *uid != "g102" && *vid != 1 && *vid != 7)
        .map(|(_, vid)| vid)
        .expect("a version to purge");
    let version = store.get_version(purged).unwrap().unwrap();
    world.set(T0 + 4 * 3600);
    let until = hour_key(world.now_ms() / 1000 - 3600);
    let request = rumble_core::api::PurgeRequest {
        id: "rules3".into(),
        versions: vec![rumble_core::api::PurgeVersion {
            bot: version.bot.clone(),
            version: version.version.clone(),
        }],
        until,
        reason: "rules 3".into(),
        all_recordings: true,
        dry_run: false,
        division: None,
    };
    let answer = bots::purge(store, &request, world.now_ms()).unwrap();
    assert_eq!(answer.vids, vec![purged]);
    // A track and its slot item, of versions that aren't purged: they go all the same.
    assert!(world.objects.exists(Bucket::Jars, &rec_other).unwrap());
    let other_slot = "1v1.9.9.a.0".to_string();
    store
        .update_slots(
            2,
            Division::OneVsOne,
            "9#9",
            &[(other_slot.clone(), None)],
            &[(
                other_slot,
                SlotEntry {
                    status: SlotStatus::Filled,
                    batch: "b-y".into(),
                    index: 0,
                    round: 0,
                    sha256_b64: "y".into(),
                    size: 5,
                    claim_until: 0,
                    seed: 2,
                    order: vec![9, 9],
                },
            )],
            false,
        )
        .unwrap();
    world.tick.store(50, Ordering::SeqCst);
    let mut runs = 0;
    let purge = loop {
        runs += 1;
        // The steps before take their share of the budget first.
        let report = world.cleanup(1000);
        let purge = report
            .purges
            .into_iter()
            .find(|p| p.id == "rules3")
            .unwrap();
        // A day of partitions (down to the version's registration), a few a run.
        if purge.finished || runs > 200 {
            break purge;
        }
    };
    world.tick.store(0, Ordering::SeqCst);
    assert!(purge.finished && runs > 1, "{runs} runs");
    assert!(
        world
            .objects
            .list(Bucket::Jars, "rec/e2/")
            .unwrap()
            .is_empty(),
        "every recording is gone"
    );
    assert!(
        store
            .get_slots(2, Division::OneVsOne, "9#9")
            .unwrap()
            .is_none()
    );
    assert!(world.cdn.paths().contains(&"/rec/e2/*".to_string()));
    let counted = posted
        .records
        .iter()
        .filter(|(uid, r)| {
            uid != "g102" && r.failed.is_none() && r.contestants.iter().any(|e| e.vid == purged)
        })
        .count() as u64;
    assert!(counted > 0);
    assert_eq!(purge.corrected, counted, "each counted battle once");
    assert!(world.cleanup(u64::MAX).purges.is_empty(), "done once");
    assert_eq!(
        bots::purge(store, &request, world.now_ms())
            .unwrap_err()
            .code,
        rumble_core::api::ErrorCode::Conflict
    );
    // A purge of Masked only: the version's battles here are all 1v1 and melee, and stay.
    let other = posted
        .records
        .iter()
        .filter(|(uid, r)| uid != "g102" && r.failed.is_none())
        .flat_map(|(_, r)| r.contestants.iter().map(|e| e.vid))
        .find(|vid| ![1, 7, purged].contains(vid))
        .expect("another version");
    let other_version = store.get_version(other).unwrap().unwrap();
    let masked = rumble_core::api::PurgeRequest {
        id: "names".into(),
        versions: vec![rumble_core::api::PurgeVersion {
            bot: other_version.bot.clone(),
            version: other_version.version.clone(),
        }],
        all_recordings: false,
        division: Some(Division::Masked),
        ..request.clone()
    };
    assert_eq!(
        bots::purge(store, &masked, world.now_ms()).unwrap().vids,
        vec![other]
    );
    let names = loop {
        let report = world.cleanup(u64::MAX);
        if let Some(p) = report.purges.into_iter().find(|p| p.id == "names")
            && p.finished
        {
            break p;
        }
    };
    assert_eq!(names.corrected, 0, "no Masked battle, nothing corrected");
    // Folded, the corrections take the version's battles out of the pairing state.
    world.set(T0 + 6 * 3600);
    world.plan();
    let kept: Vec<(String, Record)> = posted
        .records
        .iter()
        .filter(|(uid, r)| uid != "g102" && r.contestants.iter().all(|e| e.vid != purged))
        .cloned()
        .collect();
    assert_same_pairings(&world.state(), &expected_state(&kept, &[7]));
    delete_account(world);
}

/// `POST me/delete` of `g101`, who owns syn.Bot3 and posted most of the log, as the `api`
/// does it, then `cleanup` in short runs, and a new account of the same person.
fn delete_account(world: &World) {
    let store = world.store.as_ref();
    let config = rumble_core::Config::default();
    let old_engine = LogItem {
        engine: 1,
        hour: HOURS[0],
        sort: format!("{:013}#old", (T0 - 3 * 3600) * 1000),
        uid: "g101".into(),
        records: vec![],
        seeds: vec![],
        battles: 0,
        held: false,
        ttl: T0 + LOG_TTL,
    };
    store.append_log(&old_engine).unwrap();
    // The snapshot of today and the users index hold the uid.
    world.publish();
    let before = world.state();
    let holds_uid = || {
        let mut keys = world.objects.list(Bucket::State, "state/").unwrap();
        keys.retain(|k| {
            k.ends_with(".json")
                && String::from_utf8_lossy(&world.get(Bucket::State, k).unwrap()).contains("g101")
        });
        keys
    };
    assert!(holds_uid().len() >= 2, "{:?}", holds_uid());

    let mut user = store.get_user("g101").unwrap().unwrap();
    user.bots = vec!["syn.Bot3".into()];
    let now_ms = world.now_ms();
    let deletion = Deletion::new(&user, DeletedBots::Keep, now_ms);
    let bytes = serde_json::to_vec(&deletion).unwrap();
    world
        .objects
        .put(
            Bucket::State,
            &deletion.key(),
            &bytes,
            "application/json",
            None,
        )
        .unwrap();
    account::delete(store, &config, &user, deletion.bots, None, now_ms).unwrap();
    assert!(
        world.cleanup(u64::MAX).deletions.is_empty(),
        "too fresh: posts may be in flight"
    );

    // The person is back: what they post now is theirs.
    world.set(now_ms / 1000 + 3600);
    let again = user_again(world);
    let mut runs = 0;
    world.tick.store(10, Ordering::SeqCst);
    let done = loop {
        runs += 1;
        assert!(runs < 200, "the deletion never ends");
        let report = world.cleanup(2_000);
        let deletion = report.deletions.into_iter().next().expect("a deletion");
        if deletion.finished {
            break deletion;
        }
    };
    world.tick.store(0, Ordering::SeqCst);
    assert!(runs > 1, "the budget stops a run");
    assert!(done.items >= 20, "{done:?}");
    assert!(world.cleanup(u64::MAX).deletions.is_empty(), "once");
    for hour in HOURS {
        let items = store.query_log(2, hour).unwrap();
        assert!(items.iter().all(|i| i.uid != "g101"));
        assert!(items.iter().any(|i| i.uid == DELETED_UID));
    }
    let old = store.query_log(1, HOURS[0]).unwrap();
    assert_eq!(old[0].uid, DELETED_UID, "the previous engine's log too");
    let kept = store.query_log(2, again.hour).unwrap();
    assert!(kept.iter().any(|i| i.sort == again.sort && i.uid == "g101"));
    assert_eq!(store.get_bot("syn.Bot3").unwrap().unwrap().owner, None);

    // Gone for good, no file of the state names the account, and the rankings stay.
    store.delete_user("g101").unwrap();
    world.publish();
    let contributors: Contributors = world.json("data/v1/contributors.json");
    assert!(
        contributors
            .contributors
            .iter()
            .all(|c| c.login != "login-g101")
    );
    let bot3: BotDetails = world.json("data/v1/bots/syn.Bot3.json");
    assert_eq!(bot3.author.github, None);
    assert_same_pairings(&world.state(), &before);
}

/// `g101` signs in again and posts an (empty) log item.
fn user_again(world: &World) -> LogItem {
    let now = world.now_ms() / 1000;
    let store = world.store.as_ref();
    store.create_user(&user("g101", "", 0, false, now)).unwrap();
    let item = LogItem {
        engine: 2,
        hour: hour_key(now),
        sort: format!("{:013}#again", now * 1000),
        uid: "g101".into(),
        records: vec![],
        seeds: vec![],
        battles: 0,
        held: false,
        ttl: now + LOG_TTL,
    };
    store.append_log(&item).unwrap();
    item
}

/// A rumble that moves from engine version 1 to 2 (ADR 0036): the old averages rank the
/// bots at first, fade as pairings are fought again, and go once all have been.
pub fn run_move(world: &World) {
    let store = world.store.as_ref();
    // Bots 1 to 4 are ranked; vid 5 is a retired version of bot 4.
    for vid in 1..=5 {
        store.next_vid().unwrap();
        let (bot, name, state) = match vid {
            5 => (4, "0.9", VersionState::Retired),
            _ => (vid, "1.0", VersionState::Active),
        };
        store.put_version(&version(vid, bot, name, state)).unwrap();
    }
    for bot in 1..=4 {
        store
            .put_bot(&BotItem {
                id: format!("syn.Bot{bot}"),
                author: "A".into(),
                owner: None,
                homepage: None,
                description: None,
                divisions: vec![Division::OneVsOne],
                versions: if bot == 4 { vec![4, 5] } else { vec![bot] },
                current: Some(bot),
                state: BotState::Active,
                created: T0 - 86_400,
                source: BotSource::Import,
            })
            .unwrap();
    }
    let log = |engine: u32, hour: u32, battles: &[(u32, u32, f32)]| {
        let mut records = Vec::new();
        for &(a, b, noise) in battles {
            battle(a, b, noise).encode(&mut records);
        }
        store
            .append_log(&LogItem {
                engine,
                hour,
                sort: format!("{hour}#b"),
                uid: "g101".into(),
                records,
                battles: battles.len() as u32,
                seeds: vec![0; battles.len()],
                held: false,
                ttl: T0 + LOG_TTL,
            })
            .unwrap();
    };
    let config = |json: &[u8]| {
        world
            .objects
            .put(
                Bucket::State,
                "state/config.json",
                json,
                "application/json",
                None,
            )
            .unwrap();
    };
    let ranked = [(1, 2), (1, 3), (1, 4), (2, 3), (2, 4), (3, 4)];
    let moving = || {
        let index: RumbleIndex = world.json("data/v1/rumbles.json");
        let rumble = index.rumbles.iter().find(|r| r.id == "1v1").unwrap();
        assert_eq!(rumble.engine_version, 2);
        (
            rumble.battles,
            rumble.moving.map(|m| (m.from, m.fought, m.pairings)),
        )
    };
    // Bot 1's score against bot 2, and the battles behind it.
    let score = || {
        let bot: BotDetails = world.json("data/v1/bots/syn.Bot1.json");
        let p = &bot.rumbles["1v1"].pairings;
        let p = p.iter().find(|p| p.opponent == "syn.Bot2").unwrap();
        (p.score, p.battles)
    };
    let aps = || {
        let rankings: Rankings = world.json("data/v1/rankings/1v1.json");
        let row = |r: &rumble_core::data::RankingRow| (r.id.clone(), r.metrics.aps);
        rankings.bots.iter().map(row).collect::<Vec<_>>()
    };
    let retired = format!("data/v1/versions/syn.Bot4/{}.json", &sha("jar 5")[..16]);

    // ---- engine 1 ----
    config(br#"{"engineVersion": 1}"#);
    let mut old: Vec<_> = ranked.iter().map(|&(a, b)| (a, b, 0.0)).collect();
    old.extend([(5, 1, 0.0), (5, 2, 0.0)]);
    log(1, HOURS[0], &old);
    world.publish();
    let before = aps();
    let (old_score, _) = score();
    assert!(world.get(Bucket::Site, &retired).is_some());

    // ---- the switch: the same ranking, from the old averages ----
    config(b"{}");
    world.set(T0 + 3600);
    world.publish();
    assert_eq!(aps(), before);
    assert_eq!(moving(), (0, Some((1, 0, 6))));
    assert_eq!(score(), (old_score, 0));
    let plan = world
        .get(Bucket::State, "state/e2/1v1/plan.json.gz")
        .unwrap();
    let plan = Plan::from_bytes(&plan).unwrap();
    assert_eq!(plan.pairs.len(), 6, "every pairing is to be fought again");
    assert!(!plan.top.is_empty(), "from the old snapshots");

    // ---- one pairing again, and a late result of engine 1 for another ----
    log(2, 2026102412, &[(1, 2, 30.0)]);
    log(1, 2026102412, &[(3, 4, 20.0)]);
    world.set(T0 + 2 * 3600);
    world.publish();
    assert_eq!(moving(), (1, Some((1, 1, 6))));
    let new_score = old_score + 30.0;
    let (blend, battles) = score();
    assert_eq!(battles, 1);
    assert!((blend - (new_score + 0.5 * old_score) / 1.5).abs() < 0.01);
    let old_state = world.get(Bucket::State, &state_key(1, Division::OneVsOne));
    let old_state = State::from_bytes(&old_state.unwrap()).unwrap();
    assert_eq!(old_state.pairing(3, 4).unwrap().n, 2, "the late result");
    assert_eq!(
        world.state().pairing(3, 4),
        None,
        "engines are stored apart"
    );

    // ---- the rest: the old averages go, but for the retired version ----
    log(
        2,
        2026102413,
        &ranked[1..]
            .iter()
            .map(|&(a, b)| (a, b, 0.0))
            .collect::<Vec<_>>(),
    );
    world.set(T0 + 3 * 3600);
    let report = world.publish();
    assert!(report.plan.log.iter().any(|l| l.contains("every pairing")));
    assert_eq!(moving(), (6, None));
    let (after, _) = score();
    assert!(
        (after - new_score).abs() < 0.01,
        "{after} is only the new battle"
    );
    let version: VersionDetails = world.json(&retired);
    assert_eq!(version.rumbles["1v1"].pairings.len(), 2);

    // It stays finished.
    world.set(T0 + 4 * 3600);
    world.publish();
    assert_eq!(moving(), (6, None));
}

/// A plan and a publish of `bots` bots that all met: on engine 2 (`old` false), or on engine
/// 1 and half of them again on engine 2. For measuring memory and time.
pub fn run_large(world: &World, bots: u32, old: bool) {
    let store = world.store.as_ref();
    for vid in 1..=bots {
        store.next_vid().unwrap();
        store
            .put_version(&version(vid, vid, "1.0", VersionState::Active))
            .unwrap();
        store
            .put_bot(&BotItem {
                id: format!("syn.Bot{vid}"),
                author: "A".into(),
                owner: None,
                homepage: None,
                description: None,
                divisions: vec![Division::OneVsOne],
                versions: vec![vid],
                current: Some(vid),
                state: BotState::Active,
                created: T0 - 86_400,
                source: BotSource::Import,
            })
            .unwrap();
    }
    let put = |engine: u32, division: Division, share: u32| {
        let mut state = State::new(engine, division, HOURS[1]);
        for a in 1..=bots {
            for b in (a + 1..=bots).filter(|b| (a + b) % 2 < share) {
                let mut record = battle(1 + a % 50, 1 + b % 50, 0.0);
                record.division = division;
                record.contestants[0].vid = a;
                record.contestants[1].vid = b;
                state.fold(&record, 0);
            }
        }
        let key = state_key(engine, division);
        let bytes = state.to_bytes();
        world
            .objects
            .put(
                Bucket::State,
                &key,
                &bytes,
                "application/octet-stream",
                None,
            )
            .unwrap();
    };
    for division in [Division::OneVsOne, Division::Masked] {
        put(2, division, if old { 1 } else { 2 });
        if old {
            put(1, division, 2);
        }
    }
    let status = || {
        let text = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
        let peak = text.lines().find(|l| l.starts_with("VmHWM")).unwrap_or("");
        peak.to_string()
    };
    eprintln!("before: {}", status());
    let start = std::time::Instant::now();
    world.publish();
    eprintln!("old {old}: {:?}, {}", start.elapsed(), status());
}
