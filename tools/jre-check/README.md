# jre-check

Checks a candidate robot JRE before it is pinned (ADR 0033, design §4.3).

`MathCheck.java` compares `Math` with `StrictMath`, bit for bit, on 2M inputs for each of sin, cos, tan, asin,
acos, atan, atan2, exp, log, log10, pow, sinh, cosh, tanh, cbrt, expm1, log1p, sqrt and hypot. Run it with the
robot JVM's strict-math flags (`STRICT_MATH_FLAGS` in `crates/runner/src/lib.rs`); every count of the last pass
(C2-compiled) must be 0, also with `-Xint` and `-XX:TieredStopAtLevel=1`:

```sh
javac --release 21 -d /tmp/mathcheck tools/jre-check/MathCheck.java
JRE/bin/java -XX:+UnlockDiagnosticVMOptions \
  -XX:DisableIntrinsic=_dsin,_dcos,_dtan,_datan2,_dexp,_dlog,_dlog10,_dpow,_dtanh,_dcbrt \
  -cp /tmp/mathcheck MathCheck
```

A function that differs needs its intrinsic disabled (its name: `vmIntrinsics.hpp` in the JDK's source, or try
`-XX:DisableIntrinsic=_dNAME`: an unknown name stops the JVM with `Unrecognized intrinsic`). Then compare rumble
battle hashes of the old and the new JRE (`crates/rumble-client/examples/battle-hashes.rs`).
