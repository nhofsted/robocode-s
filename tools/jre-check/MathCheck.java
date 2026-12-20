// SPDX-License-Identifier: EPL-2.0
import java.util.SplittableRandom;
import java.util.function.DoubleUnaryOperator;
import java.util.function.DoubleBinaryOperator;

/**
 * Counts the inputs (2M per function) where {@code Math.f} differs from {@code StrictMath.f}
 * bit for bit; the third pass runs C2-compiled. Run it on a candidate JRE with the robot
 * JVM's strict-math flags (runner {@code STRICT_MATH_FLAGS}): every count must be 0
 * (ADR 0033, design §4.3).
 */
public class MathCheck {
    static final int N = 2_000_000;
    static double[] xs(long seed, double lo, double hi) {
        SplittableRandom r = new SplittableRandom(seed);
        double[] a = new double[N];
        for (int i = 0; i < N; i++) a[i] = lo + (hi - lo) * r.nextDouble();
        return a;
    }
    static int diff1(DoubleUnaryOperator m, DoubleUnaryOperator s, double[] x) {
        int d = 0;
        for (int i = 0; i < x.length; i++)
            if (Double.doubleToRawLongBits(m.applyAsDouble(x[i])) != Double.doubleToRawLongBits(s.applyAsDouble(x[i]))) d++;
        return d;
    }
    static int diff2(DoubleBinaryOperator m, DoubleBinaryOperator s, double[] x, double[] y) {
        int d = 0;
        for (int i = 0; i < x.length; i++)
            if (Double.doubleToRawLongBits(m.applyAsDouble(x[i], y[i])) != Double.doubleToRawLongBits(s.applyAsDouble(x[i], y[i]))) d++;
        return d;
    }
    public static void main(String[] a) {
        double[] w = xs(1, -10, 10), p = xs(2, 0, 100), u = xs(3, -1, 1), e = xs(4, -3, 3);
        String[] names = {"sin","cos","tan","asin","acos","atan","exp","log","log10","sinh","cosh","tanh","cbrt","expm1","log1p","sqrt","atan2","pow","hypot"};
        for (int rep = 0; rep < 3; rep++) {   // reps 2-3: C2-compiled loops
            StringBuilder sb = new StringBuilder("rep " + rep + ":");
            sb.append(" sin ").append(diff1(Math::sin, StrictMath::sin, w));
            sb.append(" cos ").append(diff1(Math::cos, StrictMath::cos, w));
            sb.append(" tan ").append(diff1(Math::tan, StrictMath::tan, w));
            sb.append(" asin ").append(diff1(Math::asin, StrictMath::asin, u));
            sb.append(" acos ").append(diff1(Math::acos, StrictMath::acos, u));
            sb.append(" atan ").append(diff1(Math::atan, StrictMath::atan, w));
            sb.append(" exp ").append(diff1(Math::exp, StrictMath::exp, w));
            sb.append(" log ").append(diff1(Math::log, StrictMath::log, p));
            sb.append(" log10 ").append(diff1(Math::log10, StrictMath::log10, p));
            sb.append(" sinh ").append(diff1(Math::sinh, StrictMath::sinh, e));
            sb.append(" cosh ").append(diff1(Math::cosh, StrictMath::cosh, e));
            sb.append(" tanh ").append(diff1(Math::tanh, StrictMath::tanh, e));
            sb.append(" cbrt ").append(diff1(Math::cbrt, StrictMath::cbrt, w));
            sb.append(" expm1 ").append(diff1(Math::expm1, StrictMath::expm1, e));
            sb.append(" log1p ").append(diff1(Math::log1p, StrictMath::log1p, p));
            sb.append(" sqrt ").append(diff1(Math::sqrt, StrictMath::sqrt, p));
            sb.append(" atan2 ").append(diff2(Math::atan2, StrictMath::atan2, w, e));
            sb.append(" pow ").append(diff2(Math::pow, StrictMath::pow, p, e));
            sb.append(" hypot ").append(diff2(Math::hypot, StrictMath::hypot, w, e));
            System.out.println(sb);
        }
    }
}
