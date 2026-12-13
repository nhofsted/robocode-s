// SPDX-License-Identifier: EPL-2.0

//! Behaviour tags (ADR 0030): `data/v1/tags/<division>.json`, what each bot does in its
//! recorded rounds (`robocode_s_replay::style`), for the style map's "Colour by behaviour".
//! This module holds the file, its keys, the cache of per-round features, which rounds a
//! bot's averages come from ([`pick`]) and what is counted in all its rounds
//! ([`DuelCache`]); the batch `tags` mode reads the tracks.

use crate::ids::Division;
use crate::publish::DATA_PREFIX;
use crate::recordings::{OneVsOneFile, Pair};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Rounds read against each opponent.
pub const ROUNDS_PER_OPPONENT: usize = 2;
/// Opponents read per bot.
pub const OPPONENTS: usize = 20;

/// `data/v1/tags/<division>.json` (`StyleTags` in `types.ts`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StyleTags {
    pub schema: u32,
    pub division: String,
    pub generated_at: String,
    /// The tags in legend order.
    pub tags: Vec<StyleTag>,
    /// The tags of each bot that has any, in legend order.
    pub bots: BTreeMap<String, Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StyleTag {
    pub id: String,
    pub name: String,
    pub description: String,
}

pub fn tags_key(division: Division) -> String {
    format!("{DATA_PREFIX}/tags/{}.json", division.as_str())
}

/// The cache of per-round features in the state bucket.
pub fn cache_key(engine: u32, division: Division) -> String {
    format!("state/e{engine}/tags/{}.json", division.as_str())
}

/// The features of both robots of each track read, by track key (a track never changes).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FeatureCache {
    /// `robocode_s_replay::style::FEATURES_VERSION` of the rows: another version is dropped.
    pub features_version: u32,
    /// Per track, robot 0's and robot 1's features (`null`: the round gives none: too short,
    /// undecodable or gone).
    pub tracks: BTreeMap<String, [Option<Vec<f64>>; 2]>,
}

/// What was counted in all recordings (`robocode_s_replay::style::Duel`) in the state
/// bucket.
pub fn duels_key(engine: u32, division: Division) -> String {
    format!("state/e{engine}/tags/{}-duels.json", division.as_str())
}

/// The counts of every recorded pairing, by its key prefix ([`pairings`]).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DuelCache {
    /// `robocode_s_replay::style::DUELS_VERSION` of the counts: another version is dropped.
    pub duels_version: u32,
    pub pairings: BTreeMap<String, PairingDuels>,
}

/// The rounds counted (track file names without `.track`), and over them the counts
/// (`Duel::to_array`) of the pairing's first-sorting bot and of the other; empty while no
/// round could be decoded.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PairingDuels(pub Vec<String>, pub [Vec<u32>; 2]);

/// A bot's recorded rounds against one opponent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pairing {
    /// The tracks' key prefix, the same in both bots' indexes.
    pub dir: String,
    /// 0 if the bot is the first-sorting of the two, else 1.
    pub side: usize,
    /// The other bot's id.
    pub opp: String,
    /// Each round's track file name (without `.track`) and the robot index in it of the
    /// first-sorting bot.
    pub rounds: Vec<(String, u8)>,
}

/// All recorded pairings of a bot.
pub fn pairings(file: &OneVsOneFile) -> Vec<Pairing> {
    file.pairs
        .iter()
        .filter(|p| !p.rounds.is_empty())
        .map(|p| {
            let side = usize::from(file.bot > p.opp);
            Pairing {
                dir: pairing_dir(file, p),
                side,
                opp: p.opp.clone(),
                rounds: p
                    .rounds
                    .iter()
                    .map(|r| (r.0.clone(), if side == 0 { r.4 } else { 1 - r.4.min(1) }))
                    .collect(),
            }
        })
        .collect()
}

/// The key prefix of a pairing's tracks: the bot whose id sorts first comes first.
fn pairing_dir(file: &OneVsOneFile, p: &Pair) -> String {
    let me = format!("{}_{}", file.bot, file.sha16);
    let opp = format!("{}_{}", p.opp, p.opp_sha16);
    let (a, b) = if file.bot <= p.opp {
        (me, opp)
    } else {
        (opp, me)
    };
    format!("rec/e{}/1v1/{a}/{b}", file.engine)
}

/// A round a bot is judged by: the track's key and the bot's robot index in it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Pick {
    pub key: String,
    pub me: u8,
}

/// The rounds of a bot's recordings index to judge it by: [`ROUNDS_PER_OPPONENT`] from each
/// of up to [`OPPONENTS`] opponents, spread evenly over the index's lists (so the picks stay
/// put as recordings are added).
pub fn pick(file: &OneVsOneFile) -> Vec<Pick> {
    let pairs: Vec<_> = file.pairs.iter().filter(|p| !p.rounds.is_empty()).collect();
    let mut picks = Vec::new();
    for p in spread(&pairs, OPPONENTS) {
        let dir = pairing_dir(file, p);
        for r in spread(&p.rounds, ROUNDS_PER_OPPONENT) {
            picks.push(Pick {
                key: format!("{dir}/{}.track", r.0),
                me: r.4,
            });
        }
    }
    picks
}

/// Up to `n` items, evenly spaced.
fn spread<T>(items: &[T], n: usize) -> Vec<&T> {
    if items.len() <= n {
        return items.iter().collect();
    }
    let step = items.len() as f64 / n as f64;
    (0..n).map(|i| &items[(i as f64 * step) as usize]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recordings::{Pair, Round};

    fn pair(opp: &str, rounds: usize) -> Pair {
        Pair {
            opp: opp.into(),
            opp_version: "1".into(),
            opp_sha16: "00ff".into(),
            opp_colors: None,
            rounds: (0..rounds)
                .map(|i| Round(format!("a-{i}"), i as u32, "1".into(), 10, (i % 2) as u8))
                .collect(),
        }
    }

    #[test]
    fn picks_spread_rounds_and_opponents() {
        let mut pairs: Vec<Pair> = (0..30).map(|i| pair(&format!("o{i:02}.B"), 5)).collect();
        pairs.push(pair("a.First", 1));
        pairs.push(pair("z.Empty", 0));
        let file = OneVsOneFile {
            schema: 1,
            engine: 1,
            bot: "m.Me".into(),
            version: "1".into(),
            sha16: "abcd".into(),
            colors: None,
            pairs,
        };
        let picks = pick(&file);
        assert_eq!(picks.len(), OPPONENTS * ROUNDS_PER_OPPONENT);
        // The bot whose id sorts first is the key's first directory.
        assert_eq!(picks[0].key, "rec/e1/1v1/m.Me_abcd/o00.B_00ff/a-0.track");
        assert_eq!(picks[1].key, "rec/e1/1v1/m.Me_abcd/o00.B_00ff/a-2.track");
        assert_eq!(picks[1].me, 0);
        let small = OneVsOneFile {
            pairs: vec![pair("a.First", 1)],
            ..file
        };
        assert_eq!(
            pick(&small),
            vec![Pick {
                key: "rec/e1/1v1/a.First_00ff/m.Me_abcd/a-0.track".into(),
                me: 0
            }]
        );
        // The same pairing from the other side: the opponent sorts first, and is robot 1
        // where the bot is robot 0.
        assert_eq!(
            pairings(&small),
            vec![Pairing {
                dir: "rec/e1/1v1/a.First_00ff/m.Me_abcd".into(),
                side: 1,
                opp: "a.First".into(),
                rounds: vec![("a-0".into(), 1)]
            }]
        );
    }
}
