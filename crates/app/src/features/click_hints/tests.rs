use super::*;
use crate::shared::{button::ActionButton, ui};
use gpui_kit::{
    AppContext as _, Context, FocusHandle, Focusable as _, InteractiveElement as _, Render,
    Subscription, TestAppContext,
};

use gpui_kit::component::input::{Input, InputState};

impl Hints {
    // Standalone feature tests don't mount the workspace key interceptor.
    pub(crate) fn focus_panel(bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let mut hints = Self::new(window);
        hints.start(window, cx);
        let label = hints
            .choices
            .iter()
            .find(|h| h.focus_only && h.bounds == bounds)
            .expect("no focus label on viewport")
            .label
            .to_lowercase();
        for key in label.chars() {
            assert!(hints.key(
                &Keystroke {
                    key: key.to_string(),
                    modifiers: Modifiers::none(),
                    key_char: None
                },
                window,
                cx
            ));
        }
    }
}

struct Host {
    editor: gpui_kit::Entity<InputState>,
    focus: FocusHandle,
    clicks: usize,
    panel: FocusHandle,
    panel_keys: Vec<String>,
    dense: bool,
    covered: bool,
    extra_targets: usize,
    toolbar: Vec<Bounds<Pixels>>,
    hints: Hints,
    _keys: Subscription,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .child(
                div()
                    .track_focus(&self.focus)
                    .key_context(crate::features::terminal::KEY_CONTEXT),
            )
            .on_action(cx.listener(
                |this, _: &crate::features::workspace::ClickHints, window, cx| {
                    this.hints.start(window, cx);
                    cx.notify();
                },
            ))
            .child(div().track_focus(&self.panel).on_key_down(cx.listener(
                |this, event: &gpui_kit::KeyDownEvent, _, _| {
                    this.panel_keys.push(event.keystroke.key.clone());
                },
            )))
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
                    .debug_selector(move || format!("row-{value}"))
                    .w(px(400.))
                    .h(px(30.))
                    .child(ui::click_target_for(self.panel.clone()))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            this.clicks += value;
                            if value == 100 {
                                this.editor.update(cx, |state, cx| state.focus(window, cx));
                            }
                        }),
                    )
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .left(px(if self.covered { 0. } else { 30. }))
                            .occlude(),
                    )
            }))
            .children((0..self.extra_targets).map(|i| {
                let item = div().absolute().size(px(32.)).child(ui::click_target());
                if i < 2 {
                    item.left(px(280. + 32. * i as f32)).top(px(180.))
                } else {
                    item.right(px(4.)).top(px(180. + 36. * i as f32))
                }
            }))
            .children(self.toolbar.iter().map(|b| {
                div()
                    .absolute()
                    .left(b.left())
                    .top(b.top())
                    .w(b.size.width)
                    .h(b.size.height)
                    .child(ui::click_target())
            }))
            .child(Input::new(&self.editor))
            .children(self.dense.then(|| {
                div()
                    .absolute()
                    .left(px(420.))
                    .top(px(200.))
                    .w(px(240.))
                    .h(px(90.))
                    .debug_selector(|| "dense".into())
                    .children((0..3).map(|_| {
                        div()
                            .relative()
                            .w_full()
                            .h(px(30.))
                            .child(ui::click_target())
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, _| this.clicks += 1),
                            )
                            .on_mouse_up(
                                MouseButton::Left,
                                cx.listener(|this, _, _, _| this.clicks += 1),
                            )
                    }))
                    .child(ui::focus_target(self.panel.clone()))
            }))
            .children(self.hints.overlay())
    }
}

