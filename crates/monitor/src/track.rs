//! What is known about one device, from one answer to the next. No clock, no database, no network.

use base::MINUTE;

/// So many lost answers in a row are a loss, so many good ones in a row end it.
pub const LOST: u32 = 3;
pub const BACK: u32 = 2;
/// Minutes in a row above the usual value before a device is slow.
const SLOW: u32 = 5;

#[derive(Clone, Debug, Default)]
pub struct Track {
    /// Nothing until the device has answered for the first time.
    pub up: Option<bool>,
    pub since: i64,
    pub first_up: Option<i64>,
    pub last_at: i64,
    pub last_ms: Option<f64>,
    pub usual: Option<f64>,
    pub slow_since: Option<i64>,
    /// Lost answers in a row that make a loss; [`LOST`] when nobody said otherwise.
    pub misses: Option<u32>,
    slow_minutes: u32,
    row: u32,
    row_from: i64,
    minute: Minute,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Minute {
    pub start: i64,
    pub sent: u32,
    pub lost: u32,
    sum: f64,
    pub max: f64,
}

impl Minute {
    pub fn avg(&self) -> Option<f64> {
        (self.sent > self.lost).then(|| self.sum / f64::from(self.sent - self.lost))
    }
}

impl Track {
    /// Takes one result. Returns true when the device went away or came back.
    pub fn answer(&mut self, at: i64, ms: Option<f64>) -> bool {
        self.last_at = at;
        self.last_ms = ms;
        if self.minute.sent == 0 {
            self.minute.start = at - at.rem_euclid(MINUTE);
        }
        self.minute.sent += 1;
        match ms {
            Some(v) => {
                self.minute.sum += v;
                self.minute.max = self.minute.max.max(v);
            }
            None => self.minute.lost += 1,
        }
        let good = ms.is_some();
        match self.up {
            None if good => {
                (self.up, self.since, self.first_up, self.row) = (Some(true), at, Some(at), 0);
                return true;
            }
            // It never answered: that is a question about its address, not a loss.
            None => return false,
            Some(up) if up == good => {
                self.row = 0;
                return false;
            }
            Some(_) => {}
        }
        if self.row == 0 {
            self.row_from = at;
        }
        self.row += 1;
        if self.row < if good { BACK } else { self.misses.unwrap_or(LOST) } {
            return false;
        }
        (self.up, self.since, self.row) = (Some(good), self.row_from, 0);
        if !good {
            (self.slow_since, self.slow_minutes) = (None, 0);
        }
        true
    }

    /// Goes on after a time in which nobody asked: what was true before says nothing now, so the device
    /// counts as connected until it is silent again.
    pub fn resume(&mut self, now: i64) {
        self.up = self.first_up.map(|_| true);
        (self.since, self.row, self.last_ms) = (now, 0, None);
        (self.slow_since, self.slow_minutes) = (None, 0);
    }

    /// The next question comes sooner while the answer is in doubt.
    pub fn in_doubt(&self) -> bool {
        self.row > 0
    }

    /// Closes the minute that is over, if `now` is in another one.
    pub fn minute_over(&mut self, now: i64) -> Option<Minute> {
        let start = now - now.rem_euclid(MINUTE);
        if self.minute.start == start {
            return None;
        }
        let done = std::mem::replace(&mut self.minute, Minute { start, ..Minute::default() });
        if done.sent == 0 {
            return None;
        }
        if let (Some(avg), Some(usual)) = (done.avg(), self.usual) {
            if avg > slow_from(usual) {
                self.slow_minutes += 1;
                if self.slow_minutes == SLOW {
                    self.slow_since = Some(done.start - i64::from(SLOW - 1) * MINUTE);
                }
            } else {
                (self.slow_since, self.slow_minutes) = (None, 0);
            }
        }
        Some(done)
    }

    /// Goes on after a restart with what was stored.
    pub fn restored(up: Option<bool>, since: i64, first_up: Option<i64>, usual: Option<f64>, slow_since: Option<i64>) -> Track {
        Track { up, since, first_up, usual, slow_since, slow_minutes: if slow_since.is_some() { SLOW } else { 0 }, ..Track::default() }
    }
}

/// Twice the usual time, and at least 5 ms more: below that nobody notices anything.
pub fn slow_from(usual: f64) -> f64 {
    (usual * 2.0).max(usual + 5.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fed(answers: &str) -> (Track, Vec<usize>) {
        let mut t = Track::default();
        let changes = answers.bytes().enumerate().filter_map(|(i, c)| t.answer(i as i64 * 1000, (c == b'o').then_some(1.0)).then_some(i)).collect();
        (t, changes)
    }

    #[test]
    fn one_or_two_lost_answers_change_nothing() {
        assert_eq!(fed("ooxoxxoo").1, [0]);
    }

    #[test]
    fn three_lost_answers_are_a_loss_from_the_first_of_them() {
        let (t, changes) = fed("oooxxx");
        assert_eq!((changes, t.up, t.since), (vec![0, 5], Some(false), 3000));
    }

    #[test]
    fn it_is_back_from_the_first_of_two_good_answers() {
        let (t, changes) = fed("oxxxxoxoo");
        assert_eq!((changes, t.up, t.since), (vec![0, 3, 8], Some(true), 7000));
    }

    #[test]
    fn a_device_that_never_answered_is_waiting_and_not_lost() {
        let (t, changes) = fed("xxxxxxxx");
        assert!(changes.is_empty());
        assert_eq!((t.up, t.last_at), (None, 7000));
    }

    fn minutes(t: &mut Track, from: i64, values: &[f64]) {
        for (i, v) in values.iter().enumerate() {
            let at = (from + i as i64) * MINUTE;
            t.minute_over(at);
            t.answer(at + 1, Some(*v));
        }
        t.minute_over((from + values.len() as i64) * MINUTE);
    }

    #[test]
    fn slow_only_after_five_minutes_above_the_usual_value() {
        let mut t = Track { usual: Some(2.0), ..Track::default() };
        minutes(&mut t, 0, &[9.0, 9.0, 9.0, 9.0]);
        assert_eq!(t.slow_since, None);
        minutes(&mut t, 4, &[9.0]);
        assert_eq!(t.slow_since, Some(0));
        minutes(&mut t, 5, &[9.0, 6.9]);
        assert_eq!(t.slow_since, None);
    }

    #[test]
    fn without_history_nothing_is_slow() {
        let mut t = Track::default();
        minutes(&mut t, 0, &[900.0; 9]);
        assert_eq!(t.slow_since, None);
    }

    #[test]
    fn a_minute_counts_what_was_sent_and_lost() {
        let mut t = Track::default();
        t.minute_over(0);
        for (i, v) in [Some(2.0), None, Some(4.0)].into_iter().enumerate() {
            t.answer(i as i64, v);
        }
        let m = t.minute_over(MINUTE).unwrap();
        assert_eq!((m.start, m.sent, m.lost, m.avg(), m.max), (0, 3, 1, Some(3.0), 4.0));
        assert!(t.minute_over(MINUTE + 5).is_none());
    }
}
