# 0031. A late start skips turns in every round, as in classic 1.13.0

- Status: Accepted
- Date: 2026-12-12

## Context

ADR 0028 made a round's start follow classic 1.11's wait, including a quirk across rounds: classic's `RobotPeer` compared a waking robot's turn with `currentExecutionTime`, which it never reset between rounds. A robot that started a later round late was compared with the turn it last woke in during the round before, so it usually got no `SkippedTurnEvent`s, kept its events and was never disabled, however late it was. Only the first round counted in full.

Classic 1.13.0 (2026-12-02, #130) fixes this along with other skipped-turn problems. What it changes in `RobotPeer`, and what that means here:

| Classic 1.13.0 | robocode-s |
|---|---|
| `initializeRound` resets `currentExecutionTime` to 0: a late start of any round skips turns 1 to k, and more than 30 disable the robot without a score for the round | **Changes** (this ADR) |
| The turn a robot wakes in is the one the battle woke it in (`wakeupTime`), not the battle's turn by the time its thread runs; a robot interrupted at the round's end isn't checked at all | Already so: a `Tick` carries its turn, and the server checks only when it sends one |
| A robot still running when turn T + 1 loads its commands, but asleep before that turn's wake-up, gets a `SkippedTurnEvent` for T and keeps its other events | Can't happen: the server takes in `Execute`s only while it waits for a turn's answers (engine-spec §11.3) |
| A spurious wake-up no longer lets a robot run twice in a turn | Doesn't apply: robots wait for a `Tick` |

## Decision

Follow classic 1.13.0, in both modes, as deterministic rules version 5 (`DETERMINISTIC_RULES`, `rulesVersion()`):
- **Server:** a late answer to a round's start counts from turn 0 in every round. The turn a robot last woke in is no longer carried over (`skipped::carried_last` and `Link::last_woken` are gone).
- **Round-start allowance, budgets and work cutoff** stay as ADR 0018 and ADR 0028 have them. A robot that reaches the cutoff in a later round is now late for more turns than any robot may skip, as in the first round, so classic would disable it too once it executes (a true endless loop never does; it idles in classic and crashes here, ADR 0018).
- **Classic oracle:** runs 1.13.0. Its `checkSkippedTurn` hook reads `lastExecutionTime`, as 1.13.0 moves both turns on before the check.
- **`ENGINE_VERSION` stays 1** (the owner's decision, 2026-12-12, as for rules 2 to 4): see Measured.

## Consequences

- A robot host of rules 4 is refused for deterministic battles (ADR 0018), and the rumble backend refuses clients of rules 4: a release with this needs the rules-bump steps (site and Lambdas after the packages, then `minClient`).
- A recording made by classic 1.12.0 or older of a battle with a late start in a later round no longer replays identically.

## Measured (2026-12-12)

- **Samples and test robots** (14 battles recorded by classic 1.13.0): identical in the engine replay, the server replay and live, skipped turns included. `testbots.SlowStart800` now skips 8 turns in each of its 3 rounds (before: only in the first), `testbots.SlowStart1000` is disabled in each.
- **final-5, recorded by classic 1.13.0** (30 duels, 6 melees, 5 team battles; 1310 rounds): 40 of 41 identical in the engine replay. The other, 39-teams, has a team that crashes before turn 1, which the replay can't reproduce (the 1.11.1 recording fails there too); fought live it is identical. The other 40 were not fought live on these recordings, apart from 00-duel (identical).
- **Rumble battle hashes** (`battle-hashes.rs`, 35 rounds), 1.12.0 with rules 4 against 1.13.0 with rules 5: final-5 36 of 36 and batch-13 60 of 60 identical.
- **Ranked bots** (`rules-impact.py`, 35 rounds each against sample.Crazy and sample.Walls): rules 5 changes only battles with a late round start. Rules 4, which introduced those, changed none of 1355 ranked versions (2026-11-13), so rules 5 can't either in those battles; the 29 versions ranked since then fight the same under rules 4 and 5. Other opponents were not tried.
