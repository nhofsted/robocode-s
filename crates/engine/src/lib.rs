// SPDX-License-Identifier: EPL-2.0

//! Deterministic Robocode battle engine, bit-exact with classic Robocode 1.14.0
//! (docs/engine-spec.md, ADR 0003).
//!
//! A pure simulation with no I/O, threads or clocks. Robots' decisions come in as
//! [`Commands`]; each [`Battle::step`] runs one turn and produces [`Event`]s.

/// Version of the engine as far as battle outcomes go (design §4.4). Bump it with every
/// change that can alter a battle's outcome: rules and physics, the PRNG, fuel counting and
/// its calibration (including the Java-side constants in `clients/java-determinism`, so every
/// `DETERMINISTIC_RULES` bump), java-compat behaviour, the pinned JRE. Separate from the
/// protocol version and the release version.
///
/// 1: classic 1.11.1 to 1.13.0. 2: classic 1.14.0 (ADR 0035).
pub const ENGINE_VERSION: u32 = 2;

/// How users see an engine version: the newest classic Robocode release whose battles it
/// fights. Stored data, the protocol and the rumble's API keep the integer.
pub fn engine_name(version: u32) -> String {
    match version {
        1 => "1.13.0".to_string(),
        2 => "1.14.0".to_string(),
        0 => "unknown".to_string(),
        // A newer release's: its classic version isn't known here.
        v => format!("#{v}"),
    }
}

pub mod battle;
pub mod commands;
pub mod events;
mod java;
mod pseudonym;
pub mod rules;
pub mod stats;
pub mod utils;

pub use battle::{
    Battle, BattleRules, Bullet, BulletKind, BulletState, BulletStatus, Robot, RobotSetup,
    RobotState, RobotStatus,
};
pub use commands::{BulletCommand, Commands, TeamMessage};
pub use events::{BulletInfo, Event, Results};
pub use robocode_s_java_random as java_random;
pub use stats::Statistics;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_engine_has_the_name_of_its_classic_version() {
        assert_eq!(engine_name(1), "1.13.0");
        assert_eq!(engine_name(ENGINE_VERSION), "1.14.0");
        assert_eq!(engine_name(99), "#99");
    }
}
