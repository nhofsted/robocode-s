// SPDX-License-Identifier: EPL-2.0
package testbots;

import robocode.AdvancedRobot;
import robocode.Rules;

/**
 * Fires until it has less than 0.1 energy left, then keeps trying while it drives. Until
 * classic 1.13.0 that last shot took its energy and disabled it (test robot for ADR 0035).
 */
public class LowEnergy extends AdvancedRobot {

    private static final double LEFT = 0.0625;

    public void run() {
        while (true) {
            double energy = getEnergy();
            double power = energy >= Rules.MIN_BULLET_POWER + LEFT
                    ? Math.min(Rules.MAX_BULLET_POWER, energy - LEFT)
                    : Rules.MIN_BULLET_POWER;
            if (getGunHeat() == 0 && setFireBullet(power) == null) {
                // Refused: another way than a robot whose shot was accepted.
                setTurnRight(20);
            }
            setAhead(getTime() % 60 < 30 ? 50 : -50);
            setTurnGunRight(7);
            execute();
        }
    }
}
