//! Half-page actions follow the focus path, not the mouse or the active tab.

use gpui_kit::*;

// Keep the names already stored in keymap.json.
actions!(session, [ScrollConversationDown, ScrollConversationUp]);

/// Bind both directions on the bubble path. The innermost listener consumes
/// the action even at a boundary, so an ancestor never scrolls instead.
pub fn on_scroll<E: InteractiveElement, T: 'static>(
    element: E,
    cx: &Context<T>,
    scroll: impl Fn(&mut T, bool, &Window, &mut Context<T>) + Clone + 'static,
) -> E {
    let down = scroll.clone();
    element
        .on_action(
            cx.listener(move |this, _: &ScrollConversationDown, window, cx| {
                down(this, true, window, cx);
            }),
        )
        .on_action(
            cx.listener(move |this, _: &ScrollConversationUp, window, cx| {
                scroll(this, false, window, cx);
            }),
        )
}

/// Add `GentleScroll` to the element's key context alongside its own tags.
/// The element must track focus or contain the focused descendant. For a
/// uniform list, pass `&list.0.borrow().base_handle`.
pub fn surface<E: InteractiveElement, T: 'static>(
    element: E,
    scroll: &ScrollHandle,
    cx: &Context<T>,
) -> E {
    let scroll = scroll.clone();
    on_scroll(element, cx, move |_, down, _, cx| {
        let mut offset = scroll.offset();
        let half = scroll.bounds().size.height * 0.5;
        let y = offset.y + if down { -half } else { half };
        let y = y.clamp(-scroll.max_offset().y, px(0.));
        if y != offset.y {
            offset.y = y;
            scroll.set_offset(offset);
            cx.notify();
        }
    })
}

#[cfg(test)]
mod tests {
    use super::surface;
    use ::gpui::{self, KeyContext, Keystroke};
    use core::prelude::v1::test;
    use gentle_core::keymap;
    use gpui_kit::*;

    #[gpui::test]
    fn scrolling_is_not_a_terminal_or_workspace_shortcut(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::app::bind_app_shortcuts(cx);
            for context in ["GentleWorkspace", "Terminal"] {
                let contexts = [KeyContext::parse(context).unwrap()];
                for keys in ["alt-shift-j", "alt-shift-k"] {
                    let input = [Keystroke::parse(keys).unwrap()];
                    let bindings = cx.key_bindings();
                    let (found, pending) = bindings.borrow().bindings_for_input(&input, &contexts);
                    assert!(!pending && found.is_empty(), "{context}: {keys}");
                }
            }
        });
    }

    struct Nested {
        focus: FocusHandle,
        inner: ScrollHandle,
        content_height: Pixels,
        outer: ScrollHandle,
    }

    impl Render for Nested {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let inner = div()
                .id("inner")
                .key_context("FileTree GentleScroll")
                .track_focus(&self.focus)
                .size(px(100.))
                .overflow_x_scroll()
                .overflow_y_scroll()
                .track_scroll(&self.inner)
                .child(div().w(px(200.)).h(self.content_height));
            let outer = div()
                .id("outer")
                .key_context("GentleScroll")
                .size(px(150.))
                .overflow_y_scroll()
                .track_scroll(&self.outer)
                .child(surface(inner, &self.inner, cx))
                .child(div().h(px(300.)));
            surface(outer, &self.outer, cx)
        }
    }

    #[gpui::test]
    fn focused_surface_keeps_the_scroll_even_at_its_edges(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            let user = keymap::parse(
                r#"{"bindings":[
                    {"keys":"ctrl-alt-0","action":"session::ScrollConversationDown"},
                    {"keys":"ctrl-alt-8","action":"session::ScrollConversationUp"}
                ]}"#,
            );
            assert!(crate::app::bind_keys_from(user, cx).is_empty());
        });
        let (view, cx) = cx.add_window_view(|window, cx| {
            let focus = cx.focus_handle();
            window.focus(&focus, cx);
            Nested {
                focus,
                inner: ScrollHandle::new(),
                content_height: px(175.),
                outer: ScrollHandle::new(),
            }
        });
        cx.run_until_parked();
        let (inner, outer, focus) = view.read_with(cx, |v, _| {
            (v.inner.clone(), v.outer.clone(), v.focus.clone())
        });
        assert!(outer.max_offset().y > px(0.));
        inner.set_offset(point(px(-20.), px(0.)));
        for (keys, y) in [
            ("alt-shift-j", -50.),
            ("ctrl-alt-0", -75.),
            ("alt-shift-j", -75.),
            ("alt-shift-k", -25.),
            ("ctrl-alt-8", 0.),
        ] {
            cx.simulate_keystrokes(keys);
            cx.run_until_parked();
            assert_eq!(inner.offset(), point(px(-20.), px(y)), "{keys}");
            assert_eq!(outer.offset().y, px(0.));
            cx.update(|window, _| assert!(focus.is_focused(window)));
        }

        view.update(cx, |v, cx| {
            v.content_height = px(50.);
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(inner.max_offset().y, px(0.));
        cx.simulate_keystrokes("alt-shift-j");
        cx.run_until_parked();
        assert_eq!(inner.offset(), point(px(-20.), px(0.)));
        assert_eq!(outer.offset().y, px(0.));
    }
}
