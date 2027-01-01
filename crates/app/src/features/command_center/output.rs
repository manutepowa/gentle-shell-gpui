//! The chosen session's output, or its subagent's, read over the Command
//! center in a modal the window draws ([`CommandCenter::render_output`]). Going
//! to another card there reads that one. Nothing is written or started in it.

use gpui_kit::assets::IconName;
use gpui_kit::base::FocusTrapElement as _;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::*;

use super::{CommandCenter, Note, Place, Talk};
use crate::features::session::SessionView;
use crate::features::session::command_center::Loaded;
use crate::features::workspace::{NextTab, PrevTab, ToggleCommandOutput};
use crate::shared::button::ActionButton;
use crate::shared::{keyboard_scroll, language, ui};

/// Its key context.
pub const OUTPUT_CONTEXT: &str = "GentleCommandOutput";

/// The modal, while it is open.
pub(super) struct Output {
    focus: FocusHandle,
    /// What had the keyboard as it opened, and what was chosen.
    from: Option<FocusHandle>,
    chosen: (Talk, Option<String>),
    /// The session being read, and which of its subagents.
    shows: Option<(WeakEntity<SessionView>, Option<String>)>,
}

impl CommandCenter {
    pub fn output_open(&self) -> bool {
        self.output.is_some()
    }

    /// What is chosen, as [`Output::chosen`] keeps it.
    fn chosen_id(&self) -> Option<(Talk, Option<String>)> {
        let to = self.recipient()?;
        let (talk, subagent) = to.id();
        Some((talk.clone(), subagent.map(str::to_string)))
    }

    /// Read the output of the chosen card, or go back from it.
    pub(super) fn toggle_output(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.output.is_some() {
            self.close_output(window, cx);
            return;
        }
        // The picker over the panel has the keyboard.
        if self.picks_profile.is_some() {
            return;
        }
        let Some(chosen) = self.chosen_id() else {
            let said = language::text(cx, "command_center.output.choose");
            self.note = Some(Note::said(said));
            cx.notify();
            return;
        };
        let focus = cx.focus_handle();
        self.output = Some(Output {
            focus: focus.clone(),
            from: window.focused(cx),
            chosen,
            shows: None,
        });
        self.follow_output(cx);
        focus.focus(window, cx);
        cx.notify();
    }

    /// Back to the cards, on the one read last. The keyboard goes where it
    /// was, or, from another card, to the same part of the screen.
    fn close_output(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(output) = self.drop_output(cx) else {
            return;
        };
        // A dialog over it may have the keyboard already.
        if !output.focus.contains_focused(window, cx) {
            return;
        }
        let same = self.chosen_id() == Some(output.chosen);
        match output.from {
            Some(from) if same => from.focus(window, cx),
            _ => self.take_keyboard(window, cx),
        }
    }

    /// It isn't read any more, and the keyboard stays where it is.
    pub(super) fn drop_output(&mut self, cx: &mut Context<Self>) -> Option<Output> {
        let output = self.output.take()?;
        if let Some((agent, _)) = &output.shows {
            let _ = agent.update(cx, |agent, cx| agent.leave_output(cx));
        }
        cx.notify();
        Some(output)
    }

    /// While it is open, the keyboard is its own.
    pub(super) fn focus_output(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(output) = &self.output else {
            return false;
        };
        output.focus.focus(window, cx);
        true
    }

    /// Read what is chosen now: another card, or the same one once it has its
    /// tab.
    fn follow_output(&mut self, cx: &mut Context<Self>) {
        let wanted = self.recipient().and_then(|to| {
            // Its tab went on to another conversation.
            if matches!(self.place(&to.talk, cx), Place::Moved | Place::Closed) {
                return None;
            }
            let agent = self.agent(&to.talk.key)?;
            Some((agent.downgrade(), to.subagent.map(|subagent| subagent.id)))
        });
        let Some(output) = &mut self.output else {
            return;
        };
        if output.shows == wanted {
            return;
        }
        let focus = output.focus.clone();
        let was = std::mem::replace(&mut output.shows, wanted.clone());
        if let Some((agent, _)) = was {
            let _ = agent.update(cx, |agent, cx| agent.leave_output(cx));
        }
        if let Some((agent, subagent)) = wanted {
            let _ = agent.update(cx, |agent, cx| agent.show_output(subagent, focus, cx));
        }
    }

