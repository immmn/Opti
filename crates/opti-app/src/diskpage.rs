//! Вкладка «Диск»: що займає місце — кільцями й списком найбільших файлів.
//!
//! Сканування — лише за кнопкою, в окремому потоці; поки його немає й кільця не розгортаються,
//! сторінка не тримає ні потоків, ні таймерів. Дерево живе, доки відкрите вікно (на рівні Lite —
//! доки відкрита вкладка). Переміщення в Кошик — лише після підтвердження й лише не системного.

use crate::models::bind;
use crate::status::{Arg, Status};
use crate::{state, Arc as ArcRow, BigRow, Crumb, Disk, DriveChip, ItemRow, MainWindow};
use opti_core::disk::guard::Protected;
use opti_core::disk::sunburst::{self, Item, Segment};
use opti_core::disk::tree::{self, DirId, Progress, Tree};
use opti_core::i18n;
use opti_core::settings::{effective_motion, Motion};
use opti_core::system::format::{bytes, count};
use opti_core::system::tier::Tier;
use opti_core::system::{Drive, GB};
use opti_win::info::{self, Recycled};
use opti_win::{metrics, system};
use slint::{ComponentHandle, VecModel};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Скільки елементів теки в першому кільці й у списку праворуч (решта — «Інші файли»).
const RING_LIMIT: usize = 40;
/// Тривалість розгортання й крок кадру (ruling 3а).
const UNFOLD: Duration = Duration::from_millis(250);
const FRAME: Duration = Duration::from_millis(16);
/// Як часто оновлювати рядок перебігу сканування.
const TICK: Duration = Duration::from_millis(300);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle,
    Scanning,
    Done,
}

/// Тон підсумку під заголовком.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tone {
    Ok,
    Warn,
    /// Дія триває («Переміщую в кошик…»).
    Busy,
}

/// Що збираються перемістити в Кошик: шлях і розмір — ті, що були при скануванні.
struct Pending {
    path: PathBuf,
    size: u64,
    title: String,
    /// Тека: невдача могла лишити її переміщеною частково.
    folder: bool,
}

/// Сканування, що триває: свій прапорець скасування й лічильники — старий потік, який ще
/// не помітив скасування, не плутається з новим.
struct Scan {
    cancel: Arc<AtomicBool>,
    progress: Arc<Progress>,
}

struct Page {
    /// Вибраний диск; `None` — системний.
    drive: Option<char>,
    drives: Vec<Drive>,
    phase: Phase,
    /// Номер сканування: результат застарілого (зупиненого) відкидається.
    generation: u64,
    scan: Option<Scan>,
    /// Крок неперервного індикатора — росте з кожним оновленням перебігу.
    tick: i32,
    tree: Option<Tree>,
    /// Сектор «Системне й недоступне» для кореня (0 — немає).
    unseen: u64,
    dir: DirId,
    /// Найбільші файли поточної теки (`largest_files` читається раз на теку).
    files: Vec<(String, u64)>,
    /// Перше кільце й список праворуч.
    first: Vec<(Item, u64)>,
    /// Повна розкладка кілець і кадр, що зараз показано.
    segments: Vec<Segment>,
    frame: Vec<Segment>,
    /// Кадр розгортання, `t` ∈ [0, 1].
    t: f32,
    /// Індекс сектора в `frame` для кожного `Arc`, показаного у вікні.
    shown: Vec<usize>,
    arcs: Vec<ArcRow>,
    /// Сторона квадрата кілець, логічні пікселі.
    side: f32,
    /// Сектор (індекс у `frame`) під курсором. Набір показаних секторів змінюється з кожним кадром
    /// розгортання, тож пам'ятаємо сектор, а індекс в `arcs` виводимо з нього в `set_frame`.
    hover_segment: Option<usize>,
    /// Індекс в `arcs` під курсором; −1 — немає.
    hover: i32,
    /// Індекс у `first`; −1 — нічого не вибрано.
    selected: i32,
    view: &'static str,
    pending: Option<Pending>,
    /// Підсумок дії: (текст, тон). Порожній текст — підзаголовок.
    /// Підсумок під заголовком; `None` — порожній.
    status: Option<Status<Tone>>,
    /// Переміщення в Кошик триває: друге не починаємо, кнопки кошика вимкнені.
    recycling: bool,
    animation: Option<Instant>,
}

impl Page {
    fn new() -> Page {
        Page {
            drive: None,
            drives: Vec::new(),
            phase: Phase::Idle,
            generation: 0,
            scan: None,
            tick: 0,
            tree: None,
            unseen: 0,
            dir: Tree::ROOT,
            files: Vec::new(),
            first: Vec::new(),
            segments: Vec::new(),
            frame: Vec::new(),
            t: 1.0,
            shown: Vec::new(),
            arcs: Vec::new(),
            side: 0.0,
            hover_segment: None,
            hover: -1,
            selected: -1,
            view: "rings",
            pending: None,
            status: None,
            recycling: false,
            animation: None,
        }
    }

    fn drive(&self) -> char {
        self.drive.unwrap_or_else(metrics::system_letter)
    }

