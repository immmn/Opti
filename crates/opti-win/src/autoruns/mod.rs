//! The advanced startup list, "like Autoruns": what starts with Windows or plugs into it. Reads
//! only; turning entries off and on lives with the administrator helper.

mod services;
pub mod sign;
mod tasks;

use crate::reg::{self, Hive, Value};
use crate::startup::{self, Item};
use opti_core::autoruns::{image_of_command, risk, windows_logon_file, Spot};
pub use opti_core::autoruns::{Category, Risk};
use std::path::Path;

/// Autoruns moves a turned-off value or key into this subkey of its own key. Opti does the same, so
/// each sees what the other turned off.
pub const DISABLED: &str = "AutorunsDisabled";

const RUN_ONCE: &str = r"Software\Microsoft\Windows\CurrentVersion\RunOnce";
const RUN_ONCE_EX: &str = r"Software\Microsoft\Windows\CurrentVersion\RunOnceEx";
const POLICY_RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer\Run";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const WINLOGON: &str = r"Software\Microsoft\Windows NT\CurrentVersion\Winlogon";
const ACTIVE_SETUP: &str = r"Software\Microsoft\Active Setup\Installed Components";
const OVERLAYS: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\ShellIconOverlayIdentifiers";
const BHO: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Browser Helper Objects";
const DELAY_LOAD: &str = r"Software\Microsoft\Windows\CurrentVersion\ShellServiceObjectDelayLoad";
const SHARED_SCHEDULER: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\SharedTaskScheduler";
const IFEO: &str = r"Software\Microsoft\Windows NT\CurrentVersion\Image File Execution Options";
const WINDOWS: &str = r"Software\Microsoft\Windows NT\CurrentVersion\Windows";
const APP_CERT: &str = r"SYSTEM\CurrentControlSet\Control\Session Manager\AppCertDlls";
const WINSOCK: &str = r"SYSTEM\CurrentControlSet\Services\WinSock2\Parameters";
/// File types whose context menu handlers run in Explorer.
const MENU_TYPES: [&str; 6] = ["*", "AllFilesystemObjects", "Directory", r"Directory\Background", "Drive", "Folder"];

/// Where an entry is written, and so how it is turned off and on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// A Run value or a startup folder file: on and off through `StartupApproved`, as on the
    /// basic tab.
    Approved(Item),
    /// The value `name` of `key`; a turned-off one sits in `key\AutorunsDisabled`.
    Value { hive: Hive, key: String, view32: bool, name: String },
    /// The subkey `name` of `parent`; a turned-off one sits in `parent\AutorunsDisabled`.
    Key { hive: Hive, parent: String, view32: bool, name: String },
    Task {
        path: String,
        /// Starts at sign-in or with Windows; Microsoft's other tasks are maintenance, not startup.
        at_start: bool,
    },
    /// `start` — the start type now; `early` — boot or system start.
    Service { name: String, start: u32, early: bool },
    /// Shown only: Winsock providers are changed by `netsh winsock`, not in the registry, and a
    /// mistake there leaves the PC without network.
    Shown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub category: Category,
    pub name: String,
    /// Where it is written: a registry key, a folder, a task folder.
    pub location: String,
    pub command: String,
    /// The file it starts, a full path when it was found; empty when it names none.
    pub image: String,
    pub exists: bool,
    pub enabled: bool,
    pub place: Place,
}

/// Windows error code: this entry is not switched here.
const ERROR_NOT_SUPPORTED: u32 = 50;

impl Place {
    /// A stable name of the entry for the administrator helper. The helper looks for the entry of
    /// this name in its own fresh list, so a request cannot point at anything else.
    pub fn id(&self) -> String {
        match self {
            Place::Approved(item) => format!("approved|{:?}|{}", item.source, item.name),
            Place::Value { hive, key, view32, name } => format!("value|{hive:?}|{view32}|{key}|{name}"),
            Place::Key { hive, parent, view32, name } => format!("key|{hive:?}|{view32}|{parent}|{name}"),
            Place::Task { path, .. } => format!("task|{path}"),
            Place::Service { name, .. } => format!("service|{name}"),
            Place::Shown => "shown".into(),
        }
    }
}

impl Entry {
    fn spot(&self) -> Spot {
        match &self.place {
            Place::Value { key, .. } if key == WINLOGON => Spot::Winlogon,
            Place::Value { key, .. } if key == WINDOWS || key == APP_CERT || key.starts_with(IFEO) => Spot::Injection,
            _ => Spot::Usual,
        }
    }

    /// What turning it off may break; `publisher` — the verified signer, when known.
    pub fn risk(&self, publisher: Option<&str>) -> Option<Risk> {
        let (name, early) = match &self.place {
            Place::Service { name, early, .. } => (name.as_str(), *early),
            _ => (self.name.as_str(), false),
        };
        // A file in the Windows folder without a signature found (the catalog check fails when
        // CryptSvc is off, say) is taken as Windows' own: better a warning too many than none.
        let publisher = publisher.or_else(|| in_windows(&self.image, &system_root()).then_some(WINDOWS_PUBLISHER));
        risk(self.category, self.spot(), name, publisher, early)
    }

    /// Never switched here: Winsock providers, and Windows' own `explorer.exe` and `userinit.exe`
    /// in Winlogon (without them no one can sign in).
    pub fn locked(&self) -> bool {
        match self.place {
            Place::Shown => true,
            _ => self.enabled && self.spot() == Spot::Winlogon && self.windows_logon(),
        }
    }

