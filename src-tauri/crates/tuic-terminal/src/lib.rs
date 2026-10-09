mod agy_dialog;
pub mod chrome;
mod ego_question;
pub mod grid_gate;
pub mod input_line_buffer;
pub mod output_parser;
pub mod output_watchers;
mod program_status;
pub mod terminal_grid;
// Storage seam for the color-tools inline-image plan; Phase 2 (OSC 1337) and
// Phase 3 (Kitty graphics) are the real callers of `ImageStore::store`. Fully
// covered by its own unit tests (including the refcount-eviction property the
// whole design exists for) in the meantime.
#[allow(dead_code)]
pub mod terminal_images;
// Kitty `t=f`/`t=t`/`t=s` transmission-medium readers (color-tools plan, Phase 6).
#[allow(dead_code)]
pub mod terminal_image_transmission;

pub mod vt_log;

pub mod pty_capture;
pub mod reply_grammar;