    /// Звільняє дерево й усе, що з нього збудовано.
    fn drop_tree(&mut self) {
        self.tree = None;
        self.unseen = 0;
        self.dir = Tree::ROOT;
        self.files = Vec::new();
        self.first = Vec::new();
        self.segments = Vec::new();
        self.frame = Vec::new();
        self.shown = Vec::new();
        self.arcs = Vec::new();
        self.hover_segment = None;
        self.hover = -1;
        self.selected = -1;
        self.animation = None;
    }

    /// Перше кільце й розкладка поточної теки (файли — з кешу).
    fn rebuild(&mut self) {
        let Some(tree) = &self.tree else { return };
        let unseen = if self.dir == Tree::ROOT { self.unseen } else { 0 };
        self.first = sunburst::items(tree, self.dir, self.files.clone(), RING_LIMIT, unseen);
        self.segments = sunburst::layout(tree, &self.first);
    }

    /// Перейти в теку: свіжий список її файлів і нова розкладка.
    fn enter_dir(&mut self, dir: DirId) {
        let Some(tree) = &self.tree else { return };
        self.dir = dir;
        self.files = tree::largest_files(&tree.path(dir), RING_LIMIT);
        self.selected = -1;
        self.hover_segment = None;
        self.hover = -1;
        self.rebuild();
    }

    /// Кадр розгортання `t` у поточному розмірі квадрата.
    fn set_frame(&mut self, t: f32) {
        self.t = t;
        self.frame = if t >= 1.0 { self.segments.clone() } else { sunburst::unfold(&self.segments, t) };
        let shown = visible(&self.frame, self.side);
        self.arcs = shown
            .iter()
            .map(|(i, commands)| {
                let s = &self.frame[*i];
                ArcRow {
                    commands: commands.as_str().into(),
                    ring: i32::from(s.ring),
                    kind: kind(&s.item).into(),
                    first: s.first as i32,
                }
            })
            .collect();
        self.shown = shown.into_iter().map(|s| s.0).collect();
        self.hover = arc_of(&self.shown, self.hover_segment);
    }

    /// Шлях і розмір елемента першого кільця; `None` — це не файл і не тека.
    fn item_path(&self, index: i32) -> Option<(PathBuf, u64, String)> {
        let tree = self.tree.as_ref()?;
        let (item, size) = self.first.get(usize::try_from(index).ok()?)?;
        match item {
            Item::Dir(d) => Some((tree.path(*d), *size, tree.name(*d).to_string())),
            Item::File { name, size } => Some((tree.path(self.dir).join(name), *size, name.clone())),
            _ => None,
        }
    }

    /// Шлях і розмір файлу зі списку найбільших.
    fn big_path(&self, index: i32) -> Option<(PathBuf, u64, String)> {
        let (size, path) = self.tree.as_ref()?.top_files().get(usize::try_from(index).ok()?)?;
        Some((path.clone(), *size, file_name(path)))
    }

    fn target(&self, source: &str, index: i32) -> Option<(PathBuf, u64, String)> {
        if source == "big" {
            self.big_path(index)
        } else {
            self.item_path(index)
        }
    }
}

thread_local! {
    static PAGE: RefCell<Page> = RefCell::new(Page::new());
    static DRIVES: Rc<VecModel<DriveChip>> = Rc::new(VecModel::default());
    static CRUMBS: Rc<VecModel<Crumb>> = Rc::new(VecModel::default());
    static ARCS: Rc<VecModel<ArcRow>> = Rc::new(VecModel::default());
    static ITEMS: Rc<VecModel<ItemRow>> = Rc::new(VecModel::default());
    static BIG: Rc<VecModel<BigRow>> = Rc::new(VecModel::default());
    /// Кадри розгортання: один таймер на сторінку; повторний запуск перезапускає його.
    static FRAMES: slint::Timer = slint::Timer::default();
    /// Перебіг сканування — лише поки воно триває і вкладку видно.
    static TICKER: slint::Timer = slint::Timer::default();
}

fn with_page<R>(f: impl FnOnce(&mut Page) -> R) -> R {
    PAGE.with(|p| f(&mut p.borrow_mut()))
}

/// «Хлібні крихти»: від кореня сканування до `dir` (ідентифікатор і назва).
fn crumbs(tree: &Tree, dir: DirId) -> Vec<(DirId, String)> {
    let mut out = Vec::new();
    let mut cur = Some(dir);
    while let Some(id) = cur {
        out.push((id, dir_title(tree, id)));
        cur = tree.parent(id);
    }
    out.reverse();
    out
}

/// Назва теки; корінь — «C:» для диска або ім'я теки сканування.
fn dir_title(tree: &Tree, dir: DirId) -> String {
    if dir != Tree::ROOT {
        return tree.name(dir).to_string();
    }
    let root = tree.path(Tree::ROOT);
    root.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| root.to_string_lossy().trim_end_matches('\\').to_string())
}

/// Сектор «Системне й недоступне» для кореня диска: зайняте на диску мінус знайдене, якщо
/// різниця більша за 1 % зайнятого (ruling 3); інакше 0.
fn unseen(total: u64, free: u64, found: u64) -> u64 {
    let used = total.saturating_sub(free);
    let missing = used.saturating_sub(found);
    if missing > used / 100 {
        missing
    } else {
        0
    }
}

