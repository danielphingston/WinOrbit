//! The centre of the map: clock and gauges from afar, a full system monitor up close.
use orbit_core::{lerp, smooth, Col, R, V2};

use super::cards::{Hit, Painter};
use super::hud::Action;
use super::world::Thing;
use super::{a, bytes, places};
use crate::data::telemetry::{Telemetry, HISTORY};
use crate::sys::gfx::{Align, Font};

/// The most pressing facts about the machine, most urgent first. The bool marks a warning.
pub fn insights(t: &Telemetry) -> Vec<(String, bool)> {
    let mut v = vec![];
    if let Some((pct, false)) = t.battery {
        v.push((format!("Battery {pct}%"), pct <= 20));
    }
    if let Some(g) = t.gpu.as_ref().filter(|g| g.temp >= 80) {
        v.push((format!("GPU is hot: {}°C", g.temp), true));
    }
    for d in t.disks.iter().filter(|d| d.free * 10 < d.total) {
        v.push((format!("{} has {} left", d.name, bytes(d.free)), true));
    }
    if t.ram.1 > 0 && t.ram.0 * 100 / t.ram.1 >= 85 {
        if let Some(p) = t.procs.iter().max_by_key(|p| p.mem) {
            v.push((format!("Memory is nearly full, {} uses {}", stem(&p.exe), bytes(p.mem)), true));
        }
    }
    let busy = t.procs.first().filter(|p| p.cpu >= 4.0);
    if let Some(p) = busy {
        v.push((format!("{} is using {:.0}% CPU", stem(&p.exe), p.cpu), p.cpu >= 40.0));
    }
    if t.net.0 > 1e6 {
        v.push((format!("Downloading at {}/s", bytes(t.net.0 as u64)), false));
    }
    if let Some(p) = t.procs.iter().max_by_key(|p| p.mem) {
        v.push((format!("{} holds {} of memory", stem(&p.exe), bytes(p.mem)), false));
    }
    if let Some(d) = t.disks.iter().filter(|d| d.free * 10 >= d.total).min_by_key(|d| d.free) {
        v.push((format!("{} has {} free", d.name, bytes(d.free)), false));
    }
    v.sort_by_key(|i| !i.1);
    v
}

fn stem(exe: &str) -> &str {
    let s = exe.strip_suffix(".exe").unwrap_or(exe);
    s.char_indices().nth(18).map_or(s, |(i, _)| &s[..i])
}

