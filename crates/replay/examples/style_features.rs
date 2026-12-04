// SPDX-License-Identifier: EPL-2.0

//! Behaviour tags of local recordings ([`robocode_s_replay::style`]), for tuning the rules.
//!
//! `cargo run --release -p robocode-s-replay --example style_features -- ROOT < rows`
//! reads `bot<TAB>path<TAB>me` rows (track paths relative to ROOT, `me` the bot's robot index)
//! and prints, per bot, its rounds, tags and feature means as TSV.

use robocode_s_replay::decode;
use robocode_s_replay::style::{Features, Profile, features, tags};
use std::collections::BTreeMap;
use std::io::BufRead;

fn main() {
    let root = std::env::args().nth(1).expect("ROOT");
    let mut rounds: BTreeMap<String, Vec<Features>> = BTreeMap::new();
    for line in std::io::stdin().lock().lines() {
        let line = line.unwrap();
        let [bot, path, me] = line.split('\t').collect::<Vec<_>>()[..] else {
            continue;
        };
        let Ok(bytes) = std::fs::read(format!("{root}/{path}")) else {
            eprintln!("missing {path}");
            continue;
        };
        let Ok(track) = decode(&bytes) else {
            eprintln!("undecodable {path}");
            continue;
        };
        if let Some(f) = features(&track, me.parse().unwrap()) {
            rounds.entry(bot.to_string()).or_default().push(f);
        }
    }
    println!(
        "bot\trounds\ttags\tshield_rounds\tshadow_lift\t{}",
        Features::NAMES.join("\t")
    );
    for (bot, rs) in rounds {
        let Some(p) = Profile::of(&rs) else { continue };
        let means: Vec<String> = p
            .mean
            .to_array()
            .iter()
            .map(|v| format!("{v:.4}"))
            .collect();
        println!(
            "{bot}\t{}\t{}\t{:.4}\t{:.4}\t{}",
            p.rounds,
            tags(&p).join(","),
            p.shield_rounds,
            p.shadow_lift,
            means.join("\t")
        );
    }
}
