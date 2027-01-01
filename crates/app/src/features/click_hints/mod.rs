//! Keyboard-only clicks and panel focus. Only a completed, live hint can move focus.
use crate::shared::{themes, ui};
use gpui_kit::{
    App, Bounds, IntoElement, Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent,
    ParentElement as _, Pixels, PlatformInput, Point, Styled as _, Window, deferred, div, point,
    px, rems, size,
};

#[cfg(test)]
mod tests;

struct Hint {
    target: ui::ClickTarget,
    focus_only: bool,
    position: Point<Pixels>,
    bounds: Bounds<Pixels>,
    badge: Bounds<Pixels>,
    label: String,
}

// Below this width a text button (e.g. Terminal) can fill the whole control.
const LONG_ROW_REMS: f32 = 11.;
// A 19px band protects the glyph and leaves room for a 20px badge
// between title and header controls centered 39.5px apart at 100%.
const TOOL_HALF_HEIGHT_REMS: f32 = 9.5 / 16.;

impl Hint {
    fn live(&self, window: &Window) -> bool {
        self.target
            .upgrade()
            .is_some_and(|target| target.hitbox.borrow().is_hovered_at(self.position, window))
    }

    fn right_edge_icon(&self, window: &Window) -> bool {
        let b = self.bounds;
        b.top() >= window.rem_size() * 2.
            && window.viewport_size().width - b.right() < b.size.width
            && (b.size.width - b.size.height).abs() <= px(1.)
    }

