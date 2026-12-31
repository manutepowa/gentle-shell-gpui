//! Configuration › Appearance › Fonts: a searchable picker of the installed
//! font families for the interface, the code and the terminal, with
//! ↑/↓/Enter/Esc. Monospace families come first for code and terminal.
//! Each family in the list is drawn in itself beside a short specimen, and
//! each closed picker follows a glyph in the family it uses.
//! Hovering a family or moving to it previews it in the Reading Desk only;
//! a click or Enter applies it at once, with a toast that undoes it.

use std::collections::HashSet;
use std::rc::Rc;

use crate::shared::button::ActionButton;
use gentle_core::fonts::{self, MAX_SIZE, MIN_SIZE};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::*;

use super::SettingsView;
use super::layout::setting;
use crate::platform::font_metadata;
use crate::shared::themes::{self, FontSlot, Fonts};
use crate::shared::{language, ui};

/// `None` is the Default row, shown only with a blank search.
fn picker_entries(
    names: &[String],
    query: &str,
    monospace: Option<&HashSet<String>>,
) -> Vec<Option<String>> {
    let rows = fonts::picker_rows(names, query, monospace.is_some(), |name| {
        monospace.is_some_and(|families| families.contains(&name.to_lowercase()))
    });
    query
        .trim()
        .is_empty()
        .then_some(None)
        .into_iter()
        .chain(rows.into_iter().map(Some))
        .collect()
}

fn entry_cursor(entries: &[Option<String>], selected: Option<&Option<String>>) -> usize {
    entries
        .iter()
        .position(|entry| Some(entry) == selected)
        .unwrap_or(0)
}

/// What a size field's text means.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum SizeInput {
    Valid(f32),
    /// Still being typed: empty, `12.`, or a prefix of a valid size (`1`–`3`).
    Incomplete,
    /// Not a number, or out of range.
    Invalid,
}

pub(super) fn parse_size(text: &str, range: std::ops::RangeInclusive<f32>) -> SizeInput {
    let text = text.trim();
    let digits = |s: &str| s.chars().all(|c| c.is_ascii_digit());
    if text.is_empty() {
        return SizeInput::Incomplete;
    }
    if let Some(whole) = text.strip_suffix('.') {
        return if !whole.is_empty() && digits(whole) {
            SizeInput::Incomplete
        } else {
            SizeInput::Invalid
        };
    }
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    if whole.is_empty() || !digits(whole) || !digits(fraction) {
        return SizeInput::Invalid;
    }
    if range == (MIN_SIZE..=MAX_SIZE) && fraction.is_empty() && matches!(whole, "1" | "2" | "3") {
        return SizeInput::Incomplete;
    }
    match text.parse::<f32>() {
        Ok(size) if range.contains(&size) => SizeInput::Valid(size),
        _ => SizeInput::Invalid,
    }
}

fn format_size(size: f32) -> String {
    if size.fract() == 0. {
        format!("{size:.0}")
    } else {
        format!("{size}")
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum SizeField {
    LineHeight,
    CellWidth,
    Weight,
    Pixels(FontSlot),
}

impl SizeField {
    const ALL: [Self; 5] = [
        Self::LineHeight,
        Self::Pixels(FontSlot::Code),
        Self::Pixels(FontSlot::Terminal),
        Self::CellWidth,
        Self::Weight,
    ];

    fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|field| *field == self)
            .expect("visible size field")
    }

    fn value(self, fonts: &Fonts) -> f32 {
        match self {
            Self::LineHeight => fonts.terminal_line_height(),
            Self::CellWidth => fonts.terminal_cell_width(),
            Self::Weight => fonts.terminal_weight(),
            Self::Pixels(slot) => fonts.size(slot),
        }
    }

    fn set(self, fonts: &mut Fonts, value: f32) {
        match self {
            Self::LineHeight => fonts.set_terminal_line_height(value),
            Self::CellWidth => fonts.set_terminal_cell_width(value),
            Self::Weight => fonts.set_terminal_weight(value),
            Self::Pixels(slot) => fonts.set_size(slot, value),
        }
    }

    fn parse(self, text: &str) -> SizeInput {
        parse_size(
            text,
            match self {
                Self::LineHeight => fonts::TERMINAL_LINE_HEIGHT,
                Self::CellWidth => Fonts::CELL_WIDTH,
                Self::Weight => Fonts::WEIGHT,
                Self::Pixels(_) => MIN_SIZE..=MAX_SIZE,
            },
        )
    }
}

/// One applied font change, holding what the slot had before so the toast
/// can put it back.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Change {
    Family(FontSlot, Option<SharedString>),
    Size(SizeField, f32),
    Ansi(bool),
}

impl Change {
    /// `current` with this change's slot put back; every other slot keeps
    /// what it has now, so undoing an older change never reverts newer ones.
    pub(super) fn revert(&self, current: &Fonts) -> Fonts {
        let mut fonts = current.clone();
        match self {
            Change::Family(slot, family) => fonts.set(*slot, family.clone()),
            Change::Size(slot, size) => slot.set(&mut fonts, *size),
            Change::Ansi(before) => fonts.one_half_dark = *before,
        }
        fonts
    }

