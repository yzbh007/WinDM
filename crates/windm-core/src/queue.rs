use crate::model::{Protocol, Task, TaskStatus};

/// Enforce FIFO concurrency limit (`max_down_tasks`):
/// - If active < max_down_tasks, promote earliest `Queued` tasks to `Active`.
/// - If active > max_down_tasks, demote excess tail `Active` tasks back to `Queued`.
pub fn schedule_queue(tasks: &mut [Task], max_down_tasks: usize) {
    let limit = max_down_tasks.clamp(1, 10);
    let active_indices: Vec<usize> = tasks
        .iter()
        .enumerate()
        .filter(|(_, t)| t.status == TaskStatus::Active)
        .map(|(i, _)| i)
        .collect();

    if active_indices.len() < limit {
        let mut needed = limit - active_indices.len();
        for task in tasks.iter_mut() {
            if needed == 0 {
                break;
            }
            if task.status == TaskStatus::Queued {
                task.status = TaskStatus::Active;
                task.down_speed = match task.proto {
                    Protocol::Http => 85.0,
                    Protocol::Ftp => 52.0,
                    Protocol::Bt | Protocol::Magnet => 38.0,
                };
                needed -= 1;
            }
        }
    } else if active_indices.len() > limit {
        for &idx in &active_indices[limit..] {
            tasks[idx].status = TaskStatus::Queued;
            tasks[idx].down_speed = 0.0;
        }
    }
}

/// Jump a task to the front of the queue and start it immediately,
/// preempting the last active task if already at `max_down_tasks`.
pub fn prioritize_task(tasks: &mut Vec<Task>, task_id: &str, max_down_tasks: usize) -> Option<String> {
    let idx = tasks.iter().position(|t| t.id == task_id)?;
    let mut task = tasks.remove(idx);
    let task_name = task.name.clone();
    let limit = max_down_tasks.clamp(1, 10);

    let active_indices: Vec<usize> = tasks
        .iter()
        .enumerate()
        .filter(|(_, t)| t.status == TaskStatus::Active)
        .map(|(i, _)| i)
        .collect();

    if active_indices.len() >= limit
        && let Some(&last_active_idx) = active_indices.last()
    {
        tasks[last_active_idx].status = TaskStatus::Queued;
        tasks[last_active_idx].down_speed = 0.0;
    }

    task.status = TaskStatus::Active;
    task.down_speed = match task.proto {
        Protocol::Http => 92.4,
        Protocol::Ftp => 56.0,
        Protocol::Bt | Protocol::Magnet => 41.2,
    };
    tasks.insert(0, task);
    Some(task_name)
}

/// Reorder a task by moving `from_id` before or after `target_id`.
pub fn reorder_task(tasks: &mut Vec<Task>, from_id: &str, target_id: &str, insert_before: bool) -> Option<String> {
    if from_id == target_id {
        return None;
    }
    let from_idx = tasks.iter().position(|t| t.id == from_id)?;
    let target_idx = tasks.iter().position(|t| t.id == target_id)?;
    let moved = tasks.remove(from_idx);
    let moved_name = moved.name.clone();

    let adjusted_target = if from_idx < target_idx {
        target_idx - 1
    } else {
        target_idx
    };
    let insert_idx = if insert_before {
        adjusted_target
    } else {
        adjusted_target + 1
    };
    tasks.insert(insert_idx.min(tasks.len()), moved);
    Some(moved_name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::MockEngine;

    #[test]
    fn fifo_schedule_and_prioritize() {
        let mut engine = MockEngine::new("C:\\Downloads");
        assert_eq!(
            engine.tasks.iter().filter(|t| t.status == TaskStatus::Active).count(),
            3
        );
        // Prioritize t4 (queued)
        let name = prioritize_task(&mut engine.tasks, "t4", 3);
        assert!(name.is_some());
        assert_eq!(engine.tasks[0].id, "t4");
        assert_eq!(engine.tasks[0].status, TaskStatus::Active);
        assert_eq!(
            engine.tasks.iter().filter(|t| t.status == TaskStatus::Active).count(),
            3
        );
    }

    #[test]
    fn drag_reorder_moves_task() {
        let mut engine = MockEngine::new("C:\\Downloads");
        let moved = reorder_task(&mut engine.tasks, "t5", "t4", true);
        assert!(moved.is_some());
        let pos5 = engine.tasks.iter().position(|t| t.id == "t5").unwrap();
        let pos4 = engine.tasks.iter().position(|t| t.id == "t4").unwrap();
        assert_eq!(pos5 + 1, pos4);
    }

    #[test]
    fn reorder_task_missing_target_does_not_drop_task() {
        let mut engine = MockEngine::new("C:\\Downloads");
        let before = engine.tasks.len();
        let src_id = engine.tasks[0].id.clone();
        assert!(reorder_task(&mut engine.tasks, &src_id, "does_not_exist", true).is_none());
        assert_eq!(engine.tasks.len(), before);
        assert!(engine.tasks.iter().any(|t| t.id == src_id));
    }
}