    fn place(
        &self,
        window: &Window,
        controls: &[Bounds<Pixels>],
        placed: &[Bounds<Pixels>],
    ) -> Bounds<Pixels> {
        // Match ui::kbd's type, horizontal padding, borders and minimum size.
        let rem = window.rem_size();
        let font_size = ui::code_rems(10.5).to_pixels(rem);
        let mut run = window.text_style().to_run(self.label.len());
        run.font.family = ui::mono();
        let text =
            window
                .text_system()
                .shape_line(self.label.clone().into(), font_size, &[run], None);
        let h = rems(20. / 16.)
            .to_pixels(rem)
            .max(font_size + px(2.))
            .ceil();
        let w = h.max(text.width + rem * 0.75 + px(2.)).ceil();
        let gap = px(1.);
        let viewport = window.viewport_size();
        let b = self.bounds;
        let c = self.position;
        let x = c.x - w * 0.5;
        let y = c.y - h * 0.5;
        // Panels are placed last. Prefer an inset badge even over a full
        // list of clickable rows, but never over another badge or a scrim.
        if self.focus_only && b.size.width >= w && b.size.height >= h {
            let dx = (b.size.width - w) * 0.5;
            let dy = (b.size.height - h) * 0.5;
            for x in [c.x, b.center().x, b.left() + w, b.right() - w] {
                for y in [c.y, b.center().y, b.top() + h, b.bottom() - h] {
                    let center = point(
                        x.clamp(b.center().x - dx, b.center().x + dx),
                        y.clamp(b.center().y - dy, b.center().y + dy),
                    );
                    let badge = Bounds::new(center - point(w * 0.5, h * 0.5), size(w, h));
                    if !placed.iter().any(|other| badge.intersects(other))
                        && self
                            .target
                            .upgrade()
                            .is_some_and(|t| t.hitbox.borrow().is_hovered_at(center, window))
                    {
                        return badge;
                    }
                }
            }
        }
        // Centered, near-square tools have padding around the glyph. Keep
        // text controls and partially covered targets at their full bounds.
        let anchor = if c == b.center() && (b.size.width - b.size.height).abs() <= px(2.) {
            let half = rem * TOOL_HALF_HEIGHT_REMS;
            b.intersect(&Bounds::new(
                point(c.x - half, c.y - half),
                size(half * 2., half * 2.),
            ))
        } else {
            b
        };
        let left = point(anchor.left() - gap - w, y);
        let right = point(anchor.right() + gap, y);
        let above = point(x, anchor.top() - gap - h);
        let below = point(x, anchor.bottom() + gap);
        // Keep a vertical rail in one column. A neighboring file row can
        // fill the gutter: use the icon's padding before its trailing text,
        // rather than jumping past another icon to find an empty slot.
        if self.right_edge_icon(window)
            && controls.iter().any(|other| {
                let dy = (other.center().y - b.center().y).abs();
                other.top() >= rem * 2.
                    && (other.left() - b.left()).abs() <= px(1.)
                    && (other.right() - b.right()).abs() <= px(1.)
                    && dy >= b.size.height
                    && dy <= b.size.height * 1.5
            })
        {
            let badge = Bounds::new(left, size(w, h));
            if left.x >= px(0.)
                && left.y >= px(0.)
                && badge.bottom() <= viewport.height
                && !placed.iter().any(|other| badge.intersects(other))
                && controls.iter().all(|other| {
                    !badge.intersects(other)
                        || other.center() == b.center()
                        || (other.size.width >= rem * LONG_ROW_REMS
                            && badge.left() >= other.right() - w)
                })
            {
                return badge;
            }
        }
        // These inset candidates overlap the row, so they can only win
        // as a fallback if no clear exterior slot is found.
        let mut candidates = Vec::new();
        if b.size.width >= rem * LONG_ROW_REMS && b.top() >= h {
            for p in [
                point(b.right() - w - gap, y),
                point(b.right() - (w + gap) * 2., y),
            ] {
                if self.target.upgrade().is_some_and(|target| {
                    target
                        .hitbox
                        .borrow()
                        .is_hovered_at(point(p.x + w * 0.5, c.y), window)
                }) {
                    candidates.push(p);
                }
            }
        }
        // The padding of two stacked toolbars can fit a badge even when
        // their hitboxes almost touch. Keep it aligned with the icon.
        if b.top() < h {
            let seam = c.y + rem * TOOL_HALF_HEIGHT_REMS;
            candidates.extend([
                below,
                point(x, seam),
                point(x + gap * 2., seam),
                point(x - gap * 2., seam),
            ]);
        }
        let sides = if viewport.width - b.right() < b.size.height {
            [left, below, above, right]
        } else if b.left() < b.size.height {
            [right, below, above, left]
        } else {
            [below, above, left, right]
        };
        candidates.extend(sides);
        // A wide badge can reach into the next tool's padding at high zoom.
        if anchor != b {
            candidates.extend([
                point(x, b.bottom() + gap),
                point(x, b.top() - gap - h),
                point(b.left() - gap - w, y),
                point(b.right() + gap, y),
            ]);
        }
        // A stacked toolbar may block all four neighbors. Search outward
        // in badge-sized steps, also sliding along each side.
        let max_x = (viewport.width - w).max(px(0.));
        let max_y = (viewport.height - h).max(px(0.));
        let mut best = None;
        // Allow enough reach to clear both a second toolbar and its field.
        for step in 0..=4 {
            if step > 0 {
                let dx = (w + gap) * step as f32;
                let dy = (h + gap) * step as f32;
                candidates.extend([
                    point(left.x - dx, y),
                    point(right.x + dx, y),
                    point(x, above.y - dy),
                    point(x, below.y + dy),
                ]);
                for sign in [-1., 1.] {
                    candidates.extend([
                        point(x + dx * sign, above.y),
                        point(x + dx * sign, below.y),
                        point(left.x, y + dy * sign),
                        point(right.x, y + dy * sign),
                    ]);
                }
            }
            for p in candidates.drain(..) {
                let origin = point(p.x.clamp(px(0.), max_x), p.y.clamp(px(0.), max_y));
                let badge = Bounds::new(origin, size(w, h));
                let mut covered = 0;
                let mut centers = 0;
                for other in controls {
                    if other.center() == c && anchor != b && !badge.intersects(&anchor) {
                        continue;
                    }
                    if badge.intersects(other) {
                        covered += 1;
                        centers += usize::from(badge.contains(&other.center()));
                    }
                }
                let collisions = placed
                    .iter()
                    .filter(|other| badge.intersects(other))
                    .count();
                let on_target = badge.contains(&c);
                if !on_target && covered == 0 && collisions == 0 {
                    return badge;
                }
                let score = (on_target, centers, collisions, covered);
                if best.is_none_or(|(previous, _)| score < previous) {
                    best = Some((score, badge));
                }
            }
        }
        best.unwrap().1
    }
}

