# 0030. Behaviour tags: what bots do in their recorded rounds, as colour on the style map

- Status: Proposed
- Date: 2026-12-04

## Context

The style map (ADR 0029) puts bots that win and lose against the same opponents close together, but doesn't say why a cluster is a cluster. The owner asked to identify what clusters have in common (rammers, mirror bots, bullet shielders...) and to colour the map by it.

The rumble keeps 1v1 recordings (M6): each bot has rounds against its best, worst and problem pairings and the top bots. A track holds every turn's positions, headings and states, and every bullet's birth, heading, power and end, so behaviour can be measured instead of guessed from names or descriptions.

### Measurements (prod data of 2026-12-04; `tools/style-tags`, `crates/replay/examples/style_features.rs`)

- **Sample.** 2 rounds against each of up to 20 opponents per bot: 47,679 tracks for the 1,218 bots of the 1v1 map.
- **Detectors** were tuned on reference bots (sample bots, known rammers, mirrors, shielders, surfers) and RoboWiki descriptions, then checked against the map: a tag that is real behaviour shows up in neighbourhoods built from results alone. Share of a tagged bot's 10 nearest style neighbours with the same tag, against the tag's base rate: rammer 84% vs 3%, situational shielder 67% vs 1%, head-on gun 62% vs 9%, linear gun 55% vs 12%, wave surfer 42.5% vs 5.3%, stop-and-go 41% vs 3%, oscillator 38% vs 7%, mirror 30% vs 1%, bullet shadows 24% vs 1.6%, dodger 28% vs 11%. Candidates left out: spinning (4% vs 1.6%), bullet power policy (31.5% vs 24%), "learning gun" (no simple aim explains the shots: 59% of the bots, the default rather than a style), code ancestry from jar fingerprints (94 bots with a parent; weak clusters).
- **Behaviour vs results.** A bot's 10 nearest neighbours by standardised behaviour features include 15.5% of its 10 nearest style neighbours (chance 0.8%): related, but a different similarity.
- **Cost.** Measuring a track: 1.9 ms of one desktop core for both robots, 4 MB of memory.

## Decision

- **Tags, not a layout.** Behaviour colours the results-based map (`?colour=tags`, legend chips to show and hide each tag); it is not a dimension of the map. Mixing them needs arbitrary weights between unlike units, counts correlated features several times, and would make the tags cluster by construction, losing the check above.
- **Per round, then per bot.** `robocode_s_replay::style::features` measures one robot in one round (22 features: distance, collisions, stillness, walls, mirroring, shielding, aim per shot against head-on/linear/circular models, reversals and their timing against enemy shots and waves, bullet shadows against a shifted-bearing control). `Profile::of` averages a bot's rounds weighted by length (at least 6 rounds), and `tags` applies fixed thresholds; 13 tags, most telling first.
- **A daily `tags` batch** (04:20 UTC, after `map`) writes `data/v1/tags/1v1.json` (`StyleTags`). Bots are the general 1v1 rumble's ranked versions; each is judged by 2 rounds of up to 20 opponents from its recordings index. A track never changes, so both robots' features are cached per track (`state/e<E>/tags/1v1.json`, rows of `FEATURES_VERSION`) and a run reads only new tracks, 32 GETs at a time, stopping at the time budget.
- **1v1 only.** Melee rounds mix many opponents; its detectors would differ.

## Consequences

- Tags change as recordings change (new opponents, new versions): a bot near a threshold can gain or lose one.
- Changing a detector means bumping `FEATURES_VERSION`, which re-reads every picked track on the next run (about 25,000 GETs; split over runs if the budget runs out).
- The thresholds are judged by how tags cluster on the map; new tags should pass the same check before they are shown.

## Amendment 2026-12-12: shots hidden in wall hits

Some bots fire on the turn they bump into a wall at speed 2, which costs nothing: the opponent sees one energy drop and takes it for wall damage. A 14th tag, "Hides its shots" (`shot-hider`), shows it.

- **Detector** (`style::Shots`): a bullet born on the turn of its owner's wall hit, whose power less the largest wall damage the speed before allows is under 0.1. A bot hides its shots from an opponent if that holds for at least 10 of them and a tenth (with 5, conscience.Suicidal passed by chance, 5 of 37 shots against one opponent), and for over three times its wall hits per turn around its shots.
- **Judged per opponent, over all recordings.** frst.Incognito 1.1 hides all its shots from kc.mega.BeepBoop and none from its other 164 recorded opponents, so averages bury it and a sample of 20 opponents misses it. One opponent is enough for the tag. The owner preferred reading everything to a list of opponents known to fall for it.
- **Measurements.** Incognito against BeepBoop: 114 of 114 shots. The sample of 2026-12-04 (1,218 bots, without Incognito): no pairing passes. All 1,099,837 prod recordings (143,149 pairings): only Incognito against BeepBoop passes; no other has more than 7 hidden shots at over 5%. Development versions run locally: DumDum hides 69% from BeepBoop and tries it on every opponent early on; Hadur hides all from BeepBoop, none from four others.
- **Cost.** 1.1 million recorded rounds at first, read in several runs (each pairing's first round before any's second), then only new ones; `state/e<E>/tags/1v1-shots.json` keeps the counts per pairing. The other tags still come from the sampled rounds and their cache.
- **Not checked by clustering** as the other tags were: too few bots do it. It is kept because the behaviour is unmistakable, not because it explains the map.

