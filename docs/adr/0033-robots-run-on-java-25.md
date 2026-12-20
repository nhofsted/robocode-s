# 0033. Robots run on Java 25

- Status: Proposed
- Date: 2026-12-20

## Context

Robots ran on a pinned Temurin 21 JRE (design §6.1), and rumble imports refused class files newer than Java 21 (`MAX_CLASS_MAJOR` = 65, backend §12.1). stelo.NeuroVortex 1.0 and 1.1 (2026-12-19, LiteRumble rank 4) are compiled for Java 25 (class version 69): the daily sync (backend §16.5) fetched them and failed to validate them, so they got no battles at all, and the sync only alerts after 7 days. Classic RoboRumble clients on Java 21 or older can't load them either. Bots built with a current JDK will be more common, not less.

The owner's choice (2026-12-20): run every robot on Java 25, one pinned JRE, rather than a second JRE for the robots that need it; and keep engine version 1 only if battles stay byte-identical (design §4.4: the pinned JRE is part of the engine version).

## Decision

**1. One pinned JRE: Temurin 25.0.5.1+2** (`jre::RELEASE`, `jre::FEATURE`), for battles and listings, in every sandbox: the downloaded JRE (`OpenJDK25U-jre_*_hotspot_25.0.5.1_2`, SHA-256 pinned per platform as before) and the Docker/Podman image `eclipse-temurin:25.0.5.1_2-jre` by its multi-arch digest. Rumble imports and submissions accept class files up to version 69 (Java 25).

