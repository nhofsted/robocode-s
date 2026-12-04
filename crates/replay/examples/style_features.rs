// SPDX-License-Identifier: EPL-2.0

//! Prototype: behaviour features of both robots of 1v1 tracks, for style tags.
//!
//! `cargo run --release -p robocode-s-replay --example style_features -- ROOT < paths`
//! reads track paths (relative to ROOT) from stdin and prints a TSV row per robot per track.

use robocode_s_replay::{
    ANGLE_STEPS, BULLET_ANGLE_STEPS, BulletEnd, BulletTrack, ENERGY_SCALE, POS_SCALE, RobotState,
    Track, decode,
};
use std::f64::consts::PI;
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
    "gun_hot",
    "gun_lin",
    "gun_circ",
    "dist_cv",
    "rev_rate",
    "rev_cv",
    "fire_react",
    "speed_on_fire",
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
    let ends = |bs: &[&BulletTrack], f: &dyn Fn(BulletEnd) -> bool| {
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
    let mut out = vec![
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
    ];
    out.extend(gun(t, me, &mine, n));
    out.extend(movement(t, me, &theirs, n));
    Some(out)
}

fn angle_diff(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(2.0 * PI);
    d.min(2.0 * PI - d)
}

fn body(t: &Track, f: usize, r: usize) -> f64 {
    t.frames[f][r].body as f64 * 2.0 * PI / ANGLE_STEPS as f64
}

/// Share of my shots at a moving target aimed head-on and linearly, and of those at a turning
/// target aimed circularly: within 2 degrees and clearly closer than the other models, trying
/// the target's state 0-2 turns before the shot.
fn gun(t: &Track, me: usize, mine: &[&BulletTrack], n: usize) -> [f64; 3] {
    const TOL: f64 = 2.0 * PI / 180.0;
    let op = 1 - me;
    let pos = |f: usize, r: usize| (px(t.frames[f][r].x), px(t.frames[f][r].y));
    let (w, h) = (t.width as f64, t.height as f64);
    let (mut hot, mut lin, mut moving, mut circ, mut turning) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for b in mine {
        let born = b.born as usize;
        if born < 4 || born >= n {
            continue;
        }
        let a = b.heading as f64 * 2.0 * PI / BULLET_ANGLE_STEPS as f64;
        let speed = b.speed();
        let (sx, sy) = pos(born - 1, me);
        let (mut bh, mut bl, mut bc) = (f64::MAX, f64::MAX, f64::MAX);
        let (mut mv, mut tn) = (false, false);
        for lag in 0..3 {
            let f = born - lag;
            let (ox, oy) = pos(f, op);
            let (qx, qy) = pos(f - 1, op);
            let v = ((ox - qx).powi(2) + (oy - qy).powi(2)).sqrt();
            let dh = {
                let d = (body(t, f, op) - body(t, f - 1, op)).rem_euclid(2.0 * PI);
                if d > PI { d - 2.0 * PI } else { d }
            };
            let sv = if (ox - qx) * body(t, f, op).sin() + (oy - qy) * body(t, f, op).cos() < 0.0 {
                -v
            } else {
                v
            };
            mv |= v > 1.0;
            tn |= v > 1.0 && dh.abs() > 1.0f64.to_radians();
            bh = bh.min(angle_diff(a, (ox - sx).atan2(oy - sy)));
            // Step the target forward with constant velocity (and turn rate) until the bullet
            // could reach it.
            for (turn_rate, best) in [(0.0, &mut bl), (dh, &mut bc)] {
                let (mut x, mut y, mut hd) = (ox, oy, body(t, f, op));
                for k in 1..200 {
                    hd += turn_rate;
                    x = (x + sv * hd.sin()).clamp(18.0, w - 18.0);
                    y = (y + sv * hd.cos()).clamp(18.0, h - 18.0);
                    if ((x - sx).powi(2) + (y - sy).powi(2)).sqrt() <= speed * k as f64 {
                        break;
                    }
                }
                *best = best.min(angle_diff(a, (x - sx).atan2(y - sy)));
            }
        }
        if mv {
            // The model that explains the shot: the closest, if within TOL and clearly closer
            // than the others (a gun that doesn't finish turning lands between them).
            moving += 1.0;
            let mut errs = vec![(bh, 0), (bl, 1)];
            if tn {
                errs.push((bc, 2));
            }
            errs.sort_by(|a, b| a.0.total_cmp(&b.0));
            let (best, kind) = errs[0];
            if best < TOL && errs[1].0 > 2.0 * best {
                match kind {
                    0 => hot += 1.0,
                    1 => lin += 1.0,
                    _ => circ += 1.0,
                }
            }
            if tn {
                turning += 1.0;
            }
        }
    }
    let r = |a: f64, b: f64| if b >= 5.0 { a / b } else { -1.0 };
    [r(hot, moving), r(lin, moving), r(circ, turning)]
}

