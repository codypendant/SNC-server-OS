//! How long a checkpoint may walk in one turn of its shard (src/core/ckpt_pacer.h, docs/S2_PACING.md). Pure: it reads
//! only its arguments, and decides when an object is visited, never whether.

/// Times are in nanoseconds. The pressure marks are in percent: of the WAL flush time learned before the checkpoint,
/// and of the follow-ups a shard lets wait.
#[derive(Clone, Copy, Debug)]
pub struct Config {
    pub walk_min: u64,
    /// The most without a need to catch up.
    pub walk_max: u64,
    /// The most ever.
    pub walk_ceiling: u64,
    pub walk_step: u64,
    /// The budget changes at most once in this time.
    pub update: u64,
    pub wal_high: u64,
    pub wal_low: u64,
    pub backlog_high: u64,
    pub backlog_low: u64,
    /// When the checkpoint should be over; 0: whenever.
    pub target: u64,
    /// The age from which it is degraded; 0: none.
    pub max_age: u64,
    /// The percentage of `max_age` that warns.
    pub warn: u64,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            walk_min: 20_000,
            walk_max: 100_000,
            walk_ceiling: 250_000,
            walk_step: 10_000,
            update: 1_000_000,
            wal_high: 200,
            wal_low: 125,
            backlog_high: 50,
            backlog_low: 25,
            target: 30_000_000_000,
            max_age: 300_000_000_000,
            warn: 80,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pressure {
    Low = 0,
    Hold = 1,
    High = 2,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Age {
    Ok = 0,
    Warn = 1,
    Degraded = 2,
}

#[derive(Clone, Copy, Default)]
pub struct Signals {
    pub now: u64,
    pub wal_ewma: u64,
    /// 0: unknown.
    pub wal_baseline: u64,
    pub backlog: u64,
    pub backlog_cap: u64,
    /// Objects visited, of how many.
    pub done: u64,
    pub total: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct Pacer {
    pub walk: u64,
    pub catch_up: bool,
    pub pressure: Pressure,
    pub age: Age,
    pub past_target: bool,
    started: u64,
    updated: u64,
}

pub fn pressure(c: &Config, g: &Signals) -> Pressure {
    let wal = (g.wal_ewma * 100).checked_div(g.wal_baseline).unwrap_or(0);
    let backlog = (g.backlog * 100).checked_div(g.backlog_cap).unwrap_or(0);
    if wal > c.wal_high || backlog > c.backlog_high {
        Pressure::High
    } else if wal < c.wal_low && backlog < c.backlog_low {
        Pressure::Low
    } else {
        Pressure::Hold
    }
}

impl Pacer {
    pub fn new(c: &Config, now: u64) -> Pacer {
        Pacer {
            walk: c.walk_min,
            catch_up: false,
            pressure: Pressure::Hold,
            age: Age::Ok,
            past_target: false,
            started: now,
            updated: now,
        }
    }

    /// Less of the walk is done than of the time to the target is gone.
    fn behind(&self, c: &Config, g: &Signals) -> bool {
        let elapsed = g.now.saturating_sub(self.started);
        c.target != 0
            && g.done < g.total
            && (elapsed >= c.target
                || u128::from(g.done) * u128::from(c.target) < u128::from(g.total) * u128::from(elapsed))
    }

    pub fn step(&mut self, c: &Config, g: &Signals) {
        let elapsed = g.now.saturating_sub(self.started);
        self.past_target |= c.target != 0 && elapsed > c.target;
        self.age = if c.max_age != 0 && elapsed >= c.max_age {
            Age::Degraded
        } else if c.max_age != 0 && u128::from(elapsed) * 100 >= u128::from(c.max_age) * u128::from(c.warn) {
            Age::Warn
        } else {
            Age::Ok
        };
        self.pressure = pressure(c, g);
        self.catch_up = self.behind(c, g);
        if g.now.saturating_sub(self.updated) < c.update {
            return;
        }
        self.updated = g.now;
        let calm = self.walk.min(c.walk_max);
        self.walk = match self.pressure {
            _ if self.catch_up => (self.walk + c.walk_step).min(c.walk_ceiling),
            Pressure::High => calm / 2,
            Pressure::Low => (calm + c.walk_step).min(c.walk_max),
            Pressure::Hold => calm,
        }
        .max(c.walk_min);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const C: Config = Config {
        walk_min: 10,
        walk_max: 100,
        walk_ceiling: 200,
        walk_step: 10,
        update: 5,
        wal_high: 200,
        wal_low: 125,
        backlog_high: 50,
        backlog_low: 25,
        target: 1000,
        max_age: 4000,
        warn: 50,
    };

    fn sig(now: u64, wal: u64, backlog: u64, done: u64, total: u64) -> Signals {
        Signals { now, wal_ewma: wal, wal_baseline: 100, backlog, backlog_cap: 1024, done, total }
    }

    /// The traces of P1 in tests/test_s2_pacing.cpp.
    #[test]
    fn it_does_what_the_controller_of_cxx_does() {
        let mut p = Pacer::new(&C, 0);
        for t in 1..=70 {
            p.step(&C, &sig(t, 100, 0, 1, 1));
            assert_eq!((p.pressure, p.walk), (Pressure::Low, (10 + 10 * (t / 5)).min(100)));
        }
        let mut t = 70;
        for want in [50, 25, 12, 10, 10, 10] {
            for _ in 0..5 {
                t += 1;
                p.step(&C, &sig(t, 300, 0, 1, 1));
            }
            assert_eq!((p.pressure, p.walk), (Pressure::High, want));
        }
        p.walk = 40;
        for (wal, backlog) in [(150, 0), (190, 0), (130, 0), (100, 300), (199, 260), (126, 0), (100, 500)] {
            t += 5;
            p.step(&C, &sig(t, wal, backlog, 1, 1));
            assert_eq!((p.pressure, p.walk), (Pressure::Hold, 40));
        }
        let marks = [(100, 600), (100, 200), (201, 0), (124, 255), (124, 256)];
        let at = marks.map(|(wal, backlog)| pressure(&C, &sig(0, wal, backlog, 1, 1)));
        assert_eq!(at, [Pressure::High, Pressure::Low, Pressure::High, Pressure::Low, Pressure::Hold]);
        let unknown = |backlog| pressure(&C, &Signals { wal_baseline: 0, ..sig(0, 100_000, backlog, 1, 1) });
        assert_eq!((unknown(0), unknown(600)), (Pressure::Low, Pressure::High));

        let mut p = Pacer::new(&C, 1000);
        for (now, wal, want) in [(1004, 100, 10), (1005, 100, 20), (1009, 300, 20), (1010, 300, 10)] {
            p.step(&C, &sig(now, wal, 0, 1, 1));
            assert_eq!(p.walk, want, "at {now}");
        }

        let mut p = Pacer::new(&C, 0);
        for k in 1..=60 {
            p.step(&C, &sig(5 * k, 300, 900, 0, 1000));
            assert_eq!((p.catch_up, p.pressure, p.walk), (true, Pressure::High, (10 + 10 * k).min(200)));
        }
        p.step(&C, &sig(305, 100, 0, 400, 1000));
        assert_eq!((p.catch_up, p.walk), (false, 100));
        p.walk = 200;
        p.step(&C, &sig(310, 300, 0, 400, 1000));
        assert_eq!(p.walk, 50);
        let behind = |now, done| Pacer::new(&C, 0).behind(&C, &sig(now, 100, 0, done, 1000));
        assert_eq!(
            [behind(500, 500), behind(500, 499), behind(1000, 999), behind(5000, 1000)],
            [false, true, true, false]
        );

        let mut p = Pacer::new(&C, 0);
        let ages = [(1000, false, Age::Ok), (1001, true, Age::Ok), (1999, true, Age::Ok), (2000, true, Age::Warn)];
        for (now, past, age) in ages.into_iter().chain([(3999, true, Age::Warn), (4000, true, Age::Degraded)]) {
            p.step(&C, &sig(now, 100, 0, 1000, 1000));
            assert_eq!((p.past_target, p.age), (past, age), "at {now}");
        }
        let none = Config { target: 0, max_age: 0, ..C };
        let mut p = Pacer::new(&none, 0);
        p.step(&none, &sig(1 << 30, 100, 0, 0, 1000));
        assert_eq!((p.catch_up, p.past_target, p.age), (false, false, Age::Ok));
    }

    #[test]
    fn the_budget_stays_in_its_bounds() {
        let mut x = 0x9e37_79b9_7f4a_7c15u64;
        let mut rnd = |n| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x % n
        };
        let (mut p, mut now) = (Pacer::new(&C, 0), 0);
        for _ in 0..200_000 {
            now += rnd(4);
            let before = p.updated;
            let wal_baseline = if rnd(4) == 0 { 0 } else { 100 };
            p.step(&C, &Signals { wal_baseline, ..sig(now, rnd(400), rnd(1100), rnd(1001), 1000) });
            assert!((C.walk_min..=C.walk_ceiling).contains(&p.walk));
            assert!(p.catch_up || p.updated == before || p.walk <= C.walk_max);
            if now > 3000 {
                (p, now) = (Pacer::new(&C, 0), 0);
            }
        }
    }
}
