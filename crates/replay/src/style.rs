// SPDX-License-Identifier: EPL-2.0

//! Behaviour tags for the style map (ADR 0030): what a robot does in recorded 1v1 rounds
//! (ramming, bullet shielding, wave surfing, gun type...), measured per round by
//! [`features`], averaged per bot by [`Profile::of`] and named by [`tags`].
//!
//! The thresholds were set on prod recordings (2 rounds against each of up to 20 opponents
//! per bot) so that each tag clusters on the style map: a tagged bot's nearest style
//! neighbours share its tag far more often than the tag's base rate.
//!
//! A feature that a round can't give (too few shots, no reversals...) is `-1`; `approach`
//! is a signed mean and always given.

use crate::{
    ANGLE_STEPS, BULLET_ANGLE_STEPS, BulletEnd, BulletTrack, ENERGY_SCALE, POS_SCALE, RobotState,
    Track,
};
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;

/// Bump when [`features`] changes: cached feature rows of another version are recomputed.
pub const FEATURES_VERSION: u32 = 2;

macro_rules! features {
    ($($(#[doc = $doc:literal])* $name:ident),* $(,)?) => {
        /// The behaviour of one robot in one 1v1 round (rates are per turn unless said
        /// otherwise).
        #[derive(Clone, Copy, Debug, Default, PartialEq)]
        pub struct Features {
            $($(#[doc = $doc])* pub $name: f64,)*
        }

        impl Features {
            /// The field names, in [`to_array`](Features::to_array) order.
            pub const NAMES: &[&str] = &[$(stringify!($name)),*];

            pub fn to_array(&self) -> Vec<f64> {
                vec![$(self.$name),*]
            }

            /// `None` unless `values` has one value per field.
            pub fn from_array(values: &[f64]) -> Option<Features> {
                let mut it = values.iter().copied();
                let f = Features { $($name: it.next()?,)* };
                it.next().is_none().then_some(f)
            }
        }
    };
}

features! {
    /// Turns while both robots were alive (the round's weight).
    turns,
    /// Mean distance to the opponent, pixels.
    dist,
    /// Collisions with the opponent per 1,000 turns.
    rams,
    /// Mean speed towards the opponent (negative: away).
    approach,
    /// Share of turns standing still.
    still,
    /// Share of turns within 50 pixels of a wall.
    wall,
    /// Share of turns in a corner (within 80 pixels of two walls).
    corner,
    /// Correlation of my velocity with the opponent's negated (a point mirror), best of lags 0-3.
    mirror_vel,
    /// Mean power of my shots.
    power,
    /// My shots per 100 turns.
    fire_rate,
    /// Share of the opponent's bullets that hit one of mine.
    opp_bb,
    /// Share of my shots fired within 3 turns after one of the opponent's.
    shield_react,
    /// Share of my shots at a moving target aimed head-on (see `aim`).
    gun_hot,
    /// Share of my shots at a moving target aimed linearly.
    gun_lin,
    /// Share of my shots at a turning target aimed circularly.
    gun_circ,
    /// Direction reversals per 100 turns.
    rev_rate,
    /// Coefficient of variation of the gaps between reversals (low: a regular rhythm).
    rev_cv,
    /// How much reversals bunch up in the 8 turns after an opponent shot (1 = chance).
    fire_react,
    /// Speed in the 8 turns after an opponent shot over speed otherwise.
    speed_on_fire,
    /// How much reversals bunch up in the 4 turns after an opponent wave passes (1 = chance).
    wave_react,
    /// Share of the opponent's simply aimed shots that hit me.
    simple_hit,
    /// Share of passing opponent waves that find me in a shadow of my own bullets.
    shadow_in,
    /// The same with my bearing shifted 8 and 16 degrees either way (the control).
    shadow_ctrl,
}

fn px(v: i64) -> f64 {
    v as f64 / POS_SCALE as f64
}

fn pos(t: &Track, f: usize, r: usize) -> (f64, f64) {
    (px(t.frames[f][r].x), px(t.frames[f][r].y))
}

fn body(t: &Track, f: usize, r: usize) -> f64 {
    t.frames[f][r].body as f64 * 2.0 * PI / ANGLE_STEPS as f64
}

fn angle_diff(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(2.0 * PI);
    d.min(2.0 * PI - d)
}

/// The turns of a 1v1 track with both robots alive.
fn both_alive(t: &Track) -> usize {
    t.frames
        .iter()
        .take_while(|f| f[0].state != RobotState::Dead && f[1].state != RobotState::Dead)
        .count()
}

/// `a / b`, or `-1` (not given) when there are fewer than 5 cases.
fn share(a: f64, b: f64) -> f64 {
    if b >= 5.0 { a / b } else { -1.0 }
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

/// The behaviour of robot `me` (0 or 1) in a 1v1 track; `None` for other tracks and rounds
/// shorter than 20 turns.
pub fn features(t: &Track, me: usize) -> Option<Features> {
    if me > 1 || t.frames.first().is_none_or(|f| f.len() != 2) {
        return None;
    }
    let op = 1 - me;
    // The field is in pixels, positions in POS_SCALE units.
    let (w, h) = (t.width as f64, t.height as f64);
    let n = both_alive(t);
    if n < 20 {
        return None;
    }
    let (mut dist, mut rams, mut approach, mut still) = (0.0, 0.0, 0.0, 0.0);
    let (mut wall, mut corner) = (0.0, 0.0);
    let mut vm = Vec::with_capacity(n);
    let mut vo = Vec::with_capacity(n);
    for i in 1..n {
        let (mx, my) = pos(t, i, me);
        let (ox, oy) = pos(t, i, op);
        let (dx, dy) = (ox - mx, oy - my);
        let d = (dx * dx + dy * dy).sqrt().max(1e-9);
        dist += d;
        if t.frames[i][me].state == RobotState::HitRobot {
            rams += 1.0;
        }
        let (px0, py0) = pos(t, i - 1, me);
        let (vx, vy) = (mx - px0, my - py0);
        if (vx * vx + vy * vy).sqrt() < 0.5 {
            still += 1.0;
        }
        approach += (vx * dx + vy * dy) / d;
        if mx.min(w - mx).min(my).min(h - my) < 50.0 {
            wall += 1.0;
        }
        if mx.min(w - mx) < 80.0 && my.min(h - my) < 80.0 {
            corner += 1.0;
        }
        let (qx, qy) = pos(t, i - 1, op);
        vm.push((vx, vy));
        // Negated: a point mirror moves against its opponent.
        vo.push((qx - ox, qy - oy));
    }
    let m = (n - 1) as f64;
    let mirror_vel = (0..4)
        .map(|lag| corr(&vm[lag..], &vo))
        .fold(0.0f64, f64::max);
    // Bullets fired while both were alive.
    let last = n as u32;
    let mine: Vec<&BulletTrack> = t
        .bullets
        .iter()
        .filter(|b| b.owner as usize == me && b.born < last)
        .collect();
    let theirs: Vec<&BulletTrack> = t
        .bullets
        .iter()
        .filter(|b| b.owner as usize == op && b.born < last)
        .collect();
    let opp_bb = theirs
        .iter()
        .filter(|b| b.end.is_some_and(|e| e.1 == BulletEnd::Bullet))
        .count() as f64;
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
    let ratio = |a: f64, b: f64| if b > 0.0 { a / b } else { 0.0 };
    let nm = mine.len() as f64;
    let [gun_hot, gun_lin, gun_circ] = gun(t, me, &mine, n);
    let [rev_rate, rev_cv, fire_react, speed_on_fire] = movement(t, me, &theirs, n);
    let [wave_react, simple_hit, shadow_in, shadow_ctrl] = waves(t, me, &mine, &theirs, n);
    Some(Features {
        turns: m,
        dist: dist / m,
        rams: rams * 1000.0 / m,
        approach: approach / m,
        still: still / m,
        wall: wall / m,
        corner: corner / m,
        mirror_vel,
        power: ratio(power, nm),
        fire_rate: nm * 100.0 / m,
        opp_bb: ratio(opp_bb, theirs.len() as f64),
        shield_react: ratio(react, nm),
        gun_hot,
        gun_lin,
        gun_circ,
        rev_rate,
        rev_cv,
        fire_react,
        speed_on_fire,
        wave_react,
        simple_hit,
        shadow_in,
        shadow_ctrl,
    })
}

/// Which simple aim explains a shot of `me`'s: `None` when the target wasn't moving (every
/// model agrees), `Some(None)` when none does, else `Some(Some(k))` with k 0 head-on, 1 linear,
/// 2 circular (turning targets only), and whether the target was turning. A model explains the
/// shot when it is within 2 degrees and clearly closer than the others (a gun that doesn't
/// finish turning lands between them); the target's state 0-2 turns before the shot is tried.
fn aim(t: &Track, me: usize, b: &BulletTrack, n: usize) -> Option<(Option<u8>, bool)> {
    const TOL: f64 = 2.0 * PI / 180.0;
    let op = 1 - me;
    let (w, h) = (t.width as f64, t.height as f64);
    let born = b.born as usize;
    if born < 4 || born >= n {
        return None;
    }
    let a = b.heading as f64 * 2.0 * PI / BULLET_ANGLE_STEPS as f64;
    let speed = b.speed();
    let (sx, sy) = pos(t, born - 1, me);
    let (mut bh, mut bl, mut bc) = (f64::MAX, f64::MAX, f64::MAX);
    let (mut moving, mut turning) = (false, false);
    for lag in 0..3 {
        let f = born - lag;
        let (ox, oy) = pos(t, f, op);
        let (qx, qy) = pos(t, f - 1, op);
        let v = ((ox - qx).powi(2) + (oy - qy).powi(2)).sqrt();
        let dh = {
            let d = (body(t, f, op) - body(t, f - 1, op)).rem_euclid(2.0 * PI);
            if d > PI { d - 2.0 * PI } else { d }
        };
        let hd = body(t, f, op);
        let sv = if (ox - qx) * hd.sin() + (oy - qy) * hd.cos() < 0.0 {
            -v
        } else {
            v
        };
        moving |= v > 1.0;
        turning |= v > 1.0 && dh.abs() > 1.0f64.to_radians();
        bh = bh.min(angle_diff(a, (ox - sx).atan2(oy - sy)));
        // Step the target forward with constant velocity (and turn rate) until the bullet
        // could reach it.
        for (turn_rate, best) in [(0.0, &mut bl), (dh, &mut bc)] {
            let (mut x, mut y, mut hd) = (ox, oy, hd);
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
    if !moving {
        return None;
    }
    let mut errs = vec![(bh, 0u8), (bl, 1)];
    if turning {
        errs.push((bc, 2));
    }
    errs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (best, kind) = errs[0];
    Some((
        (best < TOL && errs[1].0 > 2.0 * best).then_some(kind),
        turning,
    ))
}

/// Shares of my shots at a moving target aimed head-on and linearly, and of those at a
/// turning target aimed circularly ([`aim`]).
fn gun(t: &Track, me: usize, mine: &[&BulletTrack], n: usize) -> [f64; 3] {
    let (mut hot, mut lin, mut moving, mut circ, mut turning) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for b in mine {
        let Some((kind, tn)) = aim(t, me, b, n) else {
            continue;
        };
        moving += 1.0;
        if tn {
            turning += 1.0;
        }
        match kind {
            Some(0) => hot += 1.0,
            Some(1) => lin += 1.0,
            Some(_) => circ += 1.0,
            None => {}
        }
    }
    [share(hot, moving), share(lin, moving), share(circ, turning)]
}

/// The turns (from 1) in which `me` reversed its direction of travel.
fn reversals(t: &Track, me: usize, n: usize) -> Vec<bool> {
    let mut sign = 0.0f64;
    let mut revs = vec![false; n];
    for (f, rev) in revs.iter_mut().enumerate().skip(1) {
        let (mx, my) = pos(t, f, me);
        let (qx, qy) = pos(t, f - 1, me);
        let hd = body(t, f, me);
        let sv = (mx - qx) * hd.sin() + (my - qy) * hd.cos();
        if sv.abs() > 0.5 {
            if sign != 0.0 && sv.signum() != sign {
                *rev = true;
            }
            sign = sv.signum();
        }
    }
    revs
}

/// How much `revs` bunch up in the turns marked `after` (1 = chance), or -1.
fn bunching(revs: &[bool], after: &[bool]) -> f64 {
    let n_revs = revs.iter().filter(|&&r| r).count();
    let share_after =
        after.iter().skip(1).filter(|&&a| a).count() as f64 / (after.len() - 1) as f64;
    if n_revs >= 4 && share_after > 0.05 && share_after < 0.95 {
        let hits = revs.iter().zip(after).filter(|&(&r, &a)| r && a).count() as f64;
        (hits / n_revs as f64) / share_after
    } else {
        -1.0
    }
}

/// Reversals (rate per 100 turns, regularity), and how much reversals and speed bunch up in
/// the 8 turns after an opponent shot.
fn movement(t: &Track, me: usize, theirs: &[&BulletTrack], n: usize) -> [f64; 4] {
    let mut after = vec![false; n];
    for b in theirs {
        let start = (b.born as usize + 1).min(n);
        after[start..(b.born as usize + 9).min(n)].fill(true);
    }
    let revs = reversals(t, me, n);
    let (mut sp_after, mut n_after, mut sp_all) = (0.0, 0.0, 0.0);
    for (f, &a) in after.iter().enumerate().skip(1) {
        let (mx, my) = pos(t, f, me);
        let (qx, qy) = pos(t, f - 1, me);
        let hd = body(t, f, me);
        let s = ((mx - qx) * hd.sin() + (my - qy) * hd.cos()).abs();
        sp_all += s;
        if a {
            sp_after += s;
            n_after += 1.0;
        }
    }
    let m = (n - 1) as f64;
    let at: Vec<usize> = (0..n).filter(|&f| revs[f]).collect();
    let rev_rate = at.len() as f64 * 100.0 / m;
    let gaps: Vec<f64> = at.windows(2).map(|w| (w[1] - w[0]) as f64).collect();
    let rev_cv = if gaps.len() >= 4 {
        let g = gaps.iter().sum::<f64>() / gaps.len() as f64;
        (gaps.iter().map(|x| (x - g).powi(2)).sum::<f64>() / gaps.len() as f64).sqrt() / g
    } else {
        -1.0
    };
    let speed_on_fire = if n_after >= 20.0 && sp_all > 0.0 && n_after / m < 0.95 {
        (sp_after / n_after) / ((sp_all - sp_after) / (m - n_after)).max(0.05)
    } else {
        -1.0
    };
    [rev_rate, rev_cv, bunching(&revs, &after), speed_on_fire]
}

/// Wave surfing and bullet shadows, from the opponent's waves (each of its bullets as a
/// circle growing from where it was fired at the bullet's speed): `wave_react`,
/// `simple_hit`, `shadow_in` and `shadow_ctrl` (see [`Features`]). A shadow is the arc, seen
/// from where the wave was fired, across which one of my bullets crossed the wave front: no
/// bullet of that wave can reach me there.
fn waves(
    t: &Track,
    me: usize,
    mine: &[&BulletTrack],
    theirs: &[&BulletTrack],
    n: usize,
) -> [f64; 4] {
    let op = 1 - me;
    let revs = reversals(t, me, n);
    let mut after = vec![false; n];
    let (mut simple, mut simple_hit) = (0.0, 0.0);
    let (mut waves, mut inside, mut ctrl) = (0.0, 0.0, 0.0);
    for e in theirs {
        let born = e.born as usize;
        if born < 1 || born >= n {
            continue;
        }
        if let Some((Some(_), _)) = aim(t, op, e, n) {
            simple += 1.0;
            if e.end.is_some_and(|x| x.1 == BulletEnd::Robot(me as u8)) {
                simple_hit += 1.0;
            }
        }
        let (sx, sy) = pos(t, born - 1, op);
        let speed = e.speed();
        let radius = |f: usize| (f + 1 - born) as f64 * speed;
        // The turn the wave passes me.
        let Some(pass) = (born..n).find(|&f| {
            let (mx, my) = pos(t, f, me);
            radius(f) >= ((mx - sx).powi(2) + (my - sy).powi(2)).sqrt()
        }) else {
            continue;
        };
        after[pass..(pass + 5).min(n)].fill(true);
        let mut arcs = Vec::new();
        for b in mine {
            let end = b.end.map_or(n, |x| x.0 as usize).min(pass + 1);
            let at = |f: usize| {
                let (x, y) = b.position(f as u32);
                (x / POS_SCALE as f64, y / POS_SCALE as f64)
            };
            for f in (b.born as usize).max(born + 1)..end {
                let (x0, y0) = at(f - 1);
                let (x1, y1) = at(f);
                let d0 = ((x0 - sx).powi(2) + (y0 - sy).powi(2)).sqrt() - radius(f - 1);
                let d1 = ((x1 - sx).powi(2) + (y1 - sy).powi(2)).sqrt() - radius(f);
                if d0.signum() != d1.signum() {
                    arcs.push(((x0 - sx).atan2(y0 - sy), (x1 - sx).atan2(y1 - sy)));
                }
            }
        }
        let (mx, my) = pos(t, pass, me);
        let bearing = (mx - sx).atan2(my - sy);
        // Between the two angles of an arc (the short way round).
        let covered = |a: f64| {
            arcs.iter()
                .any(|&(a0, a1)| angle_diff(a, a0) + angle_diff(a, a1) <= angle_diff(a0, a1) + 1e-9)
        };
        waves += 1.0;
        inside += covered(bearing) as u8 as f64;
        ctrl += [-16.0f64, -8.0, 8.0, 16.0]
            .iter()
            .filter(|d| covered(bearing + d.to_radians()))
            .count() as f64
            / 4.0;
    }
    [
        bunching(&revs, &after),
        share(simple_hit, simple),
        share(inside, waves),
        share(ctrl, waves),
    ]
}

/// Whether the tutorial surfer fails to log a hit by a bullet of `power` fired at `energy`.
///
/// RoboWiki's wave surfing tutorial (BasicGFSurfer), copied into many bots, only learns from a
/// hit if the bullet's speed and that of the wave, taken from the energy drop, are the same
/// once rounded to tenths. For powers ending in 5 hundredths the speed lies halfway between
/// two tenths, and the rounding error of the subtraction decides. The error depends on the
/// power-of-two range the energy is in, so each such power works in some ranges only: 1.95 from
/// 32 to 128, 2.65 above 64, and x.25 and x.75 never.
pub fn blind_power(power: f64, energy: f64) -> bool {
    let tenths = |p: f64| ((20.0 - 3.0 * p) * 10.0).round();
    tenths(power) != tenths(energy - (energy - power))
}

/// [`blind_power`] for a recorded shot (units of `1 / ENERGY_SCALE`). kc.mega.BeepBoop and
/// jk.mega.DrussGT fire the doubles just below 2.45 and 2.95, which work from 32 to 128 where
/// 2.45 and 2.95 themselves don't; a recording can't tell them apart, so both count.
pub fn blind_shot(power: i64, energy: i64) -> bool {
    let scale = ENERGY_SCALE as f64;
    let (p, e) = (power as f64 / scale, energy as f64 / scale);
    let below = |p: f64| f64::from_bits(p.to_bits() - 1);
    blind_power(p, e) || (matches!(power, 245 | 295) && blind_power(below(p), e))
}

/// Whether a recorded power is one that can be blind: it ends in 5 hundredths, but not in
/// .25 or .75.
pub fn can_be_blind(power: i64) -> bool {
    power % 10 == 5 && power % 50 != 25
}

macro_rules! duel {
    ($($(#[doc = $doc:literal])* $name:ident),* $(,)?) => {
        /// What a robot did in its rounds against one opponent, counted in all recordings:
        /// some behaviour is kept for a few opponents, or shows only against a few, so averages
        /// bury it and a sample of opponents misses it.
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub struct Duel {
            $($(#[doc = $doc])* pub $name: u32,)*
        }

        impl Duel {
            /// The number of counts.
            pub const LEN: usize = [$(stringify!($name)),*].len();

            /// The counts in declaration order.
            pub fn to_array(&self) -> [u32; Duel::LEN] {
                [$(self.$name),*]
            }

            pub fn from_array([$($name),*]: [u32; Duel::LEN]) -> Duel {
                Duel { $($name),* }
            }

            pub fn add(&mut self, other: &Duel) {
                $(self.$name += other.$name;)*
            }
        }
    };
}

duel! {
    /// Rounds counted.
    rounds,
    /// Shots fired.
    fired,
    /// Of those, shots that hit the opponent.
    hits,
    /// Shots hidden in wall hits. Robots see a shot only as an energy drop, and most take the
    /// largest wall damage the last speed allows off it first: a shot fired on the turn of the
    /// hit that leaves less than 0.1, the lowest bullet power, goes unseen.
    hidden,
    /// Hidden shots that hit.
    hidden_hits,
    /// Wall hits in the two turns before and the two after each shot, summed: four times what
    /// `hidden` would be about by chance.
    around,
    /// Hits by bullets of a power that can be blind ([`can_be_blind`]).
    five_hits,
    /// Hits that the tutorial surfer fails to log ([`blind_shot`]).
    blind_hits,
    /// Rounds in which it shielded: it hardly moved, shot down more than 40% of the opponent's
    /// bullets, and answered its shots clearly more than the opponent answered its own.
    shielded,
    /// Rounds with at least 80 turns of moving across the line to the opponent.
    orbits,
    /// Of those, rounds with at least 95% of such turns the same way round.
    one_way,
}

/// Bump when [`Duel::of`] changes: cached counts of another version are recomputed.
pub const DUELS_VERSION: u32 = 2;

impl Duel {
    /// One round of robot `me` (0 or 1), from its 1v1 track (no counts for other tracks).
    pub fn of(t: &Track, me: usize) -> Duel {
        let mut duel = Duel::default();
        if me > 1 || t.frames.first().is_none_or(|f| f.len() != 2) {
            return duel;
        }
        duel.rounds = 1;
        let n = both_alive(t);
        let hit = |f: usize| f < n && t.frames[f][me].state == RobotState::HitWall;
        for b in &t.bullets {
            let f = b.born as usize;
            if b.owner as usize != me || f < 3 || f >= n {
                continue;
            }
            duel.fired += 1;
            let hits = b.end.is_some_and(|e| e.1 == BulletEnd::Robot(1 - me as u8)) as u32;
            duel.hits += hits;
            if can_be_blind(b.power) {
                duel.five_hits += hits;
            }
            if blind_shot(b.power, t.frames[f - 1][me].energy) {
                duel.blind_hits += hits;
            }
            duel.around += [f - 2, f - 1, f + 1, f + 2]
                .iter()
                .filter(|&&k| hit(k))
                .count() as u32;
            if !hit(f) {
                continue;
            }
            let (x, y) = pos(t, f - 1, me);
            let (x0, y0) = pos(t, f - 2, me);
            let speed = ((x - x0).powi(2) + (y - y0).powi(2)).sqrt();
            // A wall hit costs speed / 2 - 1; the robot may have sped up by 1 since.
            let damage = ((speed + 1.0).min(8.0) / 2.0 - 1.0).max(0.0);
            if speed > 1.0 && (b.power as f64 / ENERGY_SCALE as f64) - damage < 0.1 {
                duel.hidden += 1;
                duel.hidden_hits += hits;
            }
        }
        duel.shielded = shielded(t, me, n) as u32;
        let (mut left, mut right) = (0u32, 0u32);
        for f in 1..n {
            let (x0, y0) = pos(t, f - 1, me);
            let (x, y) = pos(t, f, me);
            let (ox, oy) = pos(t, f - 1, 1 - me);
            let (dx, dy) = (ox - x0, oy - y0);
            let across = ((x - x0) * dy - (y - y0) * dx) / dx.hypot(dy).max(1e-9);
            if across > 1.0 {
                right += 1;
            } else if across < -1.0 {
                left += 1;
            }
        }
        if left + right >= 80 {
            duel.orbits = 1;
            duel.one_way = (left.max(right) * 100 >= (left + right) * 95) as u32;
        }
        duel
    }

    /// Whether it hid its shots from this opponent: at least 10 and a tenth of them, and far
    /// more than its wall hits around its shots (a robot that scrapes along walls hits them
    /// at any time). With 5, one of the 286,000 sides of pairings passed by chance.
    pub fn hides(&self) -> bool {
        self.hidden >= 10 && self.hidden * 10 >= self.fired && self.hidden * 4 > self.around * 3
    }

    /// Whether this opponent fell for the hidden shots: they hit at least twice as often as
    /// the others.
    fn fools(&self) -> bool {
        self.hides()
            && self.hidden >= 20
            && self.hidden_hits >= 10
            && self.hidden_hits * (self.fired - self.hidden)
                >= 2 * (self.hits - self.hidden_hits) * self.hidden
    }

    /// Whether it shielded against this opponent: in two rounds and half of them.
    pub fn shields(&self) -> bool {
        self.shielded >= 2 && self.shielded * 2 >= self.rounds
    }
}

/// Whether `me` bullet-shielded in a round of `n` turns. Standing opposite a shielder, a robot
/// that doesn't move either sees the same bullets collide: the one that answers shots shields.
fn shielded(t: &Track, me: usize, n: usize) -> bool {
    if n < 20 {
        return false;
    }
    let fired = |r: usize| {
        t.bullets
            .iter()
            .filter(move |b| b.owner as usize == r && (b.born as usize) < n)
    };
    let op = 1 - me;
    let (stopped, theirs) = fired(op).fold((0, 0), |(s, n), b| {
        let stopped = b.end.is_some_and(|e| e.1 == BulletEnd::Bullet);
        (s + stopped as usize, n + 1)
    });
    if stopped * 10 <= theirs * 4 {
        return false;
    }
    let still = (1..n)
        .filter(|&f| {
            let ((x0, y0), (x, y)) = (pos(t, f - 1, me), pos(t, f, me));
            (x - x0).hypot(y - y0) < 0.5
        })
        .count();
    // Share of shots within 3 turns after one of the other's.
    let answers = |r: usize| {
        let (answers, shots) = fired(r).fold((0.0, 0.0f64), |(a, n), b| {
            let answer = fired(1 - r).any(|o| o.born <= b.born && b.born <= o.born + 3);
            (a + answer as u8 as f64, n + 1.0)
        });
        answers / shots.max(1.0)
    };
    still as f64 > 0.85 * (n - 1) as f64 && answers(me) > answers(op) + 0.2
}

/// What a bot's recorded pairings show, for the tags that are judged per opponent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Traits {
    /// Hides its shots from at least one opponent ([`Duel::hides`]).
    pub hides_shots: bool,
    /// Bullet-shields against at least one opponent ([`Duel::shields`]).
    pub shields: bool,
    /// At least half of its hits (of 100 or more) are of powers that can be blind. Hits, not
    /// shots: the surfer only learns from hits, and bots fire many 0.1 bullets that miss.
    pub blind_powers: bool,
    /// Orbits one way in a quarter of its rounds against opponents whose hits are blind, at
    /// least ten times as often as against others: hits by such bullets teach it nothing.
    pub tutorial_surfer: bool,
    /// At least two bots shield against it, and half of the shielders it met.
    pub shieldable: bool,
    /// Hidden shots hit it at least twice as often as others from the same bot.
    pub misses_hidden_shots: bool,
}

/// The traits of each bot, from the pairings of any two bots `[a, b]` with the counts of `a`
/// and of `b`.
pub fn traits<'a>(pairings: &[([&'a str; 2], [Duel; 2])]) -> BTreeMap<&'a str, Traits> {
    #[derive(Default)]
    struct Sums {
        hits: u32,
        five_hits: u32,
        /// `[one_way, orbits]` against opponents whose hits are blind, and against others.
        blind: [u32; 2],
        seen: [u32; 2],
        shielders_met: u32,
        shielded_by: u32,
    }
    // Each side of each pairing: the bot, its opponent, its counts and the opponent's.
    let sides = || {
        pairings
            .iter()
            .flat_map(|&([a, b], [x, y])| [(a, b, x, y), (b, a, y, x)])
    };
    let shielders: BTreeSet<&str> = sides()
        .filter(|(_, _, mine, _)| mine.shields())
        .map(|(bot, ..)| bot)
        .collect();
    let mut all: BTreeMap<&str, (Traits, Sums)> = BTreeMap::new();
    for (bot, opp, mine, theirs) in sides() {
        let (traits, sums) = all.entry(bot).or_default();
        traits.hides_shots |= mine.hides();
        traits.misses_hidden_shots |= theirs.fools();
        sums.hits += mine.hits;
        sums.five_hits += mine.five_hits;
        if theirs.hits >= 10 {
            let orbits = [mine.one_way, mine.orbits];
            let sum = if theirs.blind_hits * 100 >= theirs.hits * 95 {
                Some(&mut sums.blind)
            } else if theirs.blind_hits * 2 < theirs.hits {
                Some(&mut sums.seen)
            } else {
                None
            };
            for (sum, n) in sum.into_iter().flatten().zip(orbits) {
                *sum += n;
            }
        }
        if shielders.contains(opp) {
            sums.shielders_met += 1;
            sums.shielded_by += theirs.shields() as u32;
        }
    }
    all.into_iter()
        .map(|(bot, (mut traits, s))| {
            traits.shields = shielders.contains(bot);
            traits.blind_powers = s.hits >= 100 && s.five_hits * 2 >= s.hits;
            let ([one_way, orbits], [seen_one_way, seen_orbits]) = (s.blind, s.seen);
            traits.tutorial_surfer = orbits >= 10
                && seen_orbits >= 10
                && one_way * 4 >= orbits
                && u64::from(one_way) * u64::from(seen_orbits)
                    >= 10 * u64::from(seen_one_way) * u64::from(orbits);
            traits.shieldable = s.shielded_by >= 2 && s.shielded_by * 2 >= s.shielders_met;
            (bot, traits)
        })
        .collect()
}

/// Rounds a bot needs for tags.
pub const MIN_ROUNDS: usize = 6;
/// Rounds without shielding a bot needs for the shadow tag.
const MIN_SHADOW_ROUNDS: usize = 10;

/// A bot's behaviour over its rounds: the features' means weighted by round length (rounds
/// that don't give a feature left out; `-1` if none does), and two per-round counts.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Profile {
    pub mean: Features,
    pub rounds: usize,
    /// Share of rounds with bullet shielding: standing still and answering each shot, or
    /// stopping the opponent's bullets with tiny ones.
    pub shield_rounds: f64,
    /// How much more often than the control it is in its bullets' shadows, from rounds
    /// without shielding (`-1` with fewer than 10).
    pub shadow_lift: f64,
    /// From all its recordings ([`traits`]), so the caller sets it (default from
    /// [`Profile::of`]).
    pub traits: Traits,
}

impl Profile {
    /// `None` with fewer than [`MIN_ROUNDS`] rounds.
    pub fn of(rounds: &[Features]) -> Option<Profile> {
        if rounds.len() < MIN_ROUNDS {
            return None;
        }
        let rows: Vec<Vec<f64>> = rounds.iter().map(Features::to_array).collect();
        let approach = Features::NAMES.iter().position(|&c| c == "approach");
        let mean: Vec<f64> = (0..Features::NAMES.len())
            .map(|c| {
                let (mut sum, mut weight) = (0.0, 0.0);
                for (row, r) in rows.iter().zip(rounds) {
                    if row[c] >= 0.0 || Some(c) == approach {
                        let w = r.turns.max(1.0);
                        sum += row[c] * w;
                        weight += w;
                    }
                }
                if weight > 0.0 { sum / weight } else { -1.0 }
            })
            .collect();
        let shield_rounds = rounds
            .iter()
            .filter(|r| {
                (r.still > 0.85 && r.shield_react > 0.9) || (r.opp_bb > 0.4 && r.power < 0.3)
            })
            .count() as f64
            / rounds.len() as f64;
        // A shielder's bullets meet the waves anyway.
        let moving: Vec<&Features> = rounds
            .iter()
            .filter(|r| r.still < 0.5 && r.opp_bb < 0.4 && r.shadow_ctrl >= 0.0)
            .collect();
        let si: f64 = moving.iter().map(|r| r.shadow_in).sum();
        let sc: f64 = moving.iter().map(|r| r.shadow_ctrl).sum();
        Some(Profile {
            mean: Features::from_array(&mean).expect("one mean per feature"),
            rounds: rounds.len(),
            shield_rounds,
            shadow_lift: if sc > 0.0 && moving.len() >= MIN_SHADOW_ROUNDS {
                si / sc
            } else {
                -1.0
            },
            traits: Traits::default(),
        })
    }
}

/// A tag: id, name and description, as the site shows them.
pub struct Tag {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    rule: fn(&Profile) -> bool,
}

/// Drives into its opponent.
fn rams(p: &Profile) -> bool {
    p.mean.rams > 8.0 && p.mean.approach > 1.5
}

/// Shields in most battles.
fn shields_most(p: &Profile) -> bool {
    p.shield_rounds >= 0.6 && p.mean.opp_bb > 0.3
}

/// The tags, most telling first (the site's legend order); those about what works against a
/// bot come last, so the map colours a bot by what it does itself if it can.
pub const TAGS: &[Tag] = &[
    Tag {
        id: "rammer",
        name: "Rammer",
        description: "Drives into its opponent: frequent collisions while closing in.",
        rule: rams,
    },
    Tag {
        id: "shielder",
        name: "Bullet shielder",
        description: "Stands still and shoots the opponent's bullets out of the air in most battles.",
        rule: shields_most,
    },
    Tag {
        id: "situational-shielder",
        name: "Shields when it can",
        description: "Shoots the opponent's bullets out of the air against at least one opponent (mostly simple guns), moves against others.",
        rule: |p| {
            !shields_most(p) && (p.traits.shields || p.shield_rounds >= 0.2 && p.mean.opp_bb > 0.3)
        },
    },
    Tag {
        id: "shot-hider",
        name: "Hides its shots",
        description: "Fires at the moment it bumps into a wall, so the opponent takes the energy drop for wall damage (against at least one opponent).",
        rule: |p| p.traits.hides_shots,
    },
    Tag {
        id: "blind-powers",
        name: "Surfer-blind powers",
        description: "Most of its hits are of powers like 1.95, ending in 5 hundredths: surfers copied from the RoboWiki tutorial often fail to register those, through a rounding error.",
        rule: |p| p.traits.blind_powers,
    },
    Tag {
        id: "surfer",
        name: "Wave surfer",
        description: "Reacts to each enemy bullet's wave as it passes, and simple aim rarely hits it.",
        rule: |p| {
            (0.0..=0.12).contains(&p.mean.simple_hit)
                && p.mean.wave_react >= 1.3
                && p.mean.still < 0.3
                && p.mean.rams < 8.0
        },
    },
    Tag {
        id: "shadower",
        name: "Bullet shadows",
        description: "Moves into the gaps its own bullets cut in the enemy's waves.",
        rule: |p| {
            p.shadow_lift >= 2.6
                && p.mean.shadow_in >= 0.1
                && p.mean.dist > 330.0
                && (0.0..=0.15).contains(&p.mean.simple_hit)
                && p.mean.rams < 8.0
        },
    },
    Tag {
        id: "mirror",
        name: "Mirror",
        description: "Moves to the point opposite its opponent, copying its movement.",
        rule: |p| p.mean.mirror_vel > 0.6,
    },
    Tag {
        id: "head-on-gun",
        name: "Head-on gun",
        description: "Most shots aim straight at where the opponent is.",
        rule: |p| p.mean.gun_hot > 0.6 && p.shield_rounds < 0.2,
    },
    Tag {
        id: "linear-gun",
        name: "Linear gun",
        description: "Many shots lead the opponent along its current course (linear or circular aim).",
        rule: |p| p.mean.gun_lin.max(p.mean.gun_circ) > 0.3 && p.mean.gun_hot < 0.3,
    },
    Tag {
        id: "stop-and-go",
        name: "Stop and go",
        description: "Mostly still; moves when the opponent fires.",
        rule: |p| p.mean.speed_on_fire > 2.0 && p.mean.still > 0.2 && p.shield_rounds < 0.2,
    },
    Tag {
        id: "dodger",
        name: "Dodges on fire",
        description: "Changes direction right after the opponent fires, more than chance.",
        rule: |p| p.mean.fire_react > 1.7 && p.mean.rams < 8.0,
    },
    Tag {
        id: "oscillator",
        name: "Oscillator",
        description: "Reverses direction at a regular rhythm.",
        rule: |p| (0.0..0.35).contains(&p.mean.rev_cv) && p.mean.rev_rate > 1.5,
    },
    Tag {
        id: "wall-hugger",
        name: "Wall-hugger",
        description: "Spends most of the battle along the walls.",
        rule: |p| p.mean.wall > 0.7 && p.mean.corner < 0.5,
    },
    Tag {
        id: "close-fighter",
        name: "Close fighter",
        description: "Fights at close range (under 225 pixels on average) without ramming.",
        rule: |p| p.mean.dist < 225.0 && !rams(p),
    },
    Tag {
        id: "rarely-fires",
        name: "Rarely fires",
        description: "Fires fewer than 3 shots per 100 turns; most bots fire 5 to 7.",
        rule: |p| p.mean.fire_rate < 3.0,
    },
    Tag {
        id: "stationary",
        name: "Stationary",
        description: "Hardly moves.",
        rule: |p| p.mean.still > 0.7,
    },
    Tag {
        id: "tutorial-surfer",
        name: "Blind surfer",
        description: "Keeps circling one way when hit by surfer-blind powers, as surfers copied from the RoboWiki tutorial do: it doesn't register those hits.",
        rule: |p| p.traits.tutorial_surfer,
    },
    Tag {
        id: "shieldable",
        name: "Can be shielded",
        description: "Its bullets are easy to predict: at least two bullet shielders, and half of those it met, shoot them out of the air.",
        rule: |p| p.traits.shieldable,
    },
    Tag {
        id: "misses-hidden-shots",
        name: "Misses hidden shots",
        description: "Shots fired at the moment of a wall hit go unseen: they hit it at least twice as often as the same bot's other shots.",
        rule: |p| p.traits.misses_hidden_shots,
    },
];

/// The ids of the tags a profile earns, in [`TAGS`] order.
pub fn tags(profile: &Profile) -> Vec<&'static str> {
    TAGS.iter()
        .filter(|t| (t.rule)(profile))
        .map(|t| t.id)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RobotFrame;

    /// A 400-turn round in which robot 0 drives at the left wall, brakes into it and backs
    /// off, every 20 turns, firing `offset` turns after each hit; robot 1 stands still.
    fn bumper(offset: i64, power: f64) -> Track {
        // Distance to the wall over a cycle: 1 px of gap closed from speed 4 at speed 2.
        let gap = |k: i64| match k {
            0 => 0,
            1..=9 => 4 * k,
            _ => (19 - k) * 4 + 2,
        };
        let frames = (0..400i64)
            .map(|t| {
                let k = t % 20;
                vec![
                    RobotFrame {
                        state: if t > 0 && k == 0 {
                            RobotState::HitWall
                        } else {
                            RobotState::Active
                        },
                        x: (18 + gap(k)) * POS_SCALE,
                        y: 300 * POS_SCALE,
                        energy: 100,
                        ..Default::default()
                    },
                    RobotFrame {
                        x: 700 * POS_SCALE,
                        y: 300 * POS_SCALE,
                        energy: 100,
                        ..Default::default()
                    },
                ]
            })
            .collect();
        let bullets = (1..19)
            .map(|i| BulletTrack {
                owner: 0,
                born: (i * 20 + offset) as u32,
                x: 18 * POS_SCALE,
                y: 300 * POS_SCALE,
                heading: BULLET_ANGLE_STEPS / 4,
                power: (power * ENERGY_SCALE as f64) as i64,
                end: None,
            })
            .collect();
        Track {
            engine_version: 1,
            width: 800,
            height: 600,
            gun_cooling_milli: 100,
            frames,
            bullets,
        }
    }

    #[test]
    fn a_shot_on_the_turn_of_a_wall_hit_is_hidden_if_the_damage_could_explain_it() {
        let shots = |offset, power| Duel::of(&bumper(offset, power), 0);
        // The speed before is 4: at most 1.5 of damage, so 1.59 leaves 0.09.
        let hider = shots(0, 1.59);
        assert_eq!((hider.fired, hider.hidden, hider.around), (18, 18, 0));
        assert!(hider.hides());
        assert_eq!(shots(0, 1.7).hidden, 0);
        // A turn off, the opponent sees it.
        for offset in [-1, 1] {
            let s = shots(offset, 1.59);
            assert_eq!((s.fired, s.hidden, s.around), (18, 0, 18), "{offset}");
        }
        assert_eq!(Duel::of(&bumper(0, 1.59), 1).fired, 0);
    }

    #[test]
    fn hiding_takes_enough_shots_that_are_no_chance_hits() {
        let shots = |fired, hidden, around| Duel {
            fired,
            hidden,
            around,
            ..Default::default()
        };
        assert!(shots(100, 10, 0).hides());
        assert!(!shots(23, 9, 1).hides(), "too few");
        assert!(!shots(101, 10, 0).hides(), "too rare");
        assert!(!shots(20, 18, 72).hides(), "scrapes along a wall");
    }

    /// Simulated from 100 energy: the powers whose hits the tutorial surfer misses.
    #[test]
    fn blind_powers_depend_on_the_energy() {
        let blind = |energy: f64| -> Vec<i64> {
            (10..=300)
                .filter(|&p| blind_power(p as f64 / 100.0, energy))
                .collect()
        };
        assert_eq!(
            blind(100.0),
            [15, 45, 65, 95, 115, 145, 165, 195, 215, 265],
            "from 64 to 128"
        );
        assert_eq!(
            blind(50.0),
            [35, 45, 85, 95, 135, 145, 185, 195, 235, 285],
            "from 32 to 64"
        );
        for e in [140.0, 100.0, 50.0, 20.0, 10.0] {
            assert!(blind(e).iter().all(|&p| can_be_blind(p)), "{e}");
        }
    }

    #[test]
    fn the_double_below_2_45_is_blind_where_2_45_is_not() {
        assert!(!blind_power(2.45, 100.0));
        assert!(blind_power(2.45, 140.0));
        // What kc.mega.BeepBoop fires, and jk.mega.DrussGT.
        assert!(blind_power(2.4499999999999997, 99.69999999999999));
        assert!(blind_power(2.9499999999999997, 100.0));
        assert!(!blind_power(2.9499999999999997, 140.0));
        // Any difference that isn't a rounding error can't be missed.
        assert!(!blind_power(2.449999, 100.0));
        assert!(!blind_power(1.949999, 100.0));
        // A recording can't tell them apart.
        assert!(blind_shot(245, 10_000) && blind_shot(295, 10_000));
        assert!(blind_shot(195, 10_000) && !blind_shot(195, 14_000));
        assert!(!blind_shot(200, 10_000) && !blind_shot(275, 10_000));
    }

    #[test]
    fn duel_counts_hits_by_power() {
        let mut track = bumper(1, 1.95);
        for (i, b) in track.bullets.iter_mut().enumerate() {
            b.power = [195, 150, 225][i % 3];
            if i < 9 {
                b.end = Some((b.born + 5, BulletEnd::Robot(1), 0, 0));
            }
        }
        for f in &mut track.frames {
            f[0].energy = 100 * ENERGY_SCALE;
        }
        let d = Duel::of(&track, 0);
        assert_eq!((d.fired, d.hits, d.five_hits, d.blind_hits), (18, 9, 3, 3));
        assert_eq!(Duel::from_array(d.to_array()), d);
    }

    /// Robot 0 stands still and shoots down each of robot 1's bullets 2 turns after it was
    /// fired; robot 1 moves if `moves`.
    fn shielding(moves: bool) -> Track {
        let mut track = bumper(0, 0.1);
        for (t, f) in track.frames.iter_mut().enumerate() {
            f[0] = RobotFrame {
                x: 100 * POS_SCALE,
                y: 300 * POS_SCALE,
                ..Default::default()
            };
            if moves {
                f[1].y = (100 + (t as i64 % 80) * 5) * POS_SCALE;
            }
        }
        let theirs: Vec<BulletTrack> = track
            .bullets
            .iter()
            .map(|b| BulletTrack {
                owner: 1,
                born: b.born - 2,
                end: Some((b.born + 8, BulletEnd::Bullet, 0, 0)),
                ..b.clone()
            })
            .collect();
        for b in &mut track.bullets {
            b.end = Some((b.born + 8, BulletEnd::Bullet, 0, 0));
        }
        track.bullets.extend(theirs);
        track
    }

    #[test]
    fn the_still_robot_that_answers_shots_shields() {
        for moves in [true, false] {
            let t = shielding(moves);
            assert_eq!(Duel::of(&t, 0).shielded, 1);
            assert_eq!(Duel::of(&t, 1).shielded, 0, "moves: {moves}");
        }
    }

    #[test]
    fn one_way_orbits_are_counted() {
        // Robot 1 circles robot 0, turning back every `back` turns.
        let orbit = |back: usize| {
            let mut t = bumper(0, 0.1);
            let mut a = 0.0f64;
            for (i, f) in t.frames.iter_mut().enumerate() {
                a += if (i / back).is_multiple_of(2) {
                    0.03
                } else {
                    -0.03
                };
                f[0] = RobotFrame {
                    x: 400 * POS_SCALE,
                    y: 300 * POS_SCALE,
                    ..Default::default()
                };
                f[1].x = ((400.0 + 200.0 * a.sin()) * POS_SCALE as f64) as i64;
                f[1].y = ((300.0 + 200.0 * a.cos()) * POS_SCALE as f64) as i64;
            }
            let d = Duel::of(&t, 1);
            (d.orbits, d.one_way)
        };
        assert_eq!(orbit(1000), (1, 1));
        assert_eq!(orbit(40), (1, 0));
    }

    #[test]
    fn traits_of_both_sides() {
        let shields = Duel {
            rounds: 4,
            shielded: 2,
            ..Default::default()
        };
        let plain = Duel {
            rounds: 4,
            fired: 100,
            hits: 20,
            orbits: 20,
            ..Default::default()
        };
        let blind = Duel {
            five_hits: 20,
            blind_hits: 20,
            ..plain
        };
        let circles = Duel {
            one_way: 10,
            ..plain
        };
        let hider = Duel {
            fired: 100,
            hits: 30,
            hidden: 50,
            hidden_hits: 25,
            ..plain
        };
        let mut pairings = vec![
            // Two shielders are needed: once isn't enough for the victim.
            (["shield1", "victim"], [shields, plain]),
            (["shield2", "victim"], [shields, plain]),
            (["once", "shield1"], [plain, shields]),
            (["blind", "surfer"], [blind, circles]),
            (["plain", "surfer"], [plain, plain]),
            (["blind", "plain"], [blind, plain]),
            (["hider", "fooled"], [hider, plain]),
            (
                ["hider", "wise"],
                [
                    Duel {
                        hidden_hits: 15,
                        ..hider
                    },
                    plain,
                ],
            ),
        ];
        pairings.extend(["p1", "p2", "p3", "p4"].map(|p| (["blind", p], [blind, plain])));
        let t = traits(&pairings);
        let with = |f: fn(&Traits) -> bool| -> Vec<&str> {
            t.iter().filter(|(_, t)| f(t)).map(|(b, _)| *b).collect()
        };
        assert_eq!(with(|t| t.shields), ["shield1", "shield2"]);
        assert_eq!(with(|t| t.shieldable), ["victim"]);
        assert_eq!(with(|t| t.blind_powers), ["blind"]);
        assert_eq!(with(|t| t.tutorial_surfer), ["surfer"]);
        assert_eq!(with(|t| t.hides_shots), ["hider"]);
        assert_eq!(with(|t| t.misses_hidden_shots), ["fooled"]);
    }

    #[test]
    fn shielding_one_opponent_is_enough_for_the_tag() {
        let mut p = Profile::default();
        let tag = "situational-shielder";
        assert!(!tags(&p).contains(&tag));
        p.traits.shields = true;
        assert!(tags(&p).contains(&tag));
        // In most rounds it is the shielder's tag instead.
        p.shield_rounds = 0.8;
        p.mean.opp_bb = 0.8;
        assert!(tags(&p).contains(&"shielder") && !tags(&p).contains(&tag));
    }

    #[test]
    fn close_fighters_and_bots_that_rarely_fire() {
        let round = features(&bumper(0, 1.0), 0).unwrap();
        // 18 shots in 399 turns.
        assert!((round.fire_rate - 4.51).abs() < 0.01, "{}", round.fire_rate);
        let tagged = |f: fn(&mut Features)| {
            let mut round = round;
            f(&mut round);
            tags(&Profile::of(&[round; MIN_ROUNDS]).unwrap())
        };
        let (close, rare) = ("close-fighter", "rarely-fires");
        let far = tagged(|_| {});
        assert!(!far.contains(&close) && !far.contains(&rare));
        assert!(tagged(|f| f.dist = 200.0).contains(&close));
        let rammer = tagged(|f| (f.dist, f.rams, f.approach) = (100.0, 20.0, 2.0));
        assert!(rammer.contains(&"rammer") && !rammer.contains(&close));
        assert!(tagged(|f| f.fire_rate = 2.0).contains(&rare));
        // Never firing counts too.
        assert!(tagged(|f| f.fire_rate = 0.0).contains(&rare));
    }
}
