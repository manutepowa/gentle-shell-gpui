//! The conversation, or what one of its subagents does, read over the Command
//! center: the tab's own rows with no composer. It borrows the tab's list, so
//! where the tab was and what it had unfolded are given back at the end.

use std::collections::HashSet;

use gpui_kit::assets::IconName;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{RAIL_GUTTER, SessionView, focused_text_view, moved_folds};
use crate::features::session::agents::{Follow, empty_state};
use crate::shared::{language, ui};

/// What the tab had when the reading began.
struct Kept {
    /// [`SessionView::conversation_shown`]: in another one, none of it holds.
    conversation: u64,
    top: ListOffset,
    following: bool,
    expanded: HashSet<usize>,
    code: HashSet<(usize, usize, usize)>,
    tools: HashSet<(String, usize)>,
    width: f32,
}

/// The reading under way.
pub(in crate::features::session) struct Output {
    /// The subagent read; none for the conversation itself.
    subagent: Option<String>,
    /// What has the keyboard meanwhile ([`SessionView::keyboard_target`]).
    pub(in crate::features::session) focus: FocusHandle,
    /// The scroll of a subagent's thread.
    follow: Follow,
    /// The view it is drawn in, which places its live indicators.
    host: Option<EntityId>,
    kept: Kept,
}

impl Output {
    /// A page of history came or went: the tab's rows moved by `delta`.
    pub(super) fn moved(&mut self, delta: isize, count: usize) {
        let retained = |ix: usize| ix.checked_add_signed(delta).filter(|&ix| ix < count);
        let kept = &mut self.kept;
        kept.expanded = moved_folds(std::mem::take(&mut kept.expanded), retained);
        kept.code = std::mem::take(&mut kept.code)
            .into_iter()
            .filter_map(|(ix, block, part)| retained(ix).map(|ix| (ix, block, part)))
            .collect();
        // Row zero is the header.
        match retained(kept.top.item_ix.max(1) - 1) {
            Some(ix) => kept.top.item_ix = ix + 1,
            None => {
                kept.top.item_ix = if delta < 0 { 0 } else { count };
                kept.top.offset_in_item = px(0.);
            }
        }
    }
}

impl SessionView {
    /// Whether the conversation has anything to read.
    pub(crate) fn has_output(&self) -> bool {
        !self.hero_shown()
    }

    /// Read the conversation, or its `subagent`, from its end, with the
    /// keyboard on `focus`, until [`Self::leave_output`]. It starts nothing.
    pub(crate) fn show_output(
        &mut self,
        subagent: Option<String>,
        focus: FocusHandle,
        cx: &mut Context<Self>,
    ) {
        self.leave_output(cx);
        let state = self.list.state();
        self.output = Some(Output {
            subagent,
            focus,
            follow: Follow::default(),
            host: None,
            kept: Kept {
                conversation: self.conversation_shown(),
                top: state.logical_scroll_top(),
                following: state.is_following_tail(),
                expanded: self.expanded.clone(),
                code: self.expanded_code.clone(),
                tools: self.agents_panel.expanded_tools.clone(),
                width: self.pane_width.get(),
            },
        });
        self.forget_scrolling();
        state.set_follow_mode(FollowMode::Tail);
        cx.notify();
    }

    /// The reading ends: the tab is as it was.
    pub(crate) fn leave_output(&mut self, cx: &mut Context<Self>) {
        let Some(Output { host, kept, .. }) = self.output.take() else {
            return;
        };
        if let Some(host) = host {
            self.live_slots.clear(host);
        }
        self.forget_scrolling();
        self.pane_width.set(kept.width);
        self.agents_panel.expanded_tools = kept.tools;
        let same = kept.conversation == self.conversation_shown();
        if same && (self.expanded != kept.expanded || self.expanded_code != kept.code) {
            self.expanded = kept.expanded;
            self.expanded_code = kept.code;
            self.transcript.touch_all();
        }
        // The rows change before the scroll goes back to one of them.
        self.sync_view(cx);
        if same && !kept.following {
            self.list.state().scroll_to(kept.top);
        } else {
            self.list.state().set_follow_mode(FollowMode::Tail);
        }
        cx.notify();
    }

    /// The rail's place and a glide are of one size of the pane.
    fn forget_scrolling(&mut self) {
        self.live.glide = None;
        self.live.rail_thumb = None;
        self.live.rail_content = None;
        self.live.rail_drag = None;
        self.live.rail_hover = None;
    }

