# Rumble backend and client (M4): implementation spec

Status: **Draft for review** · 2026-10-24 · ADR [0021](adr/0021-rumble-backend.md)

This spec turns design §12 into something agents can build: crates, HTTP API, DynamoDB items, S3 layout, algorithms, configuration values, CDK resources, the client loop and the seeding import. Where it departs from design §12, it says so (§19 lists every decision taken here). Field semantics of the published data stay in [`web/src/lib/rumble/types.ts`](../web/src/lib/rumble/types.ts) and [`rumble-data.md`](rumble-data.md).

Scope of M4 (owner, 2026-10-24): 1v1 and melee, each with its mini, micro and nano rumble; recording upload slots (the browser viewer is M6); work allocation without a hard cap; the RoboWiki seeding import; a deployed AWS setup that hands out work and takes results; a CLI and GUI client that can be downloaded from the website. Teams and twin duel are not built, but nothing below assumes two bots or one bot per side where it would block them (§6.4).

## 1. Overview

```
 volunteer (robocode-s rumble run, GUI Rumble page)          AWS, eu-west-1 (+ CloudFront)
   GET  /api/v1/work      ─────────────────────────►  api Lambda ── reads plan (S3, cached)
   GET  /jars/<sha>.jar   ─────────────────────────►  CloudFront → jars bucket
   run battles (deterministic, sandboxed)
   POST /api/v1/results   ─────────────────────────►  api Lambda ── 1 transaction per post (DynamoDB)
   PUT  <presigned S3 URL> (only rounds that fill a slot) ►  jars bucket rec/...
   POST /api/v1/recordings/done ───────────────────►  api Lambda ── HeadObject, slot filled

 EventBridge Scheduler ─ hourly ─► batch Lambda "plan":    result log (DynamoDB) → pairing state (S3) → plan (S3)
                       ─ daily  ─► batch Lambda "publish": pairing state → metrics → /data/v1 (site bucket)
                       ─ daily  ─► batch Lambda "sync":    RoboWiki participants lists → bots and versions (§16.5)
```

The main change against design §12.6: **pairing statistics are not kept in DynamoDB.** Every results post writes one compact log item; an hourly job folds the new log items into a pairing state file in S3, from which it computes the work plan, and the daily job computes the rankings. A 10-bot melee battle then costs DynamoDB one log record instead of 45 pairing updates, the daily job needs no table scan, and per-user removal (§12.4) reads the same log. Rationale and numbers in §9.

## 2. Crates and build

| Path | Kind | Workspace | Contents |
|---|---|---|---|
| `crates/rumble-core` | library | root | Pure, no I/O, no async: API types (serde), batch tokens (HMAC), configuration and its defaults, rumble/division definitions, the result record format, pairing state and its folding, the planner (priorities, quotas, plan file), the metrics of the data contract and the data-file types (`types.ts` mirrored), reputation and verification state machine, result validation, jar validation, `.properties` parsing, the codesize class-file parser, the `Store` trait and `MemStore` (tests). |
| `crates/rumble-client` | library | root | Blocking HTTP client (`ureq`, already in the tree) for every endpoint, GitHub device flow, token file, jar cache, battle execution through `runner`/`server` (§13), round and battle hashes, track building (`replay`), the `Contributor` loop with events for CLI and GUI, the seeding importer (§16). |
| `crates/cli` | binary | root | `robocode-s rumble ...` subcommands (§13.6). |
| `crates/gui` | binary | root | The Rumble page (§13.7). |
| `rumble/lambda` | 2 binaries | **own workspace** | `api` (all `/api` routes) and `batch` (`plan`, `publish` and `cleanup` modes); DynamoDB, S3, SSM and GitHub implementations of `rumble-core`'s traits; tokio, `lambda_http`, `lambda_runtime`, `aws-sdk-dynamodb`, `aws-sdk-s3`, `aws-sdk-ssm`, `aws-config`, `reqwest` (rustls). |