**2. Robots run on Java 25 or newer only.** `--java` / `$ROBOCODES_JAVA` naming an older runtime (by its `release` file's `JAVA_VERSION`) is refused with a message, instead of the JVM's own refusal of the strict-math flags below. A runtime without a `release` file is tried. The rumble still takes only the pinned release (`jre::check_pinned`).

**3. The strict-math flags cover Java 25's new inexact intrinsics.** Design §4.3 makes `Math` equal `StrictMath` by disabling the inexact intrinsics. Java 24 added one for `tanh` and Java 25 one for `cbrt` (x86-64), so on Java 25 with the old list `Math.tanh` and `Math.cbrt` differed from `StrictMath`, and would differ between x86-64 and ARM clients. `STRICT_MATH_FLAGS` now also disables `_dtanh` and `_dcbrt`. Java 21 refuses those names (`Unrecognized intrinsic`), hence item 2.

Measured (`MathCheck`, 2M inputs per function, `Math` against `StrictMath` bit for bit, C2-compiled; sin, cos, tan, asin, acos, atan, atan2, exp, log, log10, pow, sinh, cosh, tanh, cbrt, expm1, log1p, sqrt, hypot):

| JRE | flags | differing |
|---|---|---|
| Temurin 21.0.12.1 | old list | none |
| Temurin 24.0.2 | old list | tanh 364,604 |
| Temurin 25.0.5.1 | old list | tanh 364,604, cbrt 166,061 |
| Temurin 25.0.5.1 | new list | none (also in the interpreter, `-Xint`, and C1, `TieredStopAtLevel=1`) |

**4. The agent computes frames from the class hierarchy.** Its four `ClassWriter`s that recompute stack-map frames (the patched `Math`, `StrictMath`, `Random`, `Enum`, the hashing JDK classes and classic's `Utils`) answered `java/lang/Object` for every common superclass, so as not to load classes inside a `java.base` transform. Java 25's `HashMap.merge` merges two `HashMap$Node` types at a branch; with `Object` there the patched `HashMap` failed verification and the agent couldn't start (`VerifyError` in `premain`). `JdkClassWriter` answers from the class files, read as resources (nothing is defined), walking their superclass chains; an interface or an unreadable class gives `Object`, as ASM does. Frames only serve the verifier: the patched code is the same.

**5. No warnings on robots' error output.** Java 24+ warns on first use of `sun.misc.Unsafe` memory access (JEP 498), which the robot host's protobuf does: every robot's error output got four lines. Robot JVMs (battles and listings) get `--sun-misc-unsafe-memory-access=allow`, Java 23's behaviour.

**6. Older clients don't get robots they can't run.** A client before this release runs robots on Java 21, which can't load class version 66–69. Validation records the Java a jar needs: the highest major version of its classes, nested jars too, minus 44 (`JarInfo::java`, the version attribute `jv`). The planner lists the planned versions above Java 21 in the plan's `java`. `GET work` derives the client's Java from its release in `X-Rumble-Client` using the config's `clientJava` (`[["0.2.11", 25]]`; before the first row, or with no readable release, Java 21). It redraws plan battles with a version the client can't run, and gives back verification items that have one. The client sends nothing new: a later JRE move adds a `clientJava` row, with no protocol change. Versions registered before have no `jv` and need Java 21 at most, since import refused anything newer then.

**Not changed:** the robot host, agent and tools are still compiled for Java 21 (`options.release = 21`, a JDK 21 builds them) and run on 25. The difftest oracle runs classic on the build's JDK 21; its `Math` is `StrictMath` there as here, so its verdicts don't change. The robot docs now say robots run on Java 25 and may be compiled for any level up to 25.

## Engine version

Kept at 1: rumble battles are byte-identical on Temurin 21 (`origin/main`) and Temurin 25 (this change), see *Measured*. Had they not been, the owner would decide between bumping it (the rumble restarts its pairings, backend §10.6) and an exception as in design §4.4. Results from clients still on Temurin 21 therefore stay comparable with those on 25, except for robots compiled for Java 22–25, which only the new clients can run.

## Consequences

- Robots compiled for Java 22–25 load, are imported by the sync and can be submitted. Only clients from 0.2.11 on fight them (item 6), so their battles come slower until older clients update; `minClient` can be raised to 0.2.11 to hurry that.
- Every client downloads the new JRE once (about 50 MB) with the release that brings it; Docker users pull the new image.
- A robot whose behaviour depends on the JDK's own code beyond `Math` (library results that changed between 21 and 25) would fight differently; the measurements below look for that.
- A later JDK can add more inexact intrinsics: moving the pinned JRE again means rerunning `MathCheck` and the hash comparison.

## Measured (2026-12-20)

- **Math:** the table of item 3 (`tools/jre-check/MathCheck.java`).
- **Rumble battle hashes** (`battle-hashes.rs`, the plans' seeds and 35 rounds), `origin/main` on Temurin 21.0.12.1 against this change on Temurin 25.0.5.1: **final-5** (30 duels, 6 melees) 36 of 36 and **batch-13** (60 duels) 60 of 60 identical, all `Ok`.
- **Tests on Java 25:** the workspace's tests (623) and the ignored ones that need Java (37: battles, deterministic threads and their punishment, the rumble client against a local server, and one battle in Docker (the new image), the OS sandbox and none, cold and warm hosts, with the same result), `java-determinism` and `java-compat`'s tests.
- **stelo.NeuroVortex 1.1** (its own jar, class version 69) fights deterministic battles (3 rounds against sample.Crazy, seed 7: 437.4 to 0), with nothing on its error output.

- **`rules-impact.py`** (35 rounds against sample.Crazy and sample.Walls, the old rules against the new, each version's jar from the rumble): 249 of the 1365 ranked versions, 498 pairs of battles, all with the same scores and skipped turns, no errors. They are the first 214 in alphabetical order, plus targeted ones: the 12 versions whose classes call `Math` or `StrictMath`'s `tanh` or `cbrt` (the intrinsics of item 3), and the 30 versions of the robots that took work to play out deterministically (named in ADR 0009, 0013, 0014, 0018, 0023, 0025, 0026 and 0027, or in the commits that fixed their battles). The owner stopped the full run there (about 8 h more) since nothing pointed to a difference.

Not run: the rest of the ranked versions; the other corpus batches; macOS, Windows and ARM (whose JREs are pinned by checksum but weren't run).

So engine version 1 is kept: no measured battle changed.
