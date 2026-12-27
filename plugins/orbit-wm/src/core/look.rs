//! What the windows look like: gaps, borders and colours.

/// Lengths are for a screen at 100 %, colours are 0xRRGGBB.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    /// Between the windows, and at the edges of the screen.
    pub inner: i32,
    /// At the edges of the screen, on top of `inner`.
    pub outer: i32,
    pub smart_gaps: bool,
    pub smart_borders: bool,
    pub border: i32,
    pub floating_border: i32,
    pub focused: u32,
    pub unfocused: u32,
    /// Background and text of the titles of tabs: with the focus, in front without it, and behind. None: from the two above.
    pub titles_of: [Option<(u32, u32)>; 3],
    /// None: as Windows has them.
    pub round: Option<bool>,
    /// Tiles keep their title bars.
    pub titles: bool,
    /// The titles of tabs say which marks a window has.
    pub marks: bool,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            inner: 0,
            outer: 0,
            smart_gaps: false,
            smart_borders: false,
            border: 2,
            floating_border: 2,
            focused: 0x4C7899,
            unfocused: 0x333333,
            titles_of: [None; 3],
            round: None,
            titles: true,
            marks: true,
        }
    }
}

/// The state of a tab, as an index into `Look::titles_of`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Tone {
    Focused,
    Front,
    Behind,
}

impl Look {
    /// The background and the text of a title.
    pub fn title(&self, tone: Tone) -> (u32, u32) {
        let part = |c: u32, shift: u32| c >> shift & 0xFF;
        let mix = |shift| ((part(self.focused, shift) + 2 * part(self.unfocused, shift)) / 3) << shift;
        let back = match tone {
            Tone::Focused => self.focused,
            Tone::Front => mix(16) | mix(8) | mix(0),
            Tone::Behind => self.unfocused,
        };
        self.titles_of[tone as usize].unwrap_or((back, readable_on(back)))
    }
}

/// Black or white.
fn readable_on(back: u32) -> u32 {
    let bright = 299 * (back >> 16 & 0xFF) + 587 * (back >> 8 & 0xFF) + 114 * (back & 0xFF);
    if bright > 140_000 { 0x000000 } else { 0xFFFFFF }
}
