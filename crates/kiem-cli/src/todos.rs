//! The todo commands. A todo is a `- [ ]` line in a note body, addressed by
//! its position among all checkbox lines — including checked ones, so
//! checking one item never renumbers the others.
//!
//! The CLI presents and accepts these positions **1-based** (1 = first
//! checkbox, as shown by `kiem todos`). The core store addresses checkboxes
//! zero-based, so the CLI converts at this boundary and never leaks the
//! internal numbering.

use anyhow::{bail, Context, Result};
use kiem_core::store::NoteStore;
use serde_json::json;

use crate::args::TodoAction;
use crate::output::{display_title, not_found_context, print_json};
use crate::project;

pub fn list(store: &NoteStore, project_override: Option<String>, as_json: bool) -> Result<()> {
    let cwd = std::env::current_dir().context("reading current directory")?;
    let tag = project::resolve(&cwd, project_override.as_deref())?;
    let todos = store.list_todo_items_for_tag(&tag)?;
    if as_json {
        // Human-facing contract: 1-based indexes matching what `todo check`
        // accepts (the core store's zero-based positions stay internal).
        let items: Vec<_> = todos
            .iter()
            .map(|t| json!({"note_id": t.note_id, "index": t.index + 1, "text": t.text}))
            .collect();
        print_json(&serde_json::Value::Array(items))?;
    } else if todos.is_empty() {
        outln!("(no open todos in {tag})");
    } else {
        for t in &todos {
            outln!("{}  {}  {}", t.note_id, t.index + 1, t.text);
        }
    }
    Ok(())
}

pub fn add(store: &mut NoteStore, note_id: String, text: String, as_json: bool) -> Result<()> {
    if text.trim().is_empty() {
        bail!("todo text is empty");
    }
    let meta = store
        .add_todo(&note_id, &text)
        .map_err(not_found_context(&note_id))?;
    if as_json {
        print_json(&serde_json::to_value(&meta)?)?;
    } else {
        outln!("Added todo to {} ({})", display_title(&meta), meta.id);
    }
    Ok(())
}

pub fn set(store: &mut NoteStore, action: TodoAction, as_json: bool) -> Result<()> {
    let (note_id, indices, checked, expect) = match action {
        TodoAction::Add { .. } => unreachable!("handled above"),
        TodoAction::Check {
            note_id,
            indices,
            expect,
        } => (note_id, indices, true, expect),
        TodoAction::Uncheck {
            note_id,
            indices,
            expect,
        } => (note_id, indices, false, expect),
    };
    // The CLI addresses checkboxes 1-based (the numbering `kiem todos`
    // prints); the core store is zero-based, so convert here at the
    // CLI/store boundary and keep 0 from silently addressing the first box.
    if let Some(zero) = indices.iter().find(|&&i| i == 0) {
        bail!(
            "invalid todo index {zero}: indexes are 1-based \
             (1 = first checkbox, as shown by `kiem todos`)"
        );
    }
    let core_indices: Vec<usize> = indices.iter().map(|&i| i - 1).collect();
    let meta = store
        .set_todos_checked_if_version(&note_id, &core_indices, checked, expect.as_deref())
        .map_err(not_found_context(&note_id))?;
    if as_json {
        print_json(&json!({"id": meta.id, "indices": indices, "checked": checked}))?;
    } else {
        let verb = if checked { "Checked" } else { "Unchecked" };
        let noun = if indices.len() == 1 { "todo" } else { "todos" };
        let positions = indices
            .iter()
            .map(usize::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        outln!(
            "{verb} {noun} {positions} in {} ({})",
            display_title(&meta),
            meta.id
        );
    }
    Ok(())
}