impl Painter<'_> {
    pub fn hub(&mut self, sr: R, clock: &(String, String)) {
        if !sr.intersects(&self.vp) {
            return;
        }
        let (c, r) = (sr.center(), sr.w / 2.0);
        self.hits.push(Hit { rect: sr, act: Action::Primary(Thing::Hub), thing: Some(Thing::Hub) });
        self.crumb("System", &sr);
        let t = self.tele;
        let on = self.hover == Some(&Thing::Hub);

        let glow = self.c(self.t.accent, if on { 0.17 } else { 0.12 });
        self.g.glow(c, r * 1.35, glow);
        let face = self.c(self.t.card, 0.94);
        self.g.disc(c, r, face);

        let ram = t.ram.0 as f64 / t.ram.1.max(1) as f64;
        let mut gauges = vec![
            ("CPU", t.cpu as f64 / 100.0, format!("{:.0}%", t.cpu), self.t.accent),
            ("RAM", ram, bytes(t.ram.0), self.t.accent3),
        ];
        if let Some(g) = &t.gpu {
            gauges.push(("GPU", g.load as f64 / 100.0, format!("{:.0}% {}°", g.load, g.temp), self.t.accent2));
        }
        const START: f64 = -2.36;
        const SWEEP: f64 = 4.72;
        for (i, (_, v, _, col)) in gauges.iter().enumerate() {
            let rr = r * (0.955 - i as f64 * 0.055);
            let track = self.c(self.t.border, 0.45);
            self.g.arc(c, rr, START, SWEEP, r * 0.024, track);
            let ink = self.c(*col, 1.0);
            self.g.arc(c, rr, START, SWEEP * v.clamp(0.004, 1.0), r * 0.024, ink);
        }
        if on {
            // Where it can be taken.
            let ink = self.c(self.t.muted, 0.8);
            self.g.fill(&R::centered(V2 { x: c.x, y: c.y - r * 0.79 }, r * 0.2, r * 0.016), r * 0.008, ink);
        }
        // Legend in the gap of the gauges.
        let px = r * 0.062;
        let step = r * 0.44;
        let x0 = c.x - step * (gauges.len() - 1) as f64 / 2.0;
        for (i, (name, _, text, col)) in gauges.iter().enumerate() {
            let x = x0 + i as f64 * step;
            let ink = self.c(*col, 0.95);
            self.g.text(name, Font::Bold, px * 0.86, x, c.y + r * 0.68, step, Align::Center, ink);
            let ink = self.c(self.t.text, 0.95);
            self.g.text(text, Font::Mono, px, x, c.y + r * 0.75, step, Align::Center, ink);
        }

        // The clock moves up and shrinks to make room as the monitor fades in.
        let deep = smooth(640.0, 1050.0, sr.w / self.s);
        let natural = self.g.text_width(&clock.0, Font::Display, 1.0).max(0.1);
        let time_px = r * lerp((1.3 / natural).min(0.46), 0.15, deep);
        let time_y = c.y - r * lerp(0.12, 0.72, deep) - time_px * 0.7 * (1.0 - deep);
        let ink = self.c(self.t.text, 1.0);
        self.g.text(&clock.0, Font::Display, time_px, c.x, time_y, r * 2.0, Align::Center, ink);
        let ink = self.c(self.t.text2, 1.0);
        self.g.text(&clock.1, Font::Body, r * lerp(0.092, 0.045, deep), c.x, time_y + time_px * 1.34, r * 1.5, Align::Center, ink);

        let brief = 1.0 - smooth(0.0, 0.5, deep);
        if brief > 0.01 {
            let lines = insights(t);
            for (i, (text, warn)) in lines.iter().take(3).enumerate() {
                let ink = self.c(if *warn { self.t.warn } else { self.t.muted }, brief);
                self.g.text(text, Font::Body, r * 0.06, c.x, c.y + r * (0.31 + i as f64 * 0.095), r * 1.4, Align::Center, ink);
            }
        }
        if deep > 0.01 {
            self.monitor(c, r, smooth(0.25, 1.0, deep));
        }
        if deep > 0.5 {
            // The figures open what knows more about them. No `thing`: there is nothing to zoom into.
            let rect = R::new(c.x - r * 0.62, c.y - r * 0.44, r * 1.24, r * 1.28);
            self.hits.push(Hit { rect, act: Action::Open(Thing::Link(places::task_manager())), thing: None });
        }
        if r > 60.0 * self.s {
            self.power_button(c, r);
        }
    }

    fn panel(&mut self, r: &R, title: &str, value: &str, ink: Col, alpha: f64, u: f64) {
        let c = self.c(self.t.bg, 0.55 * alpha);
        self.g.fill(r, u * 0.6, c);
        self.g.text(title, Font::Bold, u, r.x + u, r.y + u * 0.6, r.w * 0.5, Align::Left, a(ink, alpha * self.alpha));
        let c = self.c(self.t.text, alpha);
        self.g.text(value, Font::Mono, u * 0.95, r.right() - u, r.y + u * 0.6, r.w * 0.75, Align::Right, c);
    }

    fn monitor(&mut self, c: V2, r: f64, alpha: f64) {
        let t = self.tele;
        let u = r * 0.03;
        let gap = r * 0.025;
        let area = R::new(c.x - r * 0.62, c.y - r * 0.44, r * 1.24, r * 0.98);
        let w = (area.w - gap) / 2.0;
        let h = (area.h - gap * 2.0) / 3.0;
        let cell = |col: usize, row: usize, rows: f64| {
            R::new(area.x + col as f64 * (w + gap), area.y + row as f64 * (h + gap), w, h * rows + gap * (rows - 1.0))
        };
        let plot = |p: &R| R::new(p.x + u, p.y + u * 2.4, p.w - 2.0 * u, p.h - u * 3.4);
        let (acc, acc2, acc3) = (self.t.accent, self.t.accent2, self.t.accent3);

        let p = cell(0, 0, 1.0);
        self.panel(&p, "CPU", &format!("{:.0}% · {} threads", t.cpu, t.cores.len()), acc, alpha, u);
        let q = plot(&p);
        let bars = R::new(q.x, q.bottom() - q.h * 0.28, q.w, q.h * 0.28);
        let ink = self.c(acc, alpha);
        self.g.chart(&R::new(q.x, q.y, q.w, q.h * 0.66), t.hist.cpu.iter().copied(), HISTORY, ink);
        let bw = bars.w / t.cores.len().max(1) as f64;
        for (i, v) in t.cores.iter().enumerate() {
            let bh = bars.h * (*v as f64 / 100.0).clamp(0.03, 1.0);
            let ink = self.c(if *v > 85.0 { self.t.warn } else { acc }, 0.7 * alpha);
            self.g.fill(&R::new(bars.x + i as f64 * bw, bars.bottom() - bh, bw * 0.72, bh), 0.0, ink);
        }

        let p = cell(0, 1, 1.0);
        match &t.gpu {
            Some(g) => {
                let v = format!("{:.0}% · {}°C · {:.0} W · {}", g.load, g.temp, g.watts, bytes(g.vram.0));
                self.panel(&p, "GPU", &v, acc2, alpha, u);
                let ink = self.c(acc2, alpha);
                self.g.chart(&plot(&p), t.hist.gpu.iter().copied(), HISTORY, ink);
            }
            None => self.panel(&p, "GPU", "no sensor", acc2, alpha, u),
        }

        let p = cell(0, 2, 1.0);
        self.panel(&p, "Network", &format!("↓ {}/s  ↑ {}/s", bytes(t.net.0 as u64), bytes(t.net.1 as u64)), acc3, alpha, u);
        let peak = t.hist.net.iter().copied().fold(1e5, f32::max);
        let ink = self.c(acc3, alpha);
        self.g.chart(&plot(&p), t.hist.net.iter().map(|v| v / peak), HISTORY, ink);

        let p = cell(1, 0, 2.0);
        let up = format!("up {}h {}m", t.uptime / 3600, t.uptime / 60 % 60);
        self.panel(&p, "Processes", &up, acc, alpha, u);
        let q = plot(&p);
        let rh = u * 1.72;
        let rows = (q.h / rh) as usize;
        for (i, x) in t.procs.iter().take(rows).enumerate() {
            let y = q.y + i as f64 * rh;
            let ink = self.c(acc, 0.13 * alpha);
            let load = (x.cpu as f64 / 25.0).min(1.0);
            self.g.fill(&R::new(q.x, y, q.w * load, rh * 0.88), 0.0, ink);
            let name = if x.count > 1 { format!("{} ×{}", stem(&x.exe), x.count) } else { stem(&x.exe).to_string() };
            let ink = self.c(self.t.text, alpha);
            self.g.text(&name, Font::Body, u * 0.95, q.x + u * 0.3, y, q.w * 0.5, Align::Left, ink);
            let ink = self.c(self.t.text2, alpha);
            self.g.text(&format!("{:.1}%", x.cpu), Font::Mono, u * 0.88, q.x + q.w * 0.72, y, q.w * 0.2, Align::Right, ink);
            self.g.text(&bytes(x.mem), Font::Mono, u * 0.88, q.right(), y, q.w * 0.27, Align::Right, ink);
        }

        let p = cell(1, 2, 1.0);
        self.panel(&p, "Storage", "free", acc3, alpha, u);
        let q = plot(&p);
        for (i, d) in t.disks.iter().enumerate() {
            let y = q.y + i as f64 * u * 1.9;
            if y + u * 1.4 > q.bottom() + u * 0.6 {
                break;
            }
            let used = 1.0 - d.free as f64 / d.total as f64;
            let ink = self.c(self.t.text, alpha);
            self.g.text(&d.name, Font::Mono, u * 0.95, q.x, y, q.w * 0.15, Align::Left, ink);
            let bar = R::new(q.x + q.w * 0.12, y + u * 0.4, q.w * 0.56, u * 0.6);
            let ink = self.c(self.t.border, 0.6 * alpha);
            self.g.fill(&bar, u * 0.3, ink);
            let ink = self.c(if used > 0.9 { self.t.warn } else { acc3 }, alpha);
            self.g.fill(&R::new(bar.x, bar.y, bar.w * used, bar.h), u * 0.3, ink);
            let ink = self.c(self.t.text2, alpha);
            self.g.text(&bytes(d.free), Font::Mono, u * 0.88, q.right(), y, q.w * 0.28, Align::Right, ink);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::telemetry::{Disk, Proc};

    #[test]
    fn warnings_come_before_notes() {
        let t = Telemetry {
            disks: vec![Disk { name: "C:".into(), free: 5, total: 100 }],
            procs: vec![Proc { exe: "zen.exe".into(), cpu: 12.0, mem: 1, count: 1 }],
            ..Default::default()
        };
        let got: Vec<_> = insights(&t).into_iter().map(|i| i.0).collect();
        assert_eq!(got, ["C: has 5 B left", "zen is using 12% CPU", "zen holds 1 B of memory"]);
    }
}
