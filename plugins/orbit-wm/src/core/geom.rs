#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// The direction in which a split puts its children.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    /// Side by side: i3's `splith`.
    Across,
    /// One below the other: i3's `splitv`.
    Down,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
}

impl Axis {
    pub fn other(self) -> Self {
        if self == Axis::Across { Axis::Down } else { Axis::Across }
    }
}

impl Dir {
    pub fn axis(self) -> Axis {
        if matches!(self, Dir::Left | Dir::Right) { Axis::Across } else { Axis::Down }
    }

    pub fn forward(self) -> bool {
        matches!(self, Dir::Right | Dir::Down)
    }

    pub fn back(self) -> Self {
        match self {
            Dir::Left => Dir::Right,
            Dir::Right => Dir::Left,
            Dir::Up => Dir::Down,
            Dir::Down => Dir::Up,
        }
    }
}

impl Rect {
    /// Places for `n` squares in the middle of this, `size` large or as large as they can be.
    pub fn grid(&self, n: i32, size: i32) -> Vec<Rect> {
        let n = n.max(1);
        let gap = |s: i32| s / 3;
        // as close to a square as there is room for
        let fit = |s: i32| (1..=n).filter(|c| {
            let rows = (n + c - 1) / c;
            c * (s + gap(s)) + gap(s) <= self.w && rows * (s + gap(s)) + gap(s) <= self.h
        }).min_by_key(|c| (c - (n + c - 1) / c).abs());
        let (s, cols) = (4..=size.max(4)).rev().find_map(|s| Some((s, fit(s)?))).unwrap_or((4, n));
        let (step, rows) = (s + gap(s), (n + cols - 1) / cols);
        let (x, y) = (self.x + (self.w - cols * step + gap(s)) / 2, self.y + (self.h - rows * step + gap(s)) / 2);
        (0..n).map(|i| Rect::new(x + i % cols * step, y + i / cols * step, s, s)).collect()
    }

    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(&self) -> i32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }

    /// Smaller by `by` on every side, but never gone or pushed past its centre. A negative `by` makes it larger.
    pub fn inset(&self, by: i32) -> Self {
        let dx = if by > 0 { by.min((self.w - 1).max(0) / 2) } else { by };
        let dy = if by > 0 { by.min((self.h - 1).max(0) / 2) } else { by };
        Self::new(self.x.saturating_add(dx), self.y.saturating_add(dy), (self.w.saturating_sub(2 * dx)).max(1), (self.h.saturating_sub(2 * dy)).max(1))
    }

    /// Nothing of `r` is outside of this.
    pub fn covers(&self, r: &Rect) -> bool {
        self.x <= r.x && self.y <= r.y && self.right() >= r.right() && self.bottom() >= r.bottom()
    }

    pub fn contains(&self, (x, y): (i32, i32)) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    pub fn along(&self, axis: Axis) -> i32 {
        if axis == Axis::Across { self.w } else { self.h }
    }

    pub fn middle(&self) -> (i32, i32) {
        (self.x + self.w / 2, self.y + self.h / 2)
    }

    /// The same size, no larger than `area`, in the middle of it.
    pub fn centred_in(&self, area: &Rect) -> Self {
        let (w, h) = (self.w.clamp(1, area.w.max(1)), self.h.clamp(1, area.h.max(1)));
        Self::new(area.x + (area.w - w) / 2, area.y + (area.h - h) / 2, w, h)
    }

    /// How far each edge has moved outwards since `was`.
    pub fn grown_since(&self, was: &Rect) -> [(Dir, i32); 4] {
        [
            (Dir::Left, was.x - self.x),
            (Dir::Right, self.right() - was.right()),
            (Dir::Up, was.y - self.y),
            (Dir::Down, self.bottom() - was.bottom()),
        ]
    }
}
