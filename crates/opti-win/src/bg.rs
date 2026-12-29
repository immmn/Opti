//! Фонова служба Opti: значок у треї, глобальні гарячі клавіші й підказка на екрані.
//!
//! Усе живе в одному окремому потоці з власним циклом повідомлень і не залежить від
//! вікна програми: клавіші й трей працюють і тоді, коли інтерфейс вивантажено.
//! Підказка — вікно без активації (`WS_EX_NOACTIVATE`): вона не забирає фокус у гри.

use crate::wide;
use std::cell::Cell;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::{mpsc, Arc, Mutex};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreatePen, CreateRoundRectRgn, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint,
    InvalidateRect, MonitorFromWindow, RoundRect, SelectObject, SetBkMode, SetTextColor, SetWindowRgn, DT_CENTER,
    DT_END_ELLIPSIS, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, HFONT, MONITOR_DEFAULTTOPRIMARY, PAINTSTRUCT,
};
use windows_sys::Win32::System::DataExchange::{GlobalAddAtomW, GlobalDeleteAtom, GlobalGetAtomNameW};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetDoubleClickTime, RegisterHotKey, UnregisterHotKey};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const SERVICE_CLASS: &str = "OptiService3";
const OSD_CLASS: &str = "OptiOsd3";

const WM_TRAY: u32 = WM_APP + 1;
const WM_OSD: u32 = WM_APP + 2;
const WM_REG_HOTKEY: u32 = WM_APP + 3;
const WM_UNREG_HOTKEY: u32 = WM_APP + 4;
const WM_SET_TIP: u32 = WM_APP + 5;
const WM_SET_ICON: u32 = WM_APP + 6;
const WM_EXTERNAL: u32 = WM_APP + 20;
/// `EXTERNAL_SHOW` for a copy of Opti running as administrator, from one that is not: Windows holds
/// `WM_EXTERNAL` back there, and only this harmless request is let through.
const WM_SHOW_REQUEST: u32 = WM_APP + 21;
/// Another copy asks to switch the preset; `wparam` is the atom with its name.
const WM_PRESET: u32 = WM_APP + 22;

/// Друга копія програми просить першу показати вікно.
pub const EXTERNAL_SHOW: usize = 1;
/// Стан змінили ззовні (командним рядком) — перечитати й показати підказку.
pub const EXTERNAL_REFRESH: usize = 2;
/// Команда завершити роботу (`Opti.exe --quit`).
pub const EXTERNAL_QUIT: usize = 3;

const MOD_NOREPEAT: u32 = 0x4000;
const OSD_TIMER: usize = 1;
const OSD_MILLIS: u32 = 1600;
/// The tray icon that could not be added (Explorer is busy at sign-in): the pause between tries and
/// how many there are. An Explorer started later asks for the icon itself.
const TRAY_TIMER: usize = 2;
const TRAY_RETRY_MILLIS: u32 = 3000;
const TRAY_TRIES: u32 = 20;

const fn rgb(r: u32, g: u32, b: u32) -> u32 {
    r | (g << 8) | (b << 16)
}
const OSD_BG: u32 = rgb(0x14, 0x14, 0x15);
const OSD_BORDER: u32 = rgb(0x3a, 0x3a, 0x3d);
const OSD_MUTED: u32 = rgb(0xa1, 0xa1, 0xa6);
const OSD_TEXT: u32 = rgb(0xff, 0xff, 0xff);

/// Що сталося у фоновій службі. Обробник викликається в потоці служби.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// A click on the tray icon; a double click is one click too (`tray_click`).
    TrayClick,
    /// Обрано пункт меню трея.
    Menu(u32),
    /// Натиснуто зареєстровану комбінацію.
    Hotkey(i32),
    /// Повідомлення від іншої копії програми (`EXTERNAL_*`).
    External(usize),
    /// Another copy asks to switch the preset (`--preset`): take what it asked for with [`take_text`].
    Preset(u16),
    /// Monitors, their resolution or refresh rate changed (`WM_DISPLAYCHANGE`).
    DisplayChanged,
    /// A system setting changed (`WM_SETTINGCHANGE`), the light/dark mode of apps among others.
    SettingChanged,
    /// Windows is shutting down or the user signs out (`WM_ENDSESSION`): the process is ended soon
    /// after the handler returns, so the handler does the last things itself, in a few seconds.
    SessionEnding,
}

