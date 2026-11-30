//! Commandes Tauri des tâches communes.

use std::sync::Arc;

use couple_core::{notify::Event, tasks::TaskPlan, Task};
use tauri::State;

use crate::{now_ms, store::AppState};

/// Décalage du fuseau de l'appareil par rapport à UTC, en minutes, à un
/// instant donné (millisecondes Unix) : sert à garder la même heure locale
/// d'une fois sur l'autre pour les tâches qui se répètent.
pub(crate) fn local_offset_min(ms: i64) -> i32 {
    jiff::Timestamp::from_millisecond(ms)
        .map(|at| jiff::tz::TimeZone::system().to_offset(at).seconds() / 60)
        .unwrap_or(0)
}

/// Prévient la synchro, les rappels et le widget qu'une tâche a changé.
fn changed(state: &AppState) {
    state.sync_wanted.notify_one();
    state.reminders_wanted.notify_one();
    state.widget_wanted.notify_one();
}

#[tauri::command]
pub fn list_tasks(state: State<'_, Arc<AppState>>) -> Vec<Task> {
    let doc = state.tasks.lock();
    let unreadable = doc.unreadable_count();
    if unreadable > 0 {
        eprintln!("{unreadable} entrée(s) illisible(s) ignorée(s) dans les tâches");
    }
    doc.list()
}

#[tauri::command]
#[allow(clippy::too_many_arguments)] // arguments à plat côté interface
pub fn add_task(
    state: State<'_, Arc<AppState>>,
    author: String,
    title: String,
    assignee: String,
    due_at: Option<i64>,
    group: Option<String>,
    duration_min: Option<u32>,
    repeat: Option<String>,
) -> Result<Task, String> {
    let (group, repeat) = (group.unwrap_or_default(), repeat.unwrap_or_default());
    let plan = TaskPlan {
        assignee: &assignee,
        due_at,
        group: &group,
        duration_min,
        repeat: &repeat,
    };
    let task = state.tasks.change("d'ajouter la tâche", |doc| {
        doc.add_planned(&author, &title, &plan, now_ms())
    })?;
    changed(&state);
    crate::notify::announce(&state, |me, at| Event::task_added(&task, &author, me, at));
    Ok(task)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)] // arguments à plat côté interface
pub fn update_task(
    state: State<'_, Arc<AppState>>,
    id: String,
    title: String,
    assignee: String,
    due_at: Option<i64>,
    group: Option<String>,
    duration_min: Option<u32>,
    repeat: Option<String>,
) -> Result<Task, String> {
    let (group, repeat) = (group.unwrap_or_default(), repeat.unwrap_or_default());
    let plan = TaskPlan {
        assignee: &assignee,
        due_at,
        group: &group,
        duration_min,
        repeat: &repeat,
    };
    let task = state.tasks.change("de modifier la tâche", |doc| {
        doc.update_planned(&id, &title, &plan, now_ms())
    })?;
    changed(&state);
    Ok(task)
}

#[tauri::command]
pub fn set_task_done(
    state: State<'_, Arc<AppState>>,
    id: String,
    done: bool,
    by: String,
) -> Result<Task, String> {
    // Lu dans la même modification : deux clics rapprochés n'annoncent qu'une fois.
    let (task, newly_done) = state.tasks.change("de cocher la tâche", |doc| {
        // Une tâche qui se répète n'est jamais « faite » : chaque coche compte,
        // sauf une coche rejouée que le cœur ignore (`done_at` inchangé).
        let before = doc.get(&id).ok();
        let was_done = before.as_ref().is_some_and(|t| t.done && !t.repeats());
        let last = before.and_then(|t| t.done_at);
        doc.set_done(&id, done, &by, now_ms(), &local_offset_min)
            .map(|t| {
                let counted = t.done_at != last;
                (t, done && !was_done && counted)
            })
    })?;
    changed(&state);
    if newly_done {
        crate::notify::announce(&state, |me, at| Event::task_done(&task, &by, me, at));
    }
    Ok(task)
}

#[tauri::command]
pub fn delete_task(state: State<'_, Arc<AppState>>, id: String) -> Result<(), String> {
    state
        .tasks
        .change("de supprimer la tâche", |doc| doc.delete(&id))?;
    changed(&state);
    Ok(())
}