#[derive(Default)]
pub(crate) struct Hints {
    owner: Option<gpui_kit::WindowId>,
    choices: Vec<Hint>,
    prefix: String,
}

impl Hints {
    pub(crate) fn new(window: &Window) -> Self {
        Self {
            owner: Some(window.window_handle().window_id()),
            ..Self::default()
        }
    }

    pub(crate) fn start(&mut self, window: &Window, cx: &App) {
        self.prefix.clear();
        let viewport = Bounds::new(Default::default(), window.viewport_size());
        let mut targets: Vec<_> = ui::click_targets(window, cx)
            .into_iter()
            .filter_map(|target| {
                let hitbox = target.upgrade()?;
                let focus_only = matches!(hitbox.action, ui::HintAction::Focus(_));
                let hitbox = hitbox.hitbox.borrow();
                let bounds = hitbox
                    .bounds
                    .intersect(&hitbox.content_mask.bounds)
                    .intersect(&viewport);
                (bounds.size.width > px(0.) && bounds.size.height > px(0.))
                    .then_some((target, bounds, focus_only))
            })
            .collect();
        // Prefer a small child to a surrounding row at the same point. A
        // partially covered row can still be clicked beside its children.
        targets.sort_by_key(|(_, b, _)| (b.size.width, b.size.height));
        let mut occupied = Vec::new();
        self.choices.clear();
        for (target, bounds, focus_only) in targets {
            let center = bounds.center();
            // A wide row may only have a narrow strip visible beside an overlay.
            let left = (bounds.left() + px(1.)).min(center.x);
            let right = (bounds.right() - px(1.)).max(center.x);
            let top = (bounds.top() + px(1.)).min(center.y);
            let bottom = (bounds.bottom() - px(1.)).max(center.y);
            let positions = [
                center,
                point(center.x - bounds.size.width * 0.4, center.y),
                point(center.x + bounds.size.width * 0.4, center.y),
                point(center.x, center.y - bounds.size.height * 0.4),
                point(center.x, center.y + bounds.size.height * 0.4),
                point(left, center.y),
                point(right, center.y),
                point(center.x, top),
                point(center.x, bottom),
                point(left, top),
                point(left, bottom),
                point(right, top),
                point(right, bottom),
            ];
            let Some(position) = positions.into_iter().find(|p| {
                (focus_only || !occupied.iter().any(|b: &Bounds<Pixels>| b.contains(p)))
                    && target
                        .upgrade()
                        .is_some_and(|t| t.hitbox.borrow().is_hovered_at(*p, window))
            }) else {
                continue;
            };
            if !focus_only {
                occupied.push(bounds);
            }
            self.choices.push(Hint {
                target,
                focus_only,
                position,
                bounds,
                badge: Bounds::default(),
                label: String::new(),
            });
        }
        self.choices
            .sort_by_key(|hint| (hint.position.y, hint.position.x));
        let labels = gentle_core::click_hints::labels(self.choices.len());
        for (hint, label) in self.choices.iter_mut().zip(labels) {
            hint.label = label;
        }
        // Give the constrained top edge and right rail first choice.
        // Filtering only ever removes choices, so surviving labels don't move.
        let rem = window.rem_size();
        self.choices.sort_by_key(|h| {
            (
                h.focus_only,
                h.bounds.top() >= rem,
                !h.right_edge_icon(window),
                h.bounds.size.width,
            )
        });
        // A field may contain text right up to its trailing edge. Reserve
        // its full width, but don't treat a large pane as a row of text.
        occupied.retain_mut(|b| {
            if b.size.height > rem * 4. && b.size.width >= rem * LONG_ROW_REMS {
                return false;
            }
            if b.top() < rem * 4. {
                let padding = (b.size.height * 0.5 - rem * TOOL_HALF_HEIGHT_REMS).max(px(0.));
                b.origin.y += padding;
                b.size.height -= padding * 2.;
            }
            true
        });
        let mut placed = Vec::new();
        for hint in &mut self.choices {
            hint.badge = hint.place(window, &occupied, &placed);
            placed.push(hint.badge);
        }
    }

    #[cfg(test)]
    pub(crate) fn label_for(&self, bounds: Bounds<Pixels>) -> Option<String> {
        self.choices
            .iter()
            .find(|hint| bounds.contains(&hint.position))
            .map(|hint| hint.label.to_string())
    }

