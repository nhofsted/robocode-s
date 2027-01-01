// SPDX-License-Identifier: EPL-2.0

//! Pure core of the rumble backend and client (docs/rumble-backend.md): no I/O, no async,
//! no randomness. Callers pass random bytes and the current time in.

pub mod account;
pub mod api;
pub mod archive;
pub mod auth;
pub mod batch;
pub mod bots;
pub mod cleanup;
pub mod codesize;
pub mod config;
pub mod data;
pub mod flags;
pub mod ids;
pub mod jar;
pub mod map;
pub mod metrics;
pub mod participants;
pub mod plan;
pub mod publish;
pub mod record;
pub mod recordings;
pub mod results;
pub mod slots;
pub mod state;
pub mod store;
pub mod sync;
pub mod tags;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
pub mod token;
pub mod verify;
pub mod work;

pub use config::Config;
pub use ids::{Division, RumbleId, WeightClass};
