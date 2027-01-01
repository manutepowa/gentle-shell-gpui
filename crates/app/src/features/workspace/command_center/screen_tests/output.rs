//! Ctrl+O reads the output of the chosen card over the Command center, which
//! stays as it was under it.

use super::*;

const MODAL: &str = "command-output";
const ROWS: &str = "command-output-conversation";

impl Home {
    /// Where `n`'s conversation is read from, and whether it follows its end.
    fn reads(&self, n: usize) -> ((usize, gpui_kit::Pixels), bool) {
        self.agents[n].read_with(&self.cx, |agent, _| {
            (agent.reads_from(), agent.follows_end())
        })
    }

    /// With a long answer of `n`.
    fn long_output(&mut self, n: usize) {
        self.works(n);
        self.said(n, &"Another line\n\n".repeat(80));
    }

    fn press(&mut self, keys: &'static str) {
        self.keys(keys);
        self.redraw();
        self.redraw();
    }
}

/// It opens at the end and follows it only while it is there. Esc goes back
/// with the card still chosen and the keyboard where it was.
#[gpui::test]
fn the_output_of_a_card_opens_at_its_end_and_esc_keeps_the_card(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    home.long_output(ONE);
    home.click("command-center-card-0");
    home.redraw();
    let focus = home.focused();
    home.press("ctrl-o");
    assert!(home.shows(ROWS));
    assert!(home.focused().contains(MODAL), "{}", home.focused());
    assert!(home.reads(ONE).1);

    // Don't force a workspace redraw: the shortcut must repaint the modal.
    assert!(!home.heard().contains("jump-down"));
    home.keys("alt-shift-k");
    assert!(home.heard().contains("jump-down"));
    let (at, follows) = home.reads(ONE);
    assert!(!follows);
    home.said(ONE, "And one more");
    assert_eq!(home.reads(ONE), (at, false), "new output moves nothing");
    for _ in 0..4 {
        home.keys("alt-shift-j");
    }
    assert!(home.reads(ONE).1);
    assert!(!home.heard().contains("jump-down"));

    home.press("escape");
    assert!(!home.shows(MODAL));
    assert!(at_home(&home.workspace, &mut home.cx));
    assert_eq!(home.talks_to(), "One");
    assert_eq!(home.focused(), focus);

    // The same keys close it too.
    home.press("ctrl-o");
    assert!(home.shows(MODAL));
    home.press("ctrl-o");
    assert!(!home.shows(MODAL));
    assert_eq!(home.talks_to(), "One");
}

/// With no card chosen there is nothing to read, and it says so.
#[gpui::test]
fn without_a_card_it_asks_for_one(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    home.press("ctrl-o");
    assert!(!home.shows(MODAL));
    home.says("Choose a session to read its output");
}

/// The keys of the next and previous card go through the outputs, and Esc
/// goes back to the last one read.
#[gpui::test]
fn the_next_card_is_read_in_its_place(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    home.long_output(ONE);
    home.long_output(TWO);
    home.click("command-center-card-0");
    home.redraw();
    home.press("ctrl-o");
    home.press("ctrl-tab");
    assert!(home.shows(ROWS));
    assert_eq!(home.talks_to(), "Two");
    assert!(home.focused().contains(MODAL), "{}", home.focused());
    home.press("ctrl-shift-tab");
    assert_eq!(home.talks_to(), "One");
    home.press("ctrl-tab");
    home.press("tab");
    home.press("escape");
    assert!(!home.shows(MODAL));
    assert_eq!(home.talks_to(), "Two");

    home.press("ctrl-o");
    assert!(home.shows(MODAL));
    home.press("shift-tab");
    home.press("escape");
    assert!(!home.shows(MODAL));
    assert_eq!(home.talks_to(), "Two");
}

/// The tab is as it was left: its scroll isn't the modal's.
#[gpui::test]
fn reading_leaves_the_tab_where_it_was(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    home.long_output(ONE);
    act(&home.workspace, &mut home.cx, |ws, window, cx| {
        ws.go_to_tab(11, window, cx);
    });
    home.redraw();
    home.press("alt-shift-k");
    let left = home.reads(ONE);
    assert!(!left.1);
    act(&home.workspace, &mut home.cx, |ws, window, cx| {
        ws.show_command_center(window, cx);
    });
    home.redraw();
    home.click("command-center-card-0");
    home.redraw();
    home.press("ctrl-o");
    assert!(home.reads(ONE).1);
    home.press("escape");
    assert_eq!(home.reads(ONE), left);
}

/// A chosen subagent has its own steps read.
#[gpui::test]
fn a_subagent_is_read_too(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    home.works(THREE);
    home.subagents(THREE, &[("a", "Look around", "running")]);
    home.click("command-center-agent-2-0");
    home.redraw();
    let chosen = home.talks_to();
    home.press("ctrl-o");
    assert!(home.shows("command-output-thread"));
    assert!(!home.shows(ROWS));
    home.press("escape");
    assert_eq!(home.talks_to(), chosen);
}

/// Hints only reach what is in the modal, and Esc ends them first.
#[gpui::test]
fn hints_stay_in_the_output(cx: &mut TestAppContext) {
    let mut home = Home::new(cx);
    let _keys = home.cx.update(|_, cx| {
        crate::features::workspace::leader::watch_leader_keys(home.workspace.downgrade(), cx)
    });
    home.long_output(ONE);
    home.click("command-center-card-0");
    home.redraw();
    home.press("ctrl-o");
    let modal = home.bounds("command-output-frame");
    home.press("ctrl-f");
    let hints = home
        .workspace
        .read_with(&home.cx, |ws, _| ws.click_hints.positions());
    assert!(!hints.is_empty());
    assert!(hints.iter().all(|at| modal.contains(at)), "{hints:?}");
    home.press("escape");
    assert!(
        home.workspace
            .read_with(&home.cx, |ws, _| ws.click_hints.positions().is_empty())
    );
    assert!(home.shows(MODAL));
    home.press("escape");
    assert!(!home.shows(MODAL));
}
