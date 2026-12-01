//! Task Scheduler tasks that start a program (COM `ITaskService`), hidden ones included.

use windows::core::{Interface, BSTR};
use windows::Win32::Foundation::VARIANT_BOOL;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::System::TaskScheduler::{
    IExecAction, IRegisteredTask, ITaskDefinition, ITaskFolder, ITaskService, TaskScheduler, TASK_ACTION_EXEC,
    TASK_ACTION_TYPE, TASK_ENUM_HIDDEN, TASK_TRIGGER_BOOT, TASK_TRIGGER_LOGON, TASK_TRIGGER_TYPE2,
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
    /// Starts at sign-in or with Windows (a trigger of that kind), not only on a schedule or event.
    pub at_start: bool,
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

/// Turns a task on or off by its path. `Err` — a Windows error code (5 — no rights, 2 — no such
/// task) or, for other failures, the HRESULT.
pub fn set_enabled(path: &str, on: bool) -> Result<(), u32> {
    with_service(|service| {
        // SAFETY: COM is initialized for this thread inside `with_service`.
        unsafe {
            let task = service.GetFolder(&BSTR::from("\\"))?.GetTask(&BSTR::from(path))?;
            task.SetEnabled(VARIANT_BOOL(if on { -1 } else { 0 }))
        }
    })
}

/// A Windows error code from an HRESULT: `0x8007xxxx` carries one in its low half.
fn code(error: &windows::core::Error) -> u32 {
    let hr = error.code().0 as u32;
    if hr & 0xFFFF_0000 == 0x8007_0000 {
        hr & 0xFFFF
    } else {
        hr
    }
}

fn with_service<T>(work: impl FnOnce(&ITaskService) -> windows::core::Result<T>) -> Result<T, u32> {
    // SAFETY: the usual COM start for this thread, paired with `CoUninitialize` when it was ours;
    // the service is dropped inside the closure, before that.
    unsafe {
        let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        let owns = hr.is_ok();
        if !owns && hr.0 != RPC_E_CHANGED_MODE {
            return Err(hr.0 as u32);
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
        result.map_err(|e| code(&e))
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
        let definition = task.Definition().ok()?;
        let actions = definition.Actions().ok()?;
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
                at_start: at_start(&definition),
            });
        }
        None
    }
}

/// The task has a trigger "at sign-in" or "at startup".
fn at_start(definition: &ITaskDefinition) -> bool {
    // SAFETY: calls on live COM interfaces of this thread.
    unsafe {
        let Ok(triggers) = definition.Triggers() else { return false };
        let mut count = 0;
        if triggers.Count(&mut count).is_err() {
            return false;
        }
        (1..=count).any(|i| {
            let mut kind = TASK_TRIGGER_TYPE2::default();
            triggers.get_Item(i).is_ok_and(|t| t.Type(&mut kind).is_ok())
                && (kind == TASK_TRIGGER_LOGON || kind == TASK_TRIGGER_BOOT)
        })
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
        // Some start at sign-in or with Windows, most on a schedule or an event.
        assert!(tasks.iter().any(|t| t.at_start), "a task that starts at sign-in or boot");
        assert!(tasks.iter().any(|t| !t.at_start), "a task on a schedule");
    }

    #[test]
    fn a_missing_task_cannot_be_switched() {
        assert_eq!(set_enabled(r"\Opti\no such task", true), Err(2));
    }

    /// Creates Opti's own task for the current user with `schtasks`, switches it off and on, then
    /// removes it. Changes the Task Scheduler, so it runs only when asked: `--ignored`.
    #[test]
    #[ignore]
    fn an_own_test_task_turns_off_and_back_on() {
        let name = format!(r"\Opti-test-task-{}", std::process::id());
        let schtasks = |args: &[&str]| {
            std::process::Command::new("schtasks.exe").args(args).output().is_ok_and(|o| o.status.success())
        };
        let created = schtasks(&[
            "/create",
            "/tn",
            &name,
            "/tr",
            r"C:\Windows\System32\cmd.exe /c exit",
            "/sc",
            "once",
            "/st",
            "23:59",
            "/f",
        ]);
        assert!(created, "schtasks /create");
        let state = || list().into_iter().find(|t| t.path.eq_ignore_ascii_case(&name)).map(|t| t.enabled);
        let result = (|| {
            assert_eq!(state(), Some(true));
            set_enabled(&name, false)?;
            assert_eq!(state(), Some(false));
            set_enabled(&name, true)?;
            assert_eq!(state(), Some(true));
            Ok::<(), u32>(())
        })();
        assert!(schtasks(&["/delete", "/tn", &name, "/f"]), "schtasks /delete");
        assert_eq!(result, Ok(()));
    }
}