/// Пункт меню трея. `id == 0` — роздільник.
#[derive(Debug, Clone, Default)]
pub struct MenuItem {
    pub id: u32,
    pub label: String,
    pub checked: bool,
    pub disabled: bool,
}

impl MenuItem {
    pub fn new(id: u32, label: impl Into<String>) -> Self {
        MenuItem { id, label: label.into(), ..Default::default() }
    }
    pub fn separator() -> Self {
        MenuItem::default()
    }
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

#[derive(Default)]
struct Shared {
    /// Світла тема Opti: від неї залежить значок у треї.
    light: bool,
    tip: String,
    osd_title: String,
    osd_text: String,
}

struct Ctx {
    on_event: Box<dyn Fn(Event)>,
    menu: Box<dyn Fn() -> Vec<MenuItem>>,
    shared: Arc<Mutex<Shared>>,
    icon: Cell<HICON>,
    icons: [&'static [u8]; 2],
    osd: HWND,
    /// Fonts and scale of the hint for the monitor it was last shown on (`set_scale`).
    font_small: Cell<HFONT>,
    font_big: Cell<HFONT>,
    scale: Cell<f64>,
    taskbar_created: u32,
    /// How many tries to add the tray icon are left.
    tray_tries: Cell<u32>,
}

impl Ctx {
    fn px(&self, value: f64) -> i32 {
        (value * self.scale.get()).round() as i32
    }

    /// Fonts of the hint for a monitor with this scale (DPI / 96).
    fn set_scale(&self, scale: f64) {
        if self.scale.replace(scale) == scale {
            return;
        }
        let face = wide("Segoe UI");
        // SAFETY: the face name outlives the calls; an old font is no longer selected anywhere.
        unsafe {
            let font = |size: f64, weight: i32| {
                CreateFontW(-self.px(size), 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr())
            };
            DeleteObject(self.font_small.replace(font(12.0, 400)));
            DeleteObject(self.font_big.replace(font(19.0, 600)));
        }
    }
}

/// Зв'язок із фоновою службою з будь-якого потоку.
#[derive(Clone)]
pub struct Handle {
    hwnd: isize,
    shared: Arc<Mutex<Shared>>,
}

impl Handle {
    fn hwnd(&self) -> HWND {
        self.hwnd as HWND
    }