    /// Windows' own `explorer.exe` or `userinit.exe`: in the Windows folder, or named bare (as
    /// `Shell=explorer.exe` is), whatever PATH finds for that name.
    fn windows_logon(&self) -> bool {
        let root = system_root();
        // Вимикається весь запис, навіть якщо програма Windows не перша.
        windows_logon_file(&self.image, &root)
            || self.command.split(',').any(|part| {
                let image = image_of_command(&expand(part));
                matches!(image.to_ascii_lowercase().as_str(), "explorer.exe" | "explorer" | "userinit.exe" | "userinit")
                    || windows_logon_file(&image, &root)
            })
    }

    /// Switching it needs administrator rights: what is for all users, services and drivers. A
    /// task may need them too; that shows only when the switch says "no rights".
    pub fn needs_admin(&self) -> bool {
        match &self.place {
            Place::Approved(item) => item.source.needs_admin(),
            Place::Value { hive, .. } | Place::Key { hive, .. } => *hive == Hive::LocalMachine,
            Place::Service { .. } => true,
            Place::Task { .. } | Place::Shown => false,
        }
    }
}

/// The Windows folder from the registry, as the administrator helper takes it (not from the
/// environment, which the caller sets).
fn system_root() -> String {
    crate::system::read_hklm_string(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "SystemRoot", false)
        .or_else(|| std::env::var("SystemRoot").ok())
        .unwrap_or_else(|| r"C:\Windows".into())
}

/// The publisher taken for an unsigned file of the Windows folder.
const WINDOWS_PUBLISHER: &str = "Microsoft Windows";

