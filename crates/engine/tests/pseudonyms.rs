// SPDX-License-Identifier: EPL-2.0

//! Pseudonyms (ADR 0034): with `hide_enemy_names` and `pseudonyms`, a robot sees its enemy
//! under one made-up robot name for the whole battle, and the battle plays out as it does
//! with classic's `#<index>`.

use robocode_s_engine::{Battle, BattleRules, Commands, Event, RobotSetup};

fn setup(name: &str) -> RobotSetup {
    RobotSetup {
        name: name.to_string(),
        full_class_name: name.split(' ').next().unwrap_or(name).to_string(),
        advanced: true,
        team_robot: false,
        droid: false,
        sentry: false,
        leader: false,
        team: None,
    }
}

/// Runs a 1v1 of spinning robots; per viewer, every name it scanned, and the final energies.
fn run(rules: BattleRules, seed: i64) -> (Vec<Vec<String>>, Vec<u64>) {
    let setups = vec![setup("a.Alpha 1.0"), setup("b.Beta 2.0")];
    let mut battle = Battle::new(rules.clone(), setups, seed);
    let mut seen = vec![Vec::new(), Vec::new()];
    while battle.round < rules.num_rounds {
        battle.start_round();
        let mut turns = 0;
        while !battle.is_round_over() && turns < 300 {
            turns += 1;
            for i in 0..2 {
                battle.set_commands(
                    i,
                    Commands {
                        radar_turn_remaining: 1.0,
                        body_turn_remaining: 0.3,
                        distance_remaining: 50.0,
                        ..Commands::default()
                    },
                );
            }
            battle.step();
            for (viewer, names) in seen.iter_mut().enumerate() {
                for event in battle.take_events(viewer) {
                    if let Event::ScannedRobot { name, .. } = event
                        && !names.contains(&name)
                    {
                        names.push(name);
                    }
                }
                battle.take_bullet_updates(viewer);
            }
        }
        battle.finish_round();
    }
    let energies = battle.robots.iter().map(|r| r.energy.to_bits()).collect();
    (seen, energies)
}

#[test]
fn robots_see_one_pseudonym_for_the_whole_battle() {
    let rules = BattleRules {
        num_rounds: 3,
        hide_enemy_names: true,
        pseudonyms: true,
        ..BattleRules::default()
    };
    let (seen, _) = run(rules.clone(), 20261220);
    for (viewer, names) in seen.iter().enumerate() {
        assert_eq!(names.len(), 1, "robot {viewer} saw {names:?}");
        let name = &names[0];
        assert!(!name.starts_with('#') && name.contains('.') && name.contains(' '));
        assert!(!name.contains("Alpha") && !name.contains("Beta"), "{name}");
    }
    assert_ne!(seen[0], seen[1]);
    // The same seed, the same pseudonyms; another seed, others.
    assert_eq!(run(rules.clone(), 20261220).0, seen);
    assert_ne!(run(rules, 20261221).0, seen);
}

#[test]
fn pseudonyms_change_only_the_names() {
    let numbered = BattleRules {
        num_rounds: 2,
        hide_enemy_names: true,
        ..BattleRules::default()
    };
    let pseudonyms = BattleRules {
        pseudonyms: true,
        ..numbered.clone()
    };
    let (seen, energies) = run(numbered.clone(), 7);
    assert_eq!(seen, [["#1"], ["#0"]]);
    assert_eq!(
        run(pseudonyms, 7).1,
        energies,
        "the battle's random draws are unchanged"
    );
    // Without hide_enemy_names, pseudonyms change nothing.
    let open = BattleRules {
        hide_enemy_names: false,
        pseudonyms: true,
        ..numbered
    };
    assert_eq!(run(open, 7).0, [["b.Beta 2.0"], ["a.Alpha 1.0"]]);
}