    fn shared(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Показує підказку внизу екрана на півтори секунди. Фокус не забирає.
    pub fn show_osd(&self, title: &str, text: &str) {
        {
            let mut shared = self.shared();
            shared.osd_title = title.to_string();
            shared.osd_text = text.to_string();
        }
        // SAFETY: повідомлення без вказівників; зникле вікно просто дає помилку.
        unsafe {
            PostMessageW(self.hwnd(), WM_OSD, 0, 0);
        }
    }

    /// Міняє значок у треї за темою Opti (з будь-якого потоку).
    pub fn set_light(&self, light: bool) {
        self.shared().light = light;
        // SAFETY: як вище.
        unsafe {
            PostMessageW(self.hwnd(), WM_SET_ICON, 0, 0);
        }
    }

    /// Змінює підказку значка в треї.
    pub fn set_tooltip(&self, tip: &str) {
        self.shared().tip = tip.to_string();
        // SAFETY: як вище.
        unsafe {
            PostMessageW(self.hwnd(), WM_SET_TIP, 0, 0);
        }
    }

    /// Реєструє глобальну комбінацію. `false` — її вже зайняла інша програма.
    pub fn register_hotkey(&self, id: i32, modifiers: u32, vk: u32) -> bool {
        let packed = ((modifiers & 0xffff) << 16 | (vk & 0xffff)) as LPARAM;
        // SAFETY: SendMessage чекає, поки потік служби виконає реєстрацію у своєму вікні.
        unsafe { SendMessageW(self.hwnd(), WM_REG_HOTKEY, id as WPARAM, packed) != 0 }
    }

    pub fn unregister_hotkey(&self, id: i32) {
        // SAFETY: як вище.
        unsafe {
            SendMessageW(self.hwnd(), WM_UNREG_HOTKEY, id as WPARAM, 0);
        }
    }

    /// Прибирає значок із трея й зупиняє службу.
    pub fn shutdown(&self) {
        // SAFETY: як вище.
        unsafe {
            SendMessageW(self.hwnd(), WM_CLOSE, 0, 0);
        }
    }
}

/// Надсилає повідомлення вже запущеній копії Opti. `false` — її немає.
pub fn post_to_running(code: usize) -> bool {
    let class = wide(SERVICE_CLASS);
    // SAFETY: рядок класу живий до завершення виклику.
    unsafe {
        let hwnd = FindWindowW(class.as_ptr(), null());
        if hwnd.is_null() {
            return false;
        }
        // This copy was just started by the user, so it may bring a window to the front; without
        // passing that on, the running copy's window opens behind the active one.
        let mut pid = 0u32;
        if GetWindowThreadProcessId(hwnd, &mut pid) != 0 {
            AllowSetForegroundWindow(pid);
        }
        PostMessageW(hwnd, WM_EXTERNAL, code, 0) != 0
            || (code == EXTERNAL_SHOW && PostMessageW(hwnd, WM_SHOW_REQUEST, 0, 0) != 0)
    }
}

/// Asks the running copy to switch the preset: it alone writes the settings. `false` — there is no
/// such copy, or Windows does not let the message through (it runs as administrator).
pub fn post_preset(name: &str) -> bool {
    let (class, text) = (wide(SERVICE_CLASS), wide(name));
    // SAFETY: both strings live until the calls end; the atom goes to the running copy or is freed here.
    unsafe {
        let hwnd = FindWindowW(class.as_ptr(), null());
        if hwnd.is_null() {
            return false;
        }
        let atom = GlobalAddAtomW(text.as_ptr());
        let posted = atom != 0 && PostMessageW(hwnd, WM_PRESET, atom as usize, 0) != 0;
        if !posted && atom != 0 {
            GlobalDeleteAtom(atom);
        }
        posted
    }
}

/// The text another copy left in a global atom; the atom is freed.
pub fn take_text(atom: u16) -> Option<String> {
    // An atom holds at most 255 characters.
    let mut buf = [0u16; 256];
    // SAFETY: the buffer and its length go together.
    let len = unsafe { GlobalGetAtomNameW(atom, buf.as_mut_ptr(), buf.len() as i32) };
    if len == 0 {
        return None;
    }
    // SAFETY: the atom exists: its name was just read.
    unsafe { GlobalDeleteAtom(atom) };
    Some(String::from_utf16_lossy(&buf[..len as usize]))
}

/// Запускає фонову службу. `icons` — вміст двох `.ico`-файлів: світла й темна плитка;
/// значок у треї обирається за темою Opti (`light`), далі його міняє `Handle::set_light`.
///
/// `on_event` і `menu` викликаються в потоці служби; довгу роботу в них робити не можна.
pub fn spawn<E, M>(icons: [&'static [u8]; 2], light: bool, tooltip: &str, on_event: E, menu: M) -> Option<Handle>
where
    E: Fn(Event) + Send + 'static,
    M: Fn() -> Vec<MenuItem> + Send + 'static,
{
    let shared = Arc::new(Mutex::new(Shared { light, tip: tooltip.to_string(), ..Default::default() }));
    let (tx, rx) = mpsc::channel::<isize>();
    let thread_shared = shared.clone();
    std::thread::Builder::new()
        .name("opti-service".into())
        .spawn(move || run(icons, thread_shared, Box::new(on_event), Box::new(menu), tx))
        .ok()?;
    let hwnd = rx.recv().ok()?;
    (hwnd != 0).then_some(Handle { hwnd, shared })
}

fn run(
    icons: [&'static [u8]; 2],
    shared: Arc<Mutex<Shared>>,
    on_event: Box<dyn Fn(Event)>,
    menu: Box<dyn Fn() -> Vec<MenuItem>>,
    ready: mpsc::Sender<isize>,
) {
    // SAFETY: класи й вікна створюються та знищуються в цьому ж потоці; вказівник на Ctx
    // лежить у даних вікна лише доти, доки триває цикл повідомлень нижче.
    unsafe {
        let instance = GetModuleHandleW(null());
        let (service_class, osd_class) = (wide(SERVICE_CLASS), wide(OSD_CLASS));

        let mut wc: WNDCLASSW = zeroed();
        wc.lpfnWndProc = Some(service_proc);
        wc.hInstance = instance;
        wc.lpszClassName = service_class.as_ptr();
        RegisterClassW(&wc);
        wc.lpfnWndProc = Some(osd_proc);
        wc.lpszClassName = osd_class.as_ptr();
        RegisterClassW(&wc);

        // Звичайне приховане вікно, а не message-only: лише такі отримують «TaskbarCreated»
        // і знаходяться через FindWindow.
        let hwnd = CreateWindowExW(
            0,
            service_class.as_ptr(),
            service_class.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            let _ = ready.send(0);
            return;
        }
        let osd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT,
            osd_class.as_ptr(),
            osd_class.as_ptr(),
            WS_POPUP,
            0,
            0,
            10,
            10,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        SetLayeredWindowAttributes(osd, 0, 244, LWA_ALPHA);

        let initial_light = shared.lock().unwrap_or_else(|e| e.into_inner()).light;
        let taskbar_created = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());
        // Opti run as administrator still hears Explorer and a copy started without the rights.
        for message in [taskbar_created, WM_SHOW_REQUEST] {
            ChangeWindowMessageFilterEx(hwnd, message, MSGFLT_ALLOW, null_mut());
        }
        let ctx = Box::into_raw(Box::new(Ctx {
            on_event,
            menu,
            shared,
            icon: Cell::new(tray_icon_for_theme(initial_light, icons)),
            icons,
            osd,
            font_small: Cell::new(null_mut()),
            font_big: Cell::new(null_mut()),
            scale: Cell::new(0.0),
            taskbar_created,
            tray_tries: Cell::new(TRAY_TRIES),
        }));
        set_user_data(hwnd, ctx as isize);
        set_user_data(osd, ctx as isize);
        add_tray_icon(hwnd, &*ctx);
        let _ = ready.send(hwnd as isize);

        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let ctx = Box::from_raw(ctx);
        DeleteObject(ctx.font_small.get());
        DeleteObject(ctx.font_big.get());
        DestroyIcon(ctx.icon.get());
    }
}

#[cfg(target_pointer_width = "64")]
unsafe fn set_user_data(hwnd: HWND, value: isize) {
    // SAFETY: викликач гарантує, що вікно існує й належить цьому потоку.
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, value);
    }
}

#[cfg(target_pointer_width = "32")]
unsafe fn set_user_data(hwnd: HWND, value: isize) {
    // SAFETY: як вище; на 32-бітній системі вказівник уміщається в i32.
    unsafe {
        SetWindowLongW(hwnd, GWLP_USERDATA, value as i32);
    }
}

/// Контекст служби, збережений у даних вікна, або `None` до його встановлення.
unsafe fn ctx_of<'a>(hwnd: HWND) -> Option<&'a Ctx> {
    // SAFETY: у даних вікна лежить або нуль, або вказівник на Ctx, живий до кінця циклу повідомлень.
    unsafe {
        #[cfg(target_pointer_width = "64")]
        let raw = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
        #[cfg(target_pointer_width = "32")]
        let raw = GetWindowLongW(hwnd, GWLP_USERDATA) as isize;
        (raw as *const Ctx).as_ref()
    }
}

/// Значок із вмісту `.ico`: найближчий за розміром до потрібного.
pub fn icon_from_ico(bytes: &[u8], want: i32) -> HICON {
    let u16_at = |pos: usize| bytes.get(pos..pos + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize);
    let u32_at = |pos: usize| bytes.get(pos..pos + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let mut best: Option<(i32, usize, usize)> = None; // (оцінка, зсув, розмір)
    for i in 0..u16_at(4).unwrap_or(0) {
        let entry = 6 + i * 16;
        let (Some(&w), Some(size), Some(offset)) = (bytes.get(entry), u32_at(entry + 8), u32_at(entry + 12)) else {
            break;
        };
        if offset.checked_add(size).is_none_or(|end| end > bytes.len()) {
            continue;
        }
        let width = if w == 0 { 256 } else { i32::from(w) };
        // Найкраще — точний або трохи більший розмір; менший розтягувався б і мутнів.
        let score = if width >= want { width - want } else { 10_000 + want - width };
        if best.is_none_or(|(s, _, _)| score < s) {
            best = Some((score, offset, size));
        }
    }
    // SAFETY: зсув і розмір перевірено проти довжини буфера вище.
    unsafe {
        let icon = match best {
            Some((_, offset, size)) => {
                CreateIconFromResourceEx(bytes[offset..].as_ptr(), size as u32, 1, 0x0003_0000, want, want, 0)
            }
            None => null_mut(),
        };
        if icon.is_null() {
            LoadIconW(null_mut(), IDI_APPLICATION)
        } else {
            icon
        }
    }
}

/// Малий значок трею з `.ico`, що відповідає темі Opti.
fn tray_icon_for_theme(light: bool, icons: [&'static [u8]; 2]) -> HICON {
    // SAFETY: GetSystemMetrics не має передумов.
    let want = unsafe { GetSystemMetrics(SM_CXSMICON) };
    icon_from_ico(crate::winicon::for_theme(light, icons), want)
}

fn tray_icon(hwnd: HWND, ctx: &Ctx, action: u32) -> bool {
    // SAFETY: структура повністю ініціалізована; підказку обрізаємо під розмір поля.
    unsafe {
        let mut data: NOTIFYICONDATAW = zeroed();
        data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = hwnd;
        data.uID = 1;
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        data.uCallbackMessage = WM_TRAY;
        data.hIcon = ctx.icon.get();
        let tip = wide(&ctx.shared.lock().unwrap_or_else(|e| e.into_inner()).tip);
        // Through a copy: on x86 the structure is packed, and its fields cannot be borrowed.
        let mut text = data.szTip;
        let len = tip.len().min(text.len() - 1);
        text[..len].copy_from_slice(&tip[..len]);
        data.szTip = text;
        Shell_NotifyIconW(action, &data) != 0
    }
}

/// Adds the tray icon; a failed try is repeated on a timer.
fn add_tray_icon(hwnd: HWND, ctx: &Ctx) {
    // A try that timed out may still have added the icon: then it can be changed, but not added.
    let added = tray_icon(hwnd, ctx, NIM_ADD) || tray_icon(hwnd, ctx, NIM_MODIFY);
    let left = ctx.tray_tries.get();
    // SAFETY: a timer of this thread's own window.
    unsafe {
        if added || left == 0 {
            KillTimer(hwnd, TRAY_TIMER);
        } else {
            ctx.tray_tries.set(left - 1);
            SetTimer(hwnd, TRAY_TIMER, TRAY_RETRY_MILLIS, None);
        }
    }
}

/// The text of a menu item: Windows takes a single `&` for the mark of an access key and hides it.
fn menu_text(label: &str) -> String {
    label.replace('&', "&&")
}

fn show_menu(hwnd: HWND, ctx: &Ctx) {
    let items = (ctx.menu)();
    // SAFETY: меню створюється й знищується тут; рядки пунктів живі під час AppendMenuW.
    let chosen = unsafe {
        let menu = CreatePopupMenu();
        for item in &items {
            if item.id == 0 {
                AppendMenuW(menu, MF_SEPARATOR, 0, null());
                continue;
            }
            let mut flags = MF_STRING;
            if item.checked {
                flags |= MF_CHECKED;
            }
            if item.disabled {
                flags |= MF_GRAYED;
            }
            let label = wide(&menu_text(&item.label));
            AppendMenuW(menu, flags, item.id as usize, label.as_ptr());
        }
        let mut point: POINT = zeroed();
        GetCursorPos(&mut point);
        // Без цього меню не закривається кліком повз нього.
        SetForegroundWindow(hwnd);
        let chosen = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
            point.x,
            point.y,
            0,
            hwnd,
            null(),
        );
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        chosen
    };
    if chosen > 0 {
        (ctx.on_event)(Event::Menu(chosen as u32));
    }
}

fn show_osd(ctx: &Ctx) {
    // On the monitor the user looks at: the one of the active window, without one the main monitor.
    // SAFETY: plain queries.
    let monitor = unsafe { MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY) };
    let (work, dpi) = crate::winframe::work_area(monitor);
    ctx.set_scale(f64::from(dpi) / 96.0);
    let (width, height, radius) = (ctx.px(300.0), ctx.px(72.0), ctx.px(22.0));
    // SAFETY: вікно підказки належить цьому потоку; область передається у власність вікну (або видаляється).
    unsafe {
        let x = work.left + (work.right - work.left - width) / 2;
        let y = work.bottom - height - ctx.px(64.0);
        let region = CreateRoundRectRgn(0, 0, width + 1, height + 1, radius, radius);
        // Після успіху область належить вікну; при збої її треба звільнити самим.
        if SetWindowRgn(ctx.osd, region, 0) == 0 {
            DeleteObject(region);
        }
        SetWindowPos(ctx.osd, HWND_TOPMOST, x, y, width, height, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        InvalidateRect(ctx.osd, null(), 1);
        SetTimer(ctx.osd, OSD_TIMER, OSD_MILLIS, None);
    }
}

fn paint_osd(hwnd: HWND, ctx: &Ctx) {
    let (title, text) = {
        let shared = ctx.shared.lock().unwrap_or_else(|e| e.into_inner());
        (wide(&shared.osd_title), wide(&shared.osd_text))
    };
    // SAFETY: контекст малювання живе між BeginPaint і EndPaint; створені об'єкти GDI видаляються.
    unsafe {
        let mut paint: PAINTSTRUCT = zeroed();
        let dc = BeginPaint(hwnd, &mut paint);
        let mut rect: RECT = zeroed();
        GetClientRect(hwnd, &mut rect);

        let (brush, pen) = (CreateSolidBrush(OSD_BG), CreatePen(0, 1, OSD_BORDER));
        let (old_brush, old_pen) = (SelectObject(dc, brush), SelectObject(dc, pen));
        let radius = ctx.px(22.0);
        RoundRect(dc, 0, 0, rect.right, rect.bottom, radius, radius);

        SetBkMode(dc, 1);
        let split = rect.bottom * 2 / 5;
        let format = DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS;
        let old_font = SelectObject(dc, ctx.font_small.get());
        SetTextColor(dc, OSD_MUTED);
        let mut top = RECT { left: ctx.px(16.0), top: ctx.px(8.0), right: rect.right - ctx.px(16.0), bottom: split };
        DrawTextW(dc, title.as_ptr(), -1, &mut top, format);
        SelectObject(dc, ctx.font_big.get());
        SetTextColor(dc, OSD_TEXT);
        let mut bottom = RECT {
            left: ctx.px(16.0),
            top: split - ctx.px(2.0),
            right: rect.right - ctx.px(16.0),
            bottom: rect.bottom - ctx.px(10.0),
        };
        DrawTextW(dc, text.as_ptr(), -1, &mut bottom, format);

        SelectObject(dc, old_font);
        SelectObject(dc, old_brush);
        SelectObject(dc, old_pen);
        DeleteObject(brush);
        DeleteObject(pen);
        EndPaint(hwnd, &paint);
    }
}

thread_local! {
    /// When the last tray click was handled (`GetTickCount64`, ms); the service window's thread only.
    static LAST_CLICK: Cell<u64> = const { Cell::new(0) };
}

/// Whether a click at `now` is the second half of a double click that began at `last`.
fn second_click(now: u64, last: u64, double_ms: u64) -> bool {
    last != 0 && now.saturating_sub(last) < double_ms
}

unsafe extern "system" fn service_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: Windows викликає процедуру в потоці вікна з чинними параметрами.
    unsafe {
        let Some(ctx) = ctx_of(hwnd) else {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        };
        match msg {
            WM_TRAY => {
                match (lparam as u32) & 0xffff {
                    // A double click sends UP, DBLCLK, UP: the second UP within the double-click
                    // time belongs to the first click, so it is one toggle, not open-and-hide.
                    WM_LBUTTONUP => {
                        let now = GetTickCount64();
                        if !second_click(now, LAST_CLICK.get(), u64::from(GetDoubleClickTime())) {
                            LAST_CLICK.set(now);
                            (ctx.on_event)(Event::TrayClick);
                        }
                    }
                    WM_RBUTTONUP | WM_CONTEXTMENU => show_menu(hwnd, ctx),
                    _ => {}
                }
                0
            }
            WM_HOTKEY => {
                (ctx.on_event)(Event::Hotkey(wparam as i32));
                0
            }
            WM_OSD => {
                show_osd(ctx);
                0
            }
            WM_SET_TIP => {
                tray_icon(hwnd, ctx, NIM_MODIFY);
                0
            }
            WM_REG_HOTKEY => {
                let (modifiers, vk) = ((lparam as u32) >> 16, (lparam as u32) & 0xffff);
                RegisterHotKey(hwnd, wparam as i32, modifiers | MOD_NOREPEAT, vk) as LRESULT
            }
            WM_UNREG_HOTKEY => {
                UnregisterHotKey(hwnd, wparam as i32);
                0
            }
            WM_SET_ICON => {
                let light = ctx.shared.lock().unwrap_or_else(|e| e.into_inner()).light;
                let old = ctx.icon.replace(tray_icon_for_theme(light, ctx.icons));
                tray_icon(hwnd, ctx, NIM_MODIFY);
                DestroyIcon(old);
                0
            }
            WM_EXTERNAL => {
                (ctx.on_event)(Event::External(wparam));
                0
            }
            WM_PRESET => {
                (ctx.on_event)(Event::Preset(wparam as u16));
                0
            }
            WM_SHOW_REQUEST => {
                (ctx.on_event)(Event::External(EXTERNAL_SHOW));
                0
            }
            WM_TIMER if wparam == TRAY_TIMER => {
                add_tray_icon(hwnd, ctx);
                0
            }
            // A nonzero `wparam`: the session does end (zero — another program held it back).
            WM_ENDSESSION if wparam != 0 => {
                (ctx.on_event)(Event::SessionEnding);
                0
            }
            WM_DISPLAYCHANGE => {
                (ctx.on_event)(Event::DisplayChanged);
                0
            }
            WM_SETTINGCHANGE => {
                (ctx.on_event)(Event::SettingChanged);
                0
            }
            WM_DESTROY => {
                tray_icon(hwnd, ctx, NIM_DELETE);
                DestroyWindow(ctx.osd);
                PostQuitMessage(0);
                0
            }
            // Провідник перезапустився — значок треба додати знову.
            other if other == ctx.taskbar_created && other != 0 => {
                ctx.tray_tries.set(TRAY_TRIES);
                add_tray_icon(hwnd, ctx);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

unsafe extern "system" fn osd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: як у service_proc.
    unsafe {
        let Some(ctx) = ctx_of(hwnd) else {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        };
        match msg {
            WM_PAINT => {
                paint_osd(hwnd, ctx);
                0
            }
            WM_ERASEBKGND => 1,
            WM_TIMER if wparam == OSD_TIMER => {
                KillTimer(hwnd, OSD_TIMER);
                ShowWindow(hwnd, SW_HIDE);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

#[cfg(test)]
/// Ширини записів каталогу `.ico` у порядку файлу (0 означає 256).
fn ico_sizes(bytes: &[u8]) -> Vec<i32> {
    let count = u16::from_le_bytes([bytes[4], bytes[5]]) as usize;
    (0..count).map(|i| bytes[6 + i * 16]).map(|w| if w == 0 { 256 } else { i32::from(w) }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_double_click_is_one_tray_click() {
        assert!(!second_click(1_000, 0, 500), "the first click ever");
        assert!(second_click(1_300, 1_000, 500), "the second half of a double click");
        assert!(!second_click(1_600, 1_000, 500), "a new click");
    }

    #[test]
    fn the_asked_preset_is_taken_once() {
        // SAFETY: the string lives until the call ends.
        let atom = unsafe { GlobalAddAtomW(wide("custom_7").as_ptr()) };
        assert_eq!(take_text(atom).as_deref(), Some("custom_7"));
        assert_eq!(take_text(atom), None);
    }

    #[test]
    fn an_ampersand_in_a_name_stays_visible_in_the_menu() {
        assert_eq!(menu_text("Tom & Jerry"), "Tom && Jerry");
        assert_eq!(menu_text("Кіно"), "Кіно");
    }

    #[test]
    fn eye_icons_have_every_size() {
        for ico in [
            &include_bytes!("../../opti-app/assets/eye-tile-light.ico")[..],
            &include_bytes!("../../opti-app/assets/eye-tile-dark.ico")[..],
        ] {
            assert_eq!(ico_sizes(ico), vec![16, 20, 24, 28, 32, 40, 48, 56, 64, 256]);
            // Запасний значок — спільний `IDI_APPLICATION`; справжній створюється заново, тож відрізняється.
            let fallback = unsafe { LoadIconW(null_mut(), IDI_APPLICATION) };
            for want in [16, 20, 24, 28, 32, 40, 48, 56] {
                let icon = icon_from_ico(ico, want);
                assert!(!icon.is_null() && icon != fallback, "розмір {want}: значок не створено");
                unsafe { DestroyIcon(icon) };
            }
        }
    }
}
