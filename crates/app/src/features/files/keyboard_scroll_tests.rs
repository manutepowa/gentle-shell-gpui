use gpui_kit::*;

pub(super) fn init(cx: &mut App) {
    gpui_kit::init(cx);
    assert!(crate::app::bind_keys_from(Default::default(), cx).is_empty());
}

pub(super) fn half_page(list: &UniformListScrollHandle, cx: &mut VisualTestContext) {
    let scroll = list.0.borrow().base_handle.clone();
    let half = scroll.bounds().size.height * 0.5;
    assert!(half > px(0.) && scroll.max_offset().y > half);
    let start = scroll.offset();
    cx.simulate_keystrokes("alt-shift-j");
    cx.run_until_parked();
    assert_eq!(scroll.offset().y, start.y - half);
    cx.simulate_keystrokes("alt-shift-k");
    cx.run_until_parked();
    assert_eq!(scroll.offset(), start);
}
