use super::*;
use crate::shared::{button::ActionButton, ui};
use gpui_kit::{
    Context, FocusHandle, InteractiveElement as _, Render, Subscription, TestAppContext,
};

struct Host {
    focus: FocusHandle,
    clicks: usize,
    covered: bool,
    extra_targets: usize,
    hints: Hints,
    _keys: Subscription,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .track_focus(&self.focus)
            .key_context(crate::features::terminal::KEY_CONTEXT)
            .on_action(cx.listener(
                |this, _: &crate::features::workspace::ClickHints, window, cx| {
                    this.hints.start(window, cx);
                    cx.notify();
                },
            ))
            .child(ActionButton::new("disabled").disabled(true).label("Off"))
            .child(
                div()
                    .relative()
                    .size(px(40.))
                    .child(ui::click_target())
                    .child(div().absolute().inset_0().occlude()),
            )
            .child(
                ActionButton::new("run")
                    .label("Run")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.clicks += 1;
                        cx.notify();
                    })),
            )
            .children([10, 100].map(|value| {
                div()
                    .relative()
                    .w(px(400.))
                    .h(px(30.))
                    .child(ui::click_target())
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, _| this.clicks += value),
                    )
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .left(px(if self.covered { 0. } else { 30. }))
                            .occlude(),
                    )
            }))
            .children(
                (0..self.extra_targets)
                    .map(|_| div().relative().size(px(30.)).child(ui::click_target())),
            )
            .children(self.hints.overlay())
    }
}

#[gpui::test]
fn click_hints_in_terminal_context_skip_disabled_and_covered_and_keep_focus(
    cx: &mut TestAppContext,
) {
    cx.update(gpui_kit::init);
    cx.update(|cx| crate::app::bind_keys_from(Default::default(), cx));
    let (host, cx) = cx.add_window_view(|window, cx: &mut Context<Host>| {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let weak = cx.weak_entity();
        Host {
            focus,
            clicks: 0,
            covered: false,
            extra_targets: 0,
            hints: Hints::new(window),
            _keys: cx.intercept_keystrokes(move |event, window, cx| {
                let _ = weak.update(cx, |this, cx| {
                    if this.hints.key(&event.keystroke, window, cx) {
                        cx.stop_propagation();
                        cx.notify();
                    }
                });
            }),
        }
    });
    cx.simulate_keystrokes("ctrl-f escape a");
    cx.update(|window, cx| {
        assert!(host.read(cx).focus.is_focused(window));
        assert_eq!(host.read(cx).clicks, 0);
    });
    cx.simulate_keystrokes("ctrl-f a");
    cx.update(|_, cx| assert_eq!(host.read(cx).clicks, 1));
    cx.simulate_keystrokes("ctrl-f s ctrl-f d");
    cx.update(|_, cx| assert_eq!(host.read(cx).clicks, 111));
    cx.simulate_keystrokes("ctrl-f");
    cx.update(|_, cx| {
        host.update(cx, |this, cx| {
            this.covered = true;
            cx.notify();
        })
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("s");
    cx.update(|_, cx| assert_eq!(host.read(cx).clicks, 111));

    // Ten targets: S narrows the choices to SA. Only restarting makes AA reachable.
    cx.update(|_, cx| {
        host.update(cx, |this, cx| {
            this.covered = false;
            this.extra_targets = 7;
            cx.notify();
        });
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("ctrl-f s ctrl-f a a");
    cx.update(|_, cx| assert_eq!(host.read(cx).clicks, 112));
    cx.update(|_, cx| {
        let file = r#"{"bindings":[
            {"keys":"ctrl-f","action":null},
            {"keys":"ctrl-alt-y","action":"gentle::ClickHints"},
            {"keys":"s","action":"gentle::ClickHints"}
        ]}"#;
        crate::app::bind_keys_from(gentle_core::keymap::parse(file), cx);
    });
    cx.simulate_keystrokes("ctrl-alt-y s ctrl-f a a");
    cx.update(|_, cx| assert_eq!(host.read(cx).clicks, 112));
    cx.simulate_keystrokes("ctrl-alt-y s ctrl-alt-y a a");
    cx.update(|_, cx| assert_eq!(host.read(cx).clicks, 113));
}