    /// What the modal holds, for the view `host` that draws it.
    pub fn render_output(
        &mut self,
        host: EntityId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.output.as_ref()?;
        let Some(to) = self.recipient() else {
            // Its session closed.
            self.close_output(window, cx);
            return None;
        };
        self.follow_output(cx);
        let output = self.output.as_ref()?;
        let focus = output.focus.clone();
        let agent = output.shows.as_ref().and_then(|(agent, _)| agent.upgrade());
        let agent = agent.filter(|it| to.subagent.is_some() || it.read(cx).has_output());
        let body = agent.and_then(|agent| SessionView::output_overlay(&agent, host, window, cx));
        let body = body.unwrap_or_else(|| {
            let says = match self.loaded(&to.talk.key, cx) {
                Loaded::Failed(why) if !why.trim().is_empty() => why,
                Loaded::Loading => language::text(cx, "command_center.loading"),
                Loaded::Yes => language::text(cx, "command_center.output.empty"),
                _ => language::text(cx, "command_center.output.not_loaded"),
            };
            v_flex()
                .id("command-output-says")
                .size_full()
                .items_center()
                .justify_center()
                .p_4()
                .text_sm()
                .text_color(ui::muted())
                .child(says)
                .into_any_element()
        });
        let title = self.whose(&to);
        let close = language::text(cx, "command_center.output.close");
        let close = ActionButton::new("command-output-close")
            .ghost()
            .xsmall()
            .icon(Icon::new(IconName::X))
            .action_tooltip(close, &ToggleCommandOutput, Some(OUTPUT_CONTEXT), cx)
            .on_click(cx.listener(|this, _, window, cx| this.close_output(window, cx)));
        let modal = v_flex()
            .debug_selector(|| "command-output".into())
            .key_context(format!("{OUTPUT_CONTEXT} GentleScroll").as_str())
            .focus_trap("command-output", &focus)
            .role(Role::Group)
            .aria_label(title.clone())
            .size_full()
            .on_action(cx.listener(|this, _: &ToggleCommandOutput, window, cx| {
                this.close_output(window, cx);
            }))
            // As on the screen under it, they go through the sessions.
            .on_action(cx.listener(|this, _: &NextTab, window, cx| {
                this.step_session(true, window, cx);
            }))
            .on_action(cx.listener(|this, _: &PrevTab, window, cx| {
                this.step_session(false, window, cx);
            }))
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let key = &event.keystroke;
                if key.key == "escape" && !key.modifiers.modified() {
                    cx.stop_propagation();
                    if !event.is_held {
                        this.close_output(window, cx);
                    }
                }
            }));
        let modal = keyboard_scroll::on_scroll(modal, cx, move |this, down, _, cx| {
            let shows = this.output.as_ref().and_then(|it| it.shows.clone());
            if let Some((agent, _)) = shows {
                let _ = agent.update(cx, |agent, cx| agent.scroll_output(down, cx));
                // The workspace paints these rows inline, not the session tab.
                App::notify(cx, host);
            }
        });
        Some(
            modal
                .child(
                    h_flex()
                        .flex_none()
                        .min_w_0()
                        .gap_2()
                        .pl_4()
                        .pr_1()
                        .py_1()
                        .text_sm()
                        .text_color(ui::muted())
                        .child(div().flex_1().min_w_0().truncate().child(title))
                        .child(close),
                )
                .child(div().flex_1().min_h_0().min_w_0().child(body))
                .into_any_element(),
        )
    }
}