- `rumble/lambda` has its own `[workspace]` and `Cargo.lock` and is listed in the root `Cargo.toml` as `exclude = ["rumble"]`. The AWS SDK crates take minutes to compile; keeping them out means `cargo clippy --workspace` and `cargo test --workspace` at the root stay as they are. It depends on `rumble-core` by path (`../../crates/rumble-core`). The root workspace's `[workspace.dependencies]` gets `robocode-s-rumble-core` and `robocode-s-rumble-client`; `members = ["crates/*"]` picks them up.
- `rumble-core` depends only on: `serde`, `serde_json` (`=1.0.151`), `sha2`, `hmac` (new, RustCrypto, matches `sha2 0.11`), `base64` (in the tree), `zip` (`=8.6.0`, deflate only, as `runner`), `thiserror` is not used (plain `String` errors, as elsewhere). No `rand`: callers pass random bytes in (`getrandom` in the client and Lambdas), so the core stays deterministic under test.
- **Lambda build** (cargo-lambda isn't installed; cargo-zigbuild and zig are, as for the Linux release builds):
  ```sh
  cd rumble/lambda
  cargo zigbuild --release --target aarch64-unknown-linux-gnu.2.34 --bins
  # tools/rumble/build-lambdas.sh copies each binary to target/lambda/<name>/bootstrap
  ```
  Runtime `provided.al2023`, architecture `arm64`. `tools/rumble/build-lambdas.sh` (new) does both steps; `infra` `pnpm deploy` runs it first (`build:lambdas`), and CDK takes `Code.fromAsset('../rumble/lambda/target/lambda/<name>')`. Profile: `opt-level = "s"`, `lto = "thin"`, `strip = true`, `codegen-units = 1`.
- **Release gate** (`tools/release/release.sh` check, there is no CI): add `cargo fmt --check`, `cargo clippy -- -D warnings` and `cargo test` with `--manifest-path rumble/lambda/Cargo.toml`, and `pnpm -C infra test typecheck`.

## 3. Configuration

All tunables are one struct, `rumble_core::Config`, with the defaults below in code. Overrides are a JSON object in the state bucket, `state/config.json` (missing: defaults), written by `robocode-s rumble admin config set` (§12); Lambdas re-read it at most every 5 minutes. Secrets are not configuration (§11.5).

| Key | Default | Meaning |
|---|---|---|
| `engineVersion` | `ENGINE_VERSION` of the Lambda build | The engine version being ranked and handed out. A new one starts the move of §10.6. |
| `minClient` | `"0.2.0"` | Oldest client release accepted (semver; `X-Rumble-Client`). |
| `clientJava` | `[["0.2.11", 25]]` | `[release, java]` rows: clients from `release` on run robots on Java `java`; older ones, or without a readable `X-Rumble-Client`, on Java 21. `GET work` serves a client only versions whose `jv` it has (ADR 0033). |
| `paused` | `false` | Work requests get 204 (results are still accepted). |
| `divisions.1v1` | rounds 35, field 800×600, robots 2, share 0.7 | Battle rules per division; `gunCoolingRate` 0.1, `inactivityTime` 450, `sentryBorder` 100, `hideEnemyNames` and `pseudonyms` false but in Masked. |
| `divisions.melee` | rounds 35, field 1000×1000, robots 10, share 0.3 | |
| `divisions.masked` | as 1v1, `hideEnemyNames` and `pseudonyms` true, share 0.15 | ADR 0032, ADR 0034 (pseudonyms: only clients that send `pseudonyms=1` get Masked work). Shares weigh the divisions a client offers: with all three, about 61% 1v1, 13% Masked, 26% melee; without Masked, 70% and 30% as before. Other per-division settings: `maxBattles` 50, `priorVariance` 16, `opponentVariance` 625, `minHourly` 50; `sync.lists.masked` is empty. |
| `weightLimits` | nano 250, micro 750, mini 1500 | Codesize must be **below** the limit. |
| `batch.maxBattles` | 1v1 50, melee 10 | Per work request. |
| `batch.deadlineMinutes` | 180 | Results after the deadline are refused. |
| `rate.workSeconds` | 10 | Minimum interval between work requests per token. |
| `rate.resultsSeconds` | 5 | Minimum interval between results posts per token. |
| `rep.startRate` | 0.20 | Verification rate of a new user. |
| `rep.floorRate` | 0.01 | |
| `rep.tau` | 40 | `rate = max(floor, start · e^(−rep/τ))`: the floor at about 120 matches. |
| `rep.verifierMin` | 50 | Reputation needed to get verification, probation and watch work. |
| `rep.recorderMin` | 20 | Reputation needed to be asked for recordings. |
| `rep.quarantineMatches` | 20 | Matching verified battles that end a quarantine. |
| `rep.recheckOnPenalty` | 20 | Recent battles re-verified when a user is penalized. |
| `rep.banMismatches` | 3 | Confirmed mismatches within `rep.banWindowDays` (90) that ban. |
| `rep.ndDisagreements` | 3 | Three-way disagreements after which the version that stands out is flagged nondeterministic (§11.5); 0 turns the automatic flag off. |
| `rep.settleBefore` | 0 | Unix ms: verification items queued before it are settled without judging anyone (held records released), when served or resolved; set with `minClient` when the deterministic rules change (§12.4). 0: off. |
| `probation.battles` | 10 | Battles before a new version is ranked. |
| `probation.failShare` | 0.8 | Share of failed battles that fails probation (and deactivates an active bot over its last 20). |
| `slots.top` | 50 | Matchups with a bot ranked this high or better get recording slots (1v1 also each bot's best, worst and problem pairings, §12.5). |
| `slots.perSide` | 5 | |
| `slots.maxBytes` | 262144 | Largest track accepted (a 6,000-turn melee round is about 50 KB). |
| `plan.priorVariance` | 1v1 16, melee 25 | Prior variance of a battle's pairing score (APS points²). |
| `plan.priorWeight` | 3 | Pseudo-battles of the prior (and pseudo-opponents of `opponentVariance`). |
| `plan.opponentVariance` | 1v1 625, melee 121 | Prior variance of a bot's pairing means over its opponents (APS points²; 25 and 11 points, the median spreads in prod on 2026-10-25), for the uncertainty of an APS from few opponents (§10.2). |
| `plan.closeFactor` | 10 | Weight of a pairing whose score is within its 95% CI of 50. |
| `plan.rankFactor` | 2 | Extra weight for bots whose rank is contested (§10.3). |
| `plan.minHourly` | 1v1 200, melee 20 | Lower bound of the battles planned per hour. |
| `plan.headroom` | 1.5 | Planned battles = last hour's battles × headroom. |
| `jar.maxBytes` | 5 MiB | Jar size limit (compressed). |
| `jar.maxUnpacked` | 20 MiB, 5,000 entries | Zip-bomb guard. |
| `submit.maxBots` | 5 | Bots one user may own (§12.2). |
| `submit.versionsPerDay` | 5 | New versions per bot per day. |
| `submit.minAccountDays` | 30 | Younger GitHub accounts need the owner's approval to submit. |
| `sync.enabled` | `true` | The daily LiteRumble sync (§16.5). |
| `sync.lists` | 1v1, melee: the RoboWiki participants pages (`action=raw`) | The lists it follows. |
| `sync.mirror` | `https://robocode-archive.strangeautomata.com/robots/{id}_{version}.jar` | Tried before an entry's own URL (owner, 2026-10-26: the archive mirrors new listings within the hour; the wiki lists decide who is in); `""`: none. |
| `sync.minListShare` | 0.9 | A list with fewer entries than this share of the last trusted one's is not used (alert). |
| `sync.minEntries` | 100 | Nor one with fewer entries than this. |
| `sync.maxDelistPerRun` | 50 | More delistings in one run: none (alert). |
| `sync.maxImportsPerRun` | 200 | New versions downloaded per run; the rest the next day. |
| `sync.flags` | the RoboWiki's `RoboRumble/Country_Flags` page (`action=raw`) | The bots' flags (§16.7); `""`: not read. |
| `admins` | `[4036752]` (nhofsted) | GitHub numeric ids with the admin role. |

## 4. Identifiers

- **Bot id:** fully qualified class name without version (`jk.mega.DrussGT`), as in `rumble-data.md`. Allowed characters `[A-Za-z0-9_$.]`, at most 100.
- **Version:** the robot's `robot.version` property, 1–40 printable ASCII characters, no `,` (classic's participant format).
- **vid:** a `u32` per bot version, allocated from a counter item (§9.2). All internal keys, records and state use vids; files and API responses show bot id and version as well. Base 36 in DynamoDB keys (`vid36`).
- **Division:** `1v1`, `melee`, `masked` (later `teams`, `twinduel`). Pairings, battles and recordings belong to a division. **Masked** (ADR 0032) is 1v1 with `hideEnemyNames`, enemies named by pseudonyms (ADR 0034); it isn't listed: a version's `dv` holds only listed divisions (`1v1`, `melee`), and Masked's members are 1v1's. Submissions, imports and the sync never put `masked` in `dv`; probation runs in the listed divisions; Masked keeps no recordings yet. Division codes in binary forms: 1v1 0, melee 1, masked 2. **Rumble id:** division plus `-mini`/`-micro`/`-nano` (`types.ts`); or `-ai` and `-human` (ADR 0037): the division's members whose version has `llm` `assisted` or `generated`, and all the others; computed at `publish` like a weight class, neither where a division has no AI bots. A battle belongs to a division; it counts in each rumble both bots are members of. The planner and the recording slots' `top` know only the weight classes.
- **User id (`uid`):** `g<GitHub numeric id>` (`g583231`): stable when the login changes.
- **Engine version `E`:** prefix of every key that holds results, so versions are never mixed (O14).

## 5. HTTP API

Base `https://<domain>/api/v1/`. JSON bodies, UTF-8, `camelCase`. 64-bit seeds are strings (JavaScript can't hold them).

### 5.1 Transport through CloudFront

- `/api/*` is a CloudFront behavior to the `api` Lambda's **function URL** (auth type `AWS_IAM`) with **origin access control**: CloudFront signs every origin request with SigV4.
- **Request bodies:** Lambda function URLs don't accept unsigned payloads, and CloudFront doesn't hash bodies. Every `POST` must therefore carry **`x-amz-content-sha256: <hex SHA-256 of the exact body bytes>`** (for an empty body, of the empty string). `rumble-client` sets it on every POST; the website's single fetch wrapper (`web/src/lib/api.ts`) computes it with `crypto.subtle.digest('SHA-256', body)`. Without it, the request fails at the function URL with 403 before reaching our code. Only `GET` and `POST` are used (no `PUT`/`DELETE` to the API).
- **Our token is not in `Authorization`:** OAC overwrites that header with its signature. Clients send **`X-Rumble-Token: <token>`**; the website uses the session cookie.
- Cache policy `CACHING_DISABLED`; origin request policy `ALL_VIEWER_EXCEPT_HOST_HEADER` (passes cookies, query strings and `X-Rumble-*`; `x-amz-content-sha256` cannot be listed, OAC uses the viewer's header itself when signing); allowed methods all; response headers policy `SECURITY_HEADERS`. Request bodies over 1 MiB get 413 (the function URL's own limit is 6 MB).
- The Lambda sees the viewer IP in `CloudFront-Viewer-Address` (added to the origin request policy as a CloudFront header).

### 5.2 Versioning and common headers

- The path carries the API major version (`/api/v1`). Within v1 fields are only added. A breaking change is `/api/v2`, served next to v1 until the last client release using v1 is below `minClient`.
- Clients send `X-Rumble-Client: robocode-s/<release> (engine <E>; <os>-<arch>)`. A release below `minClient` gets **426** `client_outdated` with the download page in `message`.
- Every response is `application/json` except 204 and redirects. Errors: `{"error": "<code>", "message": "<text for humans>"}`.

| Status | `error` | When |
|---|---|---|
| 400 | `bad_request` | Malformed JSON, missing fields, invalid values |
| 401 | `unauthorized` | No or unknown token or session |
| 403 | `forbidden` | Banned user, not an admin, not the bot's owner, bad CSRF origin |
| 404 | `not_found` | |
| 409 | `engine_mismatch` | The client's engine isn't `engineVersion` (`message` says which) |
| 409 | `expired` | Batch past its deadline |
| 409 | `conflict` | Bot version exists with another jar, slot already filled, ... |
| 413 | `too_large` | Body over 1 MiB, jar over `jar.maxBytes` |
| 426 | `client_outdated` | |
| 429 | `rate_limited` | With `Retry-After` (seconds) |
| 503 | `busy` | DynamoDB throttled after the SDK's retries; with `Retry-After: 30` |

### 5.3 Rate limits

Per token, in each Lambda instance's memory (approximate: at most reserved-concurrency instances): work requests `rate.workSeconds`, results posts `rate.resultsSeconds`, other calls 2/s burst 10. **Admin tokens are exempt** from these per-token limits (the importer paces itself at 10 calls/s and still retries 429s, which a failed deploy or a proxy could produce). Per viewer IP without a token: 1/s burst 20 for `auth/*`. Global limits come from reserved concurrency (§14.3) and DynamoDB's fixed capacity (§9.5). No DynamoDB rate counters.

### 5.4 Endpoints

Auth column: `-` none, `T` upload token or session, `S` session cookie only (browser), `A` admin (token or session).

| Method, path | Auth | Purpose |
|---|---|---|
| `GET info` | - | Server facts for clients and the site |
| `GET auth/login?return=<path>` | - | Web sign-in: redirect to GitHub |
| `GET auth/callback?code&state` | - | GitHub's redirect back; sets the session |
| `POST auth/logout` | S | Ends the session |
| `POST auth/token` | - | Exchanges a GitHub device-flow token for an upload token |
| `GET me` | T | Profile, reputation tier, counters |
| `POST me` | T | `{"country"?, "hidden"?}`: change the country (ISO 3166-1 alpha-2, the RoboWiki's `un` or `ancap` (§16.7), or `null`) and whether the user is hidden from the contributors list (§15) |
| `POST me/delete` | S | `{"confirm": "<login>", "bots": "keep" \| "remove"}`: deletes the account (§7.4) |
| `GET me/tokens` | T | Upload tokens and sessions (id, label, created, last used) |
| `POST me/tokens/revoke` | T | `{"id": "..."}`; `"current"` revokes the caller's own |
| `GET me/bots` | T | The user's bots with versions and states |
| `GET work?...` | T | A batch of battles |
| `POST results` | T | Results of a batch |
| `POST recordings/done` | T | Confirms uploaded recordings |
| `POST bots/upload-url` | T | Presigned PUT for a jar |
| `POST bots/submit` | T | Registers a bot version from an upload or a URL |
| `POST bots/retire` | T | `{"bot": "id"}`: the owner retires the bot |
| `POST admin/jars/upload-url` | A | As `bots/upload-url`, for the importer |
| `POST admin/bots/import` | A | Registers an imported bot version (§16) |
| `POST admin/bots/claim` | A | `{"bot", "github"}`: gives a bot to a user |
| `POST admin/bots/remove` | A | `{"bot", "reason"}`: takedown (§12.4) |
| `POST admin/purge` | A | `{"id", "versions": [{"bot", "version"}], "until": YYYYMMDDHH, "reason", "allRecordings"?, "division"?, "dryRun"?}`: purge those versions' battles up to the hour (§12.4); with `division` only that division's battles and verification items (not with `allRecordings`; e.g. Masked's of the `#<index>` names, ADR 0034) → `{"id", "until", "vids", "missing", "stored"}` |
| `POST admin/users/update` | A | `{"uid", "rep"?, "state"?, "admin"?, "trusted"?, "mismatches"?, "clearMismatchTimes"?}`; with only `uid` it changes nothing and answers the user (what `admin repair` reads, §11.5) |
| `GET admin/bots/nd`, `POST admin/bots/nd` | A | The versions flagged nondeterministic or seen in a three-way disagreement; `{"bot", "version", "reason"?}` flags (an empty reason is `admin`) or, without `reason`, clears the flag (§11.5) |
| `GET admin/alerts` | A | Open alerts (§11.4) |
| `GET admin/config`, `POST admin/config` | A | Read and replace `state/config.json` |

#### `GET info`

```json
{"api": 1, "engineVersion": 1, "minClient": "0.2.0", "paused": false,
 "githubClientId": "Ov23li...", "deterministicRules": 1,
 "divisions": [{"id": "1v1", "rounds": 35, "battlefield": {"width": 800, "height": 600}, "robots": 2},
               {"id": "melee", "rounds": 35, "battlefield": {"width": 1000, "height": 1000}, "robots": 10}],
 "downloads": "https://rumble.planethofstede.be/download"}
```

`divisions` lists the listed divisions only: clients up to 0.2.9 refuse an info with a division they don't know (0.2.10 and later skip one).

#### `GET work?engine=<E>&max=<n>&divisions=1v1,melee&slots=<n>&twice=1&pseudonyms=1`

`max`: battles wanted (1..`batch.maxBattles` of the division; the client asks for about 20 minutes of work, §13.3). `slots`: the client's parallel battle slots (melee battles need `slots ≥ 1` of 10 JVMs; informational). `twice=1` (optional, added 2026-11-08): the client runs a battle with `twice` twice (§11.3); only such clients are served stage 2 verification items, others skip them in the queue. `pseudonyms=1` (optional, added 2026-12-20, client 0.2.11): the client runs `rules.pseudonyms` battles; a division whose config has `pseudonyms` (Masked) is served only to such clients, others are served as if they hadn't offered it (ADR 0034). Response 200:

```json
{"batch": "<batch token>", "batchId": "b-01JB2...", "engineVersion": 1,
 "deadline": "2026-10-24T15:00:00Z",
 "battles": [
  {"index": 0, "kind": "normal", "division": "1v1", "seed": "-4512334012341234",
   "rules": {"rounds": 35, "width": 800, "height": 600, "gunCoolingRate": 0.1,
             "inactivityTime": 450, "sentryBorder": 100, "hideEnemyNames": false},
   "bots": [{"id": "jk.mega.DrussGT", "version": "3.1.16", "vid": 812,
             "sha256": "9f1c...", "size": 210345, "url": "/jars/9f1c....jar", "data": null},
            {"id": "voidious.Diamond", "version": "1.8.28", "vid": 77, "sha256": "...", "size": 98123, "url": "/jars/....jar"}]}
 ]}
```

- `data` (reserved, always `null` in M4): a later server-held data snapshot per bot (`{"sha256", "size", "url"}`, a zip of the robot's data folder) that the client copies in before the battle. Clients of M4 refuse a battle whose `data` isn't `null` (they report it `notRun`), so the feature can be added without misrunning battles.
- `kind`: `normal`, `verify` (a re-run of someone's battle, §11), `probation` (a new version's battles, §12.3), `watch` (deferred after M6, #113). Robot order in `bots` is the battle's robot order (the server randomizes it).
- `rules.pseudonyms` (absent when false): hidden names are pseudonyms (ADR 0034); true in Masked.
- `twice` (absent when false): a stage 2 `verify` battle. The client runs it twice with the same seed and reports the second run's battle hash as `repeatHash` (§11.3). Only sent to clients that asked with `twice=1`.
- 204 with `Retry-After` when `paused`, or when no division the client offers has two active bots. Otherwise there is always work (no cap, §10).
- 409 `engine_mismatch` if `engine` isn't `engineVersion`.

**Batch token** (`rumble_core::token`): `base64url(payload JSON) "." base64url(HMAC-SHA256(key, payload bytes))`, no padding. Payload: `{"v":1, "id": batchId, "uid", "e": engine, "iat": unix s, "exp": unix s, "b": [[division, kind, seed, rounds, [vid...], ref?, twice?]...]}`. `ref` is the verification item's sort key for `verify` and `probation` battles; `twice` is `true` for a battle served with `twice` (absent when false; `ref` is then never absent, else `null`). The rules come from the division's configuration at `iat` and are part of the payload hash only through `division`; a configuration change of rules must therefore also change `engineVersion` or the division id. The key is the SSM SecureString `signing-key` (§14.5). Keys rotate by appending: the parameter holds `kid:hexkey` lines; the newest signs, all verify; the token's first segment carries `"k": kid`.

Assignments are therefore **not stored**: the token is the assignment. What makes a result count once is the batch marker (§9.2).

#### `POST results`

```json
{"batch": "<batch token>", "engineVersion": 1,
 "client": {"release": "0.2.0", "os": "linux", "arch": "x86_64", "sandbox": "os"},
 "battles": [
  {"index": 0, "status": "ok", "durationMs": 41230,
   "battleHash": "<hex sha256>",
   "robots": [{"score": 4123.5, "survival": 1100, "lastSurvivorBonus": 220, "bulletDamage": 2201.3,
               "bulletDamageBonus": 312.4, "ramDamage": 12.0, "ramDamageBonus": 0,
               "firsts": 22, "seconds": 13, "thirds": 0, "rank": 1,
               "colors": {"body": "#000000", "gun": "#ff0000", "radar": "#ffffff"}}, {"...": "..."}],
   "rounds": [{"turns": 912, "winner": 0, "scores": [151.2, 60.3],
               "hash": "<hex sha256>", "track": {"sha256": "<hex>", "size": 3401}}]},
  {"index": 1, "status": "robotFailed", "failure": {"robot": 1, "reason": "load", "detail": "class not found"}},
  {"index": 2, "status": "notRun"}
 ]}
```

- One post per batch, with every battle of it. Battles the client didn't run (stopped, deadline near) are `notRun`. `robotFailed` reasons: `load` (the robot couldn't be described or never connected), `crash` (its process ended during the battle); the battle's other fields are optional then. `error` is a client-side failure (no JRE, sandbox broken): not counted, and the client stops after 3 in a row.
- `robots` in the battle's robot order, as classic's results (the CLI's JSON results without `name`). `rounds[i].scores` is each robot's score in round `i` (the per-round difference of the cumulative `RoundResult`), `firsts` the robots whose `firsts` rose in that round (classic gives robots that die together a first each, so a round can have several; added 2026-10-24, absent from older clients), and `winner` the one robot whose `firsts` rose, or `-1` if none or several did (a tie fills no "rounds won by" slot). The server counts wins from `firsts`, or from `winner` when `firsts` is absent.
- `robots[i].colors` (optional, added 2026-10-25): the tank colours the robot set itself (`rumble_core::api::BotColors`, `#rrggbb`, only the parts it set), from the first snapshot in which it had set any (`Colors.set_parts` from the robot host). Absent for robots that set none and from older clients or hosts. They are not validated with the battle: malformed ones are dropped. The server keeps them with a verification run and stores a version's colours only when two agreeing runs of a battle report the same (§11.3).
- `robots[i].threads`, `robots[i].hardLimit` and `robots[i].outOfMemory` (optional, absent when false): the robot started threads the scheduler doesn't cover (§11.5), was disabled by the hard limit, or its process ran out of memory (`outOfMemory`, added 2026-11-08, #178; absent from older clients). The last two are handled alike (§11.5, "The hard limit").
- `repeatHash` (optional, added 2026-11-08): for a battle served with `twice`, the battle hash of the second run, when both runs were `ok`. The other fields (results, rounds, tracks) are the first run's, `durationMs` covers both runs, and a robot's `threads`, `hardLimit` and `outOfMemory` are set if either run set them. A second run that isn't `ok` makes the battle `notRun` (a robot failing only the second time, a stop) or `error` (a failure of the client). The server reads it only for battles its token marks `twice`; it must be 64 lowercase hex digits like `battleHash`.
- Hashes are defined in §13.4.

Response 200:

```json
{"accepted": [0, 1], "rejected": [{"index": 3, "error": "invalid", "message": "rounds: 34 of 35"}],
 "duplicate": false,
 "uploads": [{"slot": "1v1.812.77.a.2", "index": 0, "round": 7,
              "url": "https://<bucket>.s3.eu-west-1.amazonaws.com/rec/...?X-Amz-...",
              "headers": {"Content-Length": "3401", "x-amz-checksum-sha256": "<base64>",
                          "Content-Type": "application/octet-stream"},
              "expires": "2026-10-24T13:10:00Z"}],
 "user": {"battles": 1834, "reputation": 61, "tier": "verifier"}}
```

- `accepted` includes `robotFailed` battles (they count for probation and failure tracking, not for pairings) and `notRun` ones (nothing to do).
- Validation per battle (`rumble_core::results::validate`): index in the batch, at most once; `ok` battles have `robots.len()` = the battle's bots, `rounds.len()` = its rounds, finite non-negative scores, the sum of `rounds[i].scores[r]` within 1e-6 (relative) of `robots[r].score`, `firsts` equal to the rounds the robot won, hashes of 64 lowercase hex digits, `track.size` 1..`slots.maxBytes`. An invalid battle is rejected and the rest still counts; a client sending more than 5 invalid battles in a day gets a log line, not a penalty (bugs happen; verification catches cheats).
- **Retries are idempotent:** a second post of the same batch returns 200 with `duplicate: true`, the same `accepted`/`rejected`, and fresh URLs for the slots the batch claimed and hasn't filled. A post after `deadline` gets 409 `expired`; one whose `engineVersion` or token engine isn't the current one, 409 `engine_mismatch` (results of an old engine are never counted).

#### `POST recordings/done`

`{"batch": "<batch token>", "slots": ["1v1.812.77.a.2"]}` → `{"filled": ["1v1.812.77.a.2"], "failed": [{"slot": "...", "error": "missing" | "checksum" | "expired"}]}`. The server reads the object's `ChecksumSHA256` with `HeadObject` (`ChecksumMode=ENABLED`) and marks the slot filled if it matches the claim. At most 200 slots per call (400 `bad_request` otherwise); a batch can claim more, so the client confirms in chunks.

#### `POST auth/token`

`{"githubToken": "gho_...", "label": "nick-desktop"}` → `{"token": "rsu_<43 chars base64url>", "user": {...me}}`. The token is shown once. Errors: 401 if GitHub rejects the token or it wasn't issued to our OAuth app (§7.2).

#### `POST bots/upload-url`, `POST bots/submit`

`upload-url`: `{"sha256": "<hex>", "size": 123456}` → `{"url", "headers", "expires"}`: a presigned PUT to `uploads/<uid>/<sha256>.jar` in the state bucket, valid 15 minutes, with `Content-Length` and `x-amz-checksum-sha256` signed, so S3 refuses any other body.

`submit`: `{"source": "upload", "sha256": "<hex>"}` or `{"source": "url", "url": "https://..."}`, plus `"divisions": ["1v1", "melee"]`, `"homepage": "https://..."` (optional). → 200 `{"bot": "id", "version": "v", "vid": 913, "state": "probation", "codesize": 1234, "weightClass": "mini"}` or 400 `invalid` with the validation messages (§12.1). The bot id and version come from the jar. 403 if the bot exists and isn't the caller's; 409 if the version exists with another jar.

#### `GET me`

`{"uid": "g583231", "login": "nhofsted", "name": "Nick Hofstede", "country": "be", "reputation": 61, "tier": "new" | "verifier" | "quarantined" | "banned", "verifyRate": 0.044, "battles": 1834, "verifiedMatches": 61, "mismatches": 0, "hidden": false, "admin": true, "since": "2026-10-24T..."}`.

#### `GET me/tokens`, `GET me/bots`

`me/tokens`: `{"tokens": [{"id", "kind": "upload" | "session", "label", "created", "lastUsed", "current"}]}` (`id` is the opaque handle `me/tokens/revoke` takes, not the token). `me/bots`: `{"bots": [{"id", "state", "versions": [{"version", "vid", "state", "codesize", "weightClass", "created", "probation": {"battles", "failed"}, "failures": ["<detail>"]}]}]}`, versions newest first; `state` is `probation`, `active`, `failed`, `retired`, `removed` or `delisted` (§16.5; also the bot's `state`: a bot delisted before it was claimed; its owner can submit a new version or retire it); `failures` holds the clients' `detail` strings of a failed version. The website (`web/src/lib/api.ts`) relies on these shapes.

## 6. Data model of results

### 6.1 Per-battle record

The unit the server stores and the planner folds (`rumble_core::record`). A record is the result of one battle as far as the rankings need it:

```rust
pub struct Record {
    pub division: Division,
    pub weight: i8,              // +1 counts; −1 cancels an earlier record (§11.3)
    pub uid: Uid,                // who ran it (for removal), "system" for corrections
    pub contestants: Vec<Entry>, // battle robot order
    pub failed: Option<(u8, FailReason)>,
}
pub struct Entry { pub vid: u32, pub score: f32, pub firsts: u16 }
```

Binary encoding (little-endian), so log items stay small: `u8 division | i8 weight | u8 flags (bit0 failed, bit1 trusted reporter) | u8 n | n × (u32 vid, f32 score, u16 firsts) | [u8 failedRobot, u8 reason]`. 1v1: 24 bytes, melee: 104 bytes. `uid` is on the log item, not per record. `f32` scores lose nothing that matters (percentages to 1e-5).

**Teams later:** an entry becomes a team (`vid` of the team's bot version; the team's summed score), so the format holds; twin duel likewise.

### 6.2 Pairing score and survival (classic definitions)

For a battle and two of its contestants A and B (in melee, each of the 45 pairs):
- **pairing score** of A: `100 · score_A / (score_A + score_B)`, 50 if both are 0. This is classic RoboRumble's melee definition: a melee battle is split into pairs, each scored by the two bots' total scores in that battle. For 1v1 it is the usual percent score.
- **survival** of A: `100 · firsts_A / (firsts_A + firsts_B)`, 50 if both are 0: in 1v1 the share of rounds won (about the rounds survived), in melee the share of the two bots' wins.
- B's values are `100 −` A's, so a pairing stores A's side only.

## 7. Authentication

### 7.1 Web: authorization code flow

1. `GET /api/v1/auth/login?return=/account` (a relative path; anything else becomes `/`): creates a 128-bit nonce, sets `__Host-rs_oauth=<nonce>; Secure; HttpOnly; SameSite=Lax; Path=/; Max-Age=600`, and redirects (302) to `https://github.com/login/oauth/authorize?client_id=<id>&redirect_uri=https://<domain>/api/v1/auth/callback&state=<state>&allow_signup=true` with no scopes (the public profile is enough). `state` = `base64url({"n": nonce, "r": return})` + HMAC as the batch token.
2. `GET /api/v1/auth/callback?code&state`: checks the HMAC and that `state.n` equals the cookie; `POST https://github.com/login/oauth/access_token` with client id, secret and code; `GET https://api.github.com/user` with that token; upserts the user (§9.2 `USER`); deletes the GitHub token (`DELETE /applications/{client_id}/token`, basic auth with id and secret), as we never need it again.
3. Creates a session: 32 random bytes, `rss_` + base64url. Sets `__Host-rs_session=<session>; Secure; HttpOnly; SameSite=Lax; Path=/; Max-Age=2592000` (30 days), clears the oauth cookie, 302 to `return`.
- **Sessions are renewed** when used with less than 7 days left (one write).
- **CSRF:** `POST`s authenticated by the cookie must have `Origin: https://<domain>` (the stage's site origin); otherwise 403. `SameSite=Lax` already keeps the cookie off cross-site POSTs; the check covers old browsers.
- `POST auth/logout` deletes the session item and clears the cookie.

### 7.2 CLI and GUI: device flow

1. The client `POST https://github.com/login/device/code` (`client_id`, `scope` empty) and shows `user_code` and `verification_uri` (and opens the browser when it can).
2. It polls `POST https://github.com/login/oauth/access_token` (`client_id`, `device_code`, `grant_type=urn:ietf:params:oauth:grant-type:device_code`) at GitHub's `interval`, handling `authorization_pending`, `slow_down` (+5 s) and `expired_token`. The device flow needs no client secret, so the client never has one. The OAuth app must have "Enable Device Flow" on.
3. It sends the GitHub token to `POST /api/v1/auth/token`. The server checks it with `POST https://api.github.com/applications/{client_id}/token` (basic auth, our id and secret), which only succeeds for tokens issued to **our** app (a token of another app would otherwise pass `/user`), reads the user from that response, upserts the user, **deletes the GitHub token** (`DELETE /applications/{client_id}/token`) and issues an upload token: `rsu_` + base64url(32 random bytes).
4. The client stores `{ "server": "https://<domain>", "token": "rsu_...", "login": "...", "savedAt": "..." }` in `rumble.json` next to `gui.json` (`$XDG_CONFIG_HOME/robocode-s/`, `~/Library/Application Support/robocode-s/`, `%APPDATA%\robocode-s\`; `ROBOCODES_RUMBLE_CONFIG` overrides), created with mode 0600 on Unix. `ROBOCODES_RUMBLE_TOKEN` overrides the file (for headless machines).

### 7.3 Token storage and revocation

- Tokens and sessions are stored only as **SHA-256 hashes** (§9.2 `TOK`). Upload tokens don't expire; they are revoked by the user (`me/tokens/revoke`), by `robocode-s rumble logout`, or by a ban. Sessions expire after 30 days (TTL).
- Each Lambda instance caches a hash → user lookup for 5 minutes: a revocation takes effect within 5 minutes everywhere (immediately in the instance that revoked it).
- A banned user's tokens all fail (the user's state is checked with the cached lookup).

### 7.4 Deleting an account (ADR 0038)

`POST me/delete`, with a browser session only (an upload token lies in a file) and the login typed as `confirm` (400 otherwise). In this order, every step repeatable:

1. The request is stored as `state/deletions/<uid>-<ms>.json` (`rumble_core::account::Deletion`), for `cleanup`.
2. The user's bots: `keep` clears their owner (an imported one follows the participants lists again, §16.5; a submitted one stays as it is), `remove` takes them down (§12.4) and then clears it.
3. The tokens and sessions, the caller's last.
4. If the user is quarantined or has mismatches in the ban window, a hold item (`U#<uid>`/`H`: state and mismatch times, TTL `rep.banWindowDays`). The next sign-in with the same GitHub account starts with it.
5. The user item. `POST results` fails from then on (its transaction requires the user), also in instances that still have the lookup cached.

`cleanup` finishes requests older than 10 minutes, in at most half of its time budget, before its other work: it repeats steps 2 to 5 if the account is still there (the call failed), then walks the result log from the request's hour back to the account's first, for every engine version, and sets `uid` to `deleted` on the account's items (paced; the request file is the cursor). Then the uid leaves `state/users.json` (unless there is a new account) and the `snapshots/users` files, and the request file is deleted. Items posted after the request belong to a new account and stay. A held result released after the deletion is logged with the uid `deleted`.

Not rewritten, because they expire: batch markers (7 days), verification items (30 days), alerts (90 days), logs (7 days), noncurrent state file versions (7 days). The pairing state keeps the 32-bit reporter hashes of failing versions (§12.3). A banned user can't sign in and so can't delete the account; the owner does it on request.

## 8. S3

| Bucket | Served | Prefixes |
|---|---|---|
| Site bucket (exists) | `/*` | `data/v1/...` is written by `publish` (the sample-data deployment is turned off in prod once it runs, §14.6) |
| **Jars bucket** (new; `RemovalPolicy.RETAIN`) | `/jars/*`, `/rec/*` | `jars/<sha256>.jar` (immutable, `Cache-Control: public, max-age=31536000, immutable`, `Content-Type: application/java-archive`, `Content-Disposition: attachment; filename="<classname>_<version>.jar"` of the first version registered with it; `tools/rumble/jar-names.py` backfilled jars stored before 2026-11-13); `rec/e<E>/<division>/...` recordings (§12.5) |
| **State bucket** (new; private, `RETAIN`, versioned, noncurrent versions expire after 7 days) | no | `state/config.json`; `state/sync.json` (§16.5); `state/e<E>/<division>/pairings.bin`; `state/e<E>/<division>/plan.json.gz`; `state/e<E>/snapshots/<rumble>/<date>.json`, `.../snapshots/users/<date>.json`; `state/e<E>/probation.json` (probation items issued), `state/e<E>/cleanup.json` (cleaned versions, ban-removal cursors), `state/users.json` (every uid seen in the log: the users list of `publish`); `state/deletions/<uid>-<ms>.json` (accounts being deleted, §7.4); `uploads/<uid>/<sha256>.jar` (lifecycle: expire after 1 day) |

Two buckets so that CloudFront's OAC grant (`s3:GetObject` on the whole bucket) can never expose state or uploads. Removing a jar (takedown) deletes `jars/<sha>.jar` and invalidates `/jars/<sha>.jar`.

## 9. DynamoDB

### 9.1 One table

Table `rumble` (prod) / `rumble-dev`: partition key `pk` (S), sort key `sk` (S), TTL attribute `ttl` (N, unix seconds). **No GSIs.** Prod: provisioned **25 RCU / 25 WCU**, no auto-scaling, point-in-time recovery off (it costs), deletion protection on. Dev: on-demand. Attribute names are short because they count towards item size, and so towards capacity.

### 9.2 Items

| Item | `pk` | `sk` | Attributes | TTL |
|---|---|---|---|---|
| User | `U#<uid>` | `P` | `login`, `name`, `country`, `ghid` (N), `rep` (N), `st` (`new`/`quar`/`ban`), `adm` (BOOL), `bat` (N, battles), `vm` (N, verified matches), `mm` (N, mismatches), `mmt` (L of unix s, mismatches in the ban window), `qm` (N, matches in quarantine), `cr` (created), `lp` (last post), `fp` (first post with counted battles; absent for users whose first battles are from before 2027-01) | - |
| Hold | `U#<uid>` | `H` | the reputation attributes of a user under a penalty who deleted the account (§7.4) | `rep.banWindowDays` |
| Token | `T#<sha256 hex of token>` | `T` | `uid`, `k` (`upload`/`session`), `lbl`, `cr`, `lu` (last used, written at most daily) | sessions: expiry |
| Token index | `U#<uid>` | `T#<first 12 hex of hash>` | `h` (full hash), `k`, `lbl`, `cr` | sessions: expiry |
| Counter | `CTR` | `vid` | `n` (N) | - |
| Bot | `BOT#<bot id>` | `M` | `au` (author name), `uid` (owner, if claimed), `hp`, `ds` (description), `dv` (SS divisions), `vs` (L of vids, newest first), `cur` (current ranked vid), `st` (`active`/`retired`/`removed`/`delisted`, §16.5), `cr`, `src` (`import`/`submit`) | - |
| Version | `REG` | `V#<vid36>` | `bot`, `ver`, `sha`, `sz`, `cs` (codesize or absent), `wc` (`mega`/`mini`/`micro`/`nano`), `dv` (SS), `st` (`probation`/`active`/`failed`/`retired`/`removed`/`delisted`), `pb` (probation battles), `pf` (probation failures), `cls` (main class), `cr`, `ret` (retired at), `url` (source URL), `col` (JSON `BotColors`, the robot's confirmed colours, §11.3; absent until then), `rd` (release date, **ms** since the epoch, §16.5-§16.6; absent where unknown), `nd` (reason the robot's battles aren't reproducible, absent for a deterministic one, §11.5), `ndn` (N, three-way disagreements the version was in, §11.5), `llm` (`none`/`assisted`/`generated`, the jar's `robot.llm`; absent where it declares none), `llmm` (the jar's `robot.llm.model`, absent where none), `jv` (N, the Java its classes need: highest class major − 44, ADR 0033; absent for versions registered before 2026-12-20, which need 21 at most) | - |
| Batch marker | `B#<batchId>` | `B` | `uid`, `acc` (accepted indices, binary), `rej` (JSON of rejections), `slots` (SS of claimed slot ids) | `exp` + 7 days |
| Result log | `R#<E>#<YYYYMMDDHH>` (post time, UTC) | `<post ms>#<batchId>` | `uid`, `recs` (B: concatenated records), `nb` (N battles), `held` (BOOL, quarantined user) | 400 days |
| Verification | `V#<E>` | `<created ms>#<id>` | `div`, `seed`, `bots` (L of vids), `rounds`, `runs` (L of `{uid, h, rec, held, col}`; `col` the JSON of the colours each robot set as reported, absent when none were), `uids` (SS), `stage` (1, 2), `cl` (claimant uid), `cu` (claim until), `kind` (`check`/`probation`/`recheck`) | 30 days |
| Correction marker | `C#<E>` | `<seed>#<hex of the corrected record>` | - | 400 days |
| Slot | `S#<E>#<division>#<key>` | `S` | `m` (M: slot id → `{st: c/f, b: batchId, r: round, h: sha256 b64, n: size, x: claim expiry, sd: seed, v: L of N}`; `v` (M6) is the battle's robot order, the vids as passed to `claim_battle`, absent in entries written before M6), `full` (BOOL) | - |
| Alert | `ALERT` | `<ms>#<id>` | `kind`, `text`, `ref` | 90 days |
| Watch (deferred after M6, #113, model only) | `W#<E>` | `<ms>#<id>` | `div`, `bots`, `seed`, `round`, `uid`, `st` (`open`/`claimed`/`done`), `cl`, `cu` | 1 day |

Slot `key` (§12.5): 1v1 `<vidLo36>#<vidHi36>`, melee `<vid36>`. Slot ids in the API: `<division>.<vid>.<vid>.<side>.<i>` (1v1, `side` `a` for the lower vid winning, `b` for the higher) and `melee.<vid>.<w|l>.<i>`.

### 9.3 Writes per operation

| Operation | DynamoDB | WCU | RCU |
|---|---|---|---|
| Auth lookup (cache miss, ≤ once per token per instance per 5 min) | GetItem `T#` + GetItem user | - | 1 |
| `GET work`, normal | none (plan in memory, from S3) | 0 | 0 |
| `GET work`, verifier | Query `V#<E>` (pages of Limit 25, at most 40 pages, cached empty for 30 s), claim each served item (UpdateItem, condition) | 1 per item served | 0.5 |
| `POST results` (1v1, 20 battles) | TransactWriteItems: Put `B#` (~0.3 KB), Put `R#` (20 × 24 B + keys ≈ 0.6 KB), Update user (~0.3 KB) | 2 × (1 + 1 + 1) = **6** | 0 |
| ... same, melee, 5 battles (≈ 0.6 KB of records) | | 6 | 0 |
| ... each battle picked for verification (rate r) | Put `V#` (~0.5 KB) | 1 | - |
| ... each eligible battle (a top-50 bot or a `slotPairs` matchup, user ≥ `rep.recorderMin`) | GetItem slot (cached when `full`); UpdateItem claim if a side has an open slot | 2 on claim (item ≤ 2 KB) | 0.5 |
| ... claims recorded on the marker | UpdateItem `B#` `ADD slots` | 1 | - |
| `recordings/done` | UpdateItem slot per slot (condition: claimed by this batch) | 2 each | - |
| Verification result | GetItem `V#`, UpdateItem/Delete `V#`, Update 2–3 users | 3–5 | 0.5 |
| `plan` (hourly) | Query `REG` (~1,500 × 0.12 KB = 180 KB), Query the hour's `R#` partition, Update changed `REG` items | ~1 | ~25 |
| `publish` (daily) | Query `REG`, GetItem users of claimed bots | - | ~40 |

**Budget at the design's target load** (3 battles/s 1v1 sustained, batches of 20, so 0.15 posts/s; verification rate averaging 5%; 9% of battles eligible for slots):

| | WCU/s | RCU/s |
|---|---|---|
| Results transactions (0.15 × 6) | 0.90 | - |
| Verification items created (3 × 0.05 × 1) | 0.15 | - |
| Verification served and resolved (0.15 × 6) | 0.90 | 0.08 |
| Slot reads (3 × 0.09 × 0.5) | - | 0.14 |
| Slot claims and fills, initial fill (≈ 4 per eligible 1v1 battle while slots are open: 3 × 0.09 × 4 × 2) | 2.2 | - |
| Auth lookups, work requests, site API | 0.1 | 0.5 |
| Planner and publisher, averaged | ~0 | 0.02 (bursts of ~25 RCU once an hour) |
| **Total** | **≈ 4.3** | **≈ 0.8** |

So 25 WCU carry about 15 battles/s even during the initial slot fill, five times the design's target, and reads are far below 25. Bursts (a big melee post, the planner's queries) are absorbed by DynamoDB's burst capacity (up to 300 s of unused capacity). If writes are throttled anyway, the SDK retries; a post that still fails gets 503 `busy` and the client retries it later (idempotent).

**Storage:** log items about 1.3 KB per 20 battles: at 100k battles a day, 6.5 MB a day, about 2.4 GB with the 400-day TTL. Everything else is small. Within the 25 GB free.

### 9.4 Why no pairing items

The design's per-pairing items with per-bot sums updated by delta (§12.6) cost 1 WCU per pairing per battle plus the bot items (a nano 1v1 battle: 1 pairing + 2 bots × 4 rumbles = 9 WCU; a melee battle 45+) and a full table scan daily (~50 MB, about 6k RCU, beyond one Lambda run at the free rate). Folding a log hourly costs one transaction per post and makes the daily run a pure S3 job. The price: pairing counts used for planning are up to an hour old (the plan is hourly anyway), and the live state is a file only one writer (`plan`, reserved concurrency 1) may touch.

### 9.5 Dev vs prod

Same table layout and code. Dev's on-demand table costs cents at test traffic and keeps the 25/25 free provisioned capacity for prod (ADR 0016).

## 10. Work allocation

### 10.1 Principles

- **No hard cap** (owner, 2026-10-24; this replaces #23's threshold). The rumble uses all the work volunteers offer and directs it to where one more battle is most useful. The only limits are physical: DynamoDB writes (§9.3, about 15 battles/s) and the Lambda request allowance (§14.3), which the batch sizes keep far away.
- The planner runs **hourly** and writes a **plan** per division: how many battles each pairing should get in the next hour. The `api` Lambda samples battles from the plan held in memory, with no DynamoDB reads. Duplicate issue across Lambda instances only adds battles to useful pairings; nothing breaks.
- **Verification re-runs and probation battles are always served first** to clients that may run them (reputation ≥ `rep.verifierMin`), up to half of a batch; then normal battles.

### 10.2 Pairing statistics

Pairing state per (engine, division, A, B) with A < B by vid, in `pairings.bin` (§10.5): `n` battles, `s = Σ score_A`, `q = Σ score_A²`, `v = Σ survival_A`, `d` = day of the last battle. From it:
- mean `m = s/n`;
- sample variance `v̂ = (q − n·m²)/(n − 1)` for n ≥ 2;
- shrunk variance `σ² = (k₀·σ₀² + (n−1)·v̂) / (k₀ + n − 1)` with `σ₀² = plan.priorVariance` (1v1 16, i.e. 4 APS points per battle, LiteRumble's prior) and `k₀ = plan.priorWeight` (3); `σ² = σ₀²` for n < 2;
- standard error `SE = σ/√max(n,1)`; pairing 95% CI `1.96·SE`. Unlike LiteRumble, `n` is not capped at 5,000 (no cap; at 5,000 battles the SE is 0.06 points anyway).

Per bot X in a rumble (members only): `APS_X` = mean of m over its pairings with n > 0, `SE_APS_X = √(Σ σ²_XO/n_XO / P_X² + τ²_X/P_X · (1 − P_X/(members − 1)))` (P_X pairings with n > 0), `missing_X` = members it has no battle against. The second term is the uncertainty of which opponents X met: `τ²_X = (k₀·τ₀² + (P_X−1)·t̂²) / (k₀ + P_X − 1)`, the sample variance `t̂²` of its pairing means shrunk toward `τ₀² = plan.opponentVariance` (`τ₀²` for P_X < 2), with the finite-population correction. Without it, a bot that crushed two weak opponents had an APS of 98 with a tiny SE, counted as far from everyone (not contested) and got no planned battles while 700k unfought pairings were ahead of it (saguaro, 2026-10-25); a bot that met all members has only the battles' noise.

### 10.3 Priority of one more battle

For pairing (A, B) in division D, with `R(A,B)` the rumbles of D that both are members of (the general one always; `-mini` if both are mini or smaller, and so on):

```
gain(n)   = σ² / ((n + ½)(n + 1½))                 expected variance reduction of the pairing mean
                                                     (n = 0: 1.33 σ², so unfought pairings come first)
close     = plan.closeFactor (10) if |m − 50| ≤ 1.96·SE, else 1        (n = 0: 10)
contested_X,r = 1 + plan.rankFactor · exp(−z²/2),   z = gap_X,r / √(SE_APS_X² + SE_APS_nb²)
                gap = APS distance to the nearer neighbour in rumble r's APS order (nb that neighbour)
                (a bot with no SE yet, i.e. P_X < 2: contested = 1 + rankFactor;
                 n = 0: 1 + rankFactor for both bots, as an unfought pairing counts as close)
coverage_X,r  = 1 + missing_X,r / members_r          bots with incomplete pairings get more
V(A,B)    = gain(n) · close · mean_{r ∈ R(A,B)} ½ (contested_A,r · coverage_A,r + contested_B,r · coverage_B,r)
```

- An unfought pairing counts as contested (full `rankFactor`) for both bots, so `coverage` alone orders the unfought work. `contested` measures the gap to the nearest neighbour: mid-table bots always have one within hundredths of a point (contested ≈ 3), while the ends of the ladder are sparse. Before this, the leader kc.mega.BeepBoop, 1.0 point clear of #2 (z ≈ 2, contested 1.28), stayed at 252 of 1,216 pairings for three weeks behind 137k unfought mid-table pairings (2026-11-19).
- Fewest battles first falls out of `gain` (it falls with n²), uncertainty out of σ², closeness out of `close` (pairing score near 50, LiteRumble's ×10) and `contested` (bots close in rank). The rumble terms are averaged over the rumbles holding both bots, not summed: a sum made a nano pairing worth four mega ones, and after launch the unfought mega bots waited hours for the nano pairings.
- Probation versions, failed, retired and removed versions are not in the normal plan.
- **Hourly target** `H_D = max(plan.minHourly_D, plan.headroom · battles_D in the last full hour)`.
- **Quotas (1v1):** water-filling: a max-heap of `V` over all pairings; pop the top, give it one battle, recompute its `V` with `n + 1` (σ², m unchanged), push it back; `H_D` times. A pairing popped k times gets quota k. Equal `V`s (every unfought pairing of a class) are broken by a hash of the pairing seeded with the plan's `generatedAt`, not by vid: a lowest-vid tie-break gave one bot all of an hour's battles in prod's first hour. The water-filling then goes on for `3·H_D` more pops, the **overflow**, for volunteers beyond the target. Cost O(P + H log P): about 0.3 s for 605k pairings and H = 20,000.
- **Melee:** quotas per *bot* instead: water-filling over bots with `V_X = Σ_O V(X,O)` (recomputed for X after each pop by scaling its pairings' n by 1/9 of a battle each, i.e. `n_XO += 1/9` for its top 9 partners), `H_D` battles = `H_D` anchors, then `3·H_D` overflow anchors. For each bot the plan also keeps its 40 partners with the highest `V(X,O)`. Ties (anchors, partners) use the same seeded hash.

### 10.4 Serving a batch (`api`, `GET work`)

1. Choose divisions: among the client's `divisions` (absent: the listed ones), each with probability ∝ its `share` (1v1 0.7, masked 0.15, melee 0.3) among those it offers; a batch is one division. Masked is served like 1v1.
2. If the user may verify (rep ≥ `rep.verifierMin`, state `new`): up to `⌈max/2⌉` battles from `V#<E>` (oldest first, reading on past pages it cannot take from, at most 40 pages of 25, `NOT contains(uids, me)`, unclaimed or claim expired), each claimed with a conditional UpdateItem `cl = me, cu = now + deadline`. Probation battles (§12.3) come from the same queue. Watch requests (M6) likewise.
3. Fill the rest from the plan: **1v1** samples pairings with probability ∝ remaining quota (an alias table rebuilt when the plan changes; the instance decrements its copy). When the instance has used its quotas, it samples the overflow quotas the same way, and after those ∝ all the quotas, so extra volunteers still get the most useful pairings. **Melee** samples an anchor ∝ remaining anchor quota (then overflow anchors, as in 1v1), then adds 9 partners one at a time, each sampled ∝ `Σ V(chosen, O)` over the anchor's and the chosen bots' partner lists (bots not yet in the battle).
4. Seeds: 64 random bits each (`getrandom`). Robot order: shuffled.
5. Sign the token; no write.

### 10.5 The planner (`batch plan`, hourly at :12, so the hour that just ended is past its 10 minutes of grace)

1. Read `pairings.bin` (none yet: empty state, `done` = the hour before the engine version's first batch). For each hour `H` from its `done + 1` up to the last hour that ended at least 10 minutes ago: Query `R#<E>#<H>` (all pages) and fold each non-held record into the pairing state: for each pair of contestants (A, B) of a counted record, `n += w`, `s += w·score`, `q += w·score²`, `v += w·surv`, `d = today` (w = the record's weight, ±1). `robotFailed` records update the versions' failure tallies instead (§12.3). Every counted record adds 1 to the division's battle count and to each contestant's per-version battle count. The 10-minute grace covers a post whose time was taken just before an hour ended and whose write landed later.
2. Read `REG` (all versions). Drop pairings with a version that is removed or failed. Retired and delisted versions keep theirs, frozen (§12.4): they are neither planned nor ranked, and a retired version's pairings feed its version file (§15 step 5).
3. Compute the plan (§10.3) for each division and write `plan.json.gz`, then `pairings.bin` with the new `done`. The state file is its own cursor: a crash before it is written folds the same hours again into the old state, so nothing is counted twice.
4. Probation and failure transitions (§12.3) as UpdateItems on `REG`.

`pairings.bin` (`rumble_core::state`): gzip of `"RSPS" | u16 version 1 | u32 engine | u8 division | u32 done hour (YYYYMMDDHH) | u64 battles | u32 versions | versions × (u32 vid, u32 battles, u32 failed, u32 last-20 failure bits) | u32 count | count × (u32 a, u32 b, u32 n, f64 s, f64 q, f64 v, u16 day)` sorted by vid and (a, b); 38 bytes a pairing, about 23 MB for 1v1 at 1,100 bots before compression. Weights of −1 can make `n` reach 0, in which case the entry is dropped.

`plan.json.gz`:

```json
{"engine": 1, "division": "1v1", "generatedAt": "...", "hourly": 6000,
 "bots": [[vid, "id", "version", "sha256", size], ...],
 "pairs": [[vidA, vidB, quota], ...],
 "anchors": [[vid, quota], ...], "partners": {"vid": [[vid, weight], ...]},
 "overflowPairs": [[vidA, vidB, quota], ...], "overflowAnchors": [[vid, quota], ...],
 "top": [vid, ...],
 "slotPairs": [[vidLo, vidHi], ...],
 "probation": [vid, ...],
 "java": [[vid, java], ...]}
```

`top` holds the versions ranked in the top `slots.top` of any rumble of the division in the latest `publish` (from its snapshot), for slot eligibility (§12.5). `slotPairs` (additive; absent or empty in older plans and in melee) holds the 1v1 matchups that get slots besides those with a `top` bot, lower vid first, sorted: `plan` reads them from `state/e<E>/1v1/slot-pairs.json` (`{"pairs": [[lo, hi], ...]}`), which `publish` writes from the general 1v1 rumble's metrics (`rumble_core::slots::slot_pairs`, §12.5), so they are as old as the last publish. `java` (additive, absent when empty) lists the versions of `bots` that need a Java above 21 with that Java, sorted by vid; `GET work` doesn't serve their battles to clients on an older Java (`clientJava`, ADR 0033). `overflowPairs` (1v1) and `overflowAnchors` (melee) are additive too: absent in older plans, whose samplers go straight to the original quotas. The `api` Lambda reloads the plan when its S3 ETag changes (checked at most every 60 s with a conditional GET).

### 10.6 A new engine version

The Lambdas rank their build's engine version unless the config sets `engineVersion`, so **deploying a build with a new one starts the move** (ADR 0036). Release the client first, on every channel: old clients get `engine_mismatch` and tell the user to update, and the batches they still hold are refused (409).

1. **Plan:** the new version `E` starts with empty state files. The state of `E − 1` goes under them in memory (`State::set_base`), and goes on folding its own log (`R#<E−1>`) until its division has moved, so late corrections count. Nothing of `E − 1` is written into `E`'s files.
2. **Scores:** rankings, bot and version files, the map and the plan read a pairing through `State::view`: `(s + w·m_old) / (n + w)`, with `w` = 1, ½, ¼, 0 for `n` = 0, 1, 2, ≥ 3. `battles` counts `E`'s only.
3. **Priorities:** `n` counts `E`'s battles only. A pairing with only an old average ranks after those without any score (`close` 0.6 and 0.4 of theirs, for close and clear ones) and before most repeats.
4. **Progress:** `rumbles.json` has `moving: {from, fought, pairings}` per rumble.
5. **End, per division:** once no pairing of ranked bots waits, `plan` writes the division to `state/e<E>/moved.json`. From then on old averages only stand in for pairings without a new battle, i.e. those of retired versions.
6. **Until `E` has its own,** the jobs read `E − 1`'s snapshots (top bots, `rankWeekAgo`), slot pairs, map layout and tag caches. A bot's recordings index is `E − 1`'s until it has as many rounds on `E`; the tags take both. `cleanup` works through both engines.

Open verification items of `E − 1` are not served any more and settle nobody; held records of quarantined users stay held.

### 10.7 To be refined from the LiteRumble research

> **Refinement point.** The algorithm above is complete and is what M4 builds. The research on classic RoboRumble and LiteRumble (2026-10-24) is folded in as follows; further results may adjust the marked constants without changing the structure.
> - *Adopted from LiteRumble:* the pairing variance shrunk toward a prior of 16 (4 APS points per battle) with weight 3 pseudo-battles; the pairing CI `1.96·√(σ²/n)`; the variance reduction of one more battle as the base value; ×10 for a pairing whose score is within its CI of 50; bots without a CI first, then bots weighted by their APS uncertainty (here `contested` and `coverage`); incomplete pairings first (here `gain(0)` and `coverage`).
> - *Different from LiteRumble:* no cap of 5,000 battles in the CI; quotas for an hour computed over all pairings at once (water-filling) instead of one priority pair per upload, because our clients don't choose pairings and the server must hand out whole batches; melee priority computed every hour like 1v1 instead of on 2% of uploads.
> - *Open:* LiteRumble's candidate pool (opponents scoring at least 0.5 of the best, 0.25 when small) is replaced by sampling ∝ quota, which spreads work in the same way. How LiteRumble splits melee battles into pairings was not confirmed; we use classic's per-pair split (§6.2). Tunables: `closeFactor`, `rankFactor`, the `coverage` term and the melee prior variance (25, a guess: melee scores vary more).

## 11. Verification and reputation (§12.4)

### 11.1 State

User `rep` (matches since the last reset), `st`: `new` (normal), `quar` (quarantined), `ban`. Verification rate `r = max(rep.floorRate, rep.startRate · e^(−rep/rep.tau))`: 20% at 0, 8% at 37, 1% from 120 on. Tier shown: `new` below `rep.verifierMin`, `verifier` at or above it, `quarantined`, `banned`.

The owner's accounts are made verifiers once with `admin/users/update` (`rep: 1000`), so verification works from day one.

### 11.2 Choosing battles to verify

At `POST results`, for each accepted `ok` battle of a user in state `new`: with probability `r` (from the server's random bytes), Put a `V#` item `kind: check`, `stage: 1`, `runs: [{uid, h: battleHash, rec, held: false}]`. A quarantined user's battles all get one, with `held: true`, and their records are written with `held` on the log item (the planner skips them).

### 11.3 Resolving

A verifier's `verify` battle comes back in its results post (the token's `ref` names the `V#` item). The server reads the item and compares `battleHash`:

- **Colours:** when two runs agree (a stage 1 match, or the majority of stage 2), each robot's colours that both report alike become its version's `col`, with an update conditioned on `col` being absent: the first confirmed colours stay (a robot that changes its colours keeps the first ones confirmed). **Verifiers' posts** (owner, 2026-10-27: colours were stuck at none while verification lagged) set them from a single run, as their battles count unchecked: the colours of each robot of their `ok` normal and probation battles, the same conditioned update, after the results transaction. The API Lambda keeps the vids it set or found set in memory (`ResultsContext::colored`), so a warm instance writes each version once. Other users' posts never set them alone. The battle hash covers the colour values (through every snapshot's `check`), not which parts were set or the reported `colors`, which is why both runs must report the same.
- **Nondeterministic robots (§11.5):** if any bot of the item is flagged, nothing below happens: the item is deleted, a held original is released, nobody is credited or penalized.
- **Stage 1, match:** both users `rep += 1`, `vm += 1` (a quarantined original: `qm += 1`; at `rep.quarantineMatches` it returns to `new` with `rep` 0). If the original was held, its record is released: appended to the verifier's log item as a record with the original's `uid`. Delete the item. The verifier's own run is not counted again (the battle counted once already).
- **Stage 1, mismatch:** add the verifier's run, `stage: 2`, clear the claim. The next verifier (not in `uids`) breaks the tie. Stage 2 items are served only to clients that announce `twice=1` in `GET work` (others skip them), and their battle is marked `twice`.
- **Stage 2, the tie-breaker's own runs (owner, 2026-11-08, #109):** the tie-breaker runs the battle twice with the same seed (`twice`) and reports both hashes (`battleHash`, `repeatHash`). If they differ, the battle isn't reproducible and nothing below happens: the item is deleted, a held original released, nobody credited or penalized, the counted result stays, no colours, correction or rechecks. The server stores a `nondeterministic-bot` alert (the item's sort, division, seed, bots, the tie-breaker's two hashes and the earlier runs), logs `ALERT nondeterministic-bot <id>` (mailed like every `ALERT` line), and each bot of the item gets `ndn += 1` as for a three-way disagreement (§11.5). Two agreeing hashes go on as below. Without a repeat hash (a `robotFailed` run, compared by records; an item claimed by a client from before this change, or before the deploy that added it) stage 2 also goes on as below, as it did before.
- **Stage 2:** three runs (the tie-breaker's two runs agreed, or it reported one). If two hashes agree, the third user is **penalized**: `rep = 0`, `st = quar`, `mm += 1`, mismatch time appended to `mmt`. If the penalized run is the one that was counted, the server appends a correction to the log: the original record with weight −1 and the majority's record with weight +1, both `uid: system`. The two that agreed get `rep += 1`. `rep.recheckOnPenalty` of the penalized user's most recent counted battles (found by querying the last 48 hourly `R#` partitions, filtered by `uid`) get `V#` items of `kind: recheck`, each a battle that is corrected the same way if it turns out wrong. A battle is corrected once: before writing a correction, the server Puts a `C#` marker (condition: absent), and if it exists (a check and a recheck of the same battle both resolved against the counted run) writes nothing. Every such majority also stores a `penalty` **alert** (a `correction` alert where nobody is penalized, a recheck's original) with the item's sort, division, seed, bots, the three users and hashes, who was outvoted, their `mm` afterwards and whether the record was corrected or the user banned, and the Lambda logs `PENALTY <same text>` (not an `ALERT` line: no e-mail). If all three disagree: an **alert** (`ALERT` item and the log line `ALERT engine-mismatch <id>`, which a CloudWatch metric filter turns into an alarm e-mail; its text has division, seed and bots), nobody is penalized, the counted result stays; each bot of the item gets `ndn += 1` (§11.5).
- **Ban:** `rep.banMismatches` confirmed mismatches within `rep.banWindowDays` → `st = ban`: every token fails, and the `cleanup` job writes correction records (weight −1) for every counted record of the user still in the log (400 days), rate-limited to 5 WCU/s.
- A claimed item whose claim expired goes back to the queue. One still open after 30 days disappears by TTL: that battle simply stays unverified.

### 11.4 Alerts

`ALERT` items (kinds `engine-mismatch`, `nondeterministic-bot`, `penalty`, `correction`, `nondeterministic`, `ban`, `takedown`, ...) are listed by `admin/alerts` and `robocode-s rumble admin alerts`; the item of a verification is deleted once resolved, so the `penalty` alert (90 days like all alerts) is the record of which battle caused a penalty. The `api` and `batch` Lambdas log `ALERT <kind> ...` for: three-way mismatch, a tie-breaker whose two runs differ (`nondeterministic-bot`, §11.3), a bot failing after it was active (§12.3), planner errors, a takedown. A metric filter on both log groups counts them, and an alarm (≥ 1 in 5 minutes) mails the owner through an SNS topic (free tier: 1,000 e-mails a month).

### 11.5 Nondeterministic robots (owner, 2026-10-27, ADR 0023)

Verification assumes a battle is reproducible. A robot that runs threads of its own (helper threads, `Thread.sleep` loops) isn't (ADR 0014, 0018), and two honest runs of its battles differ. On 2026-10-27 prod had 34 three-way alerts (30 with one robot, `florent.test.Toad`) and two innocent volunteers penalized by tie-breaks.

- **The flag.** A version item carries `nd`, the reason its battles aren't reproducible; absent for a deterministic robot. It is set: (a) by an admin, `POST admin/bots/nd` / `robocode-s rumble admin bot nd <id> <version> on [--reason TEXT]` (`off` clears it); (b) from a results post: a robot's `RobotResult.threads` (the robot host saw it start a thread; ADR 0014) flags the version (`threads`) from any accepted battle that ran, including a verifier's; (c) from disagreements: every three-way disagreement, and every tie-breaker whose two runs differ (§11.3), adds one to `ndn` of each bot of the item, and a bot with `ndn ≥ rep.ndDisagreements` (3; 0 = off) that is higher than every other bot of that item is flagged (`disagreements`). The "higher than every other" rule keeps the opponents of a nondeterministic robot (equally in each of its disagreements) from being flagged with it. Flagging stores a `nondeterministic` alert and logs `NONDETERMINISTIC ...`. `GET admin/bots/nd` / `admin bot nd` lists the flagged versions and those with disagreements. A flag is never lifted automatically. The planner's whole-item writes (state transitions) can overwrite the flag read just before; the next signal sets it again.
- **No fault, ever.** No item with a flagged bot penalizes or credits anyone. (1) At `POST results`, a battle with a flagged bot (also one flagged by that same post) gets no verification item, whatever the rate. A quarantined user's battles with a flagged bot would be held for good, so their held record is released at once (a log item of its own, as after a match) instead. (2) `GET work` settles queued items with a flagged bot instead of serving them: the item is deleted and a held original released, so no verifier's work is spent. (3) `resolve`, for items claimed before the flag, deletes the item, releases a held original and returns `NoFault`: no credit, no penalty, no tie-break, no colours, no correction, no rechecks. A quarantined user's `qm` does not advance on such battles.
- **The hard limit (ADR 0025).** In deterministic mode a robot that takes longer than the hard limit (60 s of real time) for a turn is disabled. Its counted work can't do that (the work cutoff ends a turn first), only code that blocks or runs uncounted, and how far it then got depends on the machine. The client reports it per robot (`RobotResult.hardLimit`, absent when false), and such a battle is no fault like a flagged bot's, but without flagging anything (it is the machine's doing, not the bot's version's): (1) at `POST results` it gets no verification item, and a quarantined user's is released at once; (2) a verifier's run of an item that reports it settles the item (deleted, a held original released, `NoFault`): nobody credited or penalized, whatever its hash. The battle still counts in the rankings, on trust. A client could claim it to avoid checks of a forged result; the rumble keeps no count of the claims yet (a follow-up, if it is seen in practice).
- **Out of memory (#178, 2026-11-08).** A robot that runs its JVM out of heap (512 MB, `OutOfMemoryError`) gets the error at a turn that depends on how many bytes the JVM holds, and that includes the machine's paths (the robot's home, its jars): the battle can differ between machines, and between runs on one machine. The robot host notices the error wherever robot code, classic's robot side or a dying thread meets it, and reports it (`Execute.out_of_memory`); the client reports it per robot (`RobotResult.outOfMemory`, absent when false). The server treats it exactly like the hard limit above: no verification item, a quarantined user's record released at once, and a verifier's run that reports it settles the item without fault. Older clients don't report it: their battles with such a robot can still be checked.
- **Repair.** `robocode-s rumble admin repair UID... [--rep N] [--apply]` reads each user through `admin/users/update` (with only the uid), prints what undoing a wrongly confirmed mismatch would change (state `new`, `mm` 0, `mmt` emptied, `rep` N if given: the reputation before is not recorded for old penalties, so it stays unless given), and changes nothing without `--apply`. `admin user UID --mm N --clear-mmt` do the same by hand. Corrections the majority wrote to the log, rechecks that ran and a ban's token deletion are not undone (a banned user signs in again).

## 12. Bots: submission, validation, probation, recordings

### 12.1 Static validation (`rumble_core::jar`)

On the bytes of a jar, in this order; each failure is a message for the author:
1. Size ≤ `jar.maxBytes`; a zip with ≤ 5,000 entries, unpacked ≤ 20 MiB, no entry name with `..`, an absolute path or a backslash.
2. Exactly one robot `.properties` with `robot.classname` (classic's packager writes `<package path>/<ShortName>.properties`); `robot.version` present and valid (§4); a jar with no robot properties but a team file (`.team`) is refused for now ("teams are not open yet"); a robot's jar that also ships a team of it (`davidalves.Phoenix`) is a robot.
3. `robot.classname` is a valid bot id and `<classname with / >.class` is in the jar and parses as a class file (magic `CAFEBABE`, major version ≤ 69, Java 25; ADR 0033).
4. **Codesize:** the sum of `code_length` of every `Code` attribute of every method of every `.class` entry in the jar, as classic RoboRumble's codesize tool (`codesize.Codesize`) counts it. Weight class: nano `< 250`, micro `< 750`, mini `< 1500`, else mega. The parser reads the constant pool only to find attribute names (`Code`); it doesn't resolve anything else.
5. Metadata: `robot.author.name` (author, else the first package segment), `robot.description`, `robot.webpage`, `robot.java.source.included` ignored. `robot.llm` (`none`, `assisted` or `generated`, any case) and `robot.llm.model` (at most 80 characters, no control characters, only with `assisted`/`generated`) are the version's LLM declaration; a bad one fails a submission in step 2 (properties) with a message, while an import (§16.2) takes it as none rather than rejecting a classic jar.

The client runs the same validation before it uploads (import, and `rumble submit` later), so errors show before any upload.

### 12.2 Submission

`bots/upload-url` then a PUT, or a URL (`http`/`https`, fetched by the Lambda with a 10 s timeout and the size limit; redirects followed up to 3), then `bots/submit`: the Lambda validates, copies the jar to `jars/<sha256>.jar` (if not there), allocates a vid, and writes the version `REG V#<vid>` with `st: probation`, and the bot `M` item (created, or the new vid prepended to `vs`) in one transaction. A new bot belongs to the submitter (`uid`). **Limits** (config `submit.*`): at most 5 bots per user (`submit.maxBots`), 5 new versions per bot per day (`submit.versionsPerDay`), and a GitHub account younger than 30 days (`submit.minAccountDays`, from `created_at` at sign-in, stored on the user as `ghc`) gets 403 `forbidden` with a message to ask the owner, who can lift it (`admin/users/update` `{"trusted": true}`, attribute `tr`). Admins and imported bots are exempt. An existing bot can only get a new version from its owner (403 otherwise; unclaimed imported bots need a claim first, §16.4). The same version with the same jar: 200, nothing changes; with another jar: 409.

### 12.3 Probation, ranking, retiring

- A version in `probation` gets `probation.battles` battles, `kind: probation`, through the verification queue (`V#` items of `kind: probation`, created by the planner, each against an active bot sampled near the middle of the ranking), so only verifiers run them. They count normally when they succeed. The battles are spread over the version's divisions (a bot entered in 1v1 and melee is tested in both before it is ranked in both): `probation.battles` split evenly, the remainder going to the first divisions, so every division gets at least one when there are enough battles; each division's battles use opponents sampled from that division's ranking, with the division's number of robots. The counts `pb` and `pf` are summed over the divisions, so the pass or fail decision still comes after `probation.battles` in all. A division without enough opponents is skipped and retried with the next issue, when the earlier items may have expired.
- The planner tallies `robotFailed` for the version in the state file and copies the probation counts to `REG` (`pb`, `pf`). After `probation.battles`: if `pf/pb ≥ probation.failShare` → `failed` (shown on the owner's bots page with the clients' `detail` strings; the author can submit a fixed version); else → `active`, and the bot's previous active version → `retired` (`ret` = now), `cur` = the new vid. The previous version stays ranked until then, so a bot never drops out of the rankings while its new version is on probation.
- An active version whose last 20 battles failed at least `failShare` → `failed` with an alert (a jar that stopped working, a JVM change).
- **Only trusted reports count towards failure:** `robotFailed` battles from users below `rep.verifierMin` are logged but don't enter the failure tallies (probation battles only go to verifiers anyway), and deactivating an active version also needs failures reported by at least 3 distinct users. Otherwise one client could knock a strong bot out by reporting it failed. The log record of a `robotFailed` battle carries a `trusted` flag (flags bit1) set by the results Lambda.
- **Retire** (`bots/retire`): the bot's current version (also a delisted one, §16.5) and the bot → `retired`. **Takedown** (`admin/bots/remove`): `removed`, the jar and its recordings are deleted from S3 and CloudFront is invalidated; the bot disappears from the next published files.
- Imported bots skip probation (§16.3).
- **Delisted** (§16.5): an unclaimed imported bot that left the participants lists. Its version is neither planned nor ranked; a new version that passes probation (after a claim) replaces it as a previous active version would be.

### 12.4 Old versions' data

A retired version's pairings stay in the pairing state, frozen (owner, 2026-11-01): they are not planned (only active versions are) and not ranked (rankings use pairings between members only), but `publish` writes them as the version's **version file** (§15 step 5), so the site can compare an earlier version with the ranked one against the opponents both met. Its history stays in its bot file. The state grows by the retired versions' pairings (at most one per member each), a few MB a year at today's release rate. Its recordings are deleted by `cleanup` (S3 deletes are free), its slot items are deleted (1 WCU each). A **delisted** version (§16.5) is not dead: its pairings stay in the state, frozen (it is not planned, and rankings only use pairings between members), and its recordings, slot items and jar stay, so it is back as it was when it is listed again.

**Purge** (2026-11-01, #15): `POST admin/purge` takes the battles of some versions out of
the pairing state, so that they are fought again: for battles a change of the deterministic
rules (`DETERMINISTIC_RULES`, without an engine version change) would have ended
differently, e.g. new work prices. It stores a `purge` alert (`reference`: `<id> <until>
<vid>,...[ rec]`; a used id is refused, and `until`, the hour of the switch, must be over);
`cleanup` then works like a ban removal (§11.3). First it deletes the open verification items
with one of the versions (a correction after the purge would cancel a record twice). Then it
walks the log backwards from the hour the purge starts down to the oldest version's
registration (at most 400 days), writing for every counted record (any uid, not held, not a
failure) with one of the versions a correction (weight −1, uid `system`, sort
`<start>#purge.<id>.<source hour>.<n>`), except records a correction in a later hour already
cancelled. Starting at the purge rather than at `until` also catches records released
meanwhile and the few new-rules battles fought in between (they are fought again). With
`allRecordings` it then deletes every recording of the engine version: it saves the slot
groups of the tracks (`state/e<E>/purge-<id>-groups.json`), deletes the tracks (DeleteObjects,
1,000 a request) and invalidates `/rec/e<E>/*`, then deletes the slot items, paced, its
position saved as it goes (2026-11-01: 281,815 tracks in 37,845 groups, about two hours of
runs), and last publish's recordings cache. No recording can be shown to be what the robots
would do under the new rules (a track has no work or clock data), so all are filled again.
Resumable through `state/e<E>/cleanup.json` (`purges`, `purged`).

**A rules change, step by step:** release the client with the new rules; in one config
change set `minClient` to it and `rep.settleBefore` to now (every verification item queued
before is settled without fault: a verifier with the new rules can't judge a run of the old
ones); deploy the backend reporting the new rules; once that hour is over, purge the versions
the new rules change (`tools/difftest/corpus/rules-impact.py` finds them) with
`allRecordings`. Their pairings start from the battles since, and the planner refills them
first (coverage).

**A track format change, step by step** (track version 3, #116; ADR 0017). The battle hash
covers every round's track hash (§13.4), so a client that encodes another track version than
the others disagrees with them on every battle, as one with other rules would. Nothing else
changes: not `ENGINE_VERSION` (the battles are the same, so the rankings stay), not
`DETERMINISTIC_RULES` (the robot host's contract), not the API. The server never reads a
track, so it doesn't need to know the version: `minClient` keeps the old encoders out.

1. Release the client with the new version, on every channel.
2. Deploy the site: its decoder (`web/src/lib/replay`, from `crates/replay`) reads the new
   version and every old one. Do it before new clients upload many tracks: the old site
   can't play the new version. The deploy also publishes `/release.json`, which offers the
   release to installed clients.
3. At once, in one config change (`robocode-s rumble admin config get`, edit, `admin config
   set`): `minClient` = the new release, and `rep.settleBefore` = now + 3 h 10 min in Unix
   ms. Old clients then get 426 on every call (results, `recordings/done`), so their
   batches in flight are not counted and their slot claims expire and fill again (a track
   they PUT meanwhile is overwritten by the next claim). `settleBefore` settles without fault
   the items the old clients queued and, being in the future, also those of batches an old
   client ran and an updated one posts from its pending folder within the batch deadline
   (`batch.deadlineMinutes`, 180, plus the Lambdas' 5 minutes of cached config): those carry
   the old tracks' hashes. Verification is off for those hours.
4. Between steps 1 and 3 an updated volunteer can verify an old client's battle and be
   outvoted. Keep that window short (the owner's verifiers update at step 3), then look for
   `penalty` alerts since the release (`admin alerts`) and undo wrong ones with `admin
   repair UID --apply` (§11.5).
5. The stored recordings stay. They decode with the new decoder, their slots stay filled
   and their URLs and contents don't change, so no slot item is touched and nothing is
   invalidated. (Version 3: only the version 2 tracks of rounds in which a dead robot fired,
   2 of the corpus's 20,820 rounds, miss bullets after that turn, until their versions
   change.) If every recording must go anyway, `admin purge ... --all-recordings` deletes
   the tracks and slot items and invalidates `/rec/e<E>/*` as for the rules 3 switch, but
   it needs at least one version whose battles it purges: there is no recordings-only purge.

### 12.5 Recording slots (§12.7)

- **Eligibility** of a counted `ok` battle: the user's `rep ≥ rep.recorderMin` and not quarantined; and in 1v1 one of the two versions is in the plan's `top`, or the pair is in the plan's `slotPairs` (owner, 2026-10-24): for every bot X of the general 1v1 rumble, its 5 best pairings (highest score), 5 worst pairings (lowest score) and 5 problem bots (most negative KNN-PBI, only negative ones), pairs counted once whichever side picked them (`publish` computes them, §15). Once a matchup has slots it keeps them while both versions are current: existing slot items persist even when the pair drops out of the set. In melee, slots are per version: each contestant in `top`.
- **Slots:** 1v1: per pairing (lower vid, higher vid), `slots.perSide` (5) rounds won by the lower vid's bot (`a.0`..`a.4`) and 5 won by the other (`b.0`..`b.4`); melee: per version, 5 rounds it won (`w.*`) and 5 it didn't (`l.*`). A slot is filled by the first qualifying rounds played after the version pair (version) appears, never replaced while the versions are current.
- **Claiming (results post):** for each eligible battle, GetItem the slot item (cached per instance once `full`). For each open slot (absent, or `st: c` with `x < now`), take the next round of that side from this battle, in round order; claim all of this battle's picks in one UpdateItem with a condition on the slots' previous states. Each claim stores the round's track `sha256`, `size`, the battle's seed and round index, the batch id, and `x = now + 1 h`. The batch marker gets the slot ids (`ADD slots`).
- **Upload:** the response lists a presigned S3 PUT per claimed slot (1 hour), to `rec/e<E>/<division>/<key path>`, with `Content-Length` and `x-amz-checksum-sha256` (the reported track hash) **signed**: S3 refuses any other size or content. `recordings/done` checks the stored checksum with `HeadObject` and sets `st: f`; `full` when all 10 are filled.
- **Key paths** (readable by the M6 viewer from the published files: bot ids and the jar hashes in `BotVersion.sha256`): 1v1 `rec/e<E>/1v1/<idA>_<sha16A>/<idB>_<sha16B>/<a|b>-<i>.track` with A the bot whose id sorts first (and `a` = A won), melee `rec/e<E>/melee/<id>_<sha16>/<w|l>-<i>.track`; `sha16` is the first 16 hex digits of the version's jar hash. Objects get `Cache-Control: public, max-age=31536000, immutable` (signed into the PUT as well). The track header holds the engine version (ADR 0017); the seed, round and robot order are in the slot item and published by the recordings index (below).
- **Robot order (M6):** a claim stores the battle's robot order `v` (vids, server-randomized), so a viewer can name the track's tanks.
- **Recordings index (M6):** `publish` writes `data/v1/rec/<division>/<bot id>.json` for every bot with filled slots with an order, for its current version (`rumble-data.md`). There is no slot partition to query, so it lists `rec/e<E>/` once (1,000 keys a request), maps each object to its slot item and GetItems only the groups whose objects differ from `state/e<E>/rec-cache/<division>.json` (the filled slots read so far: filled slots don't change while their versions are current), at most what 5 min of the 10 RCU/s allowance reads per run. Files are put only if their MD5 differs from the ETag in one listing of `data/v1/rec/`; files of bots without recordings are deleted. `BotDetails.recordings` (`{"1v1": n, "melee": m}`, rounds of the current version) tells the site whether to fetch.
- **Size cap:** `slots.maxBytes` per track; the total stays bounded by construction: top-50 matchups as before, plus at most 15 extra matchups per bot (5 best, 5 worst, 5 problem), about 16.5k matchups at 1,100 bots, 10 tracks each, so about 0.6 GB more (about 3.6 KB a track), within design §12.7's budget; the slot items add 16.5k items of at most 2 KB.
- **Watch requests (deferred after M6, #113, not built yet):** a `W#` item; served like verification work to recorders; the round is uploaded to `rec/watch/<id>.track`, an LRU cache capped at 1 GB by `cleanup`. M4 defines the item only.

## 13. The client (`rumble-client`)

### 13.1 Start

1. Read the token (`rumble.json` or `ROBOCODES_RUMBLE_TOKEN`); none: "run `robocode-s rumble login`".
2. `GET info`. If `api` major isn't 1, or the release is below `minClient`, stop with the download link. If `engineVersion ≠ ENGINE_VERSION`, **refuse to run** and say which version the rumble ranks and which this build has. Check the robot host's deterministic rules (`runner::local::host_info`), as `robocode-s battle` does.
3. **Sandbox:** the rumble runs untrusted jars, so the client refuses `none` unless `--unsandboxed` is given (and the GUI asks); on macOS, which has no built-in sandbox (ADR 0019), that means Docker or `--unsandboxed`.
4. Post the batches left in `<data>/rumble/pending/` (§13.5) before asking for new work.

### 13.2 Running battles

- One `runner::pool::Pool` for the process, warm hosts `2 × slots`, mode deterministic, the chosen sandbox, `memory_mb` 512 (`--memory`).
- **Slots:** `--parallel N`, default `max(1, min(cores/2, RAM GiB/2))`; a 1v1 battle takes 1 slot, a melee battle 5. The client asks for `divisions` it has slots for.
- Each battle: an `Environment` like the CLI's with `jars` = the battle's cached jars only, **`fresh_data = true`** (robots' data files from earlier battles would make results differ between volunteers), `deterministic`, the batch's rules and seed, no recording file, no paint. `prepare_with` and `run_local_battle_with` as `crates/cli/src/battle.rs` does, on a thread per running battle. Robot names in the description are `"<id> <version>"`.
- The observer callback receives every `TurnSnapshot` (the embedded observer runs unpaced) and `RoundResult`; from them the client computes hashes (§13.4) and builds one `replay::Track` per round (§13.4), keeping the encoded tracks in memory until the batch's results are acknowledged.
- **Twice** (§11.3): the client asks for work with `twice=1`. A battle with `twice` runs a second time on the same thread and slot after an `ok` first run (`Runner::run_with`, `battle::with_repeat`); the second run's battle hash is `repeatHash`, its tracks are dropped (only the first run's can be uploaded), `durationMs` and the throughput measure cover both runs, and `Round{n, of}` counts the rounds of both (`of` = 2 × rounds). A second run that isn't `ok` makes the battle `notRun`, or `error` if it is the client's failure.
- A robot that can't be described (`prepare` fails naming it) is `robotFailed` `load`; a robot that disconnects (`RobotDisconnected`, or its process exited) is `robotFailed` `crash`; any other error is `error`. A `robotFailed` battle that ends while the client is stopping (a stop request or an abort) is `notRun` instead: the stop may be what ended the robot (#124).

### 13.3 The loop (`Contributor`)

```
loop:
  if no batch in hand or the current batch has < slots battles left to start:
      GET work (max = clamp(battles per 20 min measured, 4, maxBattles), divisions, slots)
      204 / 429 / 503 → wait Retry-After (+ up to 20% jitter); network error → backoff 5 s .. 5 min
  download missing jars (4 at a time) to the cache, check size and sha256; a mismatch is
      retried once, then the battles with that jar are reported robotFailed/load with "jar hash"
  start battles while slots are free
  when every battle of a batch is done (or 10 min before its deadline, the rest notRun):
      write pending/<batchId>.json and tracks, POST results (retry: 2 s, 4 s ... 5 min; up to the deadline)
      PUT the requested uploads (with exactly the given headers), POST recordings/done
      delete pending/<batchId>*
```

- At most two batches in flight (one running, one prefetched).
- Stop (Ctrl+C, GUI Stop): no new battles; running battles finish (a second Ctrl+C aborts them: their battles are `notRun`); post what is done. Robot hosts run in process groups of their own, so a terminal's Ctrl+C reaches only the client; on Linux they get `SIGKILL` when the client dies (`PR_SET_PDEATHSIG`). A service manager that signals the whole cgroup (systemd's default `KillMode=control-group`) still reaches the robots: use `KillMode=mixed` with `KillSignal=SIGINT`.
- 401 → stop and ask for a login; 403 → stop with the message; 409 `engine_mismatch` → stop, update needed; 409 `expired` → drop the batch.
- Events for the UI (`Event`): `Batch{division, battles}`, `BattleStarted{bots}`, `Round{n, of}`, `BattleDone{result summary}`, `Posted{accepted, rejected}`, `Uploaded{n}`, `Waiting{until, why}`, `Error{text}`.

### 13.4 Hashes and tracks

- **Round hash** = SHA-256 of `"rsr1"` ‖ `u32 LE round` ‖ for every `TurnSnapshot` of the round in order, `u64 LE server::recording::check(snapshot)` ‖ the prost encoding of the round's `RoundResult`. `check` already leaves out console output, paint, CPU times and debug properties, and which colours robots set (`Colors.set_parts`, which older robot hosts don't send); the colour values count.
- **Track:** the round as a `replay::Track` (ADR 0017) built from its snapshots: `rumble_client::track::from_snapshots(rules, snapshots) -> Track` (positions ×2, headings to 1/1024 turn, energy ×100, bullets from their first and last snapshot state, `engine_version` = `ENGINE_VERSION`), encoded with `replay::encode`; `track.sha256` = SHA-256 of the bytes. Deterministic (fdlibm), so every volunteer gets the same bytes.
- **Battle hash** = SHA-256 of `"rsb1"` ‖ `u32 LE engine` ‖ `i64 LE seed` ‖ per round (round hash ‖ track sha256) ‖ the prost encoding of each robot's final `Results` in robot order. It covers the track bytes, so clients that encode another track version disagree on every battle: a track format change is switched like a rules change (§12.4).
- Verification compares battle hashes; the per-round hashes let a mismatch report name the first round that differs (logged with the alert).

### 13.5 Local files

Under the data folder (`Environment::data`): `rumble/jars/<sha256>/<id>_<version>.jar` (the cache, like the agent's; least recently used removed above 2 GiB at start), `rumble/pending/<batchId>.json` and `<batchId>/<round>.track`, `rumble/log.txt` (last 1 MiB).

### 13.6 CLI

```
robocode-s rumble login [--server URL]           device flow; stores the token
robocode-s rumble logout                         revokes and removes the token
robocode-s rumble status                         who, tier, battles, server, engine compatibility
robocode-s rumble run [--parallel N] [--divisions 1v1,masked,melee] [--sandbox KIND] [--unsandboxed]
                      [--memory MB] [--batches N] [--json]
robocode-s rumble admin import (--division 1v1|melee) [--list URL|FILE] [--local DIR]
                      [--mirror TEMPLATE] [--dry-run] [--concurrency 4] [--report FILE]
robocode-s rumble admin user UID [--rep N] [--state new|quar|ban] [--admin true|false]
robocode-s rumble admin bot claim|remove ...      admin alerts      admin config get|set FILE
robocode-s rumble admin purge ID --until YYYYMMDDHH --versions FILE --reason TEXT [--apply]
```

`--server` defaults to `https://rumble.planethofstede.be` (`ROBOCODES_RUMBLE_SERVER`; the dev stage's `https://dev.rumble.planethofstede.be`). `run` prints one line per battle (`1v1 jk.mega.DrussGT 3.1.16 vs voidious.Diamond 1.8.28: 54.2% (41 s)`) and a line per post; `--json` prints the events as JSON lines.

### 13.7 GUI

A **Rumble** page in the shell's navigation: sign in (shows the device code with a Copy button and opens the browser; "Signed in as …" with Sign out), Contribute toggle, parallel battles slider, division checkboxes, sandbox (from the existing setting; `none` asks once), a list of running battles with round progress, totals (this session, all time, tier), and a log. It runs a `Contributor` on a thread and reads its events; stopping it is the loop's stop. Settings in `gui.json` (`rumble.parallel`, `rumble.divisions`). Contributing goes on while the user watches other pages; it stops when the window closes (after posting).

## 14. AWS infrastructure (CDK)

### 14.1 Stacks

| Stack | Region | Contents |
|---|---|---|
| `RobocodeS-Cert` | us-east-1 | unchanged |
| `RobocodeS-Site` | eu-west-1 | existing site, plus a `Rumble` construct (`infra/lib/rumble.ts`): tables, buckets, Lambdas, function URL, behaviors, schedules, alarms |
| `RobocodeS-Dev-Site` | eu-west-1 | the same `SiteStack` with `stage: 'dev'`: at `dev.rumble.planethofstede.be` with its own certificate stack `RobocodeS-Dev-Cert` (us-east-1), on-demand table, its own buckets, its own GitHub OAuth app, sample data kept |

The rumble lives in the site's stack because CloudFront's behaviors, the OAC grants (Lambda permission and bucket policy with the distribution's ARN) and the publisher's write access to the site bucket would otherwise make cross-stack cycles. `bin/robocode-s.ts` takes `-c stage=prod|dev` (default prod): prod deploys Cert and Site, dev deploys `RobocodeS-Dev-Site` only. `SiteStack` gets `stage`, and `domain`/`certificate` become optional.

### 14.2 Resources of the `Rumble` construct

- **Table** `rumble` / `rumble-dev` (§9.1): prod `billingMode PROVISIONED`, `readCapacity 25`, `writeCapacity 25`; dev `PAY_PER_REQUEST`; `timeToLiveAttribute: 'ttl'`; `RemovalPolicy.RETAIN` in prod.
- **Buckets** jars and state (§8): block public access, S3-managed encryption, `enforceSSL`; state bucket versioned, lifecycle rules (`uploads/` 1 day, noncurrent 7 days); the jars bucket with CORS off (uploads are signed PUTs from clients, not browsers; the browser upload of a jar for submission uses the state bucket's `uploads/` with CORS `PUT` from the site origin).
- **Lambda `api`**: `provided.al2023`, arm64, 256 MB, timeout 25 s, reserved concurrency 10, environment `STAGE`, `TABLE`, `JARS_BUCKET`, `STATE_BUCKET`, `SITE_ORIGIN`, `GITHUB_CLIENT_ID`, `SSM_PREFIX=/robocode-s/<stage>`; log group with 7 days' retention; `RUST_LOG=info`. Function URL `authType: AWS_IAM`, `invokeMode: BUFFERED`.
- **Lambda `batch`**: same runtime, 1,024 MB, timeout 900 s, reserved concurrency 1, 7 days' logs.
- **EventBridge Scheduler** schedules (`aws-cdk-lib/aws-scheduler`, with a role allowed `lambda:InvokeFunction`): `plan` `cron(12 * * * ? *)` with input `{"mode":"plan"}`; `publish` `cron(30 3,9,15,21 * * ? *)` UTC with `{"mode":"publish"}` (every 6 hours; owner, 2026-10-24); `cleanup` `cron(45 4 * * ? *)` with `{"mode":"cleanup"}`; `sync` `cron(15 5 * * ? *)` with `{"mode":"sync"}` (§16.5; after cleanup, picked up by the plan at 05:12). 24 × 31 + 93 ≈ 840 invocations a month. The batch Lambda may put `jars/*` (the sync's new jars) besides reading and deleting them.
- **CloudFront behaviors** added to the existing distribution: `api/*` → `FunctionUrlOrigin.withOriginAccessControl(url)` (§5.1; the origin request policy is a custom one with an allow-list of the headers the API reads plus `CloudFront-Viewer-Address`, because the managed `ALL_VIEWER_EXCEPT_HOST_HEADER` cannot be extended and forwarding `Host` breaks the function URL); `jars/*` and `rec/*` → `S3BucketOrigin.withOriginAccessControl(jarsBucket)`, `CACHING_OPTIMIZED`, no compression for `jars/*` (already zipped), compression for `rec/*` off too (range-coded). The origin access control for Lambda adds the resource policy for `cloudfront.amazonaws.com` with the distribution's `SourceArn`; it must allow both `lambda:InvokeFunctionUrl` and `lambda:InvokeFunction` (AWS requires both for function URLs since October 2025; check the generated policy).
- **IAM** (least privilege, generated by `grant*` where possible): `api`: table read/write (`GetItem`, `Query`, `PutItem`, `UpdateItem`, `DeleteItem`, `TransactWriteItems`, `BatchGetItem`); state bucket get/put on `state/config.json` (get), `state/*/plan.json.gz` (get), `state/deletions/*` (put), `uploads/*` (get, put for presigning, delete); jars bucket put on `jars/*` and `rec/*`, get/head on `rec/*`; `ssm:GetParameter` on `/robocode-s/<stage>/*` with `kms:Decrypt` through the AWS-managed `aws/ssm` key (condition `kms:ViaService ssm.eu-west-1.amazonaws.com`). `batch`: table Query/Get/Update/Put/Delete/BatchWrite; state bucket read/write; site bucket put/get on `data/*`; jars bucket delete on `rec/*` and `jars/*`; `cloudfront:CreateInvalidation` on the distribution.
- **Alarms:** metric filter `ALERT` on both log groups → alarm → SNS topic with the owner's e-mail (context `alertEmail`); alarm on `api` `Throttles` > 0 for 15 minutes; on the table's `WriteThrottleEvents` > 100 in 15 minutes.
- **Dev origin:** dev has its own domain (`devDomain` in `infra/cdk.json`), so `SITE_ORIGIN` and the state bucket's CORS origin are known before the deploy, as in prod. Its two DNS records are added by hand like prod's (`infra/README.md`).
- **Outputs:** function URL (for debugging only; it refuses unsigned calls), bucket names, table name.

### 14.3 Free-tier figures

- Lambda requests: about 2 per batch (work, results) plus 1 per batch with uploads. At 3 battles/s and 20-battle batches: 0.3/s, **780k a month**, under the 1M allowance; the client's 20-minute batches make real batches larger (1v1 at 4 slots: about 50), so typically a third of that. A budget action is not needed: the AWS free-tier usage alert (85%) is turned on by `account/setup.sh`.
- Lambda compute: `api` 256 MB × ~50 ms × 0.8M ≈ 10k GB-s; `plan` 1 GB × ~60 s × 744 ≈ 45k GB-s; `publish` 1 GB × ~300 s × 31 ≈ 9k GB-s. About 65k of the 400k GB-s.
- **Reserved concurrency needs the account's Lambda concurrency quota above 10.** New accounts often have 10, and reserved concurrency must leave 10 unreserved. Request 1,000 through Service Quotas (free) before the first deploy; `infra/README.md` says so.
- CloudFront: jars about 100–300 KB, cached; recordings cached; within 1 TB / 10M requests.
- S3 PUTs: daily data files (≈45k a month, `rumble-data.md`), plan and state hourly (≈2k), jars and recordings (§12.7's estimate). S3 GETs from the `api` Lambda's plan checks: conditional GETs once a minute per instance.

### 14.4 SCP

No change is needed: Lambda, DynamoDB, S3, CloudFront, EventBridge Scheduler, SSM, SNS, CloudWatch and KMS (the AWS-managed `aws/ssm` key) are all allowed in eu-west-1, and `PutProvisionedConcurrencyConfig` stays denied (reserved concurrency is `PutFunctionConcurrency`, which is free). `secretsmanager:CreateSecret` stays denied: the secrets are SSM SecureStrings.

### 14.5 SSM parameters (created by hand, once per stage)

`tools/rumble/secrets.sh <stage>` runs:
- `/robocode-s/<stage>/github-client-secret`: SecureString, the OAuth app's secret.
- `/robocode-s/<stage>/signing-key`: SecureString, lines `kid:64 hex` (32 random bytes), for batch tokens and OAuth state.

Standard tier, the AWS-managed key: free. CDK doesn't create them (CloudFormation can't create SecureStrings, and their values must stay out of templates); the Lambdas read them at cold start. The GitHub **client id** is CDK context (`githubClientId`, `githubClientIdDev`): not a secret. GitHub OAuth apps: one per stage, callback `https://rumble.planethofstede.be/api/v1/auth/callback` (dev: its CloudFront domain, known after the first deploy), device flow enabled.

### 14.6 Site changes

- `DeploySampleData` only in dev (context `sampleData`, default true for dev, false for prod), because its `prune` would delete the published files under `data/v1/`.
- `publish` writes `data/v1/...` with `Cache-Control: public, max-age=3600, s-maxage=90000` and then invalidates `/data/v1/*` (one path; 1,000 free a month).

## 15. Rankings (`batch publish`, every 6 hours)

1. Run `plan` first (same invocation), so the state is current to the hour.
2. Read `pairings.bin` of each division, `REG`, the bots' `M` items (Query per bot: about 1,500 × 0.5 RCU spread over the run at 10 RCU/s, ~75 s) and the claimed bots' users (country).
3. Per rumble (division × weight class; members: active versions with the division whose class is at or below the rumble's; probation versions are not members): restrict pairings to members, then compute (`rumble_core::metrics`):
   - **APS** mean of pairing scores over the bot's pairings with n > 0; **PWIN** share of those pairings with score > 50 (= 50 counts half), ×100; **survival** mean pairing survival.
   - **ANPP:** for each opponent O, `normalized(X,O) = 100 · (m_XO − min_Y m_YO) / (max_Y m_YO − min_Y m_YO)` over the members Y with a pairing against O (50 if max = min); ANPP is its mean.
   - **Vote:** each bot O gives one vote to the opponent X with the highest `m_XO` (ties share it); `vote_X = 100 · votes_X / members`.
   - **Glicko-2** (Glickman 2012, τ = 0.5, ε = 1e-6): every bot starts at r 1500, RD 350, σ 0.06; 20 rating periods over the same games, each period one game per pairing with outcome `m/100`, each using the previous period's ratings; the 20th period's r and RD are published. Deterministic and converging to the paired-comparison fit. (*Refinable with the research, §10.7.*)
   - **KNN-PBI** per pairing, as in `types.ts`: `m_XO` minus the mean of `m_YO` over the k = ⌈√members / 2⌉ bots on either side of X in APS order that have a pairing with O.
   - `rank` by APS (ties: more battles first, then bot id); `pairings` = pairings with n > 0; `battles` = Σ n of its pairings (1v1) or the battles it took part in (melee, counted by the planner per version).
   - `rankWeekAgo` from `state/e<E>/snapshots/<rumble>/<date − 7>.json` (null if absent).
4. Write the files of `rumble-data.md` exactly as `types.ts` (the Rust types in `rumble_core::data` mirror it; a test round-trips `web/src/lib/rumble/fixtures` output through them): `rumbles.json`, `rankings/<rumble>.json`, `bots/<id>.json`. `RumbleSummary.battles` from the state's battle count, `rounds` and `battlefield` from the configuration, `engineVersion` = E. Then the slot pairs of §12.5 from the general 1v1 rumble's metrics, written to `state/e<E>/1v1/slot-pairs.json` for `plan`.
5. **Bot files and history:** for each bot, read its current `bots/<id>.json` (if any) for `history`, append today's point per rumble (`version`, `rank`, `aps`, `glicko`; a later run on the same day replaces that day's point, so history stays one point a day), thin it (keep every point of the last 365 days; before that only days whose day number since 1970-01-01 is divisible by 7), and write it **only if the bytes changed** (compare the MD5 with the object's ETag). Unchanged files are not written. Bots not ranked today keep their file (with versions updated) and get no point; so does a delisted bot (§16.5), whose file keeps its last numbers. **Version files** (2026-11-01, additive): for each retired version of a bot ranked today, per rumble the bot is in, its pairings against the rumble's other members, keyed by bot id (the member's ranked version where the retired version met it, else the opponent's version it fought most, ties the newer), at `data/v1/versions/<id>/<sha16>.json` (`VersionDetails` in `types.ts`, `rumble_core::publish::version_details`); `BotVersion.shared` in the bot file counts, per rumble, the opponents both it and the ranked version have battles against, and the bot page links a version to the comparison only where that is above 0. Written with the bot's file, only if changed (one ListObjectsV2 of the prefix gives the ETags); a processed bot's files it no longer has, and the files of removed or unknown bots, are deleted. Since 2026-10-26 (additive): `BotDetails.state` (`active`, `retired` or `delisted`), `BotVersion.releasedAt` (`rd`, where known), delisted versions shown like retired ones, and the versions sorted current first, then by release date (else registration), newest first.
6. **Archive** (owner, 2026-10-24): `data/v1/archive.json` (new in v1, additive; `Archive` in `types.ts`, built by `rumble_core::archive` from the `REG` items already read, written by the batch Lambda's `archive` module): `{schema, generatedAt, bots: [{id, author, versions: [{version, sha256, size, state, added, released?}]}]}`, bots sorted by id, versions newest first (by vid), `state` one of `active`, `probation`, `retired`, `failed`, `delisted` (§16.5), `released` the release date (`YYYY-MM-DD`, additive, absent where unknown). Removed versions (§12.3 takedown) and removed bots are omitted, so a takedown disappears from the archive at the next run. About 100 bytes a version: 1,500 bots × a few versions is a few hundred KB, one file. `BotDetails.versions` also gets `size`, so bot pages link every version they show.
7. **Contributors** (owner, 2026-10-24: public, opt-out): `data/v1/contributors.json` (new in v1, additive; `Contributors` in `types.ts`): `{generatedAt, engineVersion, contributors: [{login, country, battles, battlesWeek, tier, since}]}`, sorted by battles (the user's counter: a counted battle adds its division's weight, 1 for 1v1 and 5 for melee, which takes about five times the CPU; owner, 2026-11-01; log items keep the real battle count), users with `battles > 0` that haven't hidden themselves (user attribute `hid`, set with `POST me` `{"hidden": true}`) and aren't banned. `since` is `fp`, the first counted battles, else `cr` (the sign-in may be weeks earlier). `battlesWeek` from the user's counter snapshot 7 days ago (`state/e<E>/snapshots/users/<date>.json`). **Listing users without a GSI:** `plan` adds every uid of the log items it folds to `state/users.json`; `publish` GetItems those users (0.5 RCU each, paced at 10 RCU/s), so the cost is one read per contributor per run instead of a table scan. Banned users are found by the `ban` alert the ban writes (`ALERT` partition), which `cleanup` reads.
8. Write today's snapshot `state/e<E>/snapshots/<rumble>/<date>.json` (`{id: [rank, aps, glicko, version]}`; one per day, the day's last run wins), delete snapshots older than 14 days, invalidate `/data/v1/*`.

9. **Recordings index** (M6, §12.5): after the rankings and before the bot files: `data/v1/rec/<division>/<bot id>.json`, and the `recordings` counts of the bot files. A failure is logged and leaves the bot files' counts as they were.

At 1,500 bots the run takes a few minutes: about 1,500 GETs and up to 1,500 PUTs, 32 at a time. The index adds, at full fill (about 70k slot items, 700k tracks), 700 LIST requests and about 1,500 index files (first run: 1,500 PUTs; later runs only the files of bots with new tracks).

`cleanup` (daily 04:45): delete slot items and recordings of versions retired, failed or removed (not delisted ones, §16.5; a version the sync makes active again is forgotten by `cleanup.json`, so it is cleaned again when it retires); run ban removals (§11.3); trim the watch cache (deferred after M6, #113).

### 15.1 Style maps (`batch map`, daily at 03:55; ADR 0029)

After the first publish of the day, clear of the plan at :12 (the batch function runs one invocation at a time). Per rumble of 1v1 and melee, also `-ai` and `-human`: members are the bots of the published `data/v1/rankings/<rumble>.json` (their ranked vids from `REG`, one Query); their pairings come from the division's `pairings.bin` as the last plan left it. `rumble_core::map::compute` fits strengths and 8 intransitive planes, places the bots with at least a quarter of the pairings by t-SNE of their style distances, starting from `state/e<E>/map/<rumble>.json` (the previous model and layout, by bot id; bots stuck away from a tight group of their nearest bots float, ADR 0029 amendment), and returns the file and the new state. Writes `data/v1/map/<rumble>.json` (`DATA_CACHE`) and the state; a rumble without a map loses its file; then one invalidation of `/data/v1/map/*`. A run past the time budget leaves the remaining rumbles for the next day (`deferred` in the report).

## 16. Seeding import

### 16.1 Sources

`robocode-s rumble admin import --division 1v1|melee`, run by the owner, as admin:
- **Lists:** `https://robowiki.net/w/index.php?title=RoboRumble/Participants&action=raw` (1v1) and `...title=RoboRumble/Participants/Melee&action=raw` (melee), or `--list` (URL or file). Lines between `<pre>` and `</pre>`; each `<id> <version>,<url>`; blank lines and lines starting with `#` skipped; duplicates reported. The weight-class rumbles have no lists of their own: classes come from codesize.
- **Jars,** for each entry, the first that yields a valid jar whose properties match the entry's id and version: (1) `--local DIR`, a file `<id>_<version>.jar` (the owner's RoboRumble corpus of difftest); (2) the list's URL; (3) `--mirror`, default `https://robocode-archive.strangeautomata.com/robots/{id}_{version}.jar` (the archive the classic rumble clients fall back on). Downloads: `--concurrency` (4) at a time, 30 s timeout, 2 retries, redirects followed, `http` allowed (many RoboWiki links are), 5 MiB limit.

### 16.2 Per entry

1. Validate locally (§12.1, the same code). 2. Ask `POST admin/jars/upload-url` (`{"sha256", "size"}`; the answer is `{"exists": true}` when `jars/<sha>.jar` is already there) and PUT the jar. 3. `POST admin/bots/import`:

```json
{"bot": "jk.mega.DrussGT", "version": "3.1.16", "sha256": "...", "division": "1v1",
 "author": "Julian Kent", "sourceUrl": "http://...", "source": "list" | "mirror" | "local"}
```

→ `{"vid": 812, "result": "created" | "exists" | "divisionAdded" | "updated"}` or 409 `conflict` (that version is registered with another jar). Optional `released` and `historic` (§16.6); `updated`: only the release date changed. A removed bot is 403. The server validates the jar again from S3 (it never trusts the client), registers the version **active** (no probation) with the bot's `src: import`, and adds the division to an existing bot's set (a bot in both lists is one bot with both divisions).

### 16.3 Idempotency and report

- Rerunning the import is safe: existing versions with the same jar are `exists`, nothing is uploaded twice (`exists` from the upload-url call).
- A newer version of a bot already imported (the lists change) is registered as the new active version and the old one retired.
- `--dry-run` downloads and validates only. The report (`--report`, default `import-<division>-<date>.json`) lists per entry `{id, version, result, source, sha256, codesize, weightClass, error}`, `error` one of `download (<status or reason>)`, `invalid (<validation message>)`, `mismatch (properties say <id> <version>)`, `conflict`; the command prints counts per result and the failures.
- Imported bots are attributed to the properties' author and claimable (§16.4); the import is announced on RoboWiki (§12.5).

### 16.4 Claiming

An author asks through a GitHub issue (template "Claim my bot") or the site; the owner checks and runs `robocode-s rumble admin bot claim <id> <github login>`, which sets the bot's `uid`. Automatic proof (a token in the jar, RoboWiki edits) is not built.

### 16.5 Daily sync with the participants lists (owner, 2026-10-26)

The rumble follows the RoboWiki participants lists, as LiteRumble does, for the bots it **manages**: the unclaimed imported ones (`src: import`, no `uid`, not `removed`). Claimed and submitted bots belong to their owners and are never touched (a listed one is reported as skipped); removed bots stay down. The `batch` Lambda's `sync` mode (`{"mode":"sync"}`, daily at 05:15 UTC; the plan at 05:12 the next hour picks the changes up) does it, with the pure logic in `rumble_core::sync` and the list parsing shared with the importer (`rumble_core::participants`).

- **Lists:** both pages (`sync.lists`, `action=raw`, 10 s timeout, the Lambda's User-Agent), parsed exactly as §16.1. A bot listed twice in one list takes its last line's version. A list that fails to load, has fewer than `sync.minEntries` (100) entries, or fewer than `sync.minListShare` (90%) of the entries of the last trusted list (`state/sync.json`) is **not trusted**: nothing changes in its division, and the run logs `ALERT sync <division> list not used: ...`.
- **A version's divisions are the lists it is on.** Per managed bot and trusted list:
  - a listed version the rumble doesn't have is fetched (`sync.mirror`, then the entry's URL; 5 MiB, 3 redirects, public addresses only, 250 ms between downloads, at most `sync.maxImportsPerRun` (200) per run and within the time budget; the rest the next day), validated as an import (§12.1, `robot.version` from the list if the jar has none, id and version must match), put in `jars/` if missing, and registered **active** with that list's division(s), `rd` = now (the time the rumble first saw it; ≤ 1 day late) and `url` = where it came from. The bot's other versions that are listed nowhere are **retired** (`ret` = now). A bot the rumble doesn't know at all is created this way (unclaimed, `src: import`).
  - a listed version that is **delisted** becomes active again (no new vid) with its frozen pairings; a listed version that is **retired** becomes active again (no new vid) with its frozen pairings (until 2026-11-01: from scratch, its pairings were dropped); `cleanup` is told to look at it again.
  - an active version that left a list loses that division (its pairings in that division stay frozen: not planned, not ranked, since both filter on `dv`); one that joins a list gains it.
  - a bot on no trusted list any more: its active version and the bot become **`delisted`**, `cur` still pointing to it.
  - Different versions on the two lists (39 bots in October 2026): each version is active in its own list's division (the planner and the rankings already take the active versions with the division); `cur` is the 1v1 list's version, else the melee list's.
- **Delisted** (version and bot `st`): out of the plan and the rankings, but not dead (§12.4): its pairings stay in the pairing state (`batch::dropped_versions` leaves it out), its recordings, slot items, jar, bot file (with its last rumble numbers, `BotDetails.state: "delisted"`) and archive entry stay. Probation and `bots/submit` treat a delisted current version like an active one: a claimed bot that was delisted before its claim gets a new version through probation, which then retires the delisted one; `bots/retire` retires it.
- **Safety.** A listed version whose jar can't be fetched or validated (or is left for the next day) never costs the bot its current version: the bot's active versions keep that division, and a bot whose replacement is missing is neither retired nor delisted. The failure is kept in `state/sync.json` (`{lastRun, divisions: {"1v1": {entries, at}}, failures: {"<id> <version>": {first, last, error, alerted}}}`, times in unix seconds) and logged; when one is 7 days old the run logs `ALERT sync <id> <version> could not be fetched for 7 days: ...` once. A listed version in `REG` as `probation` or `failed` is not touched (skipped). More delistings in one run than `sync.maxDelistPerRun` (50): none are made (`ALERT sync ...`), the rest of the sync goes on.
- **Writes:** per bot, the new versions first (each with the bot in the §12.2 transaction, conditional on `vs`), then the existing versions (each conditional on the state the plan saw), then the bot's `dv`, `st` and `cur`. A bot changed since it was read (claimed, taken down, a registration) is left for the next run. The batch Lambda is the only writer of the state files (reserved concurrency 1).
- **Report** (the invocation's result, logged): the lists (entries, trusted, error), versions wanted, fetched, failed and deferred, the counts imported, new bots, relisted, reactivated, retired, delisted, divisions added and removed, conflicts, the skipped bots (`claimed`, `submitted`, `removed`, or a version on probation or failed), whether the delisting guard held, and the log lines.
- `sync.enabled: false` turns it off.

### 16.6 Historic versions and release dates (owner, 2026-10-26)

The versions of the archives (strangeautomata's mirror and the archive.org dump of the RoboWiki era) are registered as **retired** versions of the bots the rumble has, each with a best-guess release date, and the versions it has get their dates; the bot pages then list a bot's whole history, sorted by release date (§15 step 5).

- **API:** `admin/bots/import` (§16.2) takes `released` (ms since the epoch), `historic` (bool) and, with `historic`, `retired` (ms: when the version left the rumble). `historic`: the bot must exist (404 `not_found`, checked before the jar is published) and not be removed (403); a new version is registered `retired` with `ret` = `retired`, else its release date, else now, `cr` = its release date (it entered the rumble then; it doesn't show as added today), the request's division, appended to `vs` (behind the bot's other versions); `cur`, the bot's state and divisions and its other versions stay as they are. An existing version with the same jar gets `rd` = `released` and, if it is retired, `cr` = `released` and `ret` = `retired` where they differ (`updated`), else `exists`; no division is added. `dateOnly` (bool, with `released`): set `rd` of the registered version of that name whatever its jar (no jar is read; 404 without such a version): a listed version whose archive jar is another build. Without `historic`, `released` is set on a new version and updated on an existing one (`updated`, or `divisionAdded` if the division was new too). Any import of a removed bot is now 403.
- **Client:** `robocode-s rumble admin import --history <versions.json> [--dry-run] [--concurrency N] [--report FILE]` (`rumble_client::history`). The dataset (made by a separate job, e.g. `/mnt/g/robocodes-archive/dataset/versions.json`) is `{"versions": [{"id", "version", "author", "sha256", "size", "files": [paths], "wiki": {...} | null, "releaseDate": RFC 3339 | null, "dateSource", "confidence", "flags": []}]}`; the client is tolerant: it needs `id`, `version`, `sha256`, `files[0]` (absolute, or relative to the dataset's folder or its parent) and a `releaseDate` (RFC 3339 or `YYYY-MM-DD`), and takes the division from `division`, else `wiki.pages` (a melee participants page and no 1v1 one: melee), else the bot's other entries (all melee-only: melee), else 1v1. Entries without those are listed as unusable. Per entry: read the jar, check that its SHA-256 is the dataset's, validate it (§12.1, id and version must match, `robot.version` from the dataset if the jar has none), upload it unless the server has it, then import it: a version on today's participants lists (both are read first) is the bot's listed current version and only gets its date (`dateOnly`, no upload); every other version is `historic`, with `retired` = the first revision of the 1v1 or melee participants page that no longer lists it (`wiki.removedAt`), else its last listing (`wiki.lastListed`), else the release of the bot's next version in the dataset (never before its own release). Results per entry: `created`, `exists`, `updated`, `divisionAdded`, `valid` (dry run), `noBot` (404: a bot the rumble doesn't have) or `failed` (`read`, `invalid`, `mismatch`, `sha256`, `upload`, `conflict`, `api`). Paced like the import (10 calls a second); the report (default `history-<date>.json`) lists the rows and the unusable entries.

### 16.7 Country flags (owner, 2026-10-27)

LiteRumble shows each bot with its author's flag, from the RoboWiki page `RoboRumble/Country_Flags`: a `<pre>` list of `<package>,<code>` lines, one "main" package per author, codes ISO 3166-1 alpha-3 plus `WIKI` (wiki bots, the United Nations flag), `MAN` (anarcho-capitalist) and `BLANK` (no flag). The rumble does the same (`rumble_core::flags`):

- **Sync:** the daily `sync` (§16.5) reads the page first (`sync.flags`, `action=raw`, 1 MiB) and writes `state/flags.json`, `{"packages": {"<package>": "<flag>"}, "at": <unix s>}`, with the codes as the site's flags: alpha-2 in lower case, `un` for `WIKI`, `ancap` for `MAN`; `BLANK` and unknown codes are left out (unknown lines are logged). A page that fails to load, lists no flags, or fewer than `sync.minListShare` of the last read's keeps the old file (`ALERT sync flags not used: ...`); the lists are synced either way.
- **Publish:** a bot's `country` (ranking rows, `BotDetails.author`) is the country its owner chose (`POST me`), else the flag of its id's first segment (`jk` for `jk.mega.DrussGT`), matched exactly as LiteRumble does; else null. A missing or unreadable `state/flags.json` only leaves the wiki flags out. Contributors keep their own country only. The account page offers the flags that are no country after the countries ("Other flags": `eu`, and the two wiki flags `un` and `ancap`, so a claimed bot can keep one).
- **Site:** `Flag.svelte` draws flag-icons' flags (`un` included) and `ancap` from its own SVG (black over yellow, as LiteRumble's).

## 17. Website changes (M4)

- `web/src/lib/api.ts`: the one fetch wrapper (adds `x-amz-content-sha256`, JSON, error mapping).
- `/download`: a chooser for Windows, Linux, macOS and Build from source, each its own page (`/download/<os>`, `/download/source`) with that system's installers (GitHub release links, the apt/dnf instructions of §6.9). How to start contributing (`robocode-s rumble login`, `run`, the GUI's Rumble page) is the docs page `/docs/rumble/contributing`.
- `/account`: sign in/out, profile (country, "hide me from the contributors list"), tier and counters, tokens (revoke).
- Bot pages: every version (current and retired) has a download link `<a href="/jars/<sha256>.jar" download="<id>_<version>.jar">`, same origin (§8), with its size and dates. There is no `/archive` page (owner, 2026-10-24); `archive.json` stays in the data for a later listing. Taken-down bots and versions are in neither. No classic-style URLs and no bulk zip.
- `/contributors`: the public leaderboard from `contributors.json`. `/submit` and `/account/bots`: submit by upload or URL, see versions and their states, retire.
- Docs: `docs/rumble` gets the contributor guide (status note removed, the replays note kept for M6); `docs/robot-development` links to submission.

## 18. Implementation plan

Packages are sized for one agent each. "Small" marks those mechanical enough for a smaller model. Every package runs `cargo fmt`, `cargo clippy --workspace -- -D warnings` and the tests it touches (no CI; `rumble/lambda` packages also its own manifest).

| # | Package | Depends on | Acceptance |
|---|---|---|---|
| P1 | **core: skeleton, config, API types, batch tokens** (`crates/rumble-core`: `config`, `api`, `token`, `ids`) | - | Serde round-trips of every §5 example; tokens: sign/verify, tamper, expiry, key rotation; config defaults match §3; overrides merge. *Small.* |
| P2 | **core: jar validation, properties, codesize** (`jar`, `codesize`) | P1 | Codesize equals classic's for the 27 sample robots and 20 corpus robots (reference numbers from classic's `codesize` tool, run once and checked in); validation messages for 10 broken jars (fixtures built in the test). *Small.* |
| P3 | **core: records, pairing state, folding** (`record`, `state`) | P1 | Encode/decode; folding 1v1 and melee records (45 pairs), negative weights, `pairings.bin` round trip; §6.2 definitions on hand-computed cases. |
| P4 | **core: metrics and data files** (`metrics`, `data`) | P3 | APS, PWIN, survival, ANPP, Vote, PBI and Glicko-2 on small hand-checked matrices; weight-class membership; JSON matches `types.ts` (fixtures from `web/src/lib/rumble/fixtures.ts` deserialize and re-serialize identically); history thinning. |
| P5 | **core: planner** (`plan`) | P3, P4 | §10.3 priorities; quotas sum to H; unfought pairings first; close pairings preferred; melee anchors and partners; the alias sampler's frequencies within 2% of quotas over 1e6 draws; 605k pairings planned in < 2 s (release build). |
| P6 | **core: store, results, reputation** (`store` trait + `MemStore`, `results`, `verify`, `slots`, `auth` logic) | P1, P3 | The §11 state machine (match, mismatch, tie-break, all differ, quarantine, release, ban, recheck) and §12.5 claiming on `MemStore`; result validation cases of §5.4; idempotent repost. |
| P7 | **lambda: api** (`rumble/lambda`, DynamoDB/S3/SSM/GitHub impls, router, all §5 routes) | P6 | Unit tests on the router with `MemStore`; an integration test against DynamoDB Local (`docker run amazon/dynamodb-local`) and a local S3 stand-in (minio) for work → results → slots → done; GitHub calls behind a trait with a fake. Build script produces `bootstrap` for arm64. |
| P8 | **lambda: batch** (`plan`, `publish`, `cleanup`) | P5, P7 | Against DynamoDB Local + minio: fold → plan → publish of a synthetic 50-bot rumble; files validate against `types.ts` (a `node` check script in `web/`); rerun after a simulated crash folds nothing twice. |
| P9 | **infra: Rumble construct and dev stage** | P7, P8 (assets) | `pnpm test` with CDK assertions: table capacity per stage, no GSIs, behaviors, OAC, Lambda permissions (both actions), reserved concurrency, schedules, log retention, IAM scopes; `pnpm typecheck`; `cdk synth` for both stages. `tools/rumble/secrets.sh`, README. |
| P10 | **client: HTTP, auth, jar cache** (`rumble-client`: `http`, `login`, `jars`, token file) | P1 | Against a local fake server (`tiny_http`-style, in tests): body hash header present on every POST, device flow polling incl. `slow_down`, 429/503 Retry-After, cache verification and LRU. *Small.* |
| P11 | **client: battle execution, hashes, tracks** (`battle`, `track`) | P10 | Two runs of the same seeded sample battle (`sample.Walls` vs `sample.Crazy`, 3 rounds) give identical battle hashes; different seeds differ; every turn's snapshot is seen (count = turns); `track::from_snapshots` output decodes and its frames match the snapshots within the quantization. |
| P12 | **client: contributor loop and pending batches** | P10, P11 | Against the fake server: a batch of 3 battles runs, posts, uploads the requested tracks with the exact headers, confirms; kill and restart re-posts the pending batch; stop finishes running battles and reports `notRun`; engine mismatch refuses. |
| P13 | **CLI: `rumble` commands** (login, logout, status, run, admin user/bot/alerts/config) | P12 | Option parsing tests like `battle.rs`'s; `--help` texts; `run --batches 1` against the fake server. *Small.* |
| P14 | **Importer** (`rumble-client::import`, `rumble admin import`) | P2, P10, P7 | Parses a saved copy of both participant pages; source order local → URL → mirror; report format; `--dry-run` on the difftest corpus folder validates all of it. |
| P15 | **GUI: Rumble page** | P12 | Sign-in flow with a fake server; start/stop; events shown; settings persisted. Owner hand-tests. |
| P16 | **Web: api wrapper, account, submit, download, docs** | P7 | `pnpm check`, unit tests for the wrapper (hash header), pages render against a mocked API; docs updated (§17). |
| P17 | **Dev deployment and end-to-end** | P9, P13, P14 | Deploy dev; GitHub app for dev; import 20 bots; two machines run `rumble run` for an hour; plan and publish run; the site shows the rankings; a forced mismatch (a client patched to flip a hash) is quarantined after the tie-break; uploads land in `rec/`. Notes go into `infra/README.md`. |
| P18 | **Prod: deploy, full import, docs** | P17, owner | Lambda quota raised, secrets set, prod deploy, `admin import` for 1v1 and melee with the report reviewed by the owner, design §12 updated (§12.3 work allocation, §12.6 data model, §15 layout) and #23 closed. |

Parallel tracks: P1 first; then P2, P3, P10 in parallel; P4/P5/P6 after P3; P7 after P6; P11 after P10; P8 after P5+P7; P9 after P7/P8; P12–P15 after P11; P16 any time after P7.

## 19. Decisions taken in this spec (for review)

1. **Pairing statistics live in an S3 state file, folded hourly from a DynamoDB result log**, instead of DynamoDB pairing items and per-bot sums updated by delta (design §12.6). A melee battle costs one record instead of 45 pairing writes, the daily run needs no table scan, and the log is the per-user log of §12.4. Rankings data stays daily; planning data is up to an hour old.
2. **Assignments are signed batch tokens, not rows.** One post per batch, made idempotent by a batch marker; the token carries seeds, bots and deadline.
3. **One table, no GSIs**, 25/25 provisioned in prod. Checked 2026-10-24: the Organization's other project uses on-demand tables only, so the provisioned 25/25 is all the rumble's.
4. **Crates:** `crates/rumble-core` and `crates/rumble-client` in the root workspace; `rumble/lambda` a separate workspace (AWS SDK compile times stay out of `cargo clippy --workspace`), built with cargo-zigbuild for `aarch64-unknown-linux-gnu.2.34`.
5. **Our token travels in `X-Rumble-Token`** (OAC owns `Authorization`); every POST carries `x-amz-content-sha256`, computed by the client and by the site's fetch wrapper.
6. **Device-flow tokens are checked with GitHub's application token API** (proves they were issued to our app) and then deleted; the server never keeps a GitHub token.
7. **Work allocation without a cap** (§10): hourly water-filled quotas over all pairings from LiteRumble-style variance reduction, a ×10 closeness factor and a rank-contest factor; verification, probation and watch work first. Supersedes #23's threshold.
8. **Melee pairings by classic's split:** each of the 45 pairs scored by the two bots' total scores in the battle; survival as the share of the two bots' wins (both divisions).
9. **Robots start with no data files** in rumble battles (`fresh_data`; owner, 2026-10-24): needed for verification to compare equal runs. Classic rumble robots keep data between battles; ours don't. Data shipped inside the jar still counts. Server-held per-bot data snapshots (promoted from verified battles) are a possible follow-up; the work item reserves `data` for them.
10. **The rumble client refuses to run unsandboxed** without `--unsandboxed` (owner, 2026-10-24); on macOS this means Docker, or that explicit opt-in (the GUI asks once, with a warning).
11. **A new version replaces the old one only after probation**, so bots don't vanish from the rankings meanwhile. **Imported bots skip probation.**
12. **Codesize** is classic's tool's: the sum of all methods' `Code` lengths in every class of the jar.
13. **Recording keys use bot ids and the first 16 hex digits of the jar hash**, so the M6 viewer finds them from published data; melee slots are per version (5 won, 5 not won).
14. **Glicko-2** is computed from scratch daily: 20 rating periods over the pairing matrix (one game per pairing, outcome = score/100).
15. **Configuration** is code defaults plus `state/config.json` overrides (admin command); secrets are hand-made SSM SecureStrings; the rumble's resources are a construct in the site stack (avoids cross-stack cycles); dev is a second copy of that stack at `dev.rumble.planethofstede.be`.
16. **Bot claims are approved by the owner** (admin command after a GitHub issue).
17. **Session cookie** `__Host-rs_session`, 30 days, renewed in the last 7; upload tokens don't expire; revocations take up to 5 minutes (per-instance cache).
18. **Verified runs don't count twice**; a wrong counted result is corrected by a −1/+1 pair of records.

19. **Rankings every 6 hours** (owner, 2026-10-24) instead of daily; history and snapshots keep one point a day.
20. **Contributors are public, opt-out** (owner): `contributors.json`, a `/contributors` page, a hide switch on the account page.
21. **Launch:** a dev-stage trial first (the owner, maybe a few RoboWiki regulars), then prod opens to everyone after the full import and a stable day. The M4 release (0.2.0) goes to every channel of design §6.9: GitHub release and download page, apt/dnf, winget, Homebrew.
22. **LiteRumble sync and version history** (owner, 2026-10-26): the RoboWiki participants lists are the source of truth for the unclaimed imported bots (§16.5): a daily `sync` imports new versions, moves divisions, and **delists** bots that left both lists (a new state: out of the plan and rankings, pairings frozen, files and jars kept, active again with the same pairings when the same version is listed again); claimed, submitted and removed bots are never touched; a failed list or a missing replacement changes nothing. Versions get a release date (`rd`); the archives' versions are registered as retired versions of the bots the rumble has (§16.6).

Open questions for the owner:
- Q2: the GitHub OAuth app owner (personal account or an organization) and the admin GitHub id(s).
- Q5: the RoboWiki announcement text. (Q3, Q4 and the archive as a mirror were answered 2026-10-24: fresh data, Docker or `--unsandboxed` on macOS, the archive as the last fallback.)
