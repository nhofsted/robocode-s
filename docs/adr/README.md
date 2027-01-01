# Architecture decision records

| # | Decision |
|---|---|
| [0001](0001-record-architecture-decisions.md) | Record architecture decisions |
| [0002](0002-out-of-process-robots.md) | Robots run out of process |
| [0003](0003-bit-exact-classic-compatibility.md) | Bit-exact compatibility with classic Robocode, against StrictMath |
| [0004](0004-protobuf-protocol.md) | Protocol Buffers with length-delimited framing |
| [0005](0005-deterministic-mode.md) | Optional deterministic mode |
| [0006](0006-cpu-time-budgets.md) | Time budgets measured in robot CPU time |
| [0007](0007-own-rumble-on-aws-free-tier.md) | Own distributed rumble on the AWS free tier |
| [0008](0008-licensing.md) | EPL-2.0 license; classic samples bundled under EPL-2.0 |
| [0009](0009-per-robot-random-streams.md) | Per-robot random streams via a Java agent |
| [0010](0010-per-robot-utils-random.md) | `Utils.getRandom()` returns a per-robot generator |
| [0011](0011-independent-geometry.md) | Independent implementation of the JDK geometry, verified against the JDK |
| [0012](0012-classic-robot-side.md) | Java robots run on classic Robocode's own robot side |
| [0013](0013-deterministic-identity-hash-codes.md) | Deterministic identity hash codes for robots |
| [0014](0014-work-metering-and-virtual-clock.md) | Work metering and a virtual clock for robots |
| [0015](0015-static-sveltekit-site.md) | One static SvelteKit site for the rumble and the user documentation |
| [0016](0016-own-aws-account.md) | The rumble runs in its own AWS account |
| [0017](0017-lossy-viewer-replays.md) | Rumble replays are lossy viewer tracks, not re-simulated intents |
| [0018](0018-deterministic-skipped-turns.md) | Deterministic skipped turns from counted work |
| [0019](0019-built-in-robot-sandbox.md) | Robots run in a built-in OS sandbox; Docker is an alternative |
| [0020](0020-remote-runner-agents-and-tls.md) | Remote runner agents and TLS |
| [0021](0021-rumble-backend.md) | Rumble backend: a result log folded into S3, signed batches, no work cap |
| [0022](0022-client-updates.md) | The programs look for a newer release and install it when the user agrees |
| [0023](0023-nondeterministic-robots.md) | Robots that aren't reproducible are flagged, and their battles never penalize anyone |
| [0024](0024-robots-that-start-threads-are-reported.md) | Robots that start threads of their own are reported |
| [0025](0025-deterministic-robot-threads.md) | Deterministic threads for robots: one virtual CPU per robot |
| [0026](0026-work-prices-per-kind.md) | Work prices per kind of instruction and JDK call |
| [0027](0027-robot-code-cannot-reach-the-robot-host.md) | Robot code can't reach the robot host: classic 1.11.2's class checks, and the agent's hooks out of reach |
| [0028](0028-round-start-allowance.md) | A round's start allows classic's wait, in counted work |
| [0029](0029-style-map.md) | The style map: a fitted intransitive model, laid out with t-SNE |
| [0030](0030-behaviour-tags.md) | Behaviour tags: what bots do in their recorded rounds, as colour on the style map |
| [0031](0031-late-round-starts-in-every-round.md) | A late start skips turns in every round, as in classic 1.13.0 |
| [0032](0032-masked-division.md) | Masked: 1v1 with the enemy's name hidden, ranked apart |
| [0033](0033-robots-run-on-java-25.md) | Robots run on Java 25 |
| [0034](0034-pseudonyms.md) | Pseudonyms: hidden enemy names that look like real robot names |
| [0035](0035-classic-1-14-0.md) | Classic 1.14.0's battles, as engine version 2 |
| [0036](0036-old-results-fade-after-an-engine-change.md) | After an engine change, the old results fade out |
| [0037](0037-ai-and-human-rumbles.md) | AI and Human: divisions ranked among the bots written with an LLM, and among the others |
| [0038](0038-account-deletion.md) | People delete their own accounts |
