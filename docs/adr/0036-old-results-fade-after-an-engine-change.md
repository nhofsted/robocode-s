# 0036. After an engine change, the old results fade out

- Status: Proposed
- Date: 2026-12-30

## Context

Engine version 2 (ADR 0035) changes ordinary battles, so the rumble has to fight its pairings again. As designed (O14), a new engine version started from nothing. On 2026-12-30 1v1 had 1222 bots and 1.6 million battles; meeting everyone once more takes about 746,000 battles, roughly a month at the average pace so far, and most of that time the rankings would say little. Staying on engine version 1 would have mixed old and new results for good.

## Decision

(The owner's: move to engine version 2, but let the old results decay.)

- **Old results fade with new battles, not with time.** A pairing's score is a mean, so weighing all of its battles down equally changes nothing.
- **Weights:** the old average counts as 1 battle until the pairing is fought again, then as ½ and ¼ next to one and two new battles, and as nothing from three on.
- **The end:** once every pairing of a division's ranked bots was fought on the new engine, the old averages no longer count there. Retired versions keep theirs, as nobody fights them again.
- **Stored apart, blended when read:** the results of each engine version stay in their own log and state files (`State::view`, rumble-backend §10.6).
- **The planner** counts new battles only. It fights the close pairings again first, by the blended scores.

## Consequences

- The rankings are usable from the first publish after the switch. While it lasts, a bot can move because its opponents were fought again, not because it changed. The ranking pages say how far the move is.
- A deploy of the backend starts the move, so the client release must come first.
- `battles` on the site starts from 0; a pairing with 0 battles has an old score.
- The same steps serve the next engine version. Only one version back counts: a move should be over before the next begins.
