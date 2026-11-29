//! Task Scheduler tasks that start a program (COM `ITaskService`), hidden ones included.

use windows::core::{Interface, BSTR};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::System::TaskScheduler::{
    IExecAction, IRegisteredTask, ITaskFolder, ITaskService, TaskScheduler, TASK_ACTION_EXEC, TASK_ACTION_TYPE,
    TASK_ENUM_HIDDEN,
};
use windows::Win32::System::Variant::{VARIANT, VT_I4};

/// `RPC_E_CHANGED_MODE`: the thread already runs COM as STA; usable, but not ours to uninitialize.
const RPC_E_CHANGED_MODE: i32 = 0x8001_0106_u32 as i32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    /// Full path in the library: `\Folder\Name`.
    pub path: String,
    pub name: String,
    /// The program of the first "start a program" action, as written (variables not expanded).
    pub exe: String,
    pub arguments: String,
    pub enabled: bool,
}

/// Every task with a "start a program" action. Empty when the Task Scheduler cannot be reached.
pub fn list() -> Vec<Task> {
    with_service(|service| {
        let mut out = Vec::new();
        // SAFETY: COM is initialized for this thread inside `with_service`.
        walk(&unsafe { service.GetFolder(&BSTR::from("\\"))? }, &mut out);
        Ok(out)
    })
    .unwrap_or_default()
}

fn with_service<T>(work: impl FnOnce(&ITaskService) -> windows::core::Result<T>) -> Option<T> {
    // SAFETY: the usual COM start for this thread, paired with `CoUninitialize` when it was ours;
    // the service is dropped inside the closure, before that.
    unsafe {
        let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        let owns = hr.is_ok();
        if !owns && hr.0 != RPC_E_CHANGED_MODE {
            return None;
        }
        let result = (|| {
            let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
            let empty = VARIANT::default();
            service.Connect(&empty, &empty, &empty, &empty)?;
            work(&service)
        })();
        if owns {
            CoUninitialize();
        }
        result.ok()
    }
}

/// A 1-based index into a task collection.
fn index(i: i32) -> VARIANT {
    let mut v = VARIANT::default();
    // SAFETY: a VT_I4 variant: the type tag and the matching union field.
    unsafe {
        let inner = &mut *v.Anonymous.Anonymous;
        inner.vt = VT_I4;
        inner.Anonymous.lVal = i;
    }
    v
}

fn walk(folder: &ITaskFolder, out: &mut Vec<Task>) {
    // SAFETY: calls on live COM interfaces of this thread.
    unsafe {
        if let Ok(tasks) = folder.GetTasks(TASK_ENUM_HIDDEN.0) {
            for i in 1..=tasks.Count().unwrap_or(0) {
                if let Some(task) = tasks.get_Item(&index(i)).ok().and_then(|t| read(&t)) {
                    out.push(task);
                }
            }
        }
        if let Ok(folders) = folder.GetFolders(0) {
            for i in 1..=folders.Count().unwrap_or(0) {
                if let Ok(sub) = folders.get_Item(&index(i)) {
                    walk(&sub, out);
                }
            }
        }
    }
}

fn read(task: &IRegisteredTask) -> Option<Task> {
    // SAFETY: calls on live COM interfaces of this thread.
    unsafe {
        let actions = task.Definition().ok()?.Actions().ok()?;
        let mut count = 0;
        actions.Count(&mut count).ok()?;
        for i in 1..=count {
            let Ok(action) = actions.get_Item(i) else { continue };
            let mut kind = TASK_ACTION_TYPE::default();
            if action.Type(&mut kind).is_err() || kind != TASK_ACTION_EXEC {
                continue;
            }
            let Ok(exec) = action.cast::<IExecAction>() else { continue };
            let (mut exe, mut arguments) = (BSTR::new(), BSTR::new());
            exec.Path(&mut exe).ok()?;
            let _ = exec.Arguments(&mut arguments);
            return Some(Task {
                path: task.Path().ok()?.to_string(),
                name: task.Name().ok()?.to_string(),
                exe: exe.to_string().trim().trim_matches('"').to_string(),
                arguments: arguments.to_string(),
                enabled: task.Enabled().ok()?.0 != 0,
            });
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_library_lists_tasks_with_programs() {
        // Every Windows has scheduled tasks that start a program; the list reads, never changes.
        let tasks = list();
        assert!(!tasks.is_empty());
        assert!(tasks.iter().all(|t| t.path.starts_with('\\') && !t.exe.is_empty()));
    }
}