/// Сектори кадру, які справді малюються: (індекс у `frame`, контур). Вужчі за проміжок дають
/// порожній контур — їх пропускаємо, а індекс зберігаємо, щоб влучання знаходило свій сектор.
fn visible(frame: &[Segment], side: f32) -> Vec<(usize, String)> {
    if side < 2.0 {
        return Vec::new();
    }
    frame
        .iter()
        .enumerate()
        .filter_map(|(i, s)| Some(sunburst::path(s, side)).filter(|p| !p.is_empty()).map(|p| (i, p)))
        .collect()
}

/// Індекс у `arcs` для сектора `segment` (−1 — його не намальовано або курсор не над сектором).
fn arc_of(shown: &[usize], segment: Option<usize>) -> i32 {
    segment.and_then(|s| shown.iter().position(|&i| i == s)).map_or(-1, |i| i as i32)
}

fn kind(item: &Item) -> &'static str {
    match item {
        Item::Dir(_) => "dir",
        Item::File { .. } => "file",
        Item::Files(_) => "files",
        Item::Rest { .. } => "rest",
        Item::Unseen(_) => "unseen",
    }
}

/// Назва сектора чи рядка; `ring` — кільце (у першому «Інше» — це «Інші файли»).
fn title(tree: &Tree, item: &Item, ring: u8) -> String {
    match item {
        Item::Dir(d) => dir_title(tree, *d),
        Item::File { name, .. } => name.clone(),
        Item::Files(_) => i18n::t("disk.files"),
        Item::Rest { .. } if ring == 1 => i18n::t("disk.rest.files"),
        Item::Rest { .. } => i18n::t("disk.rest"),
        Item::Unseen(_) => i18n::t("disk.unseen"),
    }
}

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned())
}

/// Анімувати переходи: налаштування `motion`, без нього — за рівнем комп'ютера.
fn motion_on() -> bool {
    effective_motion(state::app().settings().motion, crate::home::tier()) != Motion::Off
}

/// Показати новий стан кілець: розгорнути (якщо анімації ввімкнені й вкладку видно) або одразу
/// кінцевий кадр. Повторний виклик посеред розгортання починає його заново, без другого таймера.
fn unfold_now() {
    let animate = motion_on() && crate::ui::showing("disk");
    with_page(|p| {
        p.animation = animate.then(Instant::now);
        p.set_frame(if animate { 0.0 } else { 1.0 });
    });
    if animate {
        FRAMES.with(|t| t.start(slint::TimerMode::Repeated, FRAME, frame));
    } else {
        FRAMES.with(slint::Timer::stop);
    }
}

/// Один кадр розгортання; після останнього таймер зупиняється.
fn frame() {
    let done = with_page(|p| {
        let Some(start) = p.animation else { return true };
        let progress = (start.elapsed().as_secs_f32() / UNFOLD.as_secs_f32()).min(1.0);
        p.set_frame(sunburst::ease_out(progress));
        if progress >= 1.0 {
            p.animation = None;
        }
        progress >= 1.0
    });
    if done {
        FRAMES.with(slint::Timer::stop);
    }
    if let Some(ui) = crate::ui::window() {
        fill_arcs(&ui);
    }
}

/// Викликається при відкритті вкладки: свіжий список дисків, старий підсумок і діалог не потрібні.
pub fn open() {
    let drives = drives();
    with_page(|p| {
        p.drives = drives;
        // «Переміщую в кошик…» лишається, доки не прийде підсумок.
        if !p.recycling {
            p.status = None;
        }
        p.pending = None;
    });
}

/// Локальні диски; `OPTI_SCREENSHOT_DRIVES=<n>` — лише в режимі знімків (`--screenshot`):
/// n вигаданих дисків від C:.
fn drives() -> Vec<Drive> {
    let screenshot = std::env::args().any(|a| a == "--screenshot");
    let fake = std::env::var("OPTI_SCREENSHOT_DRIVES").ok().and_then(|v| v.parse::<u8>().ok());
    if let Some(n) = fake.filter(|_| screenshot) {
        return (0..n.min(24))
            .map(|i| {
                let total = (256 + 256 * u64::from(i)) * GB;
                Drive { letter: char::from(b'C' + i), label: String::new(), total, free: total / 3, system: i == 0 }
            })
            .collect();
    }
    metrics::fixed_drives()
}

/// Перебіг сканування оновлюється лише поки вкладку видно.
pub fn watch(on: bool) {
    let scanning = with_page(|p| p.phase == Phase::Scanning);
    if on && scanning {
        TICKER.with(|t| t.start(slint::TimerMode::Repeated, TICK, tick));
    } else {
        TICKER.with(slint::Timer::stop);
    }
}

fn tick() {
    with_page(|p| p.tick = p.tick.wrapping_add(1));
    crate::ui::refresh_disk();
}

/// Вкладку закрили (перейшли на іншу): на рівні Lite дерево не тримаємо (ruling 6).
pub fn left() {
    if crate::home::tier() == Tier::Lite {
        forget();
    }
}

/// Вікно закрито: скасувати сканування, звільнити дерево, зупинити таймери.
pub fn forget() {
    FRAMES.with(slint::Timer::stop);
    TICKER.with(slint::Timer::stop);
    with_page(|p| {
        if let Some(scan) = p.scan.take() {
            scan.cancel.store(true, Ordering::Relaxed);
        }
        p.generation += 1;
        p.phase = Phase::Idle;
        p.pending = None;
        p.status = None;
        p.drop_tree();
    });
    ARCS.with(|m| m.set_vec(Vec::new()));
    ITEMS.with(|m| m.set_vec(Vec::new()));
    BIG.with(|m| m.set_vec(Vec::new()));
    CRUMBS.with(|m| m.set_vec(Vec::new()));
}

