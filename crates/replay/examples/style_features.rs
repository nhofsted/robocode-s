// SPDX-License-Identifier: EPL-2.0

//! Prototype: behaviour features of both robots of 1v1 tracks, for style tags.
//!
//! `cargo run --release -p robocode-s-replay --example style_features -- ROOT < paths`
//! reads track paths (relative to ROOT) from stdin and prints a TSV row per robot per track.

use robocode_s_replay::{
    ANGLE_STEPS, BulletEnd, ENERGY_SCALE, POS_SCALE, RobotState, Track, decode,
};
use std::io::{BufRead, Write};

const COLS: &[&str] = &[
    "path",
    "me",
    "turns",
    "dist",
    "close",
    "rams",
    "approach",
    "lateral",
    "speed",
    "still",
    "wall",
    "corner",
    "mirror_pos",
    "mirror_vel",
    "copy_vel",
    "turn_rate",
    "fire_rate",
    "power",
    "hit_rate",
    "my_bb",
    "opp_bb",
    "shield_react",
    "won",
];

fn main() {
    let root = std::env::args().nth(1).expect("ROOT");
    let out = std::io::stdout();
    let mut out = out.lock();
    writeln!(out, "{}", COLS.join("\t")).unwrap();
    for line in std::io::stdin().lock().lines() {
        let rel = line.unwrap();
        let Ok(bytes) = std::fs::read(format!("{root}/{rel}")) else {
            eprintln!("missing {rel}");
            continue;
        };
        let track = match decode(&bytes) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("{rel}: {}", e.0);
                continue;
            }
        };
        if track.frames.first().is_none_or(|f| f.len() != 2) {
            continue;
        }
        for me in 0..2 {
            if let Some(f) = features(&track, me) {
                let vals: Vec<String> = f.iter().map(|v| format!("{v:.4}")).collect();
                writeln!(out, "{rel}\t{me}\t{}", vals.join("\t")).unwrap();
            }
        }
    }
}

fn px(v: i64) -> f64 {
    v as f64 / POS_SCALE as f64
}

/// Pearson correlation of paired 2-D vectors, both components pooled.
fn corr(a: &[(f64, f64)], b: &[(f64, f64)]) -> f64 {
    let n = a.len().min(b.len());
    if n < 10 {
        return 0.0;
    }
    let (mut sab, mut saa, mut sbb) = (0.0, 0.0, 0.0);
    for i in 0..n {
        sab += a[i].0 * b[i].0 + a[i].1 * b[i].1;
        saa += a[i].0 * a[i].0 + a[i].1 * a[i].1;
        sbb += b[i].0 * b[i].0 + b[i].1 * b[i].1;
    }
    if saa <= 0.0 || sbb <= 0.0 {
        0.0
    } else {
        sab / (saa * sbb).sqrt()
    }
}