    /// Half a page of what is being read.
    pub(crate) fn scroll_output(&mut self, down: bool, cx: &mut Context<Self>) {
        let Some(output) = &self.output else {
            return;
        };
        if output.subagent.is_none() {
            self.half_page(down, cx);
            return;
        }
        let scroll = &output.follow.scroll;
        let mut offset = scroll.offset();
        let half = scroll.bounds().size.height * 0.5;
        let y = offset.y + if down { -half } else { half };
        offset.y = y.clamp(-scroll.max_offset().y, px(0.));
        scroll.set_offset(offset);
        cx.notify();
    }

    /// What is being read, for the modal layer of the view `host`. Reading the
    /// session here also has its notifications draw that view again.
    pub(crate) fn output_overlay(
        session: &Entity<Self>,
        host: EntityId,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<AnyElement> {
        let layer = session.read(cx).live_layer();
        let body = session.update(cx, |session, cx| session.render_output(host, window, cx))?;
        Some(
            div()
                .relative()
                .size_full()
                .child(body)
                // Its live indicators, over it (see `SessionView::live_layer`).
                .child(layer)
                .into_any_element(),
        )
    }

    fn render_output(
        &mut self,
        host: EntityId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let output = self.output.as_mut()?;
        output.host = Some(host);
        let subagent = output.subagent.clone();
        // Those of the tab, which isn't drawn, and of the last frame.
        self.live_slots.clear(cx.entity_id());
        self.live_slots.clear(host);
        if let Some(id) = subagent {
            return self.render_subagent_output(&id, cx);
        }
        self.sync_view(cx);
        self.step_glide(window, cx);
        if self.fade_answers() {
            ui::request_animation_frame(window);
        }
        self.list.follow_rem_size(window.rem_size());
        let scroll = self.scroll_estimate();
        let rows = list(
            self.list.state(),
            cx.processor(|this, ix, window, cx| this.render_row(ix, window, cx)),
        );
        Some(
            div()
                .id("command-output-conversation")
                .debug_selector(|| "command-output-conversation".into())
                .relative()
                .size_full()
                .capture_action(cx.listener(Self::copy_selection))
                .on_scroll(cx.listener(Self::on_wheel))
                // A hint's click on a fold or some text leaves the keyboard
                // here; a menu it opened keeps it.
                .capture_any_mouse_down(cx.listener(|_, _, window, cx| {
                    if !crate::features::click_hints::is_hint_click(window) {
                        return;
                    }
                    let before = window.focused(cx);
                    let view = cx.weak_entity();
                    window.defer(cx, move |window, cx| {
                        let _ = view.update(cx, |this, cx| {
                            if window.focused(cx) == before || focused_text_view(window) {
                                window.focus(&this.keyboard_target(cx), cx);
                            }
                        });
                    });
                }))
                // As in the tab: only a selection keeps the keyboard.
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseUpEvent, window, cx| {
                        if focused_text_view(window)
                            && gpui_kit::base::TextSelection::selected_text(window, cx).is_empty()
                        {
                            window.focus(&this.keyboard_target(cx), cx);
                        }
                    }),
                )
                .child(self.pane_meter(cx))
                .child(
                    div()
                        .size_full()
                        .when(self.todo_rail_left(cx), |d| d.pl(px(RAIL_GUTTER)))
                        .child(rows.size_full()),
                )
                .children(self.render_rail(&scroll, cx))
                .children(self.render_history_status(cx))
                .children(self.render_jump_down(cx))
                .children(self.render_link_menu())
                .into_any_element(),
        )
    }

    /// The same steps the Agents window shows of it.
    fn render_subagent_output(&self, id: &str, cx: &mut Context<Self>) -> Option<AnyElement> {
        let helper = self.helpers().into_iter().find(|it| it.id() == id);
        let body = match helper {
            Some(helper) => self.render_helper_activity(helper, cx),
            None => empty_state(
                IconName::MessageSquare,
                language::text(cx, "session.agents.activity.gone"),
            ),
        };
        let follow = &self.output.as_ref()?.follow;
        follow.follow();
        Some(
            div()
                .relative()
                .size_full()
                .capture_action(cx.listener(Self::copy_selection))
                .child(
                    v_flex()
                        .id("command-output-thread")
                        .debug_selector(|| "command-output-thread".into())
                        .size_full()
                        .overflow_y_scroll()
                        .track_scroll(&follow.scroll)
                        .px_4()
                        .pb_4()
                        .child(body),
                )
                .children(self.render_link_menu())
                .vertical_scrollbar(&follow.scroll)
                .into_any_element(),
        )
    }

    /// The row at the top of the list, and how far into it.
    #[cfg(test)]
    pub(crate) fn reads_from(&self) -> (usize, Pixels) {
        let top = self.list.state().logical_scroll_top();
        (top.item_ix, top.offset_in_item)
    }

    #[cfg(test)]
    pub(crate) fn follows_end(&self) -> bool {
        self.list.state().is_following_tail()
    }
}