    /// Where each hint clicks.
    #[cfg(test)]
    pub(crate) fn positions(&self) -> Vec<Point<Pixels>> {
        self.choices.iter().map(|hint| hint.position).collect()
    }

    pub(crate) fn key(&mut self, key: &Keystroke, window: &mut Window, cx: &mut App) -> bool {
        if self
            .owner
            .is_some_and(|id| id != window.window_handle().window_id())
        {
            return false;
        }
        if self.choices.is_empty() {
            return false;
        }
        if key.key == "escape" {
            self.choices.clear();
        } else if key.modifiers.modified() && starts_hints(key, window, cx) {
            self.start(window, cx);
        } else if key.key.len() == 1
            && !key.modifiers.control
            && !key.modifiers.alt
            && !key.modifiers.platform
        {
            self.prefix.push_str(&key.key.to_ascii_uppercase());
            self.choices
                .retain(|hint| hint.label.starts_with(&self.prefix) && hint.live(window));
            if self
                .choices
                .first()
                .is_some_and(|hint| hint.label == self.prefix)
            {
                let hint = self.choices.remove(0);
                // The workspace is still borrowed by its interceptor. Dispatch
                // after it returns, checking the same live hitbox again.
                window.defer(cx, move |window, cx| {
                    if !hint.live(window) {
                        return;
                    }
                    if hint.focus_only {
                        if let Some(target) = hint.target.upgrade()
                            && let ui::HintAction::Focus(focus) = &target.action
                        {
                            focus.focus(window, cx);
                        }
                        return;
                    }
                    let before = window.focused(cx);
                    click(hint.position, window, cx);
                    // A click that opened a menu or an editor owns focus.
                    if window.focused(cx) == before
                        && let Some(target) = hint.target.upgrade()
                        && let ui::HintAction::Click(Some(focus)) = &target.action
                    {
                        focus.focus(window, cx);
                    }
                });
            }
        }
        true
    }

    pub(crate) fn overlay(&self) -> Option<impl IntoElement> {
        if self.choices.is_empty() {
            return None;
        }
        let labels = self.choices.iter().map(|hint| {
            let badge = ui::kbd(hint.label.clone());
            #[cfg(test)]
            let badge = {
                use gpui_kit::InteractiveElement as _;
                let selector = format!("hint-{}", hint.label);
                badge.debug_selector(move || selector)
            };
            let badge = if hint.focus_only {
                badge
                    .bg(ui::raised())
                    .border_color(ui::accent())
                    .text_color(ui::fg())
            } else {
                badge
                    .bg(ui::accent())
                    .text_color(themes::palette(|p| p.on_accent))
            };
            badge
                .absolute()
                .left(hint.badge.left())
                .top(hint.badge.top())
                .w(hint.badge.size.width)
                .h(hint.badge.size.height)
        });
        Some(deferred(div().absolute().inset_0().children(labels)).with_priority(usize::MAX))
    }
}

fn starts_hints(key: &Keystroke, window: &Window, cx: &App) -> bool {
    use crate::features::workspace::ClickHints;

    let bindings = cx.key_bindings();
    let map = bindings.borrow();
    let (route, pending) =
        map.bindings_for_input(std::slice::from_ref(key), &window.context_stack());
    !pending
        && route
            .first()
            .is_some_and(|binding| binding.action().as_any().is::<ClickHints>())
}

// The transcript captures mouse-down, while nested links activate on mouse-up.
// Mark both synchronous events only in the window dispatching the hint.
thread_local! {
    static HINT_CLICK: std::cell::Cell<Option<gpui_kit::WindowId>> = const { std::cell::Cell::new(None) };
}

pub(crate) fn is_hint_click(window: &Window) -> bool {
    HINT_CLICK.get() == Some(window.window_handle().window_id())
}

fn click(position: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let previous = HINT_CLICK.replace(Some(window.window_handle().window_id()));
    window.dispatch_event(
        PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position,
            click_count: 1,
            first_mouse: false,
            modifiers: Modifiers::default(),
        }),
        cx,
    );
    window.dispatch_event(
        PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position,
            click_count: 1,
            modifiers: Modifiers::default(),
        }),
        cx,
    );
    HINT_CLICK.set(previous);
}
