# 0034. Pseudonyms: hidden enemy names that look like real robot names

- Status: Accepted
- Date: 2026-12-20

## Context

Masked (ADR 0032) hid names as classic does: an enemy is `#<index>`. Some robots take a name apart and crash on one without a package. pe.SandboxDT 3.02 records each enemy's package as `name.substring(0, name.indexOf("."))`, which throws on `#1`; from then on it sits still. It scored 0.0 in all its Masked battles, where it averages 79 APS in 1v1, and traker.Eraser 1 behaved the same way (2026-12-20, reproduced locally against reeder.caden.Elmo: 97% and 90% with names, 0% with `#<index>`). The ranking measured a parsing assumption of 2004, not how the bots fight. The owner asked for random names with a real name's shape, plausible, without the risk of naming a real robot (2026-12-20).

## Decision

A rule `pseudonyms` beside `hideEnemyNames`. With both on, a robot sees each enemy under a made-up name instead of `#<index>`. Classic's `#<index>` stays the default, as the stock-parity tests expect it.

- **Shape:** `<author>.<package>.<Adjective><Noun> <version>`, e.g. `pcm.aim.FondTrout 0.4`: an author package of two or three letters, a second package from a word list (no weight-class words: owner, 2026-12-20), a class of two words, and a version from 0.1 to 3.9, a third of them with a patch number. It parses like real names: a package before the first dot, a version after the space.
- **Fixed word lists, no list of real robots.** The adjectives, nouns and packages are part of the drawing, so they never change once released. Any list of real robots or authors would have to grow with every new bot, and each change would change battles. So none is kept, and a pseudonym can happen to name a real author package or, rarely, a real robot (owner, 2026-12-20: "just chance it"). The word lists were cleared once, against the rumble's archive on 2026-12-20, of words that spelled a real class name of three letters or more, case-sensitively (`Toad`, `Hollow`, `Wren`…). With today's bots, then, neither `equals` nor `indexOf`/`contains` on a pseudonym's class finds a real robot. 179 adjectives × 181 nouns give 32,399 classes; with packages and versions about 10¹³ names.
- **Deterministic.** Drawn from the battle seed with SplitMix64 of its own, so the battle's `java.util.Random` draws stay as they were. A re-run (verification, replays) sees the same names. One pseudonym per robot for the whole battle, all different, none a participant's real name; each battle draws new ones, so a pseudonym tells nothing about the bot behind it.
- **Everywhere:** engine `BattleRules::pseudonyms`, protocol 1.3 `BattleRules.pseudonyms`, `.battle` files (`robocodes.battle.pseudonyms=true`, written only when set; classic ignores it), the CLI's `--pseudonyms` (implies `--hide-enemy-names`), and the GUI's "As made-up robot names" under "Hide them from the robots".
- **Masked uses them.** `divisions.masked.pseudonyms` is true. `GET work` serves a division with pseudonyms only to clients that send `pseudonyms=1` (from 0.2.11); an older client is served as if it hadn't offered Masked, and keeps getting 1v1 and melee work. `rules.pseudonyms` in work is absent when false, so other work is unchanged.

## Consequences

- Rolling out changes Masked's rules. Deploy after the 0.2.11 release, set `rep.settleBefore` to the deploy time (verification items of `#<index>` runs can't be compared with pseudonym runs), and once the batches served before the deploy are past their deadline, purge Masked's battles of the two versions `#<index>` broke (pe.SandboxDT 3.02, traker.Eraser 1) with `admin purge … --division masked` (owner, 2026-12-20). The other bots' Masked APS was within noise of their 1v1 APS, so the rest stays.
- Until enough contributors run 0.2.11, Masked gets little work.
- A bot listed later may have a class name some pseudonym contains, and author packages are random two or three letters, so `pe.` or `kc.` come up now and then. A bot that special-cases those then misjudges a few battles. That's accepted, as keeping a list would change battles.
- A robot can still tell that names are made up (by keeping a list of real names) and can still recognise an opponent by how it plays.