## Amendment 2026-12-13: surfer-blind powers, and who falls for what

Four new tags, and shielding judged per opponent. All come from counts per pairing over all recordings (`style::Duel`, rules in `style::traits`), which replace the shot counts of the previous amendment (`state/e<E>/tags/1v1-duels.json`; the old `1v1-shots.json` can be deleted). Measured on all 1,097,536 prod recordings of 2026-12-13.

- **The bug.** RoboWiki's wave surfing tutorial learns from a hit only if `round(speed(bullet power) * 10) == round(speed(energy drop) * 10)`. For powers ending in 5 hundredths the speed lies halfway between two tenths, and the rounding error of the energy subtraction decides. The error depends on the power-of-two range of the shooter's energy: 1.95 works from 32 to 128, 2.65 above 64, x.25 and x.75 never. 2.45 works only above 128 and from 16 to 32, but the double just below it works from 32 to 128: kc.mega.BeepBoop fires 2.4499999999999997, jk.mega.DrussGT 3.1.20 2.9499999999999997 (seen by running battles with exact powers; recordings round to hundredths).
- **"Surfer-blind powers"** (`blind-powers`, 37 bots): at least half of a bot's hits (of 100 or more) are of powers ending in 5 hundredths, except .25 and .75. The owner chose this over the exact test, which recordings can't make. Hits, not shots, as the surfer learns from hits only; the share of shots would miss BeepBoop and DrussGT, who fire many 0.1 bullets. No bot lies between 46% and 53%. Some tagged bots gain little: nz.jdc's nanos fire 2.45 itself, vishius.Orbiter 1.35.
- **"Blind surfer"** (`tutorial-surfer`, 29 bots): in at least a quarter of its rounds against opponents whose hits (95% of 10 or more) are blind, it moves one way for 95% of the turns, and ten times as often as against opponents whose hits mostly aren't. Of the bots found, 17 have the tutorial's field names in their jar; da.NewBGank is obfuscated and found too.
- **"Shields when it can"** now takes a single opponent (the owner: the change of behaviour is too obvious to be chance): in two rounds and half of them it hardly moves, stops over 40% of the opponent's bullets, and answers shots clearly more than the opponent does (two motionless robots see the same collisions). The old rule also wanted 30% of all bullets stopped on average, which a bot that shields a quarter of its opponents can't reach: BeepBoop (228 of 985 opponents), Hadur, Roborio, Saguaro, WhiteFang, Incognito and Cardigan were missed. The old rule still counts too, for shielders that move.
- **"Can be shielded"** (`shieldable`, 390 bots): at least two shielders, and half of those it met, shield against it.
- **"Misses hidden shots"** (`misses-hidden-shots`, 10 bots): shots hidden in wall hits (20 or more, 10 hits) hit it at least twice as often as the same bot's others. Being shot at that way is no evidence: DumDum 1.5 tries it on most opponents. BeepBoop: 50% against 4%.
- **Order.** The tags about what works against a bot come last, so they colour a bot on the map only if it has no other tag.
- **Cost.** The new counts (`DUELS_VERSION` 2) re-read all recordings once, over several runs; until then the tags judged per opponent are incomplete.

## Amendment 2026-12-13: close fighters and bots that rarely fire

Candidates measured on all 1v1 recordings, with the share of a tagged bot's 10 nearest style neighbours that have the tag against the tag's base rate.

- **"Close fighter"** (`close-fighter`, 36 bots): under 225 pixels from its opponent on average, rammers left out: 27% against 3.0%. Distances have no gap (one hump around 360 pixels); the cut is where clustering drops.
- **"Rarely fires"** (`rarely-fires`, 81 bots): under 3 shots per 100 turns: 46% against 6.7%. Most bots fire 5 to 7. Includes bots that never fire.
- **Left out: always full power.** 27% to 45% against 14% to 25%, the weakest clustering; the owner dropped it.
- **Left out: adapts to its opponent.** Bots with one main bullet power against some opponents and another against others turn out to choose it by distance, nearly all of them, and Hadur and DrussGT, which do adapt, don't show. The bots whose stillness differs most between opponents are the shielders, who have a tag.
- `FEATURES_VERSION` 2 adds shots per 100 turns, which re-reads the sampled rounds once.
