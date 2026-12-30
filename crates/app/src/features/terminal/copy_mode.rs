//! Local keyboard navigation over Rio's existing grid and scrollback.
use gpui_kit::{Context, Keystroke, Window};
use rio_vt::crosswords::vi_mode::ViMotion;

use super::{Column, Line, Mode, Pos, Scroll, Selection, SelectionType, Side, TerminalView, keys};

impl TerminalView {
    pub(super) fn toggle_copy_mode(
        &mut self,
        _: &keys::ToggleCopyMode,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.drop_first_interrupt(cx);
        self.marked = None;
        self.pending_g = false;
        let mut term = self.term.lock();
        term.selection = None;
        term.toggle_vi_mode();
        if !term.mode().contains(Mode::VI) {
            term.scroll_display(Scroll::Bottom);
        }
        drop(term);
        cx.notify();
    }

    pub(super) fn copy_mode_key(
        &mut self,
        ks: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let after_g = std::mem::take(&mut self.pending_g);
        let m = &ks.modifiers;
        if m.control || m.platform || m.function {
            return;
        }
        let key = ks.key.as_str();
        if !m.alt && !m.shift && matches!(key, "escape" | "y") {
            if key == "y" {
                self.copy(&keys::Copy, window, cx);
            }
            self.toggle_copy_mode(&keys::ToggleCopyMode, window, cx);
            return;
        }

        let mut term = self.term.lock();
        match (m.alt, m.shift, key) {
            (true, false, "j" | "k") => {
                let motion = if key == "j" {
                    ViMotion::Down
                } else {
                    ViMotion::Up
                };
                for _ in 0..5 {
                    term.vi_motion(motion);
                }
            }
            (false, false, "h") => term.vi_motion(ViMotion::Left),
            (false, false, "j") => term.vi_motion(ViMotion::Down),
            (false, false, "k") => term.vi_motion(ViMotion::Up),
            (false, false, "l") => term.vi_motion(ViMotion::Right),
            (false, false, "w") => term.vi_motion(ViMotion::SemanticRight),
            (false, false, "b") => term.vi_motion(ViMotion::SemanticLeft),
            (false, false, "e") => term.vi_motion(ViMotion::SemanticRightEnd),
            (false, false, "0") => term.vi_motion(ViMotion::First),
            (false, _, "$") => term.vi_motion(ViMotion::Last),
            (false, _, _) if ks.key_char.as_deref() == Some("$") => term.vi_motion(ViMotion::Last),
            (false, false, "g") if !after_g => {
                self.pending_g = true;
                return;
            }
            (false, shift, "g") => {
                let row = if shift {
                    term.screen_lines() as i32 - 1
                } else {
                    -(term.history_size() as i32)
                };
                term.vi_goto_pos(Pos::new(Line(row), Column(0)));
            }
            (false, shift, "v") => {
                let ty = if shift {
                    SelectionType::Lines
                } else {
                    SelectionType::Simple
                };
                if let Some(selection) = term.selection.as_mut() {
                    if selection.ty == ty {
                        term.selection = None;
                    } else {
                        selection.ty = ty;
                    }
                } else {
                    let mut selection = Selection::new(ty, term.vi_mode_cursor.pos, Side::Left);
                    // Rio extends only non-empty selections on subsequent motions.
                    selection.include_all();
                    term.selection = Some(selection);
                }
            }
            _ => return,
        }
        drop(term);
        cx.notify();
    }
}
