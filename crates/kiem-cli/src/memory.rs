//! Compact project reads and retry-safe session handoffs.
use crate::{output, project};
use anyhow::{ensure, Context, Result};
use kiem_core::{
    note::NoteDoc,
    store::{NoteStore, StoreError},
};
use serde_json::{json, Value};
use std::{collections::HashMap, path::Path};

fn short(s: &str) -> String {
    s.chars().take(240).collect()
}
pub fn brief(
    store: &NoteStore,
    dir: &Path,
    project: Option<String>,
    task: Option<String>,
    limit: usize,
    context: bool,
    as_json: bool,
) -> Result<()> {
    ensure!((1..=25).contains(&limit), "limit must be 1..25");
    let tag = project::resolve(&std::env::current_dir()?, project.as_deref())?;
    let notes = store.list_by_tag(&tag)?;
    let by_id: HashMap<_, _> = notes.iter().map(|n| (n.id.as_str(), n)).collect();
    let mut items = Vec::new();
    if let Some(q) = task {
        ensure!(!q.trim().is_empty(), "empty query");
        for hit in store.search_in(&q, limit, &notes)? {
            if let Some(n) = by_id.get(hit.note_id.as_str()) {
                items.push(json!({"ref":format!("kiem://note/{}",n.id),"title":short(&n.title),"type":n.note_type,"status":n.status,"snippet":short(&hit.snippet),"modified":n.modified_at}));
                if items.len() == limit {
                    break;
                }
            }
        }
    }
    let status = kiem_sync::status(dir).unwrap_or_else(|_| json!({"state":"unknown"}));
    let mut result = json!({"project":tag,"sync":status,"matches":items});
    if context {
        for (key, kind) in [
            ("plans", "plan"),
            ("decisions", "decision"),
            ("handoffs", "handoff"),
        ] {
            let recent = notes
                .iter()
                .filter(|n| {
                    n.note_type == kind
                        && !matches!(
                            n.status.as_deref(),
                            Some("completed" | "superseded" | "archived")
                        )
                })
                .take(limit.min(3));
            result[key] = Value::Array(
                recent
                    .map(|n| {
                        json!({
                            "ref":format!("kiem://note/{}",n.id),"title":short(&n.title),
                            "status":n.status,"modified":n.modified_at
                        })
                    })
                    .collect(),
            );
        }
        let todos = store.list_todo_items_for_tag(&tag)?;
        result["open_count"] = json!(todos.len());
        result["todos"] = Value::Array(
            todos
                .iter()
                .take(limit)
                .map(|t| json!({"note_id":t.note_id,"index":t.index+1,"text":short(&t.text)}))
                .collect(),
        );
    }
    if as_json {
        return output::print_json(&result);
    }
    outln!("{tag}  sync: {}", result["sync"]["state"]);
    for key in ["matches", "plans", "decisions", "handoffs", "todos"] {
        for row in result[key].as_array().into_iter().flatten() {
            outln!("{key}  {row}");
        }
    }
    Ok(())
}

pub fn handoff(
    store: &mut NoteStore,
    dir: &Path,
    project: Option<String>,
    key: String,
    as_json: bool,
) -> Result<()> {
    ensure!(!key.trim().is_empty(), "empty retry key");
    let tag = project::resolve(&std::env::current_dir()?, project.as_deref())?;
    let body = project::ensure_tag(
        &output::read_stdin().context("pipe a handoff on stdin")?,
        &tag,
    );
    let id = uuid::Uuid::new_v5(
        &uuid::Uuid::NAMESPACE_URL,
        format!("kiem://handoff/{tag}/{key}").as_bytes(),
    )
    .to_string();
    let mut note = NoteDoc::new(&body, &crate::author(dir)?);
    note.metadata.id = id.clone();
    note.metadata.note_type = "handoff".into();
    match store.insert_note(&note) {
        Ok(_) => {}
        Err(StoreError::DuplicateId(_)) => {
            let old = store.get_note(&id)?.context("missing handoff")?;
            ensure!(
                !old.metadata.deleted && old.body.as_str() == body,
                "handoff key already used with different content or deleted"
            );
        }
        Err(e) => return Err(e.into()),
    }
    if as_json {
        output::print_json(
            &json!({"id":id,"sync":kiem_sync::status(dir).unwrap_or_else(|_|json!({"state":"unknown"}))}),
        )?
    } else {
        outln!("kiem://note/{id}");
    }
    Ok(())
}
