# 0032. Masked: 1v1 with the enemy's name hidden, ranked apart

- Status: Proposed
- Date: 2026-12-18

## Context

Many 1v1 bots treat opponents differently by name. Some ship lists of bots their bullet shielding works against; others ship data or settings for named opponents, or recognise their author's other bots. The 1v1 ranking measures that knowledge along with the bot. The owner wants a ranking that measures only what a bot does when it doesn't know who it fights (2026-12-18).

Classic has the rule for it: `hideEnemyNames`. The engine follows classic there. Every name a robot receives goes through `name_for_event`, which gives an enemy as `#<index>` in scans, bullet hits, being hit, bullet-on-bullet, collisions and deaths (engine-spec §4.1, §12.2). The rule runs from the rumble's division config through `GET work` to the robot host. The rumble adds no leaks of its own: each robot runs in its own robot host and knows only its own name, robot order is shuffled, two versions of one bot are never paired (no ` (1)` suffix gives away a mirror match), and every battle starts with empty data folders. What hiding names can't stop is a bot recognising an opponent by how it plays.

## Decision

A third division, **Masked** (`masked`): 1v1's battles (35 rounds, 800×600, two bots) with `hideEnemyNames` on (as pseudonyms since ADR 0034), its own pairings, plan and rankings (`masked`, `masked-mini`, `masked-micro`, `masked-nano`). Name chosen by the owner, shown between 1v1 and Melee.

- **Members are 1v1's.** A version's divisions (`dv`) stay the listed ones (`Division::LISTED`: the RoboWiki lists, submissions, imports); Masked takes 1v1's active versions (`Division::roster`, `Division::member`). Submissions and imports refuse `masked`; the daily sync reads only the listed divisions' lists.
- **Probation runs in 1v1 only.** A version is planned in Masked once 1v1's probation made it active. Masked's failures don't change a version's state (transitions read the divisions in `dv`): a crash with hidden names shouldn't knock a bot out of 1v1, and a robot's own exception is a loss, not a failure.
- **Share:** a fixed share like the other divisions: 1v1 0.7 and melee 0.3 as before, Masked 0.15. Shares weigh the divisions a client offers, so a client with all three gives about 61% of its batches to 1v1, 13% to Masked and 26% to melee, and a client without Masked splits 70/30 as before. (Choosing the division whose next battle is worth most was considered and dropped, 2026-12-18: battle values of melee aren't on 1v1's scale, and a new Masked would have taken nearly all duel battles for weeks.) `minHourly` 50, other planner settings as 1v1's. All are `state/config.json` settings.
- **Codes:** division code 2 in records and `pairings.bin`; index 2 in per-division arrays (`Division::ALL` is in the order divisions were added; `Division::SHOWN` is the site's order).
- **Clients:** a client offers Masked from 0.2.10 (default all divisions; GUI settings written before Masked existed follow the 1v1 choice until Masked is set by hand). `GET work` without `divisions` means the listed ones. `GET info` lists only the listed divisions: clients up to 0.2.9 refuse an info with a division they don't know. Clients from 0.2.10 skip one.
- **Not yet:** recordings (slot groups name their division by shape, and a pair is 1v1's: `slots::groups` gives Masked none), the style map and behaviour tags.

## Consequences

- Masked starts with every 1v1 bot ranked and no pairings, so its ranking means little until a few releases' clients have offered it for a while. Raising its share in `state/config.json` speeds that up at the other divisions' expense.
- A bot's two rankings side by side show how much it depends on knowing names. That isn't on the site yet.
- Old clients keep working. They never get Masked work.
- Another division derived from a listed one (e.g. a masked melee) needs only a variant, its config and `roster`; one that records needs the slot groups to carry their division.
