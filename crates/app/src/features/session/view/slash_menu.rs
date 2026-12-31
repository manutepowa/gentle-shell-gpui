//! The `/` command and `$` skill menu over the composer.

use gpui_kit::base::A11yDisabledExt as _;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::live::MenuQuery;
use crate::features::session::{self, SessionView};
use crate::features::session::{builtins, submit::dollar_query_at};
use crate::shared::{language, ui};
use gentle_core::commands::{self, SlashCommand};

impl SessionView {
    pub(in crate::features::session) fn reset_inline_skill_menu(&mut self) {
        if self
            .live
            .slash_dismissed
            .as_ref()
            .is_some_and(|key| key.text.starts_with('$'))
        {
            self.live.slash_dismissed = None;
        }
    }

    /// A bare slash command uses the whole draft. Inline skills match only
    /// the bare name, never the backend's common `skill:` prefix.
    fn slash_matches(&self, cx: &App) -> Option<(MenuQuery, Vec<SlashCommand>)> {
        let state = self.composer.read(cx);
        let text = state.value();
        let key = if let Some(range) = dollar_query_at(&text, state.cursor()) {
            MenuQuery {
                start: range.start,
                text: text[range].to_string(),
            }
        } else if text.starts_with('/') && !text.contains(char::is_whitespace) {
            MenuQuery {
                start: 0,
                text: text.to_string(),
            }
        } else {
            return None;
        };
        if self.live.slash_dismissed.as_ref() == Some(&key) {
            return None;
        }
        let query = &key.text[1..];
        let matches = if key.text.starts_with('$') {
            self.commands()
                .into_iter()
                .filter(|command| {
                    command
                        .name
                        .strip_prefix("skill:")
                        .is_some_and(|name| name.contains(query))
                })
                .collect()
        } else {
            commands::slash_matches(self.commands(), query)
        };
        (!matches.is_empty()).then_some((key, matches))
    }

    fn slash_cursor(&self, key: &MenuQuery, count: usize) -> usize {
        if &self.live.slash_query == key {
            self.live.slash_cursor.min(count.saturating_sub(1))
        } else {
            0
        }
    }