fn host_window(
    cx: &mut TestAppContext,
) -> (gpui_kit::Entity<Host>, &mut gpui_kit::VisualTestContext) {
    cx.update(gpui_kit::init);
    cx.update(|cx| crate::app::bind_keys_from(Default::default(), cx));
    let (host, cx) = cx.add_window_view(|window, cx: &mut Context<Host>| {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let weak = cx.weak_entity();
        Host {
            focus,
            editor: cx.new(|cx| InputState::new(window, cx)),
            clicks: 0,
            panel: cx.focus_handle(),
            panel_keys: Vec::new(),
            dense: false,
            covered: false,
            extra_targets: 0,
            toolbar: Vec::new(),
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
    (host, cx)
}

#[gpui::test]
fn click_hints_focus_a_dense_panel_without_clicking_a_row(cx: &mut TestAppContext) {
    let (host, cx) = host_window(cx);
    cx.simulate_resize(size(px(740.), px(600.)));
    cx.update(|_, cx| {
        host.update(cx, |this, cx| {
            this.dense = true;
            cx.notify();
        })
    });
    cx.run_until_parked();
    let panel = cx.debug_bounds("dense").unwrap();
    cx.simulate_keystrokes("ctrl-f");
    cx.run_until_parked();
    let (label, row) = cx.update(|_, cx| {
        let choices = &host.read(cx).hints.choices;
        let rows: Vec<_> = choices
            .iter()
            .filter(|h| panel.contains(&h.position) && h.bounds != panel)
            .collect();
        assert_eq!(rows.len(), 3);
        let focus = choices
            .iter()
            .find(|h| h.bounds == panel)
            .expect("missing panel hint");
        assert!(panel.contains(&focus.badge.center()));
        assert!(rows.iter().all(|row| !row.badge.intersects(&focus.badge)));
        (focus.label.to_lowercase(), rows[0].label.to_lowercase())
    });
    cx.simulate_keystrokes(&format!("{label} x"));
    cx.update(|window, cx| {
        assert!(host.read(cx).panel.is_focused(window));
        assert_eq!(host.read(cx).panel_keys, ["x"]);
        assert_eq!(host.read(cx).clicks, 0);
    });
    cx.simulate_keystrokes(&format!("ctrl-f {row}"));
    cx.update(|_, cx| assert_eq!(host.read(cx).clicks, 2));
}

#[gpui::test]
fn click_hints_route_the_next_key_to_the_selected_panel(cx: &mut TestAppContext) {
    let (host, cx) = host_window(cx);
    cx.run_until_parked();
    let row = cx.debug_bounds("row-10").unwrap();
    let at = point(row.left() + px(1.), row.center().y);
    cx.simulate_click(at, Modifiers::none());
    cx.update(|window, cx| {
        assert!(host.read(cx).focus.is_focused(window));
        assert_eq!(host.read(cx).clicks, 10);
    });
    cx.simulate_keystrokes("ctrl-f s x");
    cx.update(|_, cx| {
        assert_eq!(host.read(cx).clicks, 20);
        assert_eq!(host.read(cx).panel_keys, ["x"]);
    });
    cx.simulate_keystrokes("ctrl-f d");
    cx.run_until_parked();
    cx.update(|window, cx| assert!(host.read(cx).editor.focus_handle(cx).is_focused(window)));
    cx.simulate_input("typed");
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(host.read(cx).clicks, 120);
        assert_eq!(host.read(cx).editor.read(cx).value(), "typed");
    });
}

#[gpui::test]
fn click_hints_leave_right_rail_icons_clear_while_filtering(cx: &mut TestAppContext) {
    let (host, cx) = host_window(cx);
    for rem in [12.8, 16., 24.] {
        cx.simulate_resize(gpui_kit::size(px(740.), px(600.)));
        cx.update(|window, cx| {
            window.set_rem_size(px(rem));
            host.update(cx, |this, cx| {
                this.extra_targets = 7;
                cx.notify();
            });
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("ctrl-f");
        cx.run_until_parked();
        let first = cx.debug_bounds("hint-AF").unwrap();
        let second = cx.debug_bounds("hint-AG").unwrap();
        assert!(!first.intersects(&second));
        let offset = px(9.5 * rem / 16. + 1.);
        if rem == 24. {
            // The badges are wider than the adjacent tools at 150%.
            assert_eq!(first.top(), px(213.));
            assert_eq!(second.top(), px(211.));
            assert!(second.left() >= px(344.), "{second:?}");
        } else {
            for toolbar in [first, second] {
                assert!(
                    (toolbar.top() - px(196.) - offset).abs() <= px(0.5),
                    "{toolbar:?}"
                );
            }
        }
        let badge = cx.debug_bounds("hint-SA").unwrap();
        assert!(
            (px(720.) - badge.right() - offset).abs() <= px(0.5),
            "{badge:?}"
        );
        assert!(badge.bottom() >= px(396.) && badge.top() <= px(428.));
        cx.simulate_keystrokes("s");
        cx.run_until_parked();
        assert_eq!(cx.debug_bounds("hint-SA"), Some(badge));
        cx.update(|window, cx| assert!(host.read(cx).focus.is_focused(window)));
        cx.simulate_keystrokes("escape");
    }
}

#[gpui::test]
fn click_hints_keep_rail_labels_aligned_beside_file_rows(cx: &mut TestAppContext) {
    let (host, cx) = host_window(cx);
    cx.simulate_resize(size(px(736.), px(600.)));
    for gutter in [32., 12.] {
        let rows = (0..10).map(|i| {
            Bounds::new(
                point(px(430. - gutter), px(170. + i as f32 * 28.)),
                size(px(260.), px(28.)),
            )
        });
        let rail = (0..6).map(|i| {
            Bounds::new(
                point(px(690.), px(183. + i as f32 * 40.)),
                size(px(34.), px(34.)),
            )
        });
        cx.update(|_, cx| {
            host.update(cx, |this, cx| {
                this.toolbar = rows.chain(rail).collect();
                cx.notify();
            })
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("ctrl-f");
        cx.run_until_parked();
        // These are the six icon codes in reading order among the file rows.
        for (i, id) in [
            "hint-AG", "hint-AK", "hint-SA", "hint-SD", "hint-SH", "hint-SK",
        ]
        .into_iter()
        .enumerate()
        {
            let badge = cx.debug_bounds(id).unwrap();
            assert_eq!(
                badge.center().y,
                px(200. + i as f32 * 40.),
                "{id}: {badge:?}"
            );
            assert!(
                (badge.right() - px(696.5)).abs() <= px(0.5),
                "{id}: {badge:?}"
            );
            if gutter == 32. {
                assert!(badge.left() >= px(690. - gutter));
            }
        }
        cx.simulate_keystrokes("escape");
    }
}

#[gpui::test]
fn click_hints_clear_stacked_tools_search_and_button_text(cx: &mut TestAppContext) {
    let (host, cx) = host_window(cx);
    let rect = |x, y, w, h| Bounds::new(point(px(x), px(y)), size(px(w), px(h)));
    // Bell in the title bar, file tools directly below, then a search field.
    let mut controls: Vec<_> = [0., 36.]
        .into_iter()
        .flat_map(|y| [598., 630., 662.].map(move |x| rect(x, y, 30., 32.)))
        .collect();
    controls.extend([
        rect(450., 72., 244., 32.),
        rect(300., 310., 108., 30.), // Open agent
        rect(170., 420., 244., 32.), // A second field with every side clear
        rect(130., 558., 130., 36.), // Terminal
    ]);
    cx.simulate_resize(size(px(708.), px(600.)));
    cx.update(|_, cx| {
        host.update(cx, |this, cx| {
            this.toolbar = controls.clone();
            cx.notify();
        })
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("ctrl-f");
    cx.run_until_parked();
    let mut placed = Vec::new();
    let mut covered = Vec::new();
    for id in [
        "hint-AA", "hint-AS", "hint-AD", "hint-AF", "hint-AG", "hint-AH", "hint-AJ", "hint-AK",
        "hint-AL", "hint-SA", "hint-SS", "hint-SD", "hint-SF",
    ] {
        let badge = cx.debug_bounds(id).unwrap();
        assert!(
            badge.left() >= px(0.)
                && badge.top() >= px(0.)
                && badge.right() <= px(708.)
                && badge.bottom() <= px(600.)
        );
        assert!(
            !placed.iter().any(|other| badge.intersects(other)),
            "{id}: {badge:?}"
        );
        placed.push(badge);
        for (i, control) in controls.iter().enumerate() {
            // The search text can fill all 244px, including the final 64px.
            // There is room outside for both its own badge and the toolbar's.
            if i < 6 && i == placed.len() - 1 && badge.intersects(control) {
                // Only the tool's own padding is available beside its glyph.
                assert_eq!(badge.right(), control.center().x - px(10.5));
            } else if badge.intersects(control) {
                covered.push((id, i, badge));
            }
        }
    }
    assert!(covered.is_empty(), "{covered:?}");
    assert_eq!(cx.debug_bounds("hint-SS").unwrap().top(), px(341.));
}

#[gpui::test]
fn click_hints_keep_title_bar_labels_separate_and_in_order(cx: &mut TestAppContext) {
    let (host, cx) = host_window(cx);
    let rect = |x, y, w, h| Bounds::new(point(px(x), px(y)), size(px(w), px(h)));
    let mut controls = vec![rect(12., 4., 186., 28.), rect(204., 4., 28., 28.)];
    controls.extend([
        rect(588., 4., 28., 28.),
        rect(620., 4., 28., 28.),
        rect(653., 8., 20., 20.),
        rect(679., 8., 20., 20.),
    ]);
    controls.push(rect(384., 44.5, 180., 26.));
    controls.extend([568., 596., 624., 668.].map(|x| rect(x, 47.5, 20., 20.)));
    controls.push(rect(384., 80., 268., 30.));
    cx.simulate_resize(size(px(708.), px(600.)));
    cx.update(|_, cx| {
        host.update(cx, |this, cx| {
            this.toolbar = controls.clone();
            cx.notify();
        })
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("ctrl-f");
    cx.run_until_parked();
    let badges = [
        "hint-AA", "hint-AS", "hint-AD", "hint-AF", "hint-AG", "hint-AH", "hint-AJ", "hint-AK",
        "hint-AL", "hint-SA", "hint-SS", "hint-SD", "hint-SF", "hint-SG", "hint-SH",
    ]
    .map(|id| cx.debug_bounds(id).unwrap());
    for (i, badge) in badges.iter().enumerate() {
        assert!(
            !badges[..i].iter().any(|other| badge.intersects(other)),
            "{i}: {badges:?}"
        );
        for control in &controls {
            let center = control.center();
            let glyph = Bounds::new(
                point(center.x - px(9.), center.y - px(9.)),
                size(px(18.), px(18.)),
            );
            assert!(!badge.intersects(&glyph), "{badge:?} over {glyph:?}");
        }
    }
    assert!(badges[0].right() <= badges[1].left());
    for (badge, control) in badges[2..6].iter().zip(&controls[2..6]) {
        assert!(
            (badge.center().x - control.center().x).abs() <= px(16.),
            "{badge:?} for {control:?}"
        );
        assert!(badge.bottom() <= px(50.));
    }
}

#[gpui::test]
fn click_hints_in_terminal_context_skip_disabled_and_covered_and_keep_focus(
    cx: &mut TestAppContext,
) {
    let (host, cx) = host_window(cx);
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
    cx.update(|window, cx| {
        assert_eq!(host.read(cx).clicks, 111);
        assert!(!host.read(cx).panel.is_focused(window));
    });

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
