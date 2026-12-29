//! A session-local terminal for a disposable Markdown copy of the answer or draft.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use gpui_kit::*;

use super::{CopyLastAnswer, EditPrompt, OpenLastAnswer, SessionView};
use crate::features::terminal::{TerminalEvent, TerminalView};
use crate::shared::language;

pub(super) struct ExternalEditor {
    pub(super) view: Entity<TerminalView>,
    _subscription: Subscription,
    file: MarkdownFile,
    original_prompt: Option<String>,
}

struct MarkdownFile(PathBuf);

impl MarkdownFile {
    fn create(text: &str) -> io::Result<Self> {
        // Editors can replace a file on save. Keep the directory private too.
        let dir = std::env::temp_dir().join(format!(
            "gentle-editor-{}-{}",
            std::process::id(),
            super::now_ms()
        ));
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&dir)?;
        let file = Self(dir.join("buffer.md"));
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        // One file terminator in addition to any trailing lines in the draft.
        writeln!(options.open(&file.0)?, "{text}")?;
        Ok(file)
    }

    fn argv(&self) -> io::Result<Vec<String>> {
        let editor = std::env::var("EDITOR").unwrap_or_default();
        let mut argv: Vec<String> = editor.split_whitespace().map(str::to_owned).collect();
        if argv.is_empty() {
            argv.push("nvim".into());
        }
        // Keep the user's config, but don't persist the buffer or process
        // modelines supplied by a response.
        if matches!(
            Path::new(&argv[0]).file_stem().and_then(|s| s.to_str()),
            Some("nvim" | "vim")
        ) {
            argv.extend(["-n", "-i", "NONE", "--cmd", "autocmd BufReadPre buffer.md setlocal nomodeline noundofile nobackup nowritebackup"].map(String::from));
        }
        argv.push(
            self.0
                .to_str()
                .ok_or(io::ErrorKind::InvalidInput)?
                .to_owned(),
        );
        Ok(argv)
    }
}

impl Drop for MarkdownFile {
    fn drop(&mut self) {
        if let Some(dir) = self.0.parent() {
            let _ = fs::remove_dir_all(dir);
        }
    }
}

impl SessionView {
    pub(super) fn on_copy_last_answer(
        &mut self,
        _: &CopyLastAnswer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.has_selected_text(window, cx) {
            cx.propagate();
        } else {
            self.copy_last_answer(cx);
        }
    }

    pub(super) fn edit_prompt(
        &mut self,
        _: &EditPrompt,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.composer.focus_handle(cx).is_focused(window) {
            let text = self.composer.read(cx).value().to_string();
            self.launch_editor(text, true, window, cx);
        }
    }

    pub(super) fn open_last_answer(
        &mut self,
        _: &OpenLastAnswer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(focus) = window.focused(cx) else {
            return;
        };
        self.with_last_answer(cx, move |this, text, cx| {
            this.in_window(cx, move |this, window, cx| {
                if focus.is_focused(window)
                    && window.is_window_active()
                    && this.external_editor.is_none()
                {
                    this.launch_editor(text, false, window, cx);
                }
            });
        });
    }

    fn launch_editor(
        &mut self,
        text: String,
        prompt: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let prepared = MarkdownFile::create(&text).and_then(|file| Ok((file.argv()?, file)));
        let (argv, file) = match prepared {
            Ok(prepared) => prepared,
            Err(err) => {
                self.warn(
                    format!("{} {err}", language::text(cx, "session.editor.file_error")),
                    window,
                    cx,
                );
                return;
            }
        };
        let view = cx.new(|cx| TerminalView::editor(argv, window, cx));
        if let Some(error) = view.read(cx).error() {
            self.warn(error.to_string(), window, cx);
            return;
        }
        let subscription = cx.subscribe_in(&view, window, |this, _, event, window, cx| {
            if matches!(event, TerminalEvent::Exited) {
                this.finish_editor(window, cx);
            }
        });
        view.focus_handle(cx).focus(window, cx);
        self.external_editor = Some(ExternalEditor {
            view,
            _subscription: subscription,
            file,
            original_prompt: prompt.then_some(text),
        });
        cx.notify();
    }

    fn finish_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.external_editor.take() else {
            return;
        };
        if editor.view.focus_handle(cx).contains_focused(window, cx) {
            self.keyboard_target(cx).focus(window, cx);
        }
        cx.notify();
        let Some(original) = editor.original_prompt else {
            return;
        };
        let mut text = match fs::read_to_string(&editor.file.0) {
            Ok(text) => text,
            Err(err) => {
                self.warn(
                    format!("{} {err}", language::text(cx, "session.editor.file_error")),
                    window,
                    cx,
                );
                return;
            }
        };
        if text.ends_with('\n') {
            text.pop();
        }
        if text == original {
            return;
        }
        if self.composer.read(cx).value().to_string() != original {
            self.warn(
                language::text(cx, "session.editor.draft_changed"),
                window,
                cx,
            );
            return;
        }
        let cursor = text.len();
        self.set_composer_text(text, cursor, window, cx);
    }
}
