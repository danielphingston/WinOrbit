//! To-Do List widget: interactive checklist with inline quick-add on the left or right of Home.
use std::sync::Arc;

use orbit_core::{TodoItem, Widget, R};

use super::{DrawCtx, HomeWidget, WidgetAct, WidgetKey};
use crate::sys::gfx::{Align, Font};
use crate::ui::a;
use crate::ui::cards::Hit;
use crate::ui::hud::Action;

pub struct TodoList;

impl HomeWidget for TodoList {
    fn kind(&self) -> &'static str {
        "todo"
    }

    fn label(&self) -> &'static str {
        "To-Do List"
    }

    fn default_title(&self) -> &'static str {
        "To-Do"
    }

    fn note(&self, w: &Widget) -> String {
        if w.items.is_empty() {
            "0 items".into()
        } else {
            let done = w.items.iter().filter(|i| i.done).count();
            format!("{done} / {} done", w.items.len())
        }
    }

    fn draw(&self, ctx: &mut DrawCtx<'_>, w: &Widget, body: R) {
        let (s, t) = (ctx.s, ctx.t);
        let id: Arc<str> = w.id.as_str().into();
        let px = (13.0 * ctx.z).clamp(10.5 * s, 16.5 * s);
        let row_h = (px * 2.15).clamp(24.0 * s, 36.0 * s);
        let input_h = (px * 2.25).clamp(26.0 * s, 38.0 * s);
        let gap = 5.0 * s;
        let done_count = w.items.iter().filter(|i| i.done).count();

        // Bottom input bar for adding new tasks directly inline.
        let clear_w = if done_count > 0 && body.w > 170.0 * s { 72.0 * s } else { 0.0 };
        let input_w = (body.w - if clear_w > 0.0 { clear_w + gap } else { 0.0 }).max(40.0 * s);
        let input_r = R::new(body.x, body.bottom() - input_h, input_w, input_h);
        let list_h = (input_r.y - body.y - gap).max(0.0);
        let list_r = R::new(body.x, body.y, body.w, list_h);

        ctx.g.push_clip(&list_r);
        if w.items.is_empty() {
            ctx.g.text("Add your first task below", Font::Body, px * 0.95, list_r.x + 4.0 * s, list_r.y + 6.0 * s, list_r.w - 8.0 * s, Align::Left, t.muted);
        }
        let mut y = list_r.y;
        for (idx, item) in w.items.iter().enumerate() {
            if y + row_h * 0.4 > list_r.bottom() {
                break;
            }
            let rr = R::new(list_r.x, y, list_r.w, row_h);
            let del_w = row_h * 0.85;
            let del_r = R::new(rr.right() - del_w, rr.y, del_w, rr.h);
            let row_over = rr.contains(ctx.pointer);
            let del_over = del_r.contains(ctx.pointer);
            if row_over {
                ctx.g.fill(&rr, 7.0 * s, a(t.accent, 0.1));
            }
            // Checkbox
            let cb = (px * 1.15).clamp(13.0 * s, 18.0 * s);
            let cbr = R::new(rr.x + 6.0 * s, rr.center().y - cb * 0.5, cb, cb);
            if item.done {
                ctx.g.fill(&cbr, 4.0 * s, t.accent);
                ctx.g.text("\u{E73E}", Font::Icon, cb * 0.72, cbr.center().x, cbr.center().y - cb * 0.36, cb, Align::Center, t.bg);
            } else {
                ctx.g.stroke(&cbr, 4.0 * s, 1.4 * s, a(if row_over { t.accent } else { t.border }, 0.9));
            }
            let tx = cbr.right() + 8.0 * s;
            let tw = (del_r.x - tx - 4.0 * s).max(10.0);
            let ty = rr.center().y - px * 0.68;
            let ink = if item.done { t.muted } else { t.text };
            let used = ctx.g.text(&item.text, Font::Body, px, tx, ty, tw, Align::Left, ink);
            if item.done {
                let sy = rr.center().y;
                ctx.g.line(orbit_core::V2 { x: tx, y: sy }, orbit_core::V2 { x: tx + used.min(tw), y: sy }, s, a(t.muted, 0.7));
            }
            // Delete button on right
            if row_over || del_over {
                ctx.g.text("×", Font::Bold, px * 1.1, del_r.center().x, del_r.center().y - px * 0.74, del_w, Align::Center, if del_over { t.accent } else { t.muted });
            }
            let toggle_r = R::new(rr.x, rr.y, (del_r.x - rr.x).max(1.0), rr.h);
            ctx.hits.push(Hit { rect: toggle_r, act: Action::Widget(WidgetAct::Toggle(id.clone(), idx)), thing: None });
            ctx.hits.push(Hit { rect: del_r, act: Action::Widget(WidgetAct::DeleteItem(id.clone(), idx)), thing: None });
            y += row_h + 2.0 * s;
        }
        ctx.g.pop_clip();

        // Inline "+ Add task…" input box
        let in_over = input_r.contains(ctx.pointer);
        ctx.g.fill(&input_r, 7.0 * s, a(t.bg, if ctx.focused { 0.75 } else { 0.45 }));
        ctx.g.stroke(&input_r, 7.0 * s, if ctx.focused { 1.5 * s } else { s }, a(if ctx.focused || in_over { t.accent } else { t.border }, if ctx.focused { 0.9 } else { 0.55 }));
        let itx = input_r.x + 10.0 * s;
        let ity = input_r.center().y - px * 0.68;
        let itw = (input_r.w - 20.0 * s).max(10.0);
        if ctx.focused {
            let used = if ctx.draft.is_empty() {
                ctx.g.text("Type task + Enter…", Font::Body, px * 0.92, itx, ity, itw, Align::Left, t.muted);
                0.0
            } else {
                ctx.g.text(ctx.draft, Font::Body, px, itx, ity, itw, Align::Left, t.text)
            };
            ctx.g.fill(&R::new((itx + used + 1.5 * s).min(input_r.right() - 6.0 * s), ity + px * 0.12, 2.0 * s, px * 1.1), 0.0, t.accent);
        } else {
            ctx.g.text("+ Add task…", Font::Body, px * 0.95, itx, ity, itw, Align::Left, if in_over { t.accent } else { t.muted });
        }
        ctx.hits.push(Hit { rect: input_r, act: Action::Widget(WidgetAct::Focus(id.clone())), thing: None });

        if clear_w > 0.0 {
            let cr = R::new(input_r.right() + gap, input_r.y, clear_w, input_h);
            let c_over = cr.contains(ctx.pointer);
            ctx.g.fill(&cr, 7.0 * s, a(t.accent, if c_over { 0.24 } else { 0.12 }));
            ctx.g.stroke(&cr, 7.0 * s, s, a(t.accent, if c_over { 0.85 } else { 0.45 }));
            ctx.g.text("Clear done", Font::Body, px * 0.82, cr.center().x, cr.center().y - px * 0.56, cr.w - 6.0 * s, Align::Center, t.accent);
            ctx.hits.push(Hit { rect: cr, act: Action::Widget(WidgetAct::ClearDone(id)), thing: None });
        }
    }

    fn on_char(&self, _w: &mut Widget, draft: &mut String, ch: char) -> bool {
        if !ch.is_control() {
            draft.push(ch);
        }
        false
    }

    fn on_key(&self, w: &mut Widget, draft: &mut String, key: WidgetKey) -> (bool, bool) {
        match key {
            WidgetKey::Enter => {
                let text = draft.trim().to_string();
                draft.clear();
                if text.is_empty() {
                    return (false, true);
                }
                w.items.push(TodoItem { done: false, text });
                (true, true)
            }
            WidgetKey::Backspace => {
                draft.pop();
                (false, true)
            }
            WidgetKey::Escape => {
                draft.clear();
                (false, false)
            }
        }
    }
}