    /// The toast after the change, naming what `applied` now uses.
    pub(super) fn message(&self, applied: &Fonts, template: &str) -> String {
        match *self {
            Change::Family(slot, _) => match (applied.get(slot), slot) {
                (Some(family), _) => {
                    format!("{} changed to {family}. Click to undo.", slot_label(slot))
                }
                (None, FontSlot::Terminal) => {
                    "Terminal font now follows the code font. Click to undo.".to_string()
                }
                (None, _) => format!("{} reset to default. Click to undo.", slot_label(slot)),
            },
            Change::Size(SizeField::LineHeight, _) => {
                template.replace("{height}", &format_size(applied.terminal_line_height()))
            }
            Change::Size(field @ (SizeField::CellWidth | SizeField::Weight), _) => {
                template.replace("{value}", &format_size(field.value(applied)))
            }
            Change::Ansi(_) => template.to_owned(),
            Change::Size(SizeField::Pixels(slot), _) => format!(
                "{} size changed to {} px. Click to undo.",
                slot_label(slot),
                format_size(applied.size(slot))
            ),
        }
    }
}

/// Marks the font toast, so a newer change replaces it.
struct FontToast;

/// What the Reading Desk draws: the applied fonts, with the family under the
/// open picker's cursor (`peek`) and any valid size being typed laid over
/// them. Nothing here reaches the app.
pub(super) fn preview_fonts(
    applied: &Fonts,
    peek: Option<(FontSlot, Option<&str>)>,
    texts: &[String; SizeField::ALL.len()],
) -> Fonts {
    let mut fonts = applied.clone();
    if let Some((slot, family)) = peek {
        fonts.set(
            slot,
            family.map(|name| SharedString::from(name.to_string())),
        );
    }
    for slot in SizeField::ALL {
        if let SizeInput::Valid(size) = slot.parse(&texts[slot.index()]) {
            slot.set(&mut fonts, size);
        }
    }
    fonts
}

/// The family `fonts` draws `slot` with: its own, else its default; the
/// terminal's default is the code font.
pub(super) fn effective_family(
    fonts: &Fonts,
    slot: FontSlot,
    default_interface: &SharedString,
) -> SharedString {
    match (fonts.get(slot), slot) {
        (Some(family), _) => family.clone(),
        (None, FontSlot::Interface) => default_interface.clone(),
        (None, FontSlot::Code) => ui::default_mono(),
        (None, FontSlot::Terminal) => fonts
            .terminal_family()
            .cloned()
            .unwrap_or_else(ui::default_mono),
    }
}

/// The picker's state: which slot's list is open, the search, the cursor.
pub(super) struct FontsUi {
    /// The text of each size field, in `SizeField::ALL` order; a valid one
    /// previews until Enter or leaving the field applies it.
    texts: [String; SizeField::ALL.len()],
    /// Number inputs in `SizeField::ALL` order.
    sizes: [Entity<InputState>; SizeField::ALL.len()],
    /// Whether the Reading Desk is expanded.
    pub(super) desk_open: bool,
    pub(super) open: Option<FontSlot>,
    search: Entity<InputState>,
    /// Index into the entries: the Default entry (when shown), then families.
    /// Hover and ↑/↓ both move it; its family is what the desk previews.
    pub(super) cursor: usize,
    scroll: UniformListScrollHandle,
    /// The installed families, read when the picker opens.
    names: Vec<String>,
    pub(super) entries: Rc<[Option<String>]>,
    query: String,
    waiting_for_metadata: bool,
    _subscriptions: Vec<Subscription>,
}

impl FontsUi {
    pub(super) fn new(window: &mut Window, cx: &mut Context<SettingsView>) -> Self {
        let search = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(language::text(cx, "settings.appearance.fonts.search"))
        });
        let applied = cx.global::<themes::Themes>().fonts.clone();
        let texts = SizeField::ALL.map(|slot| format_size(slot.value(&applied)));
        let sizes = texts
            .clone()
            .map(|text| cx.new(|cx| InputState::new(window, cx).default_value(text)));
        let mut subscriptions = vec![cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            if let InputEvent::Change = event
                && this.fonts.open.is_some()
            {
                let query = this.fonts.search.read(cx).value().to_string();
                // Opening the picker also clears the input programmatically.
                if query != this.fonts.query {
                    this.fonts.query = query;
                    this.fonts.rebuild_entries();
                    this.fonts.select_cursor(0);
                    cx.notify();
                }
            }
        })];
        for (slot, input) in SizeField::ALL.into_iter().zip(&sizes) {
            subscriptions.push(cx.subscribe_in(
                input,
                window,
                move |this, input, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => {
                        this.fonts.texts[slot.index()] = input.read(cx).value().to_string();
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } | InputEvent::Blur => {
                        this.commit_size(slot, window, cx);
                    }
                    InputEvent::Focus => {}
                },
            ));
        }
        // An undo from the toast (or any other font change) shows in the fields.
        subscriptions.push(
            cx.observe_global_in::<themes::Themes>(window, |this, window, cx| {
                this.sync_size_inputs(window, cx);
            }),
        );
        Self {
            texts,
            sizes,
            desk_open: true,
            open: None,
            search,
            cursor: 0,
            scroll: UniformListScrollHandle::new(),
            names: Vec::new(),
            entries: Rc::from([]),
            query: String::new(),
            waiting_for_metadata: false,
            _subscriptions: subscriptions,
        }
    }

    /// A language chosen later: the picker's search keeps the prompt it was
    /// made with until it is given the new one.
    pub(super) fn refresh_placeholder(
        &mut self,
        window: &mut Window,
        cx: &mut Context<SettingsView>,
    ) {
        let search = language::text(cx, "settings.appearance.fonts.search");
        self.search
            .update(cx, |state, cx| state.set_placeholder(search, window, cx));
    }

    fn rebuild_entries(&mut self) {
        let monospace = match self.open {
            Some(FontSlot::Code | FontSlot::Terminal) => font_metadata::cached_monospace(),
            _ => None,
        };
        self.entries = picker_entries(&self.names, &self.query, monospace).into();
    }

    fn select_cursor(&mut self, cursor: usize) {
        self.cursor = cursor;
        self.scroll.scroll_to_item(cursor, ScrollStrategy::Nearest);
    }
}

