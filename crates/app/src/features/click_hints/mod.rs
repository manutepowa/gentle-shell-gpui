//! Keyboard-only clicks. Never take focus: even a terminal or a transient
//! menu keeps its original keyboard context until a real click moves it.
use crate::shared::{themes, ui};
use gpui_kit::{
    App, Bounds, IntoElement, Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent,
    ParentElement as _, Pixels, PlatformInput, Point, Styled as _, Window, deferred, div, point,
    px,
};

#[cfg(test)]
mod tests;

struct Hint {
    target: ui::ClickTarget,
    position: Point<Pixels>,
    label: String,
}

impl Hint {
    fn live(&self, window: &Window) -> bool {
        self.target
            .upgrade()
            .is_some_and(|target| target.borrow().is_hovered_at(self.position, window))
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
                let hitbox = hitbox.borrow();
                let bounds = hitbox
                    .bounds
                    .intersect(&hitbox.content_mask.bounds)
                    .intersect(&viewport);
                (bounds.size.width > px(0.) && bounds.size.height > px(0.))
                    .then_some((target, bounds))
            })
            .collect();
        // Prefer a small child to a surrounding row at the same point. A
        // partially covered row can still be clicked beside its children.
        targets.sort_by_key(|(_, b)| (b.size.width, b.size.height));
        let mut occupied = Vec::new();
        self.choices.clear();
        for (target, bounds) in targets {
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
                !occupied.iter().any(|b: &Bounds<Pixels>| b.contains(p))
                    && target
                        .upgrade()
                        .is_some_and(|t| t.borrow().is_hovered_at(*p, window))
            }) else {
                continue;
            };
            occupied.push(bounds);
            self.choices.push(Hint {
                target,
                position,
                label: String::new(),
            });
        }
        self.choices
            .sort_by_key(|hint| (hint.position.y, hint.position.x));
        let labels = gentle_core::click_hints::labels(self.choices.len());
        for (hint, label) in self.choices.iter_mut().zip(labels) {
            hint.label = label;
        }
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
                    if hint.live(window) {
                        click(hint.position, window, cx);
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
            ui::kbd(hint.label.clone())
                .absolute()
                .left(hint.position.x - px(10.))
                .top(hint.position.y - px(10.))
                .bg(ui::accent())
                .text_color(themes::palette(|p| p.on_accent))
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

fn click(position: Point<Pixels>, window: &mut Window, cx: &mut App) {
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
}
