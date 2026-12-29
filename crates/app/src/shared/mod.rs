//! UI pieces and state shared by several features, with no feature logic of their own.

pub mod assets;
pub mod backdrop;
pub mod banner;
pub mod button;
pub mod command_key;
pub mod data_dir;
#[cfg(test)]
mod design_tokens;
pub mod diagnostics;
pub mod dictation;
pub mod floating;
pub mod gentle_state;
pub mod http;
pub mod keymap;
pub mod kisses;
pub mod language;
pub mod overlay;
pub mod pane;
pub mod panel_borders;
pub mod qr;
pub mod surge;
pub mod themes;
pub mod ui;
pub mod vim_keys;

/// Rename replaces a symlink rather than following it. Resolve it before
/// reading so the temporary file and the rename use the same target.
/// Allow new files, but never replace a dangling link.
fn config_write_path(path: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
    match path.symlink_metadata() {
        Ok(meta) if meta.is_symlink() => path.canonicalize(),
        Ok(_) => Ok(path.to_owned()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(path.to_owned()),
        Err(err) => Err(err),
    }
}
