//! Sticky Note widget: inline editable multi-line note pinned to the left or right of Home.
use std::sync::Arc;

use orbit_core::{Widget, R};

use super::{DrawCtx, HomeWidget, WidgetAct, WidgetKey};
use crate::sys::gfx::{Align, Font};
use crate::ui::a;
use crate::ui::cards::Hit;
use crate::ui::hud::Action;

pub struct StickyNote;

impl HomeWidget for StickyNote {
    fn kind(&self) -> &'static str {
        "note"
    }

    fn label(&self) -> &'static str {
        "Sticky Note"
    }

    fn default_title(&self) -> &'static str {
        "Sticky Note"
    }

    fn note(&self, w: &Widget) -> String {
        let lines = w.text.lines().count();
        if w.text.trim().is_empty() {
            "click to write".into()
        } else {
            format!("{lines} {}", if lines == 1 { "line" } else { "lines" })
        }
    }

    fn draw(&self, ctx: &mut DrawCtx<'_>, w: &Widget, body: R) {
        let (s, t) = (ctx.s, ctx.t);
        let id: Arc<str> = w.id.as_str().into();
        let pad = (10.0 * s).min(body.w * 0.06);
        let radius = (8.0 * s).min(body.w * 0.08);
        let over = body.contains(ctx.pointer);
        let tint = if ctx.focused {
            a(t.accent, 0.14)
        } else if over {
            a(t.accent, 0.09)
        } else {
            a(t.accent, 0.05)
        };
        ctx.g.fill(&body, radius, tint);
        let border = if ctx.focused { a(t.accent, 0.85) } else { a(t.border, if over { 0.8 } else { 0.45 }) };
        ctx.g.stroke(&body, radius, if ctx.focused { 1.6 * s } else { s }, border);
        ctx.hits.push(Hit { rect: body, act: Action::Widget(WidgetAct::Focus(id)), thing: None });

        let px = (13.5 * ctx.z).clamp(11.0 * s, 18.0 * s);
        let lh = px * 1.42;
        let inner = body.inset(pad);
        if inner.w < 16.0 || inner.h < 14.0 {
            return;
        }
        ctx.g.push_clip(&inner);
        if w.text.is_empty() && !ctx.focused {
            ctx.g.text("Click to write a note…", Font::Body, px, inner.x, inner.y, inner.w, Align::Left, t.muted);
        } else {
            let mut y = inner.y;
            let raw_lines: Vec<&str> = if w.text.is_empty() { vec![""] } else { w.text.split('\n').collect() };
            let mut last_line_w = 0.0;
            let mut last_y = inner.y;
            for para in raw_lines {
                let wrapped = wrap_line(ctx.g, para, px, inner.w);
                for line in wrapped {
                    if y + lh * 0.5 > inner.bottom() {
                        break;
                    }
                    last_line_w = ctx.g.text(&line, Font::Body, px, inner.x, y, inner.w, Align::Left, t.text);
                    last_y = y;
                    y += lh;
                }
            }
            if ctx.focused {
                let cx = (inner.x + last_line_w + 1.5 * s).min(inner.right() - 2.0 * s);
                ctx.g.fill(&R::new(cx, last_y + px * 0.1, 2.0 * s, px * 1.15), 0.0, t.accent);
            }
        }
        ctx.g.pop_clip();
    }

    fn on_char(&self, w: &mut Widget, _draft: &mut String, ch: char) -> bool {
        if ch.is_control() {
            return false;
        }
        w.text.push(ch);
        true
    }

    fn on_key(&self, w: &mut Widget, _draft: &mut String, key: WidgetKey) -> (bool, bool) {
        match key {
            WidgetKey::Enter => {
                w.text.push('\n');
                (true, true)
            }
            WidgetKey::Backspace => (w.text.pop().is_some(), true),
            WidgetKey::Escape => (false, false),
        }
    }
}

/// Simple word wrapper using exact DirectWrite widths.
fn wrap_line(g: &mut crate::sys::gfx::Gfx, text: &str, px: f64, max_w: f64) -> Vec<String> {
    if text.is_empty() || g.text_width(text, Font::Body, px) <= max_w {
        return vec![text.to_string()];
    }
    let mut out = vec![];
    let mut cur = String::new();
    for word in text.split_inclusive(' ') {
        let candidate = if cur.is_empty() { word.to_string() } else { format!("{cur}{word}") };
        if !cur.is_empty() && g.text_width(&candidate, Font::Body, px) > max_w {
            out.push(cur.trim_end().to_string());
            cur = word.to_string();
        } else {
            cur = candidate;
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}
