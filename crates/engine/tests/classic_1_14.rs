// SPDX-License-Identifier: EPL-2.0

//! What classic 1.14.0 changed in battles (ADR 0035).

use robocode_s_engine::{
    Battle, BattleRules, BulletCommand, BulletState, Commands, Event, RobotSetup, TeamMessage,
};

fn setup(name: &str, team: Option<usize>) -> RobotSetup {
    RobotSetup {
        name: name.to_string(),
        full_class_name: name.to_string(),
        advanced: true,
        team_robot: team.is_some(),
        droid: false,
        sentry: false,
        leader: false,
        team,
    }
}

fn battle(setups: Vec<RobotSetup>) -> Battle {
    let mut battle = Battle::new(BattleRules::default(), setups, 1);
    battle.start_round();
    battle
}

fn fire(id: i32, power: f64) -> Commands {
    Commands {
        bullets: vec![BulletCommand {
            id,
            power,
            assist_valid: false,
            assist_angle: 0.0,
            consumed: false,
        }],
        ..Commands::default()
    }
}

fn place(battle: &mut Battle, i: usize, x: f64, y: f64, heading: f64) {
    let r = &mut battle.robots[i];
    (r.x, r.y, r.gun_heading, r.gun_heat) = (x, y, heading, 0.0);
}

#[test]
fn a_robot_with_less_than_the_smallest_bullet_cannot_fire() {
    for (energy, fires) in [(0.0999, false), (0.1, true), (0.15, true)] {
        let mut battle = battle(vec![setup("a.A", None), setup("b.B", None)]);
        place(&mut battle, 0, 100.0, 100.0, 0.0);
        battle.robots[0].energy = energy;
        battle.set_commands(0, fire(1, 3.0));
        battle.step();
        assert_eq!(battle.bullets.len(), usize::from(fires), "{energy}");
        let left = if fires { 0.0 } else { energy };
        assert_eq!(
            battle.robots[0].energy, left,
            "a shot takes all it has left"
        );
    }
}

#[test]
fn bullets_on_one_line_hit_each_other() {
    let mut battle = battle(vec![setup("a.A", None), setup("b.B", None)]);
    let east = std::f64::consts::FRAC_PI_2;
    place(&mut battle, 0, 100.0, 582.0, east);
    place(&mut battle, 1, 700.0, 582.0, 3.0 * east);
    battle.set_commands(0, fire(1, 1.0));
    battle.set_commands(1, fire(2, 1.0));
    let mut hits = 0;
    for _ in 0..40 {
        battle.step();
        for i in 0..2 {
            battle.set_commands(i, Commands::default());
            let events = battle.take_events(i);
            hits += events
                .iter()
                .filter(|e| matches!(e, Event::BulletHitBullet { .. }))
                .count();
        }
    }
    assert_eq!(hits, 2, "one event for each owner");
    assert!(
        battle
            .bullets
            .iter()
            .all(|b| b.state != BulletState::Moving)
    );
}

#[test]
fn a_message_is_delivered_once_while_its_sender_misses_turns() {
    let team = |name| setup(name, Some(0));
    let mut battle = battle(vec![team("a.A"), team("a.B"), setup("b.C", None)]);
    let message = |n: u8| TeamMessage {
        sender: "a.A".into(),
        recipient: None,
        bytes: vec![n],
        consumed: false,
    };
    let commands = |n| Commands {
        messages: vec![message(n)],
        ..Commands::default()
    };
    battle.set_commands(0, commands(1));
    let mut received = Vec::new();
    for turn in 0..6 {
        if turn == 4 {
            // The sender is back, with another message.
            battle.set_commands(0, commands(2));
        }
        battle.step();
        let inbox = battle.take_team_messages(1);
        received.push(inbox.iter().map(|m| m.bytes[0]).collect::<Vec<_>>());
    }
    assert_eq!(received, [vec![1], vec![], vec![], vec![], vec![2], vec![]]);
}