/// A virtual list as tall as its rows, up to `max`, then scrolling under the
/// window's scrollbar, tracking `scroll`. Inside a popover, which has no
/// height of its own, a `uniform_list` alone either collapses to nothing or,
/// sized from its rows, stops at its own cap while still stretching the
/// popover to every row; the wrapper holds the cap.
fn fit_rows(list: UniformList, max: Rems, scroll: &UniformListScrollHandle) -> Div {
    v_flex()
        .relative()
        .max_h(max)
        .child(
            list.with_sizing_behavior(ListSizingBehavior::Infer)
                .track_scroll(scroll)
                .flex_1()
                .min_h_0(),
        )
        .vertical_scrollbar(scroll)
}

fn slot_label(slot: FontSlot) -> &'static str {
    match slot {
        FontSlot::Interface => "Interface font",
        FontSlot::Code => "Code font",
        FontSlot::Terminal => "Terminal font",
    }
}

/// What an open picker draws beside each family, in that family: a code
/// line for code and the terminal (the glyphs told apart: 0O, 1lI), letters
/// and digits for the interface.
fn specimen(slot: FontSlot) -> &'static str {
    match slot {
        FontSlot::Interface => "Aa Éé Ññ 0123",
        FontSlot::Code | FontSlot::Terminal => "fn retry() -> 0O 1lI",
    }
}

/// The glyph beside a closed picker, in the family it uses.
fn glyph(slot: FontSlot) -> &'static str {
    match slot {
        FontSlot::Interface => "Aa",
        FontSlot::Code => "{}",
        FontSlot::Terminal => "❯_",
    }
}

/// What the Default entry says for `slot`.
fn default_label(slot: FontSlot, cx: &App) -> String {
    match slot {
        FontSlot::Terminal => language::text(cx, "settings.appearance.fonts.same_as_code"),
        _ => language::text(cx, "settings.appearance.fonts.default"),
    }
}

