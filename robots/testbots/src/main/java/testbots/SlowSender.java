// SPDX-License-Identifier: EPL-2.0
package testbots;

import java.io.IOException;
import robocode.MessageEvent;
import robocode.TeamRobot;

/**
 * Sends a message, then sleeps for about 10 turns; it drives by how many messages it got.
 * Until classic 1.13.0 every turn the sender missed delivered the message again (test robot
 * for ADR 0035).
 */
public class SlowSender extends TeamRobot {

    private int received;

    public void run() {
        while (true) {
            if (getTime() % 50 == 20) {
                try {
                    broadcastMessage("turn " + getTime());
                } catch (IOException e) {
                    out.println(e);
                }
                execute();
                try {
                    Thread.sleep(80);
                } catch (InterruptedException e) {
                    return;
                }
            }
            setTurnRight(received % 7 * 3);
            setAhead(received % 2 == 0 ? 50 : -50);
            execute();
        }
    }

    public void onMessageReceived(MessageEvent e) {
        received++;
    }
}
