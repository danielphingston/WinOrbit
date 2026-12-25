//! Which cached pictures to let go of.
use std::collections::HashSet;
use std::hash::Hash;

/// Video memory for pictures. Going over it frees some down to `KEEP`, not just the last one.
const BUDGET: usize = 192 << 20;
const KEEP: usize = BUDGET / 5 * 4;
/// Drawn this recently means in use, in seconds.
const IN_USE: f64 = 1.0;
/// Another size of a picture that is in use goes after this long.
const SPARE: f64 = 10.0;

/// One size of one picture. `src` tells pictures apart.
pub struct Copy<S> {
    pub src: S,
    pub bytes: usize,
    /// When it was last drawn.
    pub used: f64,
}

pub fn over(bytes: usize) -> bool {
    bytes > BUDGET
}

/// The positions of the copies to drop.
pub fn drop_now<S: Eq + Hash>(all: &[Copy<S>], now: f64) -> Vec<usize> {
    let idle = |c: &Copy<S>| now - c.used;
    let in_use: HashSet<&S> = all.iter().filter(|c| idle(c) <= IN_USE).map(|c| &c.src).collect();
    let spare = |c: &Copy<S>| idle(c) > SPARE && in_use.contains(&c.src);
    let mut out: Vec<usize> = (0..all.len()).filter(|&i| spare(&all[i])).collect();
    let mut left = all.iter().map(|c| c.bytes).sum::<usize>() - out.iter().map(|&i| all[i].bytes).sum::<usize>();
    if left > BUDGET {
        let mut old: Vec<usize> = (0..all.len()).filter(|i| idle(&all[*i]) > IN_USE && !out.contains(i)).collect();
        old.sort_by(|&a, &b| all[a].used.total_cmp(&all[b].used));
        for i in old {
            if left <= KEEP {
                break;
            }
            left -= all[i].bytes;
            out.push(i);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn copy(src: u32, mb: usize, used: f64) -> Copy<u32> {
        Copy { src, bytes: mb << 20, used }
    }

    #[test]
    fn the_oldest_go_first_and_only_as_many_as_needed() {
        let all = [copy(1, 60, 50.0), copy(2, 60, 10.0), copy(3, 60, 30.0), copy(4, 60, 99.9)];
        // 240 MB: without the oldest 180 are left, still above what is kept.
        assert_eq!(drop_now(&all, 100.0), [1, 2]);
        assert_eq!(drop_now(&all[..3], 100.0), [0; 0]);
    }

    #[test]
    fn what_is_on_screen_stays_even_over_the_budget() {
        let all = [copy(1, 150, 99.5), copy(2, 150, 99.9)];
        assert_eq!(drop_now(&all, 100.0), [0; 0]);
    }

    #[test]
    fn other_sizes_of_a_picture_in_use_are_spare() {
        let all = [copy(1, 1, 80.0), copy(1, 14, 100.0), copy(2, 1, 80.0), copy(1, 4, 95.0)];
        assert_eq!(drop_now(&all, 100.0), [0]);
    }
}