fn start_scan() {
    let started = with_page(|p| {
        if p.phase == Phase::Scanning {
            return None;
        }
        // Старе дерево звільняємо до нового сканування: двох дерев у пам'яті не буває.
        p.drop_tree();
        p.generation += 1;
        p.phase = Phase::Scanning;
        p.tick = 0;
        p.status = None;
        let scan = Scan { cancel: Arc::new(AtomicBool::new(false)), progress: Arc::new(Progress::default()) };
        let handles = (Arc::clone(&scan.cancel), Arc::clone(&scan.progress));
        p.scan = Some(scan);
        Some((p.generation, p.drive(), handles))
    });
    let Some((generation, letter, (cancel, progress))) = started else { return };
    FRAMES.with(slint::Timer::stop);
    let root = PathBuf::from(format!("{letter}:\\"));
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let threads = crate::home::tier().scan_threads(cores);
    state::log(&format!("disk: scan {} threads={threads}", root.display()));
    let spawned = std::thread::Builder::new().name("opti-disk-scan".into()).spawn(move || {
        let at = Instant::now();
        let tree = tree::scan(&root, threads, &cancel, &progress);
        let elapsed = at.elapsed();
        let _ = slint::invoke_from_event_loop(move || scanned(generation, letter, tree, elapsed));
    });
    if spawned.is_err() {
        with_page(|p| {
            p.phase = Phase::Idle;
            p.scan = None;
        });
    }
    watch(crate::ui::showing("disk"));
    crate::ui::refresh_disk();
}

fn stop_scan() {
    with_page(|p| {
        if let Some(scan) = p.scan.take() {
            scan.cancel.store(true, Ordering::Relaxed);
        }
        if p.phase == Phase::Scanning {
            p.generation += 1;
            p.phase = Phase::Idle;
            state::log("disk: scan stopped");
        }
    });
    TICKER.with(slint::Timer::stop);
    crate::ui::refresh_disk();
}

/// Сканування скінчилось (у потоці інтерфейсу).
fn scanned(generation: u64, letter: char, tree: Option<Tree>, elapsed: Duration) {
    let current = with_page(|p| p.generation == generation);
    if !current {
        return;
    }
    TICKER.with(slint::Timer::stop);
    let Some(tree) = tree else {
        // Не скасовано (скасоване вже має інше покоління), а не прочиталось: корінь недоступний
        // чи диск зник.
        state::log(&format!("disk: scan {letter}: failed"));
        with_page(|p| {
            p.phase = Phase::Idle;
            p.scan = None;
            p.status = Some(Status::new("disk.scan.failed", Tone::Warn).with("drive", Arg::Text(format!("{letter}:"))));
        });
        crate::ui::refresh_disk();
        return;
    };
    let stats = tree.stats();
    state::log(&format!(
        "disk: scanned {letter}: in {} ms: {} dirs, {} files, {} denied, {}",
        elapsed.as_millis(),
        stats.dirs,
        stats.files,
        stats.denied,
        tree.size(Tree::ROOT)
    ));
    // Свіжий список дисків: зайняте місце змінилось, поки йшло сканування.
    let all = drives();
    let drive = all.iter().find(|d| d.letter == letter);
    let unseen_bytes = drive.map_or(0, |d| unseen(d.total, d.free, tree.size(Tree::ROOT)));
    with_page(|p| {
        p.drives = all;
        p.unseen = unseen_bytes;
        p.tree = Some(tree);
        p.phase = Phase::Done;
        p.scan = None;
        p.enter_dir(Tree::ROOT);
    });
    unfold_now();
    crate::ui::refresh_disk();
}

/// Перейти в теку з розгортанням.
fn open_dir(dir: DirId) {
    let changed = with_page(|p| {
        if p.tree.is_none() {
            return false;
        }
        p.enter_dir(dir);
        true
    });
    if changed {
        unfold_now();
        crate::ui::refresh_disk();
    }
}

fn select(index: i32) {
    with_page(|p| p.selected = index);
    crate::ui::refresh_disk();
}