/// The file is in the Windows folder or under it.
fn in_windows(image: &str, system_root: &str) -> bool {
    let root = format!(r"{}\", system_root.trim_end_matches('\\').to_lowercase());
    image.replace('/', "\\").to_lowercase().starts_with(&root)
}

/// Turns an entry off or on, the way Autoruns does: a registry value or key goes into the
/// `AutorunsDisabled` subkey of its key and back; Run values and startup folder files through
/// `StartupApproved` (as Task Manager); a task through the Task Scheduler; a service or driver gets
/// the start type "Disabled", the old one saved. `Err` — a Windows error code: 5 — no rights,
/// 50 — this entry is not switched here.
pub fn set_enabled(entry: &Entry, on: bool) -> Result<(), u32> {
    if entry.locked() {
        return Err(ERROR_NOT_SUPPORTED);
    }
    if entry.enabled == on {
        return Ok(());
    }
    match &entry.place {
        Place::Approved(item) => startup::set_enabled(item, on),
        // A program may write its entry again after it was turned off (an update does). The copy put
        // aside then is only its older version: it gives way, or the entry could never be turned off.
        Place::Value { hive, key, view32, name } => {
            let off = format!(r"{key}\{DISABLED}");
            if on {
                return reg::move_value(*hive, &off, key, name, *view32);
            }
            replacing(
                || reg::move_value(*hive, key, &off, name, *view32),
                || reg::delete_value_view(*hive, &off, name, *view32),
            )
        }
        Place::Key { hive, parent, view32, name } => {
            let off = format!(r"{parent}\{DISABLED}");
            let mark = unfinished(name);
            let unmark = || {
                let _ = reg::delete_value_view(*hive, &off, &mark, *view32);
            };
            if on {
                return reg::move_key(*hive, &off, parent, name, *view32).inspect(|()| unmark());
            }
            // Turning off may have stopped half-way through the delete: then the copy is the whole
            // entry, and what is still active is only a part of it. The copy stays, the part goes.
            // Without the mark a smaller active entry is a newer version, written by its program.
            let marked = reg::open(*hive, &off, *view32).is_some_and(|k| k.dword(&mark).is_some());
            if marked && reg::tree_within(*hive, &format!(r"{parent}\{name}"), &format!(r"{off}\{name}"), *view32)? {
                return reg::delete_tree_view(*hive, parent, name, *view32).inspect(|()| unmark());
            }
            replacing(
                || reg::move_key_marked(*hive, parent, &off, name, *view32, &mark),
                || reg::delete_tree_view(*hive, &off, name, *view32),
            )
        }
        Place::Task { path, .. } => tasks::set_enabled(path, on),
        Place::Service { name, start, .. } => services::set_enabled(name, *start, on),
        Place::Shown => Err(ERROR_NOT_SUPPORTED),
    }
}

/// The value of `AutorunsDisabled` that is there while the key `name` is being turned off (see
/// [`reg::move_key_marked`]).
fn unfinished(name: &str) -> String {
    format!("OptiUnfinished:{name}")
}

/// Moves, and when the place is taken removes what is there and moves again.
fn replacing(shift: impl Fn() -> Result<(), u32>, clear: impl FnOnce() -> Result<(), u32>) -> Result<(), u32> {
    const ERROR_ALREADY_EXISTS: u32 = 183;
    match shift() {
        Err(ERROR_ALREADY_EXISTS) => clear().and_then(|()| shift()),
        result => result,
    }
}

/// Everything, in the order of the categories. Takes a second or two (the Task Scheduler and the
/// services): call it off the UI thread.
pub fn list() -> Vec<Entry> {
    let mut out = Vec::new();
    logon(&mut out);
    for task in tasks::list() {
        let folder = match task.path.rfind('\\') {
            Some(0) | None => "\\".to_string(),
            Some(i) => task.path[..i].to_string(),
        };
        let command =
            if task.arguments.is_empty() { task.exe.clone() } else { format!("{} {}", task.exe, task.arguments) };
        // With the arguments: `rundll32.exe <dll>,Entry` is about the DLL, not rundll32.
        let (image, exists) = file(&format!("{} {}", quoted(&task.exe), task.arguments));
        out.push(Entry {
            category: Category::Tasks,
            name: task.name,
            location: folder,
            command,
            image,
            exists,
            enabled: task.enabled,
            place: Place::Task { path: task.path, at_start: task.at_start },
        });
    }
    for service in services::list() {
        let exists = Path::new(&service.image).is_file();
        out.push(Entry {
            category: if service.driver { Category::Drivers } else { Category::Services },
            name: service.title,
            location: format!(r"HKLM\{}\{}", services::SERVICES, service.name),
            command: service.command,
            image: service.image,
            exists,
            enabled: service.enabled,
            place: Place::Service { name: service.name, start: service.start, early: service.early },
        });
    }
    explorer(&mut out);
    other(&mut out);
    out
}

/// The text with environment variables expanded (as Windows does for the commands it starts).
pub(crate) fn expand(text: &str) -> String {
    startup::expand(text)
}

/// A path as a command: in quotes, so spaces stay part of it.
fn quoted(path: &str) -> String {
    format!("\"{}\"", path.trim_matches('"'))
}

/// The file a command starts, found on disk (System32, PATH) when it is a short name.
fn file(command: &str) -> (String, bool) {
    let image = image_of_command(&expand(command));
    match startup::locate(&image) {
        Some(path) => (path.to_string_lossy().into_owned(), true),
        None => (image, false),
    }
}

/// `HKLM\Software\WOW6432Node\…` for the 32-bit view: as `regedit` shows it.
fn location(hive: Hive, key: &str, view32: bool) -> String {
    let root = if hive == Hive::CurrentUser { "HKCU" } else { "HKLM" };
    let key = if view32 && key.len() > 9 && key[..9].eq_ignore_ascii_case(r"Software\") {
        format!(r"Software\WOW6432Node\{}", &key[9..])
    } else {
        key.to_string()
    };
    format!(r"{root}\{key}")
}

fn string(value: &Value) -> Option<&str> {
    match value {
        Value::Str(s) => Some(s.as_str()),
        _ => None,
    }
}

/// String values of `key` that are commands (and of `key\AutorunsDisabled`, turned off).
/// `only` — just these value names (Winlogon), otherwise every named value.
fn values(out: &mut Vec<Entry>, category: Category, hive: Hive, key: &str, view32: bool, only: &[&str]) {
    for (path, enabled) in [(key.to_string(), true), (format!(r"{key}\{DISABLED}"), false)] {
        let Some(open) = reg::open(hive, &path, view32) else { continue };
        for (name, value) in open.values() {
            let Some(command) = string(&value).map(str::trim).filter(|c| !c.is_empty()) else { continue };
            let wanted =
                if only.is_empty() { !name.is_empty() } else { only.iter().any(|o| o.eq_ignore_ascii_case(&name)) };
            if !wanted {
                continue;
            }
            let (image, exists) = file(command);
            out.push(Entry {
                category,
                name: name.clone(),
                location: location(hive, key, view32),
                command: command.to_string(),
                image,
                exists,
                enabled,
                place: Place::Value { hive, key: key.to_string(), view32, name },
            });
        }
    }
}

/// Subkeys of `parent` (and of `parent\AutorunsDisabled`, turned off), each read by `entry`:
/// (name, command, file) or `None` to skip.
fn subkeys(
    out: &mut Vec<Entry>,
    category: Category,
    hive: Hive,
    parent: &str,
    view32: bool,
    entry: impl Fn(&str, &reg::Key) -> Option<(String, String, String)>,
) {
    for (path, enabled) in [(parent.to_string(), true), (format!(r"{parent}\{DISABLED}"), false)] {
        let Some(open) = reg::open(hive, &path, view32) else { continue };
        for sub in open.subkeys() {
            if sub.eq_ignore_ascii_case(DISABLED) {
                continue;
            }
            let Some(key) = reg::open(hive, &format!(r"{path}\{sub}"), view32) else { continue };
            let Some((name, command, image)) = entry(&sub, &key) else { continue };
            let exists = Path::new(&image).is_file();
            out.push(Entry {
                category,
                name,
                location: location(hive, parent, view32),
                command,
                image,
                exists,
                enabled,
                place: Place::Key { hive, parent: parent.to_string(), view32, name: sub },
            });
        }
    }
}

fn logon(out: &mut Vec<Entry>) {
    // Programs from the Store are on the basic tab only: their files carry no signature of their own
    // (the package does), so here every one would read "Unsigned".
    for item in startup::classic() {
        let folder = matches!(item.source, startup::Source::FolderUser | startup::Source::FolderCommon);
        let link = folder && item.exe.to_ascii_lowercase().ends_with(".lnk");
        let (image, exists) = if link {
            match crate::shortcut::target(Path::new(&item.exe)) {
                Some(target) => (target.clone(), Path::new(&target).is_file()),
                // A shortcut without a path still works: that is how a program from the Store is added.
                None => (item.exe.clone(), true),
            }
        } else {
            file(&item.command)
        };
        let location = match item.source {
            startup::Source::RunUser => location(Hive::CurrentUser, RUN, false),
            startup::Source::RunMachine => location(Hive::LocalMachine, RUN, false),
            startup::Source::RunMachine32 => location(Hive::LocalMachine, RUN, true),
            startup::Source::FolderUser | startup::Source::FolderCommon => {
                Path::new(&item.exe).parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
            }
            startup::Source::Store | startup::Source::StorePolicy => String::new(),
        };
        out.push(Entry {
            category: Category::Logon,
            name: item.title.clone(),
            location,
            command: item.command.clone(),
            image,
            exists,
            enabled: item.enabled,
            place: Place::Approved(item),
        });
    }
    // Run values that Autoruns turned off: only the AutorunsDisabled part (the rest is above).
    for (hive, view32) in [(Hive::CurrentUser, false), (Hive::LocalMachine, false), (Hive::LocalMachine, true)] {
        let mut run = Vec::new();
        values(&mut run, Category::Logon, hive, RUN, view32, &[]);
        out.extend(run.into_iter().filter(|e| !e.enabled));
    }
    for (hive, view32) in [(Hive::CurrentUser, false), (Hive::LocalMachine, false), (Hive::LocalMachine, true)] {
        values(out, Category::Logon, hive, RUN_ONCE, view32, &[]);
    }
    for view32 in [false, true] {
        run_once_ex(out, Hive::LocalMachine, RUN_ONCE_EX, view32);
    }
    for hive in [Hive::CurrentUser, Hive::LocalMachine] {
        values(out, Category::Logon, hive, POLICY_RUN, false, &[]);
    }
    values(out, Category::Logon, Hive::LocalMachine, WINLOGON, false, &["Shell", "Userinit", "Taskman"]);
    values(out, Category::Logon, Hive::CurrentUser, WINLOGON, false, &["Shell"]);
    for view32 in [false, true] {
        subkeys(out, Category::Logon, Hive::LocalMachine, ACTIVE_SETUP, view32, |sub, key| {
            let command = key.string("StubPath").filter(|c| !c.trim().is_empty())?;
            let name = key.string("").filter(|n| !n.is_empty()).unwrap_or_else(|| sub.to_string());
            let (image, _) = file(&command);
            Some((name, command, image))
        });
    }
}

/// RunOnceEx: each subkey is a section run once at the next sign-in. Its default value is the
/// title, its named string values are the commands — a command line or `dll|function|arguments`.
/// A command is turned off within its section (`<section>\AutorunsDisabled`), so RunOnceEx never
/// takes it for a section of its own; when the section runs, Windows removes it with the rest.
fn run_once_ex(out: &mut Vec<Entry>, hive: Hive, root: &str, view32: bool) {
    let Some(open) = reg::open(hive, root, view32) else { return };
    for section in open.subkeys() {
        if section.eq_ignore_ascii_case(DISABLED) {
            continue;
        }
        let key = format!(r"{root}\{section}");
        let title = reg::open(hive, &key, view32).and_then(|k| k.string("")).filter(|t| !t.trim().is_empty());
        let mut found = Vec::new();
        values(&mut found, Category::Logon, hive, &key, view32, &[]);
        out.extend(found.into_iter().map(|e| {
            let (image, exists) = match e.command.split('|').map(str::trim).find(|part| !part.is_empty()) {
                Some(first) if e.command.contains('|') => file(first),
                _ => (e.image.clone(), e.exists),
            };
            let name = title.as_ref().map_or_else(|| e.name.clone(), |title| format!("{title} ({})", e.name));
            Entry { name, image, exists, ..e }
        }));
    }
}

/// The DLL of a COM class (`InprocServer32`), in the same registry view.
fn class_dll(clsid: &str, view32: bool) -> Option<String> {
    let path = format!(r"Software\Classes\CLSID\{clsid}\InprocServer32");
    let dll = reg::open(Hive::LocalMachine, &path, view32)
        .or_else(|| reg::open(Hive::CurrentUser, &path, false))
        .and_then(|k| k.string(""))?;
    let (image, _) = file(&quoted(&expand(&dll)));
    Some(image)
}

fn class_name(clsid: &str, view32: bool) -> Option<String> {
    reg::open(Hive::LocalMachine, &format!(r"Software\Classes\CLSID\{clsid}"), view32)
        .and_then(|k| k.string(""))
        .filter(|n| !n.trim().is_empty())
}

fn explorer(out: &mut Vec<Entry>) {
    // A handler subkey names its class in the default value, or is named by the class itself.
    let handler = |view32: bool| {
        move |sub: &str, key: &reg::Key| {
            let clsid = key.string("").filter(|c| c.starts_with('{')).unwrap_or_else(|| sub.to_string());
            let dll = class_dll(&clsid, view32)?;
            Some((sub.trim().to_string(), clsid, dll))
        }
    };
    for hive in [Hive::LocalMachine, Hive::CurrentUser] {
        for kind in MENU_TYPES {
            let parent = format!(r"Software\Classes\{kind}\ShellEx\ContextMenuHandlers");
            subkeys(out, Category::Explorer, hive, &parent, false, handler(false));
        }
    }
    subkeys(out, Category::Explorer, Hive::LocalMachine, OVERLAYS, false, handler(false));
    for view32 in [false, true] {
        subkeys(out, Category::Explorer, Hive::LocalMachine, BHO, view32, |sub, _| {
            let dll = class_dll(sub, view32)?;
            Some((class_name(sub, view32).unwrap_or_else(|| sub.to_string()), sub.to_string(), dll))
        });
    }
    // Values: name → class (delay load) and class → name (shared scheduler).
    for (key, class_in_value) in [(DELAY_LOAD, true), (SHARED_SCHEDULER, false)] {
        for (path, enabled) in [(key.to_string(), true), (format!(r"{key}\{DISABLED}"), false)] {
            let Some(open) = reg::open(Hive::LocalMachine, &path, false) else { continue };
            for (name, value) in open.values() {
                let Some(text) = string(&value) else { continue };
                let (clsid, title) = if class_in_value { (text, name.as_str()) } else { (name.as_str(), text) };
                let Some(image) = class_dll(clsid, false) else { continue };
                out.push(Entry {
                    category: Category::Explorer,
                    name: if title.is_empty() { clsid.to_string() } else { title.to_string() },
                    location: location(Hive::LocalMachine, key, false),
                    command: clsid.to_string(),
                    exists: Path::new(&image).is_file(),
                    image,
                    enabled,
                    place: Place::Value { hive: Hive::LocalMachine, key: key.to_string(), view32: false, name },
                });
            }
        }
    }
}

fn other(out: &mut Vec<Entry>) {
    // IFEO is one key for both views: read it once, or every Debugger would be listed twice.
    debuggers(out, Hive::LocalMachine, IFEO);
    for view32 in [false, true] {
        values(out, Category::Other, Hive::LocalMachine, WINDOWS, view32, &["AppInit_DLLs"]);
    }
    values(out, Category::Other, Hive::LocalMachine, APP_CERT, false, &[]);
    winsock(out);
}

/// `Debugger` of every program under the IFEO key `root`, turned on and off (`…\AutorunsDisabled`).
fn debuggers(out: &mut Vec<Entry>, hive: Hive, root: &str) {
    let Some(ifeo) = reg::open(hive, root, false) else { return };
    for exe in ifeo.subkeys() {
        let key = format!(r"{root}\{exe}");
        let mut found = Vec::new();
        values(&mut found, Category::Other, hive, &key, false, &["Debugger"]);
        out.extend(found.into_iter().map(|e| Entry { name: exe.clone(), ..e }));
    }
}

/// Winsock protocol and name space providers: one row per provider DLL and name.
fn winsock(out: &mut Vec<Entry>) {
    let mut seen: Vec<(String, String)> = Vec::new();
    let mut add = |out: &mut Vec<Entry>, name: String, dll: String, location: String| {
        if dll.is_empty() || seen.iter().any(|(n, d)| *n == name && d.eq_ignore_ascii_case(&dll)) {
            return;
        }
        seen.push((name.clone(), dll.clone()));
        let (image, exists) = file(&quoted(&dll));
        out.push(Entry {
            category: Category::Other,
            name,
            location,
            command: dll,
            image,
            exists,
            enabled: true,
            place: Place::Shown,
        });
    };
    let protocols = format!(r"{WINSOCK}\Protocol_Catalog9\Catalog_Entries64");
    if let Some(root) = reg::open(Hive::LocalMachine, &protocols, false) {
        for sub in root.subkeys() {
            let Some(key) = reg::open(Hive::LocalMachine, &format!(r"{protocols}\{sub}"), false) else { continue };
            let item = key.values().into_iter().find_map(|(n, v)| match v {
                Value::Binary(bytes) if n.eq_ignore_ascii_case("PackedCatalogItem") => Some(bytes),
                _ => None,
            });
            if let Some((dll, name)) = item.as_deref().and_then(packed_item) {
                add(out, services::indirect(&name), dll, location(Hive::LocalMachine, &protocols, false));
            }
        }
    }
    let spaces = format!(r"{WINSOCK}\NameSpace_Catalog5\Catalog_Entries64");
    if let Some(root) = reg::open(Hive::LocalMachine, &spaces, false) {
        for sub in root.subkeys() {
            let Some(key) = reg::open(Hive::LocalMachine, &format!(r"{spaces}\{sub}"), false) else { continue };
            let dll = key.string("LibraryPath").unwrap_or_default();
            let name = key.string("DisplayString").map(|s| services::indirect(&s)).unwrap_or_else(|| sub.clone());
            add(out, name, dll, location(Hive::LocalMachine, &spaces, false));
        }
    }
}

/// `PackedCatalogItem`: the provider DLL as an ANSI path (`MAX_PATH` bytes), then
/// `WSAPROTOCOL_INFOW` whose last field, the protocol name, starts 116 bytes into it.
fn packed_item(bytes: &[u8]) -> Option<(String, String)> {
    const PATH: usize = 260;
    const NAME: usize = PATH + 116;
    let path = bytes.get(..PATH)?;
    let dll = String::from_utf8_lossy(&path[..path.iter().position(|&b| b == 0).unwrap_or(PATH)]).into_owned();
    let name = bytes.get(NAME..).map(reg::utf16_string).unwrap_or_default();
    Some((dll, name))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Opti's own key under HKCU for one test, removed afterwards (also when the test fails).
    struct Sandbox(String);

    impl Sandbox {
        fn new(test: &str) -> Sandbox {
            let path = format!(r"Software\Opti\autoruns-test-{test}-{}", std::process::id());
            let _ = reg::delete_tree(Hive::CurrentUser, &path);
            Sandbox(path)
        }
    }

    impl Drop for Sandbox {
        fn drop(&mut self) {
            let _ = reg::delete_tree(Hive::CurrentUser, &self.0);
        }
    }

    fn sz(text: &str) -> Vec<u8> {
        text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
    }

    fn entry_at(place: Place, enabled: bool) -> Entry {
        Entry {
            category: Category::Logon,
            name: "OptiTest".into(),
            location: String::new(),
            command: String::new(),
            image: String::new(),
            exists: false,
            enabled,
            place,
        }
    }

    #[test]
    fn a_value_moves_into_autoruns_disabled_and_back() {
        let sandbox = Sandbox::new("value");
        let key = format!(r"{}\Run", sandbox.0);
        reg::set_value(Hive::CurrentUser, &key, "OptiTest", 1, &sz(r"C:\x\opti-test.exe /a")).expect("value");
        let place = Place::Value { hive: Hive::CurrentUser, key: key.clone(), view32: false, name: "OptiTest".into() };
        let read = |path: &str| reg::open(Hive::CurrentUser, path, false).and_then(|k| k.string("OptiTest"));
        let off = format!(r"{key}\{DISABLED}");

        set_enabled(&entry_at(place.clone(), true), false).expect("off");
        assert_eq!(read(&key), None);
        assert_eq!(read(&off).as_deref(), Some(r"C:\x\opti-test.exe /a"));
        // The list reads it back as a turned-off entry of the same place.
        let mut found = Vec::new();
        values(&mut found, Category::Logon, Hive::CurrentUser, &key, false, &[]);
        assert_eq!(found.len(), 1);
        assert!(!found[0].enabled && found[0].place == place);

        set_enabled(&entry_at(place, false), true).expect("on");
        assert_eq!(read(&key).as_deref(), Some(r"C:\x\opti-test.exe /a"));
        assert_eq!(read(&off), None);
    }

    #[test]
    fn a_debugger_is_listed_once_and_a_turned_off_one_is_still_found() {
        let sandbox = Sandbox::new("ifeo");
        let hive = Hive::CurrentUser;
        let on = format!(r"{}\on.exe", sandbox.0);
        let off = format!(r"{}\off.exe\{DISABLED}", sandbox.0);
        reg::set_value(hive, &on, "Debugger", 1, &sz(r"C:\x\dbg.exe")).expect("on");
        reg::set_value(hive, &off, "Debugger", 1, &sz(r"C:\x\old.exe")).expect("off");
        let mut found = Vec::new();
        debuggers(&mut found, hive, &sandbox.0);
        let mut shown: Vec<(&str, &str, bool)> =
            found.iter().map(|e| (e.name.as_str(), e.command.as_str(), e.enabled)).collect();
        shown.sort();
        assert_eq!(shown, [("off.exe", r"C:\x\old.exe", false), ("on.exe", r"C:\x\dbg.exe", true)]);
    }

    #[test]
    fn run_once_ex_sections_give_one_entry_per_command() {
        let sandbox = Sandbox::new("once-ex");
        let root = format!(r"{}\RunOnceEx", sandbox.0);
        let section = format!(r"{root}\0001");
        // Settings of RunOnceEx itself are not entries.
        reg::set_value(Hive::CurrentUser, &root, "Title", 1, &sz("Setup")).expect("title");
        reg::set_value(Hive::CurrentUser, &section, "", 1, &sz("Driver pack")).expect("section title");
        reg::set_value(Hive::CurrentUser, &section, "1", 1, &sz(r"C:\x\pack.dll|Install|/q")).expect("dll");
        reg::set_value(Hive::CurrentUser, &section, "2", 1, &sz(r"C:\x\setup.exe /s")).expect("exe");

        let mut found = Vec::new();
        run_once_ex(&mut found, Hive::CurrentUser, &root, false);
        let shown: Vec<(&str, &str, bool)> =
            found.iter().map(|e| (e.name.as_str(), e.image.as_str(), e.enabled)).collect();
        assert_eq!(shown, [("Driver pack (1)", r"C:\x\pack.dll", true), ("Driver pack (2)", r"C:\x\setup.exe", true)]);
        assert!(found.iter().all(|e| e.category == Category::Logon));

        // Off and on like any value: within the section, so RunOnceEx never takes it for a section.
        set_enabled(&found[0], false).expect("off");
        let mut again = Vec::new();
        run_once_ex(&mut again, Hive::CurrentUser, &root, false);
        assert_eq!(again.len(), 2);
        let off = again.iter().find(|e| e.name == "Driver pack (1)").expect("still listed");
        assert!(!off.enabled);
        assert_eq!(off.place, found[0].place);
        set_enabled(off, true).expect("on");
        let back = reg::open(Hive::CurrentUser, &section, false).and_then(|k| k.string("1"));
        assert_eq!(back.as_deref(), Some(r"C:\x\pack.dll|Install|/q"));
    }

    #[test]
    fn a_key_moves_with_everything_in_it_and_never_overwrites() {
        let sandbox = Sandbox::new("key");
        let parent = format!(r"{}\Handlers", sandbox.0);
        let inner = format!(r"{parent}\OptiTest\Inner");
        reg::set_value(Hive::CurrentUser, &format!(r"{parent}\OptiTest"), "", 1, &sz("{class}")).expect("default");
        reg::set_value(Hive::CurrentUser, &inner, "Deep", 1, &sz("kept")).expect("deep");
        let place =
            Place::Key { hive: Hive::CurrentUser, parent: parent.clone(), view32: false, name: "OptiTest".into() };
        let off = format!(r"{parent}\{DISABLED}\OptiTest");

        set_enabled(&entry_at(place.clone(), true), false).expect("off");
        assert!(!reg::key_exists(Hive::CurrentUser, &format!(r"{parent}\OptiTest")));
        let deep = reg::open(Hive::CurrentUser, &format!(r"{off}\Inner"), false).and_then(|k| k.string("Deep"));
        assert_eq!(deep.as_deref(), Some("kept"));

        // A key of the same name back in place: turning on would overwrite it, so it refuses.
        reg::create_key(Hive::CurrentUser, &format!(r"{parent}\OptiTest")).expect("same name");
        assert_eq!(set_enabled(&entry_at(place.clone(), false), true), Err(183));
        reg::delete_tree(Hive::CurrentUser, &format!(r"{parent}\OptiTest")).expect("clean");

        set_enabled(&entry_at(place, false), true).expect("on");
        let back = reg::open(Hive::CurrentUser, &format!(r"{parent}\OptiTest"), false).and_then(|k| k.string(""));
        assert_eq!(back.as_deref(), Some("{class}"));
        assert!(reg::key_exists(Hive::CurrentUser, &inner));
        assert!(!reg::key_exists(Hive::CurrentUser, &off));
    }

    #[test]
    fn an_entry_written_again_by_its_program_can_be_turned_off_again() {
        let sandbox = Sandbox::new("again");
        let hive = Hive::CurrentUser;
        let run = format!(r"{}\Run", sandbox.0);
        let value = Place::Value { hive, key: run.clone(), view32: false, name: "OptiTest".into() };
        let parent = format!(r"{}\Handlers", sandbox.0);
        let key = Place::Key { hive, parent: parent.clone(), view32: false, name: "OptiTest".into() };
        for text in ["old", "new"] {
            reg::set_value(hive, &run, "OptiTest", 1, &sz(text)).expect("value");
            reg::set_value(hive, &format!(r"{parent}\OptiTest"), "", 1, &sz(text)).expect("key");
            set_enabled(&entry_at(value.clone(), true), false).expect("value off");
            set_enabled(&entry_at(key.clone(), true), false).expect("key off");
        }
        let read = |path: String, name: &str| reg::open(hive, &path, false).and_then(|k| k.string(name));
        assert_eq!(read(run.clone(), "OptiTest"), None);
        assert_eq!(read(format!(r"{run}\{DISABLED}"), "OptiTest").as_deref(), Some("new"));
        assert!(!reg::key_exists(hive, &format!(r"{parent}\OptiTest")));
        assert_eq!(read(format!(r"{parent}\{DISABLED}\OptiTest"), "").as_deref(), Some("new"));
        // Turning on never overwrites what the program has written since.
        reg::set_value(hive, &run, "OptiTest", 1, &sz("newest")).expect("value");
        assert_eq!(set_enabled(&entry_at(value, false), true), Err(183));
    }

    #[test]
    fn what_a_half_done_turning_off_left_never_replaces_the_full_copy() {
        let sandbox = Sandbox::new("half");
        let hive = Hive::CurrentUser;
        let parent = format!(r"{}\Handlers", sandbox.0);
        let (active, copy) = (format!(r"{parent}\OptiTest"), format!(r"{parent}\{DISABLED}\OptiTest"));
        // The delete stopped half-way: the copy is whole, the active key lost its subkey.
        reg::set_value(hive, &copy, "", 1, &sz("{class}")).expect("copy");
        reg::set_value(hive, &format!(r"{copy}\Inner"), "Deep", 1, &sz("kept")).expect("copy's subkey");
        reg::set_value(hive, &active, "", 1, &sz("{class}")).expect("leftover");
        let off = format!(r"{parent}\{DISABLED}");
        reg::set_value(hive, &off, &unfinished("OptiTest"), 4, &1u32.to_le_bytes()).expect("mark");
        let place = Place::Key { hive, parent, view32: false, name: "OptiTest".into() };

        set_enabled(&entry_at(place, true), false).expect("off");
        assert_eq!(mark_at(&off), None, "finished");
        let read = |path: &str, name: &str| reg::open(hive, path, false).and_then(|k| k.string(name));
        assert_eq!(read(&format!(r"{copy}\Inner"), "Deep").as_deref(), Some("kept"));
        assert_eq!(read(&copy, "").as_deref(), Some("{class}"));
        assert!(!reg::key_exists(hive, &active));
    }

    fn mark_at(off: &str) -> Option<u32> {
        reg::open(Hive::CurrentUser, off, false).and_then(|k| k.dword(&unfinished("OptiTest")))
    }

    #[test]
    fn a_smaller_entry_written_by_an_update_replaces_the_old_copy() {
        let sandbox = Sandbox::new("smaller");
        let hive = Hive::CurrentUser;
        let parent = format!(r"{}\Handlers", sandbox.0);
        let (active, off) = (format!(r"{parent}\OptiTest"), format!(r"{parent}\{DISABLED}"));
        let place = Place::Key { hive, parent: parent.clone(), view32: false, name: "OptiTest".into() };
        reg::set_value(hive, &active, "", 1, &sz("{class}")).expect("default");
        reg::set_value(hive, &active, "Obsolete", 1, &sz("old")).expect("obsolete");
        set_enabled(&entry_at(place.clone(), true), false).expect("off");
        assert_eq!(mark_at(&off), None);
        // The update registers the same class without the obsolete value.
        reg::set_value(hive, &active, "", 1, &sz("{class}")).expect("updated");
        set_enabled(&entry_at(place.clone(), true), false).expect("off again");
        set_enabled(&entry_at(place, false), true).expect("on");
        let read = |name: &str| reg::open(hive, &active, false).and_then(|k| k.string(name));
        assert_eq!((read("").as_deref(), read("Obsolete")), (Some("{class}"), None));
        assert!(reg::open(hive, &off, false).is_some_and(|k| k.is_empty()), "nothing of ours is left");
    }

    #[test]
    fn a_stale_mark_is_not_listed_and_goes_when_the_entry_is_turned_on() {
        let sandbox = Sandbox::new("stale");
        let hive = Hive::CurrentUser;
        let parent = format!(r"{}\Handlers", sandbox.0);
        let off = format!(r"{parent}\{DISABLED}");
        reg::set_value(hive, &format!(r"{off}\OptiTest"), "", 1, &sz("{class}")).expect("copy");
        reg::set_value(hive, &off, &unfinished("OptiTest"), 4, &1u32.to_le_bytes()).expect("mark");
        let mut found = Vec::new();
        subkeys(&mut found, Category::Explorer, hive, &parent, false, |sub, _| {
            Some((sub.to_string(), String::new(), String::new()))
        });
        values(&mut found, Category::Explorer, hive, &parent, false, &[]);
        assert_eq!(found.iter().map(|e| (e.name.as_str(), e.enabled)).collect::<Vec<_>>(), [("OptiTest", false)]);
        set_enabled(&found[0], true).expect("on");
        assert_eq!(mark_at(&off), None);
    }

    #[test]
    fn locked_and_shown_entries_are_never_switched() {
        let root = system_root();
        let shell = |image: String, enabled: bool| Entry {
            image,
            enabled,
            ..entry_at(
                Place::Value { hive: Hive::LocalMachine, key: WINLOGON.into(), view32: false, name: "Shell".into() },
                enabled,
            )
        };
        let windows_shell = shell(format!(r"{root}\explorer.exe"), true);
        assert!(windows_shell.locked());
        assert_eq!(set_enabled(&windows_shell, false), Err(ERROR_NOT_SUPPORTED));
        assert_eq!(windows_shell.risk(Some("Microsoft Windows")), Some(Risk::Boot));
        // Another shell may be turned off (with a warning).
        assert!(!shell(r"C:\Shells\other.exe".into(), true).locked());
        assert_eq!(set_enabled(&entry_at(Place::Shown, true), false), Err(ERROR_NOT_SUPPORTED));
        assert!(entry_at(Place::Shown, true).locked());
    }

    #[test]
    fn winlogon_locks_windows_programs_after_another_command() {
        let root = system_root();
        let entry = |part: &str| Entry {
            command: format!(r"D:\x.exe, {part},"),
            image: r"D:\x.exe".into(),
            ..entry_at(
                Place::Value { hive: Hive::LocalMachine, key: WINLOGON.into(), view32: false, name: "Userinit".into() },
                true,
            )
        };
        assert!(entry(&format!(r"{root}\System32\userinit.exe")).locked());
        assert!(entry(&format!(r#""{root}\EXPLORER.EXE""#)).locked());
        assert!(entry("userinit").locked());
        assert!(!entry(r"D:\Other\userinit.exe").locked());
    }

    #[test]
    fn a_bare_windows_shell_is_locked_wherever_path_finds_it() {
        let place =
            Place::Value { hive: Hive::LocalMachine, key: WINLOGON.into(), view32: false, name: "Shell".into() };
        let bare = Entry {
            command: "explorer.exe".into(),
            image: r"D:\Elsewhere\explorer.exe".into(),
            ..entry_at(place.clone(), true)
        };
        assert!(bare.locked());
        let userinit = Entry { command: r"userinit.exe, D:\x\more.exe".into(), ..entry_at(place.clone(), true) };
        assert!(userinit.locked());
        // Another program of that name in a folder of its own is not Windows'.
        let other = Entry {
            command: r"D:\Shells\explorer.exe".into(),
            image: r"D:\Shells\explorer.exe".into(),
            ..entry_at(place, true)
        };
        assert!(!other.locked());
    }

    #[test]
    fn an_unsigned_service_of_the_windows_folder_still_warns() {
        let service = |image: String| Entry {
            category: Category::Services,
            image,
            ..entry_at(Place::Service { name: "SomeSvc".into(), start: 2, early: false }, true)
        };
        let root = system_root();
        assert_eq!(service(format!(r"{root}\System32\somesvc.dll")).risk(None), Some(Risk::Windows));
        assert_eq!(service(r"D:\Tools\somesvc.exe".into()).risk(None), None);
    }

    #[test]
    fn ids_name_the_place_not_the_state() {
        let value =
            |name: &str| Place::Value { hive: Hive::CurrentUser, key: RUN.into(), view32: false, name: name.into() };
        assert_eq!(value("A").id(), value("A").id());
        assert_ne!(value("A").id(), value("B").id());
        assert_eq!(Place::Service { name: "x".into(), start: 2, early: false }.id(), "service|x");
        assert_eq!(Place::Service { name: "x".into(), start: 4, early: false }.id(), "service|x");
    }

    #[test]
    fn the_32_bit_view_is_shown_as_regedit_does() {
        assert_eq!(
            location(Hive::LocalMachine, RUN, true),
            r"HKLM\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run"
        );
        assert_eq!(location(Hive::CurrentUser, RUN, false), r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run");
        assert_eq!(location(Hive::LocalMachine, APP_CERT, true), format!(r"HKLM\{APP_CERT}"));
    }

    #[test]
    fn a_packed_winsock_item_gives_its_dll_and_name() {
        let mut bytes = vec![0u8; 260 + 116];
        bytes[..25].copy_from_slice(br"%SystemRoot%\system32\a.d");
        bytes.extend("MSAFD Tcpip [TCP/IP]".encode_utf16().flat_map(u16::to_le_bytes));
        bytes.extend([0, 0, 0, 0]);
        let (dll, name) = packed_item(&bytes).expect("parsed");
        assert_eq!(dll, r"%SystemRoot%\system32\a.d");
        assert_eq!(name, "MSAFD Tcpip [TCP/IP]");
        assert_eq!(packed_item(&[0u8; 10]), None);
    }

    #[test]
    fn this_pc_has_entries_in_every_reading_category() {
        // Reads only. Every Windows has logon, task, service, driver and Winsock entries.
        let all = list();
        for category in [Category::Logon, Category::Tasks, Category::Services, Category::Drivers, Category::Other] {
            assert!(all.iter().any(|e| e.category == category), "{category:?}");
        }
        // Userinit is Windows' own logon entry.
        assert!(all.iter().any(|e| e.name.eq_ignore_ascii_case("Userinit") && e.exists), "Userinit");
        assert!(all.iter().filter(|e| e.place == Place::Shown).all(|e| e.category == Category::Other));
    }
}
