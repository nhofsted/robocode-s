# 0037. AI and Human: divisions ranked among the bots written with an LLM, and among the others

- Status: Proposed
- Date: 2026-12-31

## Context

The owner wants a rumble competition that only allows bots written or assisted by LLMs, labelled "AI", next to General, Mini, Micro and Nano, in 1v1, Masked and Melee, and a Human version as well (2026-12-31). A version already declares this in its properties: `robot.llm` is `none`, `assisted` or `generated`, stored per version and shown as a badge.

A competition can be a division, with battles, pairings and a plan of its own (as Masked, ADR 0032), or a ranking of some of a division's bots by the division's own battles (as the weight classes). Masked needs its own battles because its rules differ. Here the rules are the division's: a battle between two AI bots is the same battle in both rankings.

On 2026-12-31, two of the 1,222 ranked 1v1 bots declare LLM use (fnh.mega.DumDum and nn.PokerFace, both `generated`), and none of the 409 melee bots. No ranked bot declares `none`.

## Decision

Two more rumbles ranked from each division's battles: `<division>-ai` and `<division>-human` (`RumbleId::by`).

- **AI:** the division's ranked versions that declare `assisted` or `generated`.
- **Human:** all the others, also those that declare nothing. Requiring `none` would leave it empty: nearly every bot is older than the property. The site says that it means "doesn't declare", not "proven".
- The ranked version decides, so a new version can move a bot.
- **Battles:** the division's, counted between two members. No share, plan or client change; `publish` computes both after the weight classes.
- **Published** like the others (`rankings/1v1-ai.json`, the bot files, snapshots), with `authors` in `rumbles.json`. An empty AI is skipped (owner, 2026-12-31), and Human with it, as it would repeat the general rumble. So melee gets both with its first AI bot.
- **Shown** as General, Human, AI, Mini, Micro, Nano (owner, 2026-12-31).
- **No weight classes** of their own.
- **Not planned for:** the planner's priorities and the recording slots' `top` don't know them.
- **Style maps** of their own in 1v1 and melee (owner, 2026-12-31), computed by the daily `map` job like the weight classes'. A map needs 20 placed bots; until AI has them, its map page says so and links the division's general map.

## Consequences

- They are up to date from their first `publish`, need no client release, and cost no battles.
- AI starts with two bots and one pairing in 1v1 and Masked, so its scores say little until more bots declare. If few pairings prove too noisy, give pairs of members extra priority in the division's plan.
- Human starts as the general rumble without those two bots, so its scores differ little from General's.
- Human repeats nearly all of a division's pairings, so most bot files grow by about the size of their general entries, and `publish` does more. Measured at production's size (`a_large_rumble`, 1,222 bots, 1v1 and Masked full): 30 s instead of 21 s, and a peak of 1,563 MB instead of 1,066 MB, which includes the test's in-memory copy of every written file. The last known production run took 333 s and 1,081 MB (2026-12-08), of the job's 720 s and the Lambda's 2,048 MB: with the same increases about 490 s and at most 1.6 GB. Check the first run.
- The declaration is unchecked: what an author writes, or leaves out, decides.