/// Distance variation, direction reversals (rate per 100 turns, regularity) and how much
/// reversals and speed bunch up in the 8 turns after an opponent shot.
fn movement(t: &Track, me: usize, theirs: &[&BulletTrack], n: usize) -> [f64; 5] {
    let op = 1 - me;
    let pos = |f: usize, r: usize| (px(t.frames[f][r].x), px(t.frames[f][r].y));
    let mut after = vec![false; n];
    for b in theirs {
        let start = (b.born as usize + 1).min(n);
        after[start..(b.born as usize + 9).min(n)].fill(true);
    }
    let (mut ds, mut dq) = (0.0, 0.0);
    let mut sign = 0.0f64;
    let mut revs = Vec::new();
    let (mut sp_after, mut n_after, mut sp_all) = (0.0, 0.0, 0.0);
    #[allow(clippy::needless_range_loop)] // f indexes frames too
    for f in 1..n {
        let (mx, my) = pos(f, me);
        let (ox, oy) = pos(f, op);
        let d = ((ox - mx).powi(2) + (oy - my).powi(2)).sqrt();
        ds += d;
        dq += d * d;
        let (qx, qy) = pos(f - 1, me);
        let hd = body(t, f, me);
        let sv = (mx - qx) * hd.sin() + (my - qy) * hd.cos();
        sp_all += sv.abs();
        if after[f] {
            sp_after += sv.abs();
            n_after += 1.0;
        }
        if sv.abs() > 0.5 {
            let s = sv.signum();
            if sign != 0.0 && s != sign {
                revs.push(f);
            }
            sign = s;
        }
    }
    let m = (n - 1) as f64;
    let mean = ds / m;
    let dist_cv = (dq / m - mean * mean).max(0.0).sqrt() / mean.max(1.0);
    let rev_rate = revs.len() as f64 * 100.0 / m;
    let gaps: Vec<f64> = revs.windows(2).map(|w| (w[1] - w[0]) as f64).collect();
    let rev_cv = if gaps.len() >= 4 {
        let g = gaps.iter().sum::<f64>() / gaps.len() as f64;
        (gaps.iter().map(|x| (x - g).powi(2)).sum::<f64>() / gaps.len() as f64).sqrt() / g
    } else {
        -1.0
    };
    let share_after = n_after / m;
    let fire_react = if revs.len() >= 4 && share_after > 0.05 && share_after < 0.95 {
        (revs.iter().filter(|&&f| after[f]).count() as f64 / revs.len() as f64) / share_after
    } else {
        -1.0
    };
    let speed_on_fire = if n_after >= 20.0 && sp_all > 0.0 && share_after < 0.95 {
        (sp_after / n_after) / ((sp_all - sp_after) / (m - n_after)).max(0.05)
    } else {
        -1.0
    };
    [dist_cv, rev_rate, rev_cv, fire_react, speed_on_fire]
}