    /// ↑/↓ move through the `/` menu, Tab fills in the highlighted command,
    /// Enter picks it (see [`Pick`]): a command the app shows natively opens
    /// its screen on that one press, a skill becomes an inline reference in
    /// the prompt, and the rest is filled in for the next Enter to send. Esc
    /// closes the menu. Runs as a keystroke interceptor so it wins over the
    /// composer.
    pub(in crate::features::session) fn slash_menu_key(
        &mut self,
        keystroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let m = &keystroke.modifiers;
        if m.platform || m.control || m.alt || m.shift {
            return false;
        }
        if !self.composer.focus_handle(cx).is_focused(window) {
            return false;
        }
        let Some((key, matches)) = self.slash_matches(cx) else {
            return false;
        };
        let n = matches.len();
        let cursor = self.slash_cursor(&key, n);
        match keystroke.key.as_str() {
            "up" | "down" => {
                let next = if keystroke.key == "up" {
                    (cursor + n - 1) % n
                } else {
                    (cursor + 1) % n
                };
                self.live.slash_query = key;
                self.live.slash_cursor = next;
                self.live.slash_scroll.scroll_to_item(next);
            }
            "tab" if !key.text.starts_with('$') => {
                if !matches[cursor].is_soon() {
                    self.insert_command(&matches[cursor].name, window, cx);
                }
            }
            "enter" | "tab" => {
                let picked = &matches[cursor].name;
                if matches[cursor].is_soon() {
                    return true;
                }
                // Typed in full, completion has nothing left to add: Enter
                // is the composer's own send, as it was.
                if pick(picked) == Pick::Complete && key.text == format!("/{picked}") {
                    return false;
                }
                self.pick_command(picked, window, cx);
            }
            "escape" => {
                self.live.slash_dismissed = Some(key);
                self.live.escape_closed = Some(std::time::Instant::now());
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    /// What picking a `/` row does, whether it was highlighted and Enter was
    /// pressed or the pointer clicked it: one press is enough for everything
    /// the row means.
    pub(in crate::features::session) fn pick_command(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.command_pending(name) {
            return;
        }
        match pick(name) {
            // Sent as a command would be: the screen opens on this press.
            Pick::Open => self.open_screen_command(name, window, cx),
            // Nothing opens and nothing is sent: the prompt keeps the skill.
            Pick::Skill => self.insert_skill_reference(name, window, cx),
            // Filled in for the next Enter, as before.
            Pick::Complete => self.insert_command(name, window, cx),
        }
    }

    /// Whether the `/` menu is up (it opens over what is above the composer).
    pub(in crate::features::session) fn slash_menu_open(&self, cx: &App) -> bool {
        self.slash_matches(cx).is_some()
    }

    pub(in crate::features::session) fn inline_skill_menu_open(&self, cx: &App) -> bool {
        self.slash_matches(cx)
            .is_some_and(|(key, _)| key.text.starts_with('$'))
    }

    pub(super) fn render_slash_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (key, matches) = self.slash_matches(cx)?;
        let cursor = self.slash_cursor(&key, matches.len());
        let inline = key.text.starts_with('$');
        Some(
            ui::pop_in(
                "slash-menu",
                v_flex()
                    .w_full()
                    .p_1()
                    .rounded_xl()
                    .border_1()
                    .border_color(ui::border_strong())
                    .bg(ui::surface())
                    .shadow_lg()
                    .font_family(cx.theme().font_family.clone())
                    .child(
                        div()
                            .px_2()
                            .pt_1()
                            .pb_1()
                            .child(ui::section_label(language::text(
                                cx,
                                if inline {
                                    "palette.group.skills"
                                } else {
                                    "session.slash.section"
                                },
                            ))),
                    )
                    .child(
                        div()
                            .relative()
                            .child(
                                v_flex()
                                    .id("slash-list")
                                    .max_h(rems(SLASH_MENU_H / 16.))
                                    .overflow_y_scroll()
                                    .track_scroll(&self.live.slash_scroll)
                                    .children(matches.into_iter().enumerate().map(
                                        |(i, command)| {
                                            let pending = command.is_soon();
                                            let SlashCommand {
                                                name,
                                                description,
                                                source,
                                                ..
                                            } = command;
                                            let label = if inline {
                                                format!(
                                                    "${}",
                                                    name.strip_prefix("skill:").unwrap_or(&name)
                                                )
                                            } else {
                                                format!("/{name}")
                                            };
                                            let source = source.map(|source| {
                                                SharedString::from(session::skill_source_text(
                                                    &source, cx,
                                                ))
                                            });
                                            // The app's own built-ins carry a text key here;
                                            // a backend command brings its own sentence.
                                            let description = builtins::description_key(&name)
                                                .map(|key| language::text(cx, key))
                                                .unwrap_or(description);
                                            h_flex()
                                                .id(("command", i))
                                                .debug_selector(move || {
                                                    format!("slash-command-{i}")
                                                })
                                                .role(Role::ListBoxOption)
                                                .aria_label(label.clone())
                                                .aria_selected(i == cursor)
                                                .w_full()
                                                .px_2()
                                                .py_1p5()
                                                .gap_3()
                                                .rounded_lg()
                                                .when(!pending, |row| {
                                                    row.cursor_pointer()
                                                        .hover(|s| s.bg(ui::surface_hover()))
                                                        .when(i == cursor, |s| {
                                                            s.bg(ui::surface_hover())
                                                        })
                                                })
                                                .child(
                                                    div()
                                                        .flex_shrink_0()
                                                        .font_family(ui::mono())
                                                        .text_size(ui::code_rems(12.))
                                                        .text_color(if pending {
                                                            ui::faint()
                                                        } else {
                                                            ui::accent()
                                                        })
                                                        .child(label),
                                                )
                                                .child(
                                                    div()
                                                        .flex_1()
                                                        .min_w_0()
                                                        // The source truncates before the
                                                        // description gives up its last words.
                                                        .when(source.is_some(), |d| {
                                                            d.min_w(rems(96. / 16.))
                                                        })
                                                        .overflow_hidden()
                                                        .text_ellipsis()
                                                        .whitespace_nowrap()
                                                        .text_size(rems(12. / 16.))
                                                        .text_color(if pending {
                                                            ui::faint()
                                                        } else {
                                                            ui::muted()
                                                        })
                                                        .child(description),
                                                )
                                                // Where a skill comes from: supplementary, so it
                                                // truncates first and reads whole in the tooltip.
                                                .when_some(source, |row, source| {
                                                    row.child(
                                                        div()
                                                            .id(("skill-source", i))
                                                            .min_w_0()
                                                            .max_w(rems(200. / 16.))
                                                            .overflow_hidden()
                                                            .text_ellipsis()
                                                            .whitespace_nowrap()
                                                            .text_size(rems(11. / 16.))
                                                            .text_color(ui::faint())
                                                            .child(source.clone())
                                                            .tooltip(move |window, cx| {
                                                                ui::tooltip(source.clone())
                                                                    .build(window, cx)
                                                            }),
                                                    )
                                                })
                                                // Pending commands are visible but disabled.
                                                .when(pending, |row| {
                                                    row.child(div().flex_shrink_0().child(
                                                        ui::chip(
                                                            language::text(
                                                                cx,
                                                                "session.slash.soon",
                                                            ),
                                                            ui::faint(),
                                                        ),
                                                    ))
                                                })
                                                .on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        this.pick_command(&name, window, cx)
                                                    },
                                                ))
                                                .test_support()
                                                .a11y_disabled(pending)
                                        },
                                    )),
                            )
                            .vertical_scrollbar(&self.live.slash_scroll),
                    ),
            )
            .into_any_element(),
        )
    }
}

/// The `/` menu shows about eight commands; the rest scroll.
const SLASH_MENU_H: f32 = 256.;

/// What Enter on the highlighted `/` row (or a click on it) means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pick {
    /// A Gentle Shell command the app shows natively: one press opens its
    /// screen, instead of filling the text in and waiting for a second.
    Open,
    /// A skill, as this tab's backend lists it (`skill:name`): the prompt
    /// invokes it, so it stays there as a marked reference.
    Skill,
    /// Everything else: filled in, and the next Enter sends it.
    Complete,
}

/// What `name` (a `/` row's command, without the slash) is picked as. Skills
/// are the ones the backend lists as such — never a guess about a command
/// that only looks like one — and only a command with a native screen opens.
fn pick(name: &str) -> Pick {
    if name.starts_with("skill:") {
        return Pick::Skill;
    }
    match builtins::classify(&format!("/{name}")) {
        builtins::Submit::Open(_) => Pick::Open,
        _ => Pick::Complete,
    }
}
