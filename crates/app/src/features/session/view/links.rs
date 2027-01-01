//! Links in an answer: a click opens one (a web page where Configuration ›
//! Devices › Browser › Open pages says, anything else as anywhere); a
//! right-click (a long press on a touch screen) offers to copy its address,
//! which a label like “Read the guide” doesn't show and copying its text
//! doesn't give.
//!
//! The menu is the tab's own: the text reports a link's click once the
//! button is released, after the answer's selection menu has already
//! looked for something to offer.

use gpui_kit::assets::IconName;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::component::text::{
    InlineElement, InlineRenderContext, MarkdownNode, MarkdownParseContext, MarkdownPlugin,
    markdown_ast::Node,
};
use gpui_kit::component::{ActiveTheme as _, Icon};
use gpui_kit::*;

use super::super::{SessionEvent, SessionView};
use crate::features::browser::external;
use crate::shared::{language, ui};

const NAME: &str = "answer-link";

/// Give plain link labels a hitbox for click hints. Leave images and rich
/// labels to the native renderer so their formatting survives.
pub(super) struct AnswerLinks(pub WeakEntity<SessionView>);

impl MarkdownPlugin for AnswerLinks {
    fn name(&self) -> &str {
        NAME
    }

    fn parse(&self, node: &Node, _: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let Node::Link(link) = node else {
            return None;
        };
        let [Node::Text(label)] = link.children.as_slice() else {
            return None;
        };
        if label.value.trim().is_empty() || label.value.contains('\n') {
            return None;
        }
        Some(
            MarkdownNode::new(NAME, SharedString::from(link.url.clone())).text(label.value.clone()),
        )
    }

    fn render_inline(
        &self,
        node: &MarkdownNode,
        context: &InlineRenderContext,
        _: &mut Window,
        cx: &mut App,
    ) -> Option<InlineElement> {
        let url = node.data::<SharedString>()?.clone();
        let view = self.0.clone();
        let activate = move |event: &ClickEvent, window: &mut Window, cx: &mut App| {
            gpui_kit::base::TextSelection::end(window, cx);
            cx.stop_propagation();
            on_link_click(view.clone())(&url, event, window, cx);
        };
        let id = node.source_range().map_or(0, |range| range.start);
        let label = SharedString::from(node.as_text().to_owned());
        let link = div()
            .id((NAME, id))
            .role(Role::Link)
            .aria_label(label.clone())
            .cursor_pointer()
            .text_size(context.font_size())
            .line_height(context.line_height())
            .text_color(cx.theme().link)
            .text_decoration_1()
            .hover(|link| link.text_color(cx.theme().link_hover))
            .child(label)
            .child(ui::click_target())
            .on_click(activate.clone())
            .on_aux_click(activate);
        Some(InlineElement::new(link))
    }
}

/// The open link menu: where it was asked for, and the focus to give back.
pub(in crate::features::session) struct LinkMenu {
    menu: Entity<PopupMenu>,
    position: Point<Pixels>,
    previous_focus: Option<FocusHandle>,
    _dismiss: Subscription,
}

/// The answer text's link handler: a secondary click opens the link menu,
/// any other the link (a middle click too, as the text does by default). A
/// web page goes where the pages agents open go: a card in the app, shown
/// at once, or the browser outside it. Anything else (`mailto:`, a file)
/// opens as the system does.
pub(super) fn on_link_click(
    view: WeakEntity<SessionView>,
) -> impl Fn(&SharedString, &ClickEvent, &mut Window, &mut App) + Send + Sync + 'static {
    move |url, event, window, cx| {
        if event.is_secondary() {
            let (url, position) = (url.to_string(), event.position());
            let _ = view.update(cx, |this, cx| {
                this.open_link_menu(url, position, window, cx)
            });
        } else if event.standard_click() || event.is_middle_click() {
            let web = gentle_core::web_browsers::is_web_url(url);
            let outside = !web || external::agent_pages(cx).outside();
            if !web {
                cx.open_url(url);
            } else if outside {
                external::open(url, cx);
            } else {
                let url = url.to_string();
                let _ = view.update(cx, |_, cx| cx.emit(SessionEvent::OpenWeb(url)));
            }
            // External links consume the transcript's mouse-up. Restore focus
            // after the hint finishes dispatching, including on Wayland.
            if crate::features::click_hints::is_hint_click(window)
                && (outside || external::window_on_wayland(cx))
            {
                let view = view.clone();
                window.defer(cx, move |window, cx| {
                    if let Some(view) = view.upgrade() {
                        window.focus(&view.read(cx).keyboard_target(cx), cx);
                    }
                });
            }
        }
    }
}

impl SessionView {
    fn open_link_menu(
        &mut self,
        url: String,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_link_menu(window, cx);
        let previous_focus = window.focused(cx);
        let view = cx.entity().downgrade();
        let menu = PopupMenu::build(window, cx, move |menu, _, cx| {
            menu.item(
                PopupMenuItem::new(language::text(cx, "session.view.copy_link"))
                    .icon(Icon::new(IconName::Link))
                    .on_click(move |_, _, cx| {
                        let url = url.clone();
                        let _ = view.update(cx, |this, cx| this.copy_text(url, cx));
                    }),
            )
        });
        menu.focus_handle(cx).focus(window, cx);
        let dismiss = cx.subscribe_in(&menu, window, |this, menu, _: &DismissEvent, window, cx| {
            if this
                .live
                .link_menu
                .as_ref()
                .is_some_and(|m| &m.menu == menu)
            {
                this.close_link_menu(window, cx);
            }
        });
        self.live.link_menu = Some(LinkMenu {
            menu,
            position,
            previous_focus,
            _dismiss: dismiss,
        });
        cx.notify();
    }

    fn close_link_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.live.link_menu.take() else {
            return;
        };
        if open.menu.focus_handle(cx).contains_focused(window, cx)
            && let Some(previous) = open.previous_focus
        {
            previous.focus(window, cx);
        }
        cx.notify();
    }

    /// The link menu is open, and on screen: it has the keyboard.
    pub(crate) fn link_menu_shows(&self, window: &Window, cx: &App) -> bool {
        let open = self.live.link_menu.as_ref();
        open.is_some_and(|open| open.menu.focus_handle(cx).contains_focused(window, cx))
    }

    /// The link menu over everything, where it was asked for.
    pub(crate) fn render_link_menu(&self) -> Option<AnyElement> {
        let open = self.live.link_menu.as_ref()?;
        Some(
            deferred(
                anchored()
                    .position(open.position)
                    .snap_to_window_with_margin(px(8.))
                    .child(open.menu.clone()),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }
}