impl SettingsView {
    fn request_font_metadata(&mut self, cx: &mut Context<Self>) {
        if self.fonts.waiting_for_metadata || font_metadata::cached_monospace().is_some() {
            return;
        }
        self.fonts.waiting_for_metadata = true;
        let task = cx.background_executor().spawn(async {
            font_metadata::load_monospace();
        });
        cx.spawn(async move |this, cx| {
            task.await;
            let _ = this.update(cx, |this, cx| {
                let fonts = &mut this.fonts;
                fonts.waiting_for_metadata = false;
                if matches!(fonts.open, Some(FontSlot::Code | FontSlot::Terminal)) {
                    // The user may have searched, navigated, or switched slots
                    // while the metadata was loading. Keep the current row by value.
                    let selected = fonts.entries.get(fonts.cursor).cloned();
                    fonts.rebuild_entries();
                    fonts.select_cursor(entry_cursor(&fonts.entries, selected.as_ref()));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Open the picker for `slot` (closing any other), or close it.
    fn set_fonts_menu(
        &mut self,
        slot: Option<FontSlot>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.fonts.open == slot {
            return;
        }
        self.fonts.open = slot;
        if let Some(slot) = slot {
            self.fonts.names = cx.text_system().all_font_names();
            self.fonts.query.clear();
            self.fonts.search.update(cx, |state, cx| {
                state.set_value("", window, cx);
                state.focus(window, cx);
            });
            // Start on the slot's own family, so Enter keeps it.
            let current = cx
                .global::<themes::Themes>()
                .fonts
                .get(slot)
                .map(|f| f.to_string());
            if slot != FontSlot::Interface {
                self.request_font_metadata(cx);
            }
            self.fonts.rebuild_entries();
            self.fonts
                .select_cursor(entry_cursor(&self.fonts.entries, Some(&current)));
        }
        cx.notify();
    }

    /// ↑/↓/Enter/Esc while a fonts picker is open.
    pub(super) fn fonts_key(
        &mut self,
        keystroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if keystroke.key == "escape" && self.cancel_size_edit(window, cx) {
            return true;
        }
        let Some(slot) = self.fonts.open else {
            return false;
        };
        let m = &keystroke.modifiers;
        if m.platform || m.control || m.alt {
            return false;
        }
        let key = keystroke.key.as_str();
        if key == "escape" {
            self.set_fonts_menu(None, window, cx);
            return true;
        }
        if !matches!(key, "up" | "down" | "enter") {
            return false;
        }
        let entries = &self.fonts.entries;
        let n = entries.len();
        let cursor = self.fonts.cursor.min(n.saturating_sub(1));
        match key {
            "up" | "down" if n > 0 => {
                let cursor = if key == "up" {
                    (cursor + n - 1) % n
                } else {
                    (cursor + 1) % n
                };
                self.fonts.select_cursor(cursor);
            }
            "up" | "down" => {}
            "enter" => {
                if let Some(entry) = entries.get(cursor).cloned() {
                    self.choose_font(slot, entry.as_deref(), window, cx);
                }
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    /// Apply `family` to `slot` at once, with a toast that undoes it.
    fn choose_font(
        &mut self,
        slot: FontSlot,
        family: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_fonts_menu(None, window, cx);
        let applied = cx.global::<themes::Themes>().fonts.clone();
        let mut next = applied.clone();
        next.set(
            slot,
            family.map(|name| SharedString::from(name.to_string())),
        );
        if next != applied {
            let before = applied.get(slot).cloned();
            self.apply_font_change(next, Change::Family(slot, before), window, cx);
        }
        cx.notify();
    }

    /// Enter or leaving a size field: apply a valid new size, else put the
    /// applied one back in the field.
    fn commit_size(&mut self, slot: SizeField, window: &mut Window, cx: &mut Context<Self>) {
        let applied = cx.global::<themes::Themes>().fonts.clone();
        let before = slot.value(&applied);
        match slot.parse(&self.fonts.texts[slot.index()]) {
            SizeInput::Valid(size) if size != before => {
                let mut next = applied;
                slot.set(&mut next, size);
                self.apply_font_change(next, Change::Size(slot, before), window, cx);
            }
            _ => {
                self.fonts.texts[slot.index()] = format_size(before);
                self.set_size_input(slot, window, cx);
            }
        }
        cx.notify();
    }

    fn apply_font_change(
        &mut self,
        next: Fonts,
        change: Change,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        themes::apply_fonts(next, cx);
        // What the app really uses now: an uninstalled family is dropped.
        let applied = cx.global::<themes::Themes>().fonts.clone();
        let template = match change {
            Change::Size(SizeField::LineHeight, _) => {
                language::text(cx, "settings.appearance.fonts.height_changed")
            }
            Change::Size(SizeField::CellWidth, _) => {
                language::text(cx, "settings.appearance.fonts.width_changed")
            }
            Change::Size(SizeField::Weight, _) => {
                language::text(cx, "settings.appearance.fonts.weight_changed")
            }
            Change::Ansi(_) => language::text(cx, "settings.appearance.fonts.ansi_changed"),
            _ => String::new(),
        };
        let note = Notification::info(change.message(&applied, &template))
            .id::<FontToast>()
            .on_click(move |_, window, cx| {
                // The click runs inside the notice's own update; removing it
                // now would read it, so wait for that update to end.
                let change = change.clone();
                window.defer(cx, move |window, cx| {
                    let current = cx.global::<themes::Themes>().fonts.clone();
                    themes::apply_fonts(change.revert(&current), cx);
                    window.remove_notification::<FontToast>(cx);
                });
            });
        window.push_notification(note, cx);
    }

    /// Esc in a size field: put the applied size back and leave the field,
    /// instead of letting Esc close the whole screen. False when no size
    /// field has focus.
    fn cancel_size_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(slot) = SizeField::ALL.into_iter().find(|&slot| {
            self.fonts.sizes[slot.index()]
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
        }) else {
            return false;
        };
        let applied = slot.value(&cx.global::<themes::Themes>().fonts);
        // Restore the text first: the blur that follows then has nothing
        // new to apply.
        self.fonts.texts[slot.index()] = format_size(applied);
        self.set_size_input(slot, window, cx);
        window.blur(cx);
        cx.notify();
        true
    }

    /// Show the applied sizes in every field the user is not typing in.
    fn sync_size_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let applied = cx.global::<themes::Themes>().fonts.clone();
        for slot in SizeField::ALL {
            let input = &self.fonts.sizes[slot.index()];
            if input.read(cx).focus_handle(cx).is_focused(window) {
                continue;
            }
            self.fonts.texts[slot.index()] = format_size(slot.value(&applied));
            self.set_size_input(slot, window, cx);
        }
    }

    fn set_size_input(&mut self, slot: SizeField, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.fonts.texts[slot.index()].clone();
        self.fonts.sizes[slot.index()].update(cx, |state, cx| {
            if state.value().as_ref() != text {
                state.set_value(text, window, cx);
            }
        });
    }

    /// What the Reading Desk draws, and whether it differs from the app.
    pub(super) fn desk_fonts(&self, cx: &App) -> (Fonts, bool) {
        let applied = &cx.global::<themes::Themes>().fonts;
        let fonts = &self.fonts;
        let peek = fonts.open.and_then(|slot| {
            fonts
                .entries
                .get(fonts.cursor)
                .map(|entry| (slot, entry.as_deref()))
        });
        let preview = preview_fonts(applied, peek, &fonts.texts);
        let previewing = preview != *applied;
        (preview, previewing)
    }

    /// The Fonts rows: a button per slot showing its family, opening its
    /// picker, after a glyph drawn in that family.
    pub(super) fn fonts_rows(&self, cx: &mut Context<Self>) -> Vec<Div> {
        let applied = cx.global::<themes::Themes>().fonts.clone();
        let default_interface = ui::default_interface(cx);
        let mut rows: Vec<_> = FontSlot::ALL
            .into_iter()
            .map(|slot| {
                let name = language::text(
                    cx,
                    match slot {
                        FontSlot::Interface => "settings.appearance.fonts.interface",
                        FontSlot::Code => "settings.appearance.fonts.code",
                        FontSlot::Terminal => "settings.appearance.fonts.terminal",
                    },
                );
                setting(
                    name,
                    None,
                    h_flex()
                        .w(rems(340. / 16.))
                        .max_w_full()
                        .gap_3()
                        .child(
                            div()
                                .flex_none()
                                .w(rems(24. / 16.))
                                .text_center()
                                .text_size(rems(15. / 16.))
                                .font_family(effective_family(&applied, slot, &default_interface))
                                .text_color(ui::accent())
                                .child(glyph(slot)),
                        )
                        .child(div().flex_1().min_w_0().child(self.font_picker(slot, cx)))
                        .child(self.size_field(SizeField::Pixels(slot))),
                )
            })
            .collect();
        rows.push(setting(
            language::text(cx, "settings.appearance.fonts.line_height"),
            None,
            self.size_field(SizeField::LineHeight),
        ));
        rows.push(setting(
            language::text(cx, "settings.appearance.fonts.cell_width"),
            None,
            self.size_field(SizeField::CellWidth),
        ));
        rows.push(setting(
            language::text(cx, "settings.appearance.fonts.weight"),
            None,
            self.size_field(SizeField::Weight),
        ));
        rows.push(setting(
            language::text(cx, "settings.appearance.fonts.ansi"),
            Some(language::text(cx, "settings.appearance.fonts.ansi_hint").into()),
            super::layout::switch(
                "terminal-ansi",
                applied.one_half_dark,
                cx.listener(|this, on: &bool, window, cx| {
                    let mut next = cx.global::<themes::Themes>().fonts.clone();
                    let before = next.one_half_dark;
                    next.one_half_dark = *on;
                    this.apply_font_change(next, Change::Ansi(before), window, cx);
                }),
            ),
        ));
        rows
    }

    /// The size column: a number field for code and terminal. The interface
    /// has no size of its own (Interface size, the zoom, sets it), so its row
    /// keeps the column empty to line the pickers up.
    fn size_field(&self, slot: SizeField) -> Div {
        let column = h_flex().w(rems(80. / 16.)).flex_shrink_0().items_center();
        if matches!(slot, SizeField::Pixels(font) if !font.has_size()) {
            return column;
        }
        let input = &self.fonts.sizes[slot.index()];
        let invalid = slot.parse(&self.fonts.texts[slot.index()]) == SizeInput::Invalid;
        // The unit sits inside the field, so the digits keep its width.
        column.child(
            super::layout::field(
                h_flex()
                    .gap_1()
                    .child(
                        div()
                            .flex_1()
                            .min_w(rems(28. / 16.))
                            .child(Input::new(input).appearance(false).small()),
                    )
                    .children(matches!(slot, SizeField::Pixels(_)).then(|| {
                        div()
                            .flex_none()
                            .text_xs()
                            .text_color(ui::faint())
                            .child("px")
                    })),
                invalid,
            )
            .px_2(),
        )
    }

    fn font_picker(&self, slot: FontSlot, cx: &mut Context<Self>) -> impl IntoElement {
        let weak = cx.entity().downgrade();
        let open = self.fonts.open == Some(slot);
        let current = cx
            .global::<themes::Themes>()
            .fonts
            .get(slot)
            .map(|f| f.to_string());
        let label = current.clone().unwrap_or_else(|| default_label(slot, cx));
        // The family the Default entry draws in: the slot's own default.
        let default_family = {
            let mut defaults = cx.global::<themes::Themes>().fonts.clone();
            defaults.set(slot, None);
            effective_family(&defaults, slot, &ui::default_interface(cx))
        };
        let trigger = ActionButton::new(SharedString::from(format!("font-{}", slot.key())))
            .small()
            .w_full()
            .label(label)
            .muted(current.is_none())
            .dropdown_caret(true);
        // Share the cached entries with the popover without copying the list.
        let entries = if open {
            self.fonts.entries.clone()
        } else {
            Rc::from([])
        };
        let cursor = self.fonts.cursor;
        let search = self.fonts.search.clone();
        let scroll = self.fonts.scroll.clone();
        let toggle = weak.clone();

        Popover::new(SharedString::from(format!("font-menu-{}", slot.key())))
            .anchor(Anchor::TopLeft)
            .trigger(trigger)
            .open(open)
            .track_focus(&self.fonts.search.focus_handle(cx))
            .on_open_change(move |open, window, cx| {
                let slot = open.then_some(slot);
                let _ = toggle.update(cx, |this, cx| this.set_fonts_menu(slot, window, cx));
            })
            .w(rems(360. / 16.))
            .appearance(false)
            .content(move |_, _, cx| {
                let entries_for_list = entries.clone();
                let current_for_list = current.clone();
                let default_title: SharedString = default_label(slot, cx).into();
                let weak_for_list = weak.clone();
                let default_family = default_family.clone();
                let cursor_for_list = cursor;
                let slot_for_list = slot;

                let list = uniform_list(
                    "font-menu-rows",
                    entries.len(),
                    move |range: std::ops::Range<usize>, _, _| {
                        entries_for_list[range.start..range.end]
                            .iter()
                            .enumerate()
                            .map(|(offset, entry)| {
                                let index = range.start + offset;
                                let entry = entry.clone();
                                let chosen = entry == current_for_list;
                                let title: SharedString = match &entry {
                                    Some(name) => name.clone().into(),
                                    None => default_title.clone(),
                                };
                                let family = entry.clone();
                                // Each family drawn in itself, beside its specimen.
                                let face: SharedString = match &entry {
                                    Some(name) => name.clone().into(),
                                    None => default_family.clone(),
                                };
                                let hover_weak = weak_for_list.clone();
                                let click_weak = weak_for_list.clone();
                                let aria = title.clone();
                                ui::picker_row(
                                    ("font-menu-row", index),
                                    index == cursor_for_list,
                                    chosen,
                                    None,
                                    h_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .gap_3()
                                        .font_family(face)
                                        .child(
                                            div()
                                                .w(rems(128. / 16.))
                                                .flex_none()
                                                .truncate()
                                                .text_size(rems(13. / 16.))
                                                .text_color(match (chosen, &entry) {
                                                    (true, _) => ui::accent(),
                                                    (_, Some(_)) => ui::fg(),
                                                    _ => ui::muted(),
                                                })
                                                .child(title),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .truncate()
                                                .text_size(rems(12.5 / 16.))
                                                .text_color(ui::muted())
                                                .child(specimen(slot_for_list)),
                                        ),
                                )
                                .on_hover(move |hovered, _, cx| {
                                    if *hovered {
                                        let _ = hover_weak.update(cx, |this, cx| {
                                            if this.fonts.open == Some(slot_for_list)
                                                && this.fonts.cursor != index
                                            {
                                                this.fonts.cursor = index;
                                                cx.notify();
                                            }
                                        });
                                    }
                                })
                                .role(Role::ListBoxOption)
                                .aria_label(aria)
                                .aria_selected(chosen)
                                .on_click(move |_, window, cx| {
                                    let family = family.clone();
                                    let _ = click_weak.update(cx, |this, cx| {
                                        this.choose_font(
                                            slot_for_list,
                                            family.as_deref(),
                                            window,
                                            cx,
                                        )
                                    });
                                })
                                .test_support()
                                .into_any_element()
                            })
                            .collect::<Vec<_>>()
                    },
                )
                .px(rems(6. / 16.))
                .pb(rems(6. / 16.));
                let list = fit_rows(list, rems(320. / 16.), &scroll)
                    .child(ui::focus_target(search.focus_handle(cx)));

                let list = if entries.is_empty() || entries.as_ref() == [None] {
                    v_flex()
                        .id("font-menu-list")
                        .child(list)
                        .child(
                            div()
                                .px_3()
                                .py_1p5()
                                .text_xs()
                                .text_color(ui::faint())
                                .child(language::text(cx, "settings.appearance.fonts.no_match")),
                        )
                        .into_any_element()
                } else {
                    list.into_any_element()
                };

                let Some(settings) = weak.upgrade() else {
                    return div().into_any_element();
                };
                let content = settings.update(cx, |_, cx| {
                    crate::shared::keyboard_scroll::surface(
                        v_flex().key_context("GentleScroll"),
                        &scroll.0.borrow().base_handle,
                        cx,
                    )
                });
                let content = content
                    .w_full()
                    .font_family(cx.theme().font_family.clone())
                    .text_color(ui::fg())
                    .child(ui::search_well(&search))
                    .child(list);
                ui::island(cx)
                    .w_full()
                    .child(ui::popover_in(
                        ElementId::Name("font-menu-in".into()),
                        content,
                    ))
                    .into_any_element()
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Change, FontSlot, HashSet, SizeField, SizeInput, effective_family, entry_cursor, fit_rows,
        format_size, picker_entries, preview_fonts,
    };
    use crate::shared::themes::Fonts;
    use crate::shared::ui;
    use gpui_kit::component::scroll::{ScrollbarHandle as _, ScrollbarMode};
    // Not a glob: GPUI exports a `test` attribute that would shadow `#[test]`.
    use gpui_kit::component::{Theme, v_flex};
    use gpui_kit::{
        Context, InteractiveElement as _, IntoElement, Modifiers, MouseButton, ParentElement as _,
        Pixels, Render, Styled as _, TestAppContext, UniformListScrollHandle, VisualTestContext,
        Window, anchored, div, point, px, rems, uniform_list,
    };

    fn texts(fonts: &Fonts) -> [String; SizeField::ALL.len()] {
        SizeField::ALL.map(|slot| format_size(slot.value(fonts)))
    }

    #[test]
    fn size_text_distinguishes_valid_intermediate_and_invalid() {
        let parse_size = |text| SizeField::Pixels(FontSlot::Terminal).parse(text);
        assert_eq!(parse_size("14"), SizeInput::Valid(14.));
        assert_eq!(parse_size(" 8.5 "), SizeInput::Valid(8.5));
        assert_eq!(parse_size("8"), SizeInput::Valid(8.));
        assert_eq!(parse_size("32"), SizeInput::Valid(32.));
        for typing in ["", "  ", "1", "2", "3", "12."] {
            assert_eq!(parse_size(typing), SizeInput::Incomplete, "{typing:?}");
        }
        for bad in [
            "7", "33", "0", "99", "abc", "-14", "+14", "1e1", ".5", "1.2.3", "NaN", "inf", "14px",
        ] {
            assert_eq!(parse_size(bad), SizeInput::Invalid, "{bad:?}");
        }
    }

    #[test]
    fn nothing_hovered_or_typed_previews_the_applied_fonts() {
        let applied = Fonts::default();
        assert_eq!(preview_fonts(&applied, None, &texts(&applied)), applied);
    }

    #[test]
    fn a_hovered_family_previews_only_its_slot() {
        let applied = Fonts::default();
        let preview = preview_fonts(
            &applied,
            Some((FontSlot::Code, Some("IosevkaTerm"))),
            &texts(&applied),
        );
        assert_eq!(
            preview.get(FontSlot::Code).map(|f| f.as_ref()),
            Some("IosevkaTerm")
        );
        assert_eq!(preview.get(FontSlot::Interface), None);
        assert_eq!(preview.get(FontSlot::Terminal), None);
        assert_eq!(preview.size(FontSlot::Code), applied.size(FontSlot::Code));
        // Hovering the Default row of a chosen slot previews the default.
        let mut chosen = Fonts::default();
        chosen.set(FontSlot::Code, Some("Menlo".into()));
        let preview = preview_fonts(&chosen, Some((FontSlot::Code, None)), &texts(&chosen));
        assert_eq!(preview.get(FontSlot::Code), None);
    }

    #[test]
    fn terminal_typography_previews_valid_heights_without_changing_size() {
        let applied = Fonts::default();
        let mut typed = texts(&applied);
        for height in ["1", "1.5", "2"] {
            typed[0] = height.into();
            let preview = preview_fonts(&applied, None, &typed);
            assert_eq!(
                preview.terminal_line_height(),
                height.parse::<f32>().unwrap()
            );
            assert_eq!(preview.size(FontSlot::Terminal), 13.);
        }
        for height in ["1.3", "0.9", "2.1", "", "1.", "NaN"] {
            typed[0] = height.into();
            assert_eq!(preview_fonts(&applied, None, &typed), applied);
        }
    }

    #[test]
    fn only_a_valid_typed_size_previews() {
        let applied = Fonts::default();
        let mut typed = texts(&applied);
        typed[2] = "18".into();
        let preview = preview_fonts(&applied, None, &typed);
        assert_eq!(preview.size(FontSlot::Terminal), 18.);
        assert_eq!(preview.size(FontSlot::Code), applied.size(FontSlot::Code));
        for unfinished in ["", "1", "99", "abc"] {
            typed[2] = unfinished.into();
            let preview = preview_fonts(&applied, None, &typed);
            assert_eq!(
                preview.size(FontSlot::Terminal),
                applied.size(FontSlot::Terminal)
            );
        }
    }

    #[test]
    fn undo_puts_back_only_the_changed_slot() {
        let mut fonts = Fonts::default();
        fonts.set(FontSlot::Code, Some("IosevkaTerm".into()));
        let code_change = Change::Family(FontSlot::Code, None);
        // A later, unrelated change survives undoing the earlier one.
        fonts.set_size(FontSlot::Terminal, 18.);
        let undone = code_change.revert(&fonts);
        assert_eq!(undone.get(FontSlot::Code), None);
        assert_eq!(undone.size(FontSlot::Terminal), 18.);
        let mut taller = undone.clone();
        taller.set_terminal_line_height(1.6);
        assert_eq!(
            Change::Size(SizeField::LineHeight, 1.3).revert(&taller),
            undone
        );
        let size_change = Change::Size(SizeField::Pixels(FontSlot::Terminal), 13.);
        let undone = size_change.revert(&undone);
        assert_eq!(undone, Fonts::default());
    }

    #[test]
    fn the_toast_names_what_was_applied() {
        let mut fonts = Fonts::default();
        fonts.set(FontSlot::Code, Some("IosevkaTerm".into()));
        fonts.set_size(FontSlot::Terminal, 15.5);
        assert_eq!(
            Change::Family(FontSlot::Code, None).message(&fonts, ""),
            "Code font changed to IosevkaTerm. Click to undo."
        );
        assert_eq!(
            Change::Family(FontSlot::Interface, Some("Georgia".into())).message(&fonts, ""),
            "Interface font reset to default. Click to undo."
        );
        assert_eq!(
            Change::Family(FontSlot::Terminal, Some("Menlo".into())).message(&fonts, ""),
            "Terminal font now follows the code font. Click to undo."
        );
        assert_eq!(
            Change::Size(SizeField::Pixels(FontSlot::Terminal), 13.).message(&fonts, ""),
            "Terminal font size changed to 15.5 px. Click to undo."
        );
    }

    #[test]
    fn terminal_preview_inherits_only_the_code_family() {
        let interface = "Kit Interface".into();
        let mut fonts = Fonts::default();
        assert_eq!(
            effective_family(&fonts, FontSlot::Interface, &interface),
            interface
        );
        assert_eq!(
            effective_family(&fonts, FontSlot::Code, &interface),
            ui::default_mono()
        );
        assert_eq!(
            effective_family(&fonts, FontSlot::Terminal, &interface),
            ui::default_mono()
        );
        fonts.set(FontSlot::Code, Some("Candidate".into()));
        fonts.set_size(FontSlot::Code, 20.);
        assert_eq!(
            effective_family(&fonts, FontSlot::Terminal, &interface),
            "Candidate"
        );
        assert_ne!(fonts.size(FontSlot::Terminal), 20.);
        fonts.set(FontSlot::Terminal, Some("Own".into()));
        assert_eq!(
            effective_family(&fonts, FontSlot::Terminal, &interface),
            "Own"
        );
    }

    #[test]
    fn metadata_promotes_monospace_without_moving_selection_to_another_family() {
        let names = ["Menlo".to_string(), "Arial".to_string()];
        let before = picker_entries(&names, "", None);
        assert_eq!(before, [None, Some("Arial".into()), Some("Menlo".into())]);

        let monospace = HashSet::from(["menlo".to_string()]);
        let after = picker_entries(&names, "", Some(&monospace));
        assert_eq!(after, [None, Some("Menlo".into()), Some("Arial".into())]);
        assert_eq!(entry_cursor(&after, before.get(1)), 2);
        assert_eq!(entry_cursor(&after, before.first()), 0);
    }

    /// A popover-like host: a content-sized column, positioned like the
    /// popover, with a header and the font list of `rows` 28 px rows.
    struct ListHost(usize, UniformListScrollHandle);

    impl Render for ListHost {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let list = uniform_list("rows", self.0, |range, _, _| {
                range
                    .map(|i| div().h(px(28.)).child(format!("Font {i}")))
                    .collect::<Vec<_>>()
            })
            .pb(px(6.));
            div().size_full().child(
                anchored().child(
                    v_flex()
                        .w(px(360.))
                        .debug_selector(|| "popover".into())
                        .child(div().h(px(30.)))
                        .child(fit_rows(list, rems(20.), &self.1).debug_selector(|| "list".into())),
                ),
            )
        }
    }

    fn open(
        rows: usize,
        cx: &mut TestAppContext,
    ) -> (UniformListScrollHandle, &mut VisualTestContext) {
        let scroll = UniformListScrollHandle::new();
        let host = scroll.clone();
        let (_, cx) = cx.add_window_view(move |_, _| ListHost(rows, host));
        draw(cx);
        (scroll, cx)
    }

    fn draw(cx: &mut VisualTestContext) {
        cx.run_until_parked();
        cx.update(|window, cx| {
            _ = window.draw(cx);
        });
    }

    fn heights(rows: usize, cx: &mut TestAppContext) -> (Pixels, Pixels) {
        let (_, cx) = open(rows, cx);
        let height = |cx: &mut VisualTestContext, selector| {
            cx.debug_bounds(selector).expect("drawn").size.height
        };
        (height(cx, "list"), height(cx, "popover"))
    }

    #[gpui_kit::test]
    fn the_font_list_fits_its_rows_up_to_the_cap(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        // Two rows: the list shows both, and the popover hugs them.
        assert_eq!(heights(2, cx), (px(62.), px(92.)));
        // Many rows: the list stops at 320 px and so does the popover,
        // instead of growing to every row.
        assert_eq!(heights(200, cx), (px(320.), px(350.)));
    }

    /// Past its cap the list shows the scrollbar: a press near the bottom of
    /// its track scrolls the rows.
    #[gpui_kit::test]
    fn the_font_list_scrolls_from_its_scrollbar(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            Theme::set_scrollbar_mode(ScrollbarMode::Always, cx);
        });
        let (scroll, cx) = open(200, cx);
        assert_eq!(scroll.offset().y, px(0.));
        let list = cx.debug_bounds("list").expect("drawn");
        let at = point(list.right() - px(6.), list.bottom() - px(8.));
        cx.simulate_mouse_move(at, None, Modifiers::default());
        draw(cx);
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        draw(cx);
        assert!(scroll.offset().y < px(0.), "{:?}", scroll.offset());
    }

    #[test]
    fn metadata_respects_the_active_search() {
        let names = ["Arial".to_string(), "Menlo".to_string()];
        let monospace = HashSet::from(["menlo".to_string()]);
        let rows = picker_entries(&names, "ari", Some(&monospace));
        assert_eq!(rows, [Some("Arial".into())]);
        assert!(picker_entries(&names, "zzz", Some(&monospace)).is_empty());
    }
}

#[cfg(all(test, unix))]
mod capture_tests {
    use super::FontSlot;
    use gpui_kit::{TestAppContext, VisualTestContext};

    #[gpui::test]
    fn half_pages_scroll_the_open_font_picker_not_the_page(cx: &mut TestAppContext) {
        use crate::features::workspace::{isolated_with_shell, settings_capture_window};
        use gpui_kit::px;

        if isolated_with_shell(
            "features::settings::fonts::capture_tests::half_pages_scroll_the_open_font_picker_not_the_page",
            true,
        ) {
            return;
        }
        let (settings, mut cx) = settings_capture_window(cx);
        let scroll = cx.update(|window, cx| {
            settings.update(cx, |s, cx| {
                s.navigate_to(
                    crate::features::settings::SettingsPage::AppearanceTypography,
                    cx,
                );
                s.set_fonts_menu(Some(FontSlot::Interface), window, cx);
                s.fonts.entries = vec![None; 100].into();
                s.fonts.select_cursor(0);
                s.fonts.scroll.0.borrow().base_handle.clone()
            })
        });
        cx.run_until_parked();
        let state = |cx: &VisualTestContext| {
            settings.read_with(cx, |s, _| (s.fonts.cursor, s.body_offset()))
        };
        let before = state(&cx);
        let half = scroll.bounds().size.height * 0.5;
        assert!(half > px(0.) && scroll.max_offset().y > half);
        cx.simulate_keystrokes("alt-shift-j");
        cx.run_until_parked();
        assert_eq!(scroll.offset().y, -half);
        assert_eq!(state(&cx), before);
    }

    #[gpui::test]
    fn floating_terminal_enter_does_not_choose_a_configuration_font(cx: &mut TestAppContext) {
        use crate::features::workspace::{isolated_with_shell, settings_capture_window};
        if isolated_with_shell(
            "features::settings::fonts::capture_tests::floating_terminal_enter_does_not_choose_a_configuration_font",
            true,
        ) {
            return;
        }
        let (settings, mut cx) = settings_capture_window(cx);
        cx.update(|window, cx| {
            settings.update(cx, |s, cx| {
                s.navigate_to(
                    crate::features::settings::SettingsPage::AppearanceTypography,
                    cx,
                );
                s.set_fonts_menu(Some(FontSlot::Interface), window, cx);
            });
            let _ = window.draw(cx);
        });
        let picker =
            |cx: &VisualTestContext| settings.read_with(cx, |s, _| (s.fonts.open, s.fonts.cursor));
        let before = picker(&cx);
        assert_eq!(before.0, Some(FontSlot::Interface));
        cx.simulate_keystrokes("ctrl-`");
        cx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        assert!(
            cx.debug_bounds("floating-terminal").is_some(),
            "float opens over font picker"
        );
        assert_eq!(picker(&cx), before, "picker still open after focus moved");
        for key in ["down", "up", "enter", "escape"] {
            cx.simulate_keystrokes(key);
            assert_eq!(picker(&cx), before, "{key} changed the underlying picker");
        }
        cx.simulate_keystrokes("ctrl-` escape");
        assert!(
            picker(&cx).0.is_none(),
            "Escape closes picker again after hiding"
        );
    }
}