fn features(t: &Track, me: usize) -> Option<Vec<f64>> {
    let op = 1 - me;
    // The field is in pixels, positions in POS_SCALE units.
    let (w, h) = (t.width as f64, t.height as f64);
    // Turns while both are alive.
    let alive = t
        .frames
        .iter()
        .take_while(|f| f[0].state != RobotState::Dead && f[1].state != RobotState::Dead)
        .count();
    let n = alive.min(t.frames.len());
    if n < 20 {
        return None;
    }
    let pos = |t_: usize, r: usize| (px(t.frames[t_][r].x), px(t.frames[t_][r].y));
    let (mut dist, mut close, mut rams, mut approach, mut lateral, mut speed, mut still) =
        (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    let (mut wall, mut corner, mut mirror_pos, mut turn) = (0.0, 0.0, 0.0, 0.0);
    let mut vm = Vec::with_capacity(n);
    let mut vo = Vec::with_capacity(n);
    for i in 1..n {
        let (mx, my) = pos(i, me);
        let (ox, oy) = pos(i, op);
        let (dx, dy) = (ox - mx, oy - my);
        let d = (dx * dx + dy * dy).sqrt().max(1e-9);
        dist += d;
        if d < 150.0 {
            close += 1.0;
        }
        if t.frames[i][me].state == RobotState::HitRobot {
            rams += 1.0;
        }
        let (px0, py0) = pos(i - 1, me);
        let (vx, vy) = (mx - px0, my - py0);
        let s = (vx * vx + vy * vy).sqrt();
        speed += s;
        if s < 0.5 {
            still += 1.0;
        }
        approach += (vx * dx + vy * dy) / d;
        lateral += ((vx * dy - vy * dx) / d).abs();
        let edge = mx.min(w - mx).min(my).min(h - my);
        if edge < 50.0 {
            wall += 1.0;
        }
        if mx.min(w - mx) < 80.0 && my.min(h - my) < 80.0 {
            corner += 1.0;
        }
        let (rx, ry) = (w - ox - mx, h - oy - my);
        mirror_pos += (rx * rx + ry * ry).sqrt();
        let db = (t.frames[i][me].body - t.frames[i - 1][me].body).rem_euclid(ANGLE_STEPS);
        let db = db.min(ANGLE_STEPS - db) as f64 * 360.0 / ANGLE_STEPS as f64;
        turn += db;
        let (qx, qy) = pos(i - 1, op);
        vm.push((vx, vy));
        vo.push((ox - qx, oy - qy));
    }
    let m = (n - 1) as f64;
    // Mirror: my velocity against the opponent's (negated for a point mirror), at lags 0-3.
    let mut mirror_vel: f64 = 0.0;
    let mut copy_vel: f64 = 0.0;
    for lag in 0..4 {
        let a = &vm[lag..];
        let neg: Vec<(f64, f64)> = vo.iter().map(|&(x, y)| (-x, -y)).collect();
        mirror_vel = mirror_vel.max(corr(a, &neg));
        copy_vel = copy_vel.max(corr(a, &vo));
    }
    // Bullets fired while both were alive.
    let last = n as u32;
    let mine: Vec<_> = t
        .bullets
        .iter()
        .filter(|b| b.owner as usize == me && b.born < last)
        .collect();
    let theirs: Vec<_> = t
        .bullets
        .iter()
        .filter(|b| b.owner as usize == op && b.born < last)
        .collect();
    let ends = |bs: &[&robocode_s_replay::BulletTrack], f: &dyn Fn(BulletEnd) -> bool| {
        bs.iter().filter(|b| b.end.is_some_and(|e| f(e.1))).count() as f64
    };
    let nm = mine.len() as f64;
    let no = theirs.len() as f64;
    let hit = ends(
        &mine,
        &|e| matches!(e, BulletEnd::Robot(r) if r as usize == op),
    );
    let my_bb = ends(&mine, &|e| e == BulletEnd::Bullet);
    let opp_bb = ends(&theirs, &|e| e == BulletEnd::Bullet);
    // Shield reaction: share of my shots fired within 3 turns after an opponent shot.
    let react = mine
        .iter()
        .filter(|b| {
            theirs
                .iter()
                .any(|o| o.born <= b.born && b.born <= o.born + 3)
        })
        .count() as f64;
    let power: f64 = mine
        .iter()
        .map(|b| b.power as f64 / ENERGY_SCALE as f64)
        .sum();
    let won = {
        let f = t.frames.last().unwrap();
        (f[op].state == RobotState::Dead && f[me].state != RobotState::Dead) as u8 as f64
    };
    let safe = |a: f64, b: f64| if b > 0.0 { a / b } else { 0.0 };
    Some(vec![
        m,
        dist / m,
        close / m,
        rams * 1000.0 / m,
        approach / m,
        lateral / m,
        speed / m,
        still / m,
        wall / m,
        corner / m,
        mirror_pos / m,
        mirror_vel,
        copy_vel,
        turn / m,
        nm * 100.0 / m,
        safe(power, nm),
        safe(hit, nm),
        safe(my_bb, nm),
        safe(opp_bb, no),
        safe(react, nm),
        won,
    ])
}
