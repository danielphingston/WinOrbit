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
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(&self) -> i32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }

    /// Smaller by `by` on every side, but never gone. A negative `by` makes it larger.
    pub fn inset(&self, by: i32) -> Self {
        Self::new(self.x + by, self.y + by, (self.w - 2 * by).max(1), (self.h - 2 * by).max(1))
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
