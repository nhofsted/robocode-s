// SPDX-License-Identifier: EPL-2.0
package testbots;

import robocode.AdvancedRobot;
import robocode.Bullet;
import robocode.BulletHitBulletEvent;
import robocode.ScannedRobotEvent;
import robocode.util.Utils;

/**
 * Drives to the top wall and fires along it at the other one there: their bullets are on
 * exactly the same line. Until classic 1.13.0 those flew through each other (test robot for
 * ADR 0035).
 */
public class HeadOn extends AdvancedRobot {

    private double direction = 90;
    private int hits;

    public void run() {
        setAdjustGunForRobotTurn(true);
        setAdjustRadarForGunTurn(true);
        while (true) {
            double top = getBattleFieldHeight() - 18;
            setTurnRight(Utils.normalRelativeAngleDegrees(-getHeading()));
            setAhead(getHeading() == 0 && getY() < top ? 100 : 0);
            setTurnGunRight(Utils.normalRelativeAngleDegrees(direction - getGunHeading()));
            setTurnRadarRight(45);
            if (getY() == top && getGunHeading() == direction && getGunHeat() == 0 && getEnergy() > 10) {
                // Of another power after a hit, so that a hit changes the battle.
                Bullet b = setFireBullet(1 + hits % 3 * 0.5);
                if (b != null) {
                    out.println("fired " + b.getPower());
                }
            }
            execute();
        }
    }

    public void onScannedRobot(ScannedRobotEvent e) {
        direction = Math.sin(getHeadingRadians() + e.getBearingRadians()) >= 0 ? 90 : 270;
    }

    public void onBulletHitBullet(BulletHitBulletEvent e) {
        hits++;
    }
}