/// Подвійний клік по рядку списку чи його стрілка: тека — заглибитись, інше — вибрати.
fn open_item(index: i32) {
    let dir = with_page(|p| match p.first.get(usize::try_from(index).ok()?) {
        Some((Item::Dir(d), _)) => Some(*d),
        _ => None,
    });
    match dir {
        Some(d) => open_dir(d),
        None => select(index),
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Click {
    Up(DirId),
    Open(DirId),
    Select(i32),
    Nothing,
}

/// Клік по сектору: тека — увійти; інше в першому кільці — вибрати рядок списку. «Файли» й «Інше»
/// глибших кілець не мають свого рядка, а вибір їхнього предка в першому кільці лише збиває з пантелику.
fn click_of(segment: &Segment) -> Click {
    match segment {
        Segment { item: Item::Dir(d), .. } => Click::Open(*d),
        Segment { ring: 1, first, .. } => Click::Select(*first as i32),
        _ => Click::Nothing,
    }
}

fn chart_click(x: f32, y: f32) {
    let click = with_page(|p| {
        let Some(tree) = &p.tree else { return Click::Nothing };
        if sunburst::is_center(p.side, x, y) {
            return tree.parent(p.dir).map_or(Click::Nothing, Click::Up);
        }
        sunburst::hit(&p.frame, p.side, x, y).map_or(Click::Nothing, |i| click_of(&p.frame[i]))
    });
    match click {
        Click::Up(d) | Click::Open(d) => open_dir(d),
        Click::Select(i) => select(i),
        Click::Nothing => {}
    }
}

/// Курсор над кільцями: сектор під ним і текст підказки (лише коли сектор змінився).
fn chart_move(ui: &MainWindow, x: f32, y: f32) {
    let changed = with_page(|p| {
        let segment = sunburst::hit(&p.frame, p.side, x, y);
        if segment == p.hover_segment {
            return None;
        }
        p.hover_segment = segment;
        p.hover = arc_of(&p.shown, segment);
        // Підказка — за сектором, навіть якщо в цьому кадрі він ще не намальований: з'явиться
        // наступним кадром уже з правильним текстом.
        let tip = p.tree.as_ref().zip(segment).map(|(tree, i)| {
            let s = &p.frame[i];
            (title(tree, &s.item, s.ring), bytes(s.size))
        });
        Some((p.hover, tip))
    });
    let Some((hover, tip)) = changed else { return };
    let g = ui.global::<Disk>();
    if let Some((title, size)) = tip {
        g.set_hover_title(title.into());
        g.set_hover_size(size.into());
    }
    g.set_hover(hover);
}

fn chart_resized(side: f32) {
    let changed = with_page(|p| {
        if (p.side - side).abs() < 0.5 {
            return false;
        }
        p.side = side;
        p.hover_segment = None;
        // Розмір вікна змінюється без анімації: поточний кадр у новому розмірі.
        let t = p.t;
        p.set_frame(t);
        true
    });
    if changed {
        if let Some(ui) = crate::ui::window() {
            fill_arcs(&ui);
        }
    }
}

fn reveal(source: &str, index: i32) {
    if let Some((path, _, _)) = with_page(|p| p.target(source, index)) {
        system::reveal(&path.to_string_lossy());
    }
}

fn ask_recycle(source: &str, index: i32) {
    let target = with_page(|p| if p.recycling { None } else { p.target(source, index) });
    let Some((path, size, title)) = target else { return };
    if !Protected::from_env().can_recycle(&path) {
        return;
    }
    with_page(|p| {
        // Теки — це вузли дерева; файли в ньому вузлів не мають.
        let folder = p.tree.as_ref().is_some_and(|t| t.find(&path).is_some());
        p.pending = Some(Pending { path, size, title, folder });
    });
    crate::ui::refresh_disk();
}

fn confirm_recycle() {
    let Some(pending) = with_page(|p| p.pending.take()) else { return };
    // Ще раз: системне не чіпаємо, хоч би що було в діалозі.
    let allowed = Protected::from_env().can_recycle(&pending.path);
    if !allowed {
        state::log(&format!("disk: recycle refused {}", pending.path.display()));
    }
    let generation = with_page(|p| {
        if !allowed {
            p.status = Some(Status::new("disk.recycle.refused", Tone::Warn));
            return None;
        }
        if p.recycling {
            return None;
        }
        p.recycling = true;
        p.status = Some(Status::new("disk.recycling", Tone::Busy));
        Some(p.generation)
    });
    crate::ui::refresh_disk();
    let Some(generation) = generation else { return };
    // Власник запитань Windows («Видалити назавжди?») — наше вікно; дізнаємось у потоці інтерфейсу.
    let owner = info::own_foreground_window();
    std::thread::spawn(move || {
        let result = info::to_recycle_bin(&pending.path, owner);
        let _ = slint::invoke_from_event_loop(move || recycled(generation, &pending, result));
    });
}

/// Ключ підсумку й тон: `gone` — шлях справді зник; `folder` — переміщували теку.
fn recycle_status(result: Recycled, gone: bool, folder: bool) -> (&'static str, Tone) {
    match result {
        Recycled::Done if gone => ("disk.recycled", Tone::Ok),
        // Не відновити з Кошика — тож не «зелене», а попередження.
        Recycled::Deleted if gone => ("disk.deleted", Tone::Warn),
        Recycled::Cancelled => ("disk.recycle.cancelled", Tone::Warn),
        _ if folder => ("disk.recycle.failed.folder", Tone::Warn),
        _ => ("disk.recycle.failed", Tone::Warn),
    }
}

/// Підсумок переміщення в Кошик (у потоці інтерфейсу): дерево змінюється лише після успіху
/// (зокрема, коли Windows видалила назавжди — місця так само поменшало).
fn recycled(generation: u64, pending: &Pending, result: Recycled) {
    let gone = matches!(result, Recycled::Done | Recycled::Deleted) && pending.path.symlink_metadata().is_err();
    state::log(&format!("disk: recycle {} {} -> {result:?}", pending.path.display(), pending.size));
    if gone {
        state::log(&format!("disk: recycled {} {}", pending.path.display(), pending.size));
    }
    let (key, tone) = recycle_status(result, gone, pending.folder);
    let status = Some(Status::new(key, tone).with("size", Arg::Bytes(pending.size)));
    // Зайняте місце на дисках змінилось (Кошик теж на диску, а видалене назавжди — звільнило місце).
    let all = drives();
    let rebuilt = with_page(|p| {
        p.status = status;
        p.recycling = false;
        p.drives = all;
        if !gone || p.generation != generation {
            return false;
        }
        let Some(tree) = p.tree.as_mut() else { return false };
        tree.remove(&pending.path, pending.size);
        // Поточна тека могла зникнути разом із прибраним — тоді в корінь.
        let dir = if tree.find(&tree.path(p.dir)).is_some() { p.dir } else { Tree::ROOT };
        p.enter_dir(dir);
        let t = p.t;
        p.set_frame(t);
        true
    });
    if rebuilt {
        crate::home::mark_stale();
    }
    crate::ui::refresh_disk();
}

pub fn connect(ui: &MainWindow) {
    let g = ui.global::<Disk>();
    g.on_pick_drive(|letter| {
        let Some(letter) = letter.chars().next() else { return };
        let changed = with_page(|p| {
            if p.phase == Phase::Scanning || p.drive() == letter {
                return false;
            }
            p.drive = Some(letter);
            p.phase = Phase::Idle;
            p.status = None;
            p.drop_tree();
            true
        });
        if changed {
            FRAMES.with(slint::Timer::stop);
            crate::ui::refresh_disk();
        }
    });
    g.on_scan(start_scan);
    g.on_stop(stop_scan);
    g.on_set_view(|view| {
        with_page(|p| p.view = if view == "big" { "big" } else { "rings" });
        crate::ui::refresh_disk();
    });
    g.on_open_crumb(|id| {
        if let Ok(id) = DirId::try_from(id) {
            open_dir(id);
        }
    });
    g.on_chart_resized(chart_resized);
    let weak = ui.as_weak();
    g.on_chart_move(move |x, y| {
        if let Some(ui) = weak.upgrade() {
            chart_move(&ui, x, y);
        }
    });
    g.on_chart_click(chart_click);
    g.on_select_item(select);
    g.on_open_item(open_item);
    g.on_reveal(|source, index| reveal(&source, index));
    g.on_ask_recycle(|source, index| ask_recycle(&source, index));
    g.on_confirm_recycle(confirm_recycle);
    g.on_cancel_recycle(|| {
        with_page(|p| p.pending = None);
        crate::ui::refresh_disk();
    });
}

/// Чип диска: літера й «зайнято з усього»; диска немає в списку — лише літера.
fn chip(drive: Option<&Drive>, letter: char) -> DriveChip {
    DriveChip {
        letter: letter.to_string().into(),
        title: format!("{letter}:").into(),
        sub: drive
            .map(|d| i18n::tv("disk.drive.sub", &[("used", &bytes(d.used())), ("total", &bytes(d.total))]))
            .unwrap_or_default()
            .into(),
    }
}

/// Лише кільця й підсвітка — швидко, для кадрів розгортання й зміни розміру.
fn fill_arcs(ui: &MainWindow) {
    let g = ui.global::<Disk>();
    let (arcs, hover) = with_page(|p| (p.arcs.clone(), p.hover));
    ARCS.with(|m| bind(m, arcs, || g.get_arcs(), |v| g.set_arcs(v)));
    g.set_hover(hover);
}

pub fn fill(ui: &MainWindow) {
    let g = ui.global::<Disk>();
    let guard = Protected::from_env();
    with_page(|p| {
        let letter = p.drive();
        if p.drives.is_empty() {
            p.drives = drives();
        }
        let drives: Vec<DriveChip> = p.drives.iter().map(|d| chip(Some(d), d.letter)).collect();
        DRIVES.with(|m| bind(m, drives, || g.get_drives(), |v| g.set_drives(v)));
        g.set_drive(letter.to_string().into());
        g.set_state(
            match p.phase {
                Phase::Idle => "idle",
                Phase::Scanning => "scanning",
                Phase::Done => "done",
            }
            .into(),
        );
        g.set_empty(i18n::tv("disk.empty", &[("drive", &format!("{letter}:"))]).into());
        let (files, done) = p
            .scan
            .as_ref()
            .map_or((0, 0), |s| (s.progress.files.load(Ordering::Relaxed), s.progress.bytes.load(Ordering::Relaxed)));
        g.set_progress(i18n::tv("disk.progress", &[("files", &count(files)), ("size", &bytes(done))]).into());
        g.set_tick(p.tick);
        g.set_view(p.view.into());
        let tone = p.status.as_ref().map(|s| s.tone);
        g.set_status(p.status.as_ref().map(Status::text).unwrap_or_default().into());
        g.set_status_ok(tone == Some(Tone::Ok));
        g.set_status_busy(tone == Some(Tone::Busy));
        g.set_recycling(p.recycling);
        // На рівні Lite вихід із вкладки скасовує сканування (ruling 6) — так і пишемо.
        let lite = crate::home::tier() == Tier::Lite;
        g.set_scan_note(i18n::t(if lite { "disk.scanning.note.lite" } else { "disk.scanning.note" }).into());
        g.set_current(chip(p.drives.iter().find(|d| d.letter == letter), letter));
        match &p.pending {
            Some(pending) => {
                g.set_confirm_title(i18n::t("disk.confirm.title").into());
                g.set_confirm_text(
                    i18n::tv("disk.confirm.text", &[("name", &pending.title), ("size", &bytes(pending.size))]).into(),
                );
            }
            None => {
                g.set_confirm_title("".into());
                g.set_confirm_text("".into());
            }
        }

        let tree = p.tree.as_ref();
        let crumbs: Vec<Crumb> = tree
            .map(|t| crumbs(t, p.dir))
            .unwrap_or_default()
            .into_iter()
            .map(|(id, title)| Crumb { id: id as i32, title: title.into() })
            .collect();
        CRUMBS.with(|m| bind(m, crumbs, || g.get_crumbs(), |v| g.set_crumbs(v)));
        g.set_center_title(tree.map(|t| dir_title(t, p.dir)).unwrap_or_default().into());
        g.set_center_size(tree.map(|t| bytes(t.size(p.dir))).unwrap_or_default().into());
        g.set_summary(
            tree.map(|t| {
                let s = t.stats();
                i18n::tv(
                    "disk.summary",
                    &[("dirs", &count(s.dirs)), ("files", &count(s.files)), ("denied", &count(s.denied))],
                )
            })
            .unwrap_or_default()
            .into(),
        );

        let total: u64 = p.first.iter().map(|i| i.1).sum::<u64>().max(1);
        let items: Vec<ItemRow> = match tree {
            Some(t) => p
                .first
                .iter()
                .enumerate()
                .map(|(i, (item, size))| {
                    let protected = p.item_path(i as i32).is_some_and(|(path, _, _)| !guard.can_recycle(&path));
                    ItemRow {
                        index: i as i32,
                        title: title(t, item, 1).into(),
                        size: bytes(*size).into(),
                        share: (*size as f64 / total as f64) as f32,
                        kind: kind(item).into(),
                        protected,
                    }
                })
                .collect(),
            None => Vec::new(),
        };
        ITEMS.with(|m| bind(m, items, || g.get_items(), |v| g.set_items(v)));
        g.set_selected(p.selected);

        let top = tree.map(Tree::top_files).unwrap_or_default();
        let largest = top.first().map_or(1, |f| f.0.max(1));
        let note = i18n::t("disk.protected");
        let big: Vec<BigRow> = top
            .iter()
            .enumerate()
            .map(|(i, (size, path))| {
                let protected = !guard.can_recycle(path);
                let folder = path.parent().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
                BigRow {
                    index: i as i32,
                    title: file_name(path).into(),
                    sub: if protected { format!("{note} · {folder}") } else { folder }.into(),
                    size: bytes(*size).into(),
                    share: (*size as f64 / largest as f64) as f32,
                    protected,
                }
            })
            .collect();
        BIG.with(|m| bind(m, big, || g.get_big(), |v| g.set_big(v)));
    });
    fill_arcs(ui);
}

/// Для знімків (`OPTI_SCREENSHOT_DISK=<тека>`): синхронно просканувати теку (не диск) і показати
/// кільця одразу кінцевим кадром. `OPTI_SCREENSHOT_DISK_VIEW=big` — список найбільших файлів;
/// `OPTI_SCREENSHOT_DISK_SELECT=<n>` — вибраний рядок; `OPTI_SCREENSHOT_DISK_ASK=1` — ще й діалог
/// «Перемістити в кошик?» для нього (нічого не переміщує).
pub fn screenshot_scan(folder: &Path) {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let threads = crate::home::tier().scan_threads(cores);
    let Some(tree) = tree::scan(folder, threads, &AtomicBool::new(false), &Progress::default()) else { return };
    let select = std::env::var("OPTI_SCREENSHOT_DISK_SELECT").ok().and_then(|v| v.parse::<i32>().ok());
    let big = std::env::var("OPTI_SCREENSHOT_DISK_VIEW").is_ok_and(|v| v == "big");
    with_page(|p| {
        p.drop_tree();
        p.tree = Some(tree);
        p.phase = Phase::Done;
        p.view = if big { "big" } else { "rings" };
        p.enter_dir(Tree::ROOT);
        p.set_frame(1.0);
        p.selected = select.unwrap_or(-1);
    });
    if let (Some(index), true) = (select, std::env::var("OPTI_SCREENSHOT_DISK_ASK").is_ok_and(|v| v == "1")) {
        ask_recycle(if big { "big" } else { "rings" }, index);
    }
    crate::ui::refresh_disk();
}

#[cfg(test)]
mod tests {
    use super::*;
    use opti_core::disk::sunburst::Item;
    use opti_core::disk::tree::{scan, Progress};
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::AtomicBool;

    /// Тимчасова тека тесту; прибирається за будь-якого результату.
    struct Tmp(PathBuf);

    impl Tmp {
        fn new(name: &str) -> Tmp {
            let dir = std::env::temp_dir().join(format!("opti-diskpage-test-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).expect("тека");
            Tmp(dir)
        }
    }

    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn crumbs_go_from_the_root() {
        let tmp = Tmp::new("crumbs");
        fs::create_dir_all(tmp.0.join("a").join("b")).expect("теки");
        fs::write(tmp.0.join("a").join("b").join("f"), b"xyz").expect("файл");
        let tree = scan(&tmp.0, 1, &AtomicBool::new(false), &Progress::default()).expect("дерево");
        let b = tree.find(&tmp.0.join("a").join("b")).expect("b");
        let a = tree.find(&tmp.0.join("a")).expect("a");
        let path: Vec<(DirId, String)> = crumbs(&tree, b);
        assert_eq!(path.len(), 3);
        assert_eq!(path[0].0, Tree::ROOT);
        assert_eq!(path[1], (a, "a".to_string()));
        assert_eq!(path[2], (b, "b".to_string()));
        assert_eq!(crumbs(&tree, Tree::ROOT).len(), 1);
    }

    #[test]
    fn unseen_only_above_one_percent() {
        // Зайнято 1000, знайдено 900 — бракує 10 %.
        assert_eq!(unseen(2000, 1000, 900), 100);
        // Бракує 0,5 % — не показуємо.
        assert_eq!(unseen(2000, 1000, 995), 0);
        // Знайдено більше, ніж зайнято (файли з'явились під час сканування).
        assert_eq!(unseen(2000, 1000, 1200), 0);
    }

    fn seg(start: f32, sweep: f32) -> Segment {
        Segment { ring: 1, start, sweep, item: Item::Unseen(1), size: 1, first: 0 }
    }

    #[test]
    fn hover_follows_its_segment_across_frames() {
        let mut p = Page::new();
        p.side = 300.0;
        p.segments = vec![seg(0.0, 2.0), seg(2.0, 100.0), seg(102.0, 200.0)];
        p.hover_segment = Some(2);
        p.set_frame(1.0);
        assert_eq!(p.hover, 2);
        // Перший сектор ще вужчий за проміжок і не малюється: третій — другий в `arcs`.
        p.set_frame(0.25);
        assert_eq!(p.shown, [1, 2]);
        assert_eq!(p.hover, 1);
        p.set_frame(0.0);
        assert_eq!(p.hover, -1);
    }

    #[test]
    fn deeper_files_and_rest_sectors_do_not_change_the_selection() {
        let at = |ring: u8, item: Item| Segment { ring, start: 0.0, sweep: 10.0, item, size: 1, first: 3 };
        assert_eq!(click_of(&at(1, Item::Dir(5))), Click::Open(5));
        assert_eq!(click_of(&at(2, Item::Dir(6))), Click::Open(6));
        assert_eq!(click_of(&at(3, Item::Dir(7))), Click::Open(7));
        assert_eq!(click_of(&at(1, Item::File { name: "x".into(), size: 1 })), Click::Select(3));
        assert_eq!(click_of(&at(1, Item::Unseen(1))), Click::Select(3));
        assert_eq!(click_of(&at(2, Item::Files(5))), Click::Nothing);
        assert_eq!(click_of(&at(3, Item::Files(6))), Click::Nothing);
        assert_eq!(click_of(&at(1, Item::Rest { size: 1, count: 2 })), Click::Select(3));
        assert_eq!(click_of(&at(2, Item::Rest { size: 1, count: 2 })), Click::Nothing);
        assert_eq!(click_of(&at(3, Item::Rest { size: 1, count: 2 })), Click::Nothing);
    }

    #[test]
    fn recycle_status_tells_every_outcome_apart() {
        let key = |result, gone, folder| recycle_status(result, gone, folder).0;
        assert_eq!(key(Recycled::Done, true, false), "disk.recycled");
        assert_eq!(key(Recycled::Done, true, true), "disk.recycled");
        assert_eq!(key(Recycled::Deleted, true, false), "disk.deleted");
        assert_eq!(key(Recycled::Cancelled, false, true), "disk.recycle.cancelled");
        assert_eq!(key(Recycled::Failed, false, false), "disk.recycle.failed");
        assert_eq!(key(Recycled::Failed, false, true), "disk.recycle.failed.folder");
        // «Готово», а шлях на місці — не віримо: невдача.
        assert_eq!(key(Recycled::Done, false, true), "disk.recycle.failed.folder");
        assert_eq!(key(Recycled::Deleted, false, false), "disk.recycle.failed");
        assert!(recycle_status(Recycled::Done, true, false).1 == Tone::Ok);
        assert!(recycle_status(Recycled::Deleted, true, false).1 == Tone::Warn);
        for (k, _) in [recycle_status(Recycled::Deleted, true, false), recycle_status(Recycled::Failed, false, true)] {
            assert_ne!(i18n::t(k), k, "{k} є в словнику");
        }
    }

    #[test]
    fn narrow_sectors_are_skipped_but_indices_kept() {
        let frame = vec![seg(0.0, 90.0), seg(90.0, 0.3), seg(90.3, 200.0)];
        let shown = visible(&frame, 300.0);
        assert_eq!(shown.iter().map(|s| s.0).collect::<Vec<_>>(), [0, 2]);
        assert!(shown.iter().all(|s| s.1.starts_with('M')));
        let indices: Vec<usize> = shown.iter().map(|s| s.0).collect();
        assert_eq!(arc_of(&indices, Some(2)), 1);
        assert_eq!(arc_of(&indices, Some(1)), -1);
        assert_eq!(arc_of(&indices, None), -1);
    }
}
