//! The pictures of a folder by month, and where each one goes in the grid.
use crate::geom::R;

const MONTHS: [&str; 12] =
    ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// Year, month and day of a number of seconds since 1970, both in the same time zone.
pub fn date(secs: i64) -> (i64, u32, u32) {
    let z = secs.div_euclid(86400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = ((doy - (153 * mp + 2) / 5 + 1) as u32, if mp < 10 { mp + 3 } else { mp - 9 } as u32);
    (yoe + era * 400 + (m <= 2) as i64, m, d)
}

/// The other way round.
pub fn seconds(y: i64, m: u32, d: u32, time: (u32, u32, u32)) -> i64 {
    let y = y - (m <= 2) as i64;
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if m > 2 { m as i64 - 3 } else { m as i64 + 9 }) + 2) / 5 + d as i64 - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    days * 86400 + time.0 as i64 * 3600 + time.1 as i64 * 60 + time.2 as i64
}

/// "June 2026"
pub fn month(secs: i64) -> String {
    let (y, m, _) = date(secs);
    format!("{} {y}", MONTHS[m as usize - 1])
}

/// "12 June 2026, 14:03"
pub fn moment(secs: i64) -> String {
    let ((y, m, d), t) = (date(secs), secs.rem_euclid(86400));
    format!("{d} {} {y}, {:02}:{:02}", MONTHS[m as usize - 1], t / 3600, t / 60 % 60)
}

/// One month: its name, and the first and the number of its pictures.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub title: String,
    pub first: usize,
    pub len: usize,
}

/// Pictures by month, in the order they come.
pub fn groups(times: impl IntoIterator<Item = i64>) -> Vec<Group> {
    let mut out: Vec<Group> = vec![];
    let mut last = None;
    for (i, at) in times.into_iter().enumerate() {
        let (y, m, _) = date(at);
        match out.last_mut() {
            Some(g) if last == Some((y, m)) => g.len += 1,
            _ => out.push(Group { title: month(at), first: i, len: 1 }),
        }
        last = Some((y, m));
    }
    out
}

/// A grid of squares below a title for each month.
#[derive(Debug, Clone, Default)]
pub struct Grid {
    cols: usize,
    cell: f64,
    gap: f64,
    title: f64,
    /// Top of each month.
    tops: Vec<f64>,
    pub height: f64,
}

impl Grid {
    /// `cell` is about how wide a picture gets, `title` how high the line above a month is.
    pub fn new(groups: &[Group], width: f64, cell: f64, gap: f64, title: f64) -> Self {
        let cols = (((width + gap) / (cell + gap)).round() as usize).max(2);
        let cell = (width + gap) / cols as f64 - gap;
        let mut y = 0.0;
        let tops = groups.iter().map(|g| (y, y += title + g.len.div_ceil(cols) as f64 * (cell + gap) + gap).0).collect();
        Self { cols, cell, gap, title, tops, height: y }
    }

    pub fn cols(&self) -> usize {
        self.cols
    }

    pub fn top(&self, group: usize) -> f64 {
        self.tops.get(group).copied().unwrap_or(0.0)
    }

    /// Where a picture is, from the top left of the grid.
    pub fn cell(&self, groups: &[Group], i: usize) -> R {
        let g = groups.partition_point(|g| g.first <= i).saturating_sub(1);
        let n = i - groups.get(g).map_or(0, |g| g.first);
        let step = self.cell + self.gap;
        R::new((n % self.cols) as f64 * step, self.top(g) + self.title + (n / self.cols) as f64 * step, self.cell, self.cell)
    }

    /// The months that are seen between these heights.
    pub fn seen(&self, from: f64, to: f64) -> std::ops::Range<usize> {
        self.tops.partition_point(|&t| t <= from).saturating_sub(1)..self.tops.partition_point(|&t| t < to)
    }

    /// The picture a row above or below, in the same column if there is one.
    pub fn beside(&self, groups: &[Group], i: usize, down: bool) -> usize {
        let g = groups.partition_point(|g| g.first <= i).saturating_sub(1);
        let Some(here) = groups.get(g) else { return i };
        let (n, cols) = (i - here.first, self.cols);
        let (row, col, rows) = (n / cols, n % cols, here.len.div_ceil(cols));
        let last = |g: &Group, row: usize| g.first + (row * cols + col).min(g.len - 1);
        match down {
            true if row + 1 < rows => last(here, row + 1),
            true => groups.get(g + 1).map_or(i, |g| last(g, 0)),
            false if row > 0 => i - cols,
            false if g > 0 => last(&groups[g - 1], groups[g - 1].len.div_ceil(cols) - 1),
            false => i,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_go_there_and_back() {
        assert_eq!((date(0), date(-1), date(951_782_400)), ((1970, 1, 1), (1969, 12, 31), (2000, 2, 29)));
        for (y, m, d) in [(1970, 1, 1), (2000, 2, 29), (2026, 12, 31), (1999, 3, 1), (2100, 2, 28)] {
            assert_eq!(date(seconds(y, m, d, (23, 59, 59))), (y, m, d));
        }
        assert_eq!(moment(seconds(2026, 6, 12, (14, 3, 9))), "12 June 2026, 14:03");
    }

    #[test]
    fn pictures_fall_into_months() {
        let at = |m, d| seconds(2026, m, d, (12, 0, 0));
        let g = groups([at(6, 30), at(6, 1), at(5, 31), seconds(2025, 5, 31, (0, 0, 0))]);
        let names: Vec<_> = g.iter().map(|g| (g.title.as_str(), g.first, g.len)).collect();
        assert_eq!(names, [("June 2026", 0, 2), ("May 2026", 2, 1), ("May 2025", 3, 1)]);
        assert!(groups([]).is_empty());
    }

    #[test]
    fn nothing_overlaps_and_the_arrow_keys_reach_everything() {
        let group = |first, len| Group { title: String::new(), first, len };
        let g = [group(0, 7), group(7, 1), group(8, 12)];
        let grid = Grid::new(&g, 1000.0, 180.0, 8.0, 40.0);
        let all: Vec<R> = (0..20).map(|i| grid.cell(&g, i)).collect();
        for (i, a) in all.iter().enumerate() {
            assert!(a.x >= 0.0 && a.right() <= 1000.001 && a.bottom() <= grid.height && a.w > 150.0);
            assert!(all[i + 1..].iter().all(|b| !a.inset(0.01).intersects(b)));
        }
        assert_eq!(grid.seen(0.0, 10.0), 0..1);
        assert_eq!(grid.seen(grid.top(1) + 1.0, grid.top(2) + 1.0), 1..3);
        let mut i = 0;
        for _ in 0..10 {
            i = grid.beside(&g, i, true);
        }
        assert!(i >= 8 + 12 - grid.cols());
        for _ in 0..10 {
            i = grid.beside(&g, i, false);
        }
        assert!(i < grid.cols());
    }
}
