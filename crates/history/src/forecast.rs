//! When something will be used up or full: a straight line by the middle of all slopes (Theil-Sen) over the last days, which
//! one odd day does not bend. A new toner, a larger disk or deleted files begin a new line.

/// Only these last days count.
pub const DAYS: i64 = 30;
/// With fewer days nothing is foretold.
const FEWEST: usize = 5;
/// Further away than this nothing is foretold.
pub const FURTHEST: i64 = 180;
/// A step against the trend of at least so much, and of several usual steps, begins a new line.
const JUMP: f64 = 5.0;

#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// The day, counted like the days given, and whether the line is a good one.
    On {
        day: i64,
        sure: bool,
    },
    TooFew,
    NoDirection,
    TooFar,
}

#[derive(Debug, PartialEq)]
pub struct Forecast {
    /// The change of one day, if a line could be drawn.
    pub per_day: Option<f64>,
    pub outcome: Outcome,
}

fn middle(mut all: Vec<f64>) -> f64 {
    all.sort_by(f64::total_cmp);
    let n = all.len();
    match n {
        0 => 0.0,
        _ if n % 2 == 1 => all[n / 2],
        _ => (all[n / 2 - 1] + all[n / 2]) / 2.0,
    }
}

/// `points`: day and value, one for each day, the oldest first. `rising`: it fills up; otherwise it is used up.
pub fn forecast(points: &[(i64, f64)], rising: bool, limit: f64, today: i64) -> Forecast {
    let all: Vec<(i64, f64)> = points.iter().copied().filter(|p| p.0 > today - DAYS).collect();
    let toward = if rising { 1.0 } else { -1.0 };
    let usual = middle(all.windows(2).map(|w| (w[1].1 - w[0].1).abs()).collect());
    let back = JUMP.max(3.0 * usual);
    let from = (1..all.len()).rev().find(|&i| (all[i].1 - all[i - 1].1) * toward <= -back).unwrap_or(0);
    let line = &all[from..];
    let Some(&(last, value)) = line.last() else { return Forecast { per_day: None, outcome: Outcome::TooFew } };
    // What is there already needs no line.
    if (value - limit) * toward >= 0.0 {
        return Forecast { per_day: None, outcome: Outcome::On { day: today, sure: true } };
    }
    if line.len() < FEWEST {
        return Forecast { per_day: None, outcome: Outcome::TooFew };
    }
    let slopes: Vec<f64> = line.iter().enumerate().flat_map(|(i, a)| line[i + 1..].iter().map(move |b| (b.1 - a.1) / (b.0 - a.0) as f64)).collect();
    let good = slopes.iter().filter(|s| **s * toward < 0.0).count();
    let bad = slopes.iter().filter(|s| **s * toward > 0.0).count();
    let slope = middle(slopes);
    let per_day = Some(slope);
    if slope * toward <= 1e-6 || bad <= 2 * good {
        return Forecast { per_day, outcome: Outcome::NoDirection };
    }
    let start = middle(line.iter().map(|p| p.1 - slope * (p.0 - last) as f64).collect());
    let left = ((limit - start) / slope).max(0.0);
    let day = (last + left.ceil().min(1e9) as i64).max(today);
    if day - today > FURTHEST {
        return Forecast { per_day, outcome: Outcome::TooFar };
    }
    let off = middle(line.iter().map(|p| (p.1 - start - slope * (p.0 - last) as f64).abs()).collect());
    let sure = line.len() >= 14 && off <= (0.1 * (limit - start).abs()).max(1.0);
    Forecast { per_day, outcome: Outcome::On { day, sure } }
}
