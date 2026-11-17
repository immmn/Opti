//! Дерево тек: сканування диска в плоский масив вузлів.
//!
//! Зберігаємо лише теки (~40 байт на теку), імена — в одному спільному рядку; файли не
//! пам'ятаємо, крім сотні найбільших. Розмір — логічний (`len()` файлу). Посилання й точки
//! з'єднання не обходимо: інакше `Application Data` дав би подвійний розмір чи нескінченний цикл.

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;

pub type DirId = u32;

/// Скільки найбільших файлів пам'ятає дерево.
const TOP_LIMIT: usize = 100;
/// Немає такої теки (кінець списку, відсутній батько).
const NONE: u32 = u32::MAX;

/// Хід сканування: скільки файлів і байтів уже пораховано.
#[derive(Debug, Default)]
pub struct Progress {
    pub files: AtomicU64,
    pub bytes: AtomicU64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stats {
    pub files: u64,
    pub dirs: u64,
    /// Теки, вміст яких не вдалося прочитати.
    pub denied: u64,
}

#[derive(Debug, Clone, Copy)]
struct Node {
    /// Зсув імені у спільному рядку.
    name: u32,
    name_len: u32,
    parent: u32,
    first_child: u32,
    next_sibling: u32,
    /// Усе під текою (разом із нею самою).
    size: u64,
    /// Лише файли прямо в теці.
    files_size: u64,
}

impl Node {
    fn new(name: u32, name_len: u32, parent: u32) -> Node {
        Node { name, name_len, parent, first_child: NONE, next_sibling: NONE, size: 0, files_size: 0 }
    }
}

pub struct Tree {
    root: PathBuf,
    nodes: Vec<Node>,
    names: String,
    top: Vec<(u64, PathBuf)>,
    stats: Stats,
    /// Шляхи (малими літерами), уже прибрані через `remove`: повторне видалення нічого не міняє.
    removed: Vec<PathBuf>,
}

impl Tree {
    pub const ROOT: DirId = 0;

    fn node(&self, id: DirId) -> &Node {
        &self.nodes[id as usize]
    }

    /// Повний шлях теки; корінь — це корінь сканування.
    pub fn path(&self, id: DirId) -> PathBuf {
        let mut parts = Vec::new();
        let mut cur = id;
        while cur != Self::ROOT {
            parts.push(self.name(cur));
            cur = self.node(cur).parent;
        }
        let mut path = self.root.clone();
        path.extend(parts.iter().rev());
        path
    }

    /// Ім'я теки; корінь — як у корені сканування («C:\»).
    pub fn name(&self, id: DirId) -> &str {
        let n = self.node(id);
        &self.names[n.name as usize..(n.name + n.name_len) as usize]
    }

    pub fn size(&self, id: DirId) -> u64 {
        self.node(id).size
    }

    pub fn files_size(&self, id: DirId) -> u64 {
        self.node(id).files_size
    }

    pub fn parent(&self, id: DirId) -> Option<DirId> {
        Some(self.node(id).parent).filter(|&p| p != NONE)
    }

    /// Наявні підтеки, від більших (за рівних розмірів — за ім'ям).
    pub fn children(&self, id: DirId) -> Vec<DirId> {
        let mut out = Vec::new();
        let mut cur = self.node(id).first_child;
        while cur != NONE {
            out.push(cur);
            cur = self.node(cur).next_sibling;
        }
        out.sort_by(|&a, &b| self.size(b).cmp(&self.size(a)).then_with(|| self.name(a).cmp(self.name(b))));
        out
    }

    /// Тека за шляхом, без урахування регістру.
    pub fn find(&self, path: &Path) -> Option<DirId> {
        let lower = |p: &Path| -> Vec<String> {
            p.components().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect()
        };
        let root = lower(&self.root);
        let want = lower(path);
        if want.len() < root.len() || want[..root.len()] != root[..] {
            return None;
        }
        let mut cur = Self::ROOT;
        for part in &want[root.len()..] {
            let mut child = self.node(cur).first_child;
            loop {
                if child == NONE {
                    return None;
                }
                if self.name(child).to_lowercase() == *part {
                    break;
                }
                child = self.node(child).next_sibling;
            }
            cur = child;
        }
        Some(cur)
    }

    /// До 100 найбільших файлів, від більших.
    pub fn top_files(&self) -> &[(u64, PathBuf)] {
        &self.top
    }

    pub fn stats(&self) -> Stats {
        self.stats
    }

    /// Об'єкт переміщено в Кошик: тека — зникає разом із вмістом, файл — з top_files і files_size
    /// батька; `size` віднімається від усіх предків. Невідомий шлях — нічого не змінює.
    pub fn remove(&mut self, path: &Path, size: u64) {
        let lower = PathBuf::from(path.to_string_lossy().to_lowercase());
        // Повторний виклик для вже прибраного (чи вкладеного в прибране) — нічого не змінює.
        if self.removed.iter().any(|gone| lower.starts_with(gone)) {
            return;
        }
        if let Some(id) = self.find(path) {
            if id == Self::ROOT {
                return;
            }
            self.unlink(id);
            self.subtract_from(self.node(id).parent, size);
            self.top.retain(|(_, p)| !PathBuf::from(p.to_string_lossy().to_lowercase()).starts_with(&lower));
            self.removed.push(lower);
            return;
        }
        let Some(parent) = path.parent().and_then(|p| self.find(p)) else {
            return;
        };
        // Файл міг вирости після сканування: віднімаємо не більше, ніж за ним пораховано в теці.
        let size = size.min(self.node(parent).files_size);
        self.top.retain(|(_, p)| p.to_string_lossy().to_lowercase() != lower.to_string_lossy());
        self.nodes[parent as usize].files_size -= size;
        self.subtract_from(parent, size);
        self.removed.push(lower);
    }

    /// Відчіплює теку від списку підтек батька.
    fn unlink(&mut self, id: DirId) {
        let parent = self.node(id).parent as usize;
        let next = self.node(id).next_sibling;
        if self.nodes[parent].first_child == id {
            self.nodes[parent].first_child = next;
            return;
        }
        let mut cur = self.nodes[parent].first_child;
        while cur != NONE {
            if self.nodes[cur as usize].next_sibling == id {
                self.nodes[cur as usize].next_sibling = next;
                return;
            }
            cur = self.nodes[cur as usize].next_sibling;
        }
    }

    /// Віднімає `size` від теки й усіх її предків.
    fn subtract_from(&mut self, mut id: u32, size: u64) {
        while id != NONE {
            let node = &mut self.nodes[id as usize];
            node.size = node.size.saturating_sub(size);
            id = node.parent;
        }
    }
}

/// Сотня найбільших файлів: мін-купа за (розмір, зворотний шлях) — результат не залежить від порядку.
#[derive(Default)]
struct Top(BinaryHeap<Reverse<(u64, Reverse<PathBuf>)>>);

impl Top {
    fn offer(&mut self, size: u64, path: impl FnOnce() -> PathBuf) {
        if self.0.len() >= TOP_LIMIT && self.0.peek().is_some_and(|Reverse((min, _))| size < *min) {
            return;
        }
        self.0.push(Reverse((size, Reverse(path()))));
        if self.0.len() > TOP_LIMIT {
            self.0.pop();
        }
    }

    fn merge(&mut self, other: Top) {
        for Reverse((size, Reverse(path))) in other.0 {
            self.offer(size, || path);
        }
    }

    fn into_sorted(self) -> Vec<(u64, PathBuf)> {
        let mut out: Vec<_> = self.0.into_iter().map(|Reverse((size, Reverse(path)))| (size, path)).collect();
        out.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        out
    }
}

/// Лічильники одного потоку.
#[derive(Default)]
struct Counts {
    files: u64,
    denied: u64,
}

/// Піддерево однієї одиниці роботи; вузол 0 — її корінь.
struct Part {
    nodes: Vec<Node>,
    names: String,
}

/// Чи це посилання або точка з'єднання (reparse point): за ними не йдемо.
fn is_link(entry: &fs::DirEntry, meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const REPARSE_POINT: u32 = 0x400;
        let _ = entry;
        meta.file_attributes() & REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        let _ = meta;
        entry.file_type().is_ok_and(|t| t.is_symlink())
    }
}

/// Читає одну теку: повертає суму файлів прямо в ній і її підтеки (ім'я, шлях).
/// `None` — теку не вдалося прочитати.
fn list_dir(
    dir: &Path,
    top: &mut Top,
    counts: &mut Counts,
    progress: &Progress,
) -> Option<(u64, Vec<(String, PathBuf)>)> {
    let entries = fs::read_dir(dir).ok()?;
    let mut files_size = 0u64;
    let mut files = 0u64;
    let mut subdirs = Vec::new();
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        // Посилання й точки з'єднання не обходимо і не рахуємо.
        if is_link(&entry, &meta) {
            continue;
        }
        if meta.is_dir() {
            subdirs.push((entry.file_name().to_string_lossy().into_owned(), entry.path()));
        } else {
            let len = meta.len();
            files_size += len;
            files += 1;
            top.offer(len, || entry.path());
        }
    }
    counts.files += files;
    progress.files.fetch_add(files, Ordering::Relaxed);
    progress.bytes.fetch_add(files_size, Ordering::Relaxed);
    Some((files_size, subdirs))
}

fn push_node(nodes: &mut Vec<Node>, names: &mut String, name: &str, parent: u32) -> u32 {
    let id = nodes.len() as u32;
    nodes.push(Node::new(names.len() as u32, name.len() as u32, parent));
    names.push_str(name);
    id
}

/// Обходить одну одиницю роботи в поточному потоці; `None` — скасовано.
fn scan_unit(
    name: &str,
    path: &Path,
    parent: u32,
    cancel: &AtomicBool,
    top: &mut Top,
    counts: &mut Counts,
    progress: &Progress,
) -> Option<Part> {
    let mut part = Part { nodes: Vec::new(), names: String::new() };
    push_node(&mut part.nodes, &mut part.names, name, parent);
    let mut stack = vec![(0u32, path.to_path_buf())];
    while let Some((id, dir)) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        match list_dir(&dir, top, counts, progress) {
            Some((files_size, subdirs)) => {
                part.nodes[id as usize].files_size = files_size;
                for (child, child_path) in subdirs {
                    let cid = push_node(&mut part.nodes, &mut part.names, &child, id);
                    stack.push((cid, child_path));
                }
            }
            None => counts.denied += 1,
        }
    }
    Some(part)
}

/// Скануємо `root`. `None` — скасовано. `threads` ≥ 1.
///
/// Корінь і його діти читаються тут, а теки другого рівня роздаються потокам зі спільної черги;
/// кожну таку обходить один потік. Частини зливаються в порядку черги, тому дерево не залежить
/// від кількості потоків.
pub fn scan(root: &Path, threads: usize, cancel: &AtomicBool, progress: &Progress) -> Option<Tree> {
    let mut nodes = Vec::new();
    let mut names = String::new();
    let mut top = Top::default();
    let mut counts = Counts::default();
    let root_name = root.to_string_lossy().into_owned();
    push_node(&mut nodes, &mut names, &root_name, NONE);

    let mut units: Vec<(String, PathBuf, u32)> = Vec::new();
    if cancel.load(Ordering::Relaxed) {
        return None;
    }
    match list_dir(root, &mut top, &mut counts, progress) {
        Some((files_size, subdirs)) => {
            nodes[0].files_size = files_size;
            for (name, path) in subdirs {
                if cancel.load(Ordering::Relaxed) {
                    return None;
                }
                let id = push_node(&mut nodes, &mut names, &name, 0);
                match list_dir(&path, &mut top, &mut counts, progress) {
                    Some((files_size, subdirs)) => {
                        nodes[id as usize].files_size = files_size;
                        units.extend(subdirs.into_iter().map(|(n, p)| (n, p, id)));
                    }
                    None => counts.denied += 1,
                }
            }
        }
        None => counts.denied += 1,
    }

    let next = AtomicUsize::new(0);
    let done: Mutex<Vec<(usize, Part)>> = Mutex::new(Vec::new());
    let totals: Mutex<(Top, Counts)> = Mutex::new((Top::default(), Counts::default()));
    std::thread::scope(|scope| {
        for _ in 0..threads.max(1) {
            scope.spawn(|| {
                let mut top = Top::default();
                let mut counts = Counts::default();
                let mut mine = Vec::new();
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some((name, path, parent)) = units.get(i) else { break };
                    match scan_unit(name, path, *parent, cancel, &mut top, &mut counts, progress) {
                        Some(part) => mine.push((i, part)),
                        None => break,
                    }
                }
                done.lock().expect("done").extend(mine);
                let mut all = totals.lock().expect("totals");
                all.0.merge(top);
                all.1.files += counts.files;
                all.1.denied += counts.denied;
            });
        }
    });
    if cancel.load(Ordering::Relaxed) {
        return None;
    }

    let (worker_top, worker_counts) = totals.into_inner().expect("totals");
    top.merge(worker_top);
    counts.files += worker_counts.files;
    counts.denied += worker_counts.denied;

    // Частини приєднуються за порядком черги; батьки завжди мають менший номер за дітей.
    let mut parts = done.into_inner().expect("done");
    parts.sort_by_key(|(i, _)| *i);
    for (_, part) in parts {
        let base = nodes.len() as u32;
        let name_base = names.len() as u32;
        for (k, mut node) in part.nodes.into_iter().enumerate() {
            node.name += name_base;
            if k > 0 {
                node.parent += base;
            }
            nodes.push(node);
        }
        names.push_str(&part.names);
    }

    // Розміри: кожна тека — свої файли плюс підтеки. Батьки йдуть перед дітьми, тож ідемо з кінця.
    for node in &mut nodes {
        node.size = node.files_size;
    }
    for i in (1..nodes.len()).rev() {
        let (size, parent) = (nodes[i].size, nodes[i].parent as usize);
        nodes[parent].size += size;
    }
    // Списки підтек; ідемо з кінця, щоб діти лишились у порядку створення.
    for i in (1..nodes.len()).rev() {
        let parent = nodes[i].parent as usize;
        nodes[i].next_sibling = nodes[parent].first_child;
        nodes[parent].first_child = i as u32;
    }

    let dirs = nodes.len() as u64 - 1;
    Some(Tree {
        root: root.to_path_buf(),
        nodes,
        names,
        top: top.into_sorted(),
        stats: Stats { files: counts.files, dirs, denied: counts.denied },
        removed: Vec::new(),
    })
}

/// Найбільші `limit` файлів прямо в теці (не в підтеках), від більших; читається зараз.
pub fn largest_files(dir: &Path, limit: usize) -> Vec<(String, u64)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<(String, u64)> = entries
        .flatten()
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            (!meta.is_dir() && !is_link(&e, &meta)).then(|| (e.file_name().to_string_lossy().into_owned(), meta.len()))
        })
        .collect();
    files.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    files.truncate(limit);
    files
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::AtomicBool;

    /// Тимчасова тека тесту; прибирається за будь-якого результату.
    struct Tmp(PathBuf);

    impl Tmp {
        fn new(name: &str) -> Tmp {
            let dir = std::env::temp_dir().join(format!("opti-disk-test-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).expect("тека");
            Tmp(dir)
        }
        fn file(&self, rel: &str, size: usize) {
            let path = self.0.join(rel);
            fs::create_dir_all(path.parent().expect("батько")).expect("тека");
            fs::write(path, vec![0u8; size]).expect("файл");
        }
    }

    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn scan_with(root: &Path, threads: usize) -> Tree {
        scan(root, threads, &AtomicBool::new(false), &Progress::default()).expect("дерево")
    }

    fn sample(name: &str) -> Tmp {
        let tmp = Tmp::new(name);
        tmp.file("a/x", 100);
        tmp.file("a/b/y", 50);
        tmp.file("z", 10);
        tmp
    }

    #[test]
    fn sizes_add_up_through_the_tree() {
        let tmp = sample("sizes");
        let tree = scan_with(&tmp.0, 2);
        let a = tree.find(&tmp.0.join("a")).expect("a");
        assert_eq!(tree.size(Tree::ROOT), 160);
        assert_eq!(tree.size(a), 150);
        assert_eq!(tree.files_size(a), 100);
        assert_eq!(tree.stats(), Stats { files: 3, dirs: 2, denied: 0 });
        assert_eq!(tree.parent(a), Some(Tree::ROOT));
        assert_eq!(tree.name(a), "a");
        assert_eq!(tree.path(a), tmp.0.join("a"));
    }

    #[test]
    fn children_are_sorted_by_size() {
        let tmp = Tmp::new("sorted");
        tmp.file("small/f", 10);
        tmp.file("big/f", 500);
        let tree = scan_with(&tmp.0, 1);
        let names: Vec<&str> = tree.children(Tree::ROOT).into_iter().map(|id| tree.name(id)).collect();
        assert_eq!(names, ["big", "small"]);
    }

    #[cfg(windows)]
    #[test]
    fn junctions_are_not_followed() {
        let tmp = Tmp::new("junction");
        let outside = Tmp::new("junction-outside");
        outside.file("big", 1000);
        tmp.file("inside/f", 5);
        let link = tmp.0.join("inside").join("link");
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&outside.0)
            .output()
            .is_ok_and(|o| o.status.success());
        assert!(made, "mklink /J не спрацював");
        let tree = scan_with(&tmp.0, 2);
        let _ = fs::remove_dir(&link);
        assert_eq!(tree.size(Tree::ROOT), 5);
        assert_eq!(tree.stats().dirs, 1);
        assert_eq!(tree.stats().files, 1);
    }

    #[test]
    fn top_files_keep_the_largest_hundred() {
        let tmp = Tmp::new("top");
        for n in 1..=120 {
            tmp.file(&format!("d{}/f{n}", n % 3), n);
        }
        let tree = scan_with(&tmp.0, 2);
        let top = tree.top_files();
        assert_eq!(top.len(), 100);
        assert_eq!(top[0].0, 120);
        assert_eq!(top[99].0, 21);
    }

    #[test]
    fn cancelled_scan_returns_none() {
        let tmp = sample("cancel");
        let cancel = AtomicBool::new(true);
        assert!(scan(&tmp.0, 2, &cancel, &Progress::default()).is_none());
    }

    #[test]
    fn several_threads_give_the_same_tree() {
        let tmp = Tmp::new("threads");
        for i in 0..4 {
            for j in 0..3 {
                for k in 0..3 {
                    tmp.file(&format!("p{i}/q{j}/r{k}/f"), 10 * (i + j + k + 1));
                    tmp.file(&format!("p{i}/q{j}/g"), 7);
                }
            }
        }
        let one = scan_with(&tmp.0, 1);
        let four = scan_with(&tmp.0, 4);
        assert_eq!(one.size(Tree::ROOT), four.size(Tree::ROOT));
        assert_eq!(one.stats(), four.stats());
        assert_eq!(one.top_files(), four.top_files());
        let sizes = |t: &Tree| -> Vec<(PathBuf, u64)> {
            let mut all: Vec<_> = (0..t.stats().dirs as DirId + 1).map(|id| (t.path(id), t.size(id))).collect();
            all.sort();
            all
        };
        assert_eq!(sizes(&one), sizes(&four));
    }

    #[test]
    fn remove_subtracts_from_every_ancestor() {
        let tmp = sample("remove");
        let mut tree = scan_with(&tmp.0, 2);
        let a = tree.find(&tmp.0.join("a")).expect("a");
        tree.remove(&tmp.0.join("a").join("b"), 50);
        assert_eq!(tree.size(a), 100);
        assert_eq!(tree.size(Tree::ROOT), 110);
        assert_eq!(tree.find(&tmp.0.join("a").join("b")), None);
        assert!(tree.children(a).is_empty());
        assert!(tree.top_files().iter().any(|(_, p)| p.ends_with("x")));

        tree.remove(&tmp.0.join("a").join("x"), 100);
        assert_eq!(tree.files_size(a), 0);
        assert_eq!(tree.size(Tree::ROOT), 10);
        assert!(!tree.top_files().iter().any(|(_, p)| p.ends_with("x")));

        tree.remove(&tmp.0.join("nope").join("q"), 7);
        assert_eq!(tree.size(Tree::ROOT), 10);
        assert_eq!(tree.size(a), 0);
    }

    #[test]
    fn removing_a_folder_drops_its_files_from_top_and_is_idempotent() {
        let tmp = sample("remove-twice");
        let mut tree = scan_with(&tmp.0, 1);
        let a = tree.find(&tmp.0.join("a")).expect("a");
        let b = tmp.0.join("a").join("b");
        tree.remove(&b, 50);
        assert!(!tree.top_files().iter().any(|(_, p)| p.ends_with("y")));
        tree.remove(&b, 50);
        assert_eq!((tree.size(a), tree.size(Tree::ROOT)), (100, 110));
        tree.remove(&tmp.0.join("a").join("b").join("y"), 50);
        assert_eq!((tree.size(a), tree.size(Tree::ROOT)), (100, 110));
        let x = tmp.0.join("a").join("x");
        tree.remove(&x, 100);
        tree.remove(&x, 100);
        assert_eq!((tree.size(a), tree.files_size(a), tree.size(Tree::ROOT)), (0, 0, 10));
        // Розмір більший за те, що лишилось у теці, — це не наш файл.
        tree.remove(&tmp.0.join("a").join("other"), 5);
        assert_eq!(tree.size(Tree::ROOT), 10);
    }

    #[test]
    fn removing_a_file_that_grew_subtracts_what_was_counted() {
        // Перше кільце бере розміри файлів наживо: файл міг вирости після сканування.
        let tmp = sample("remove-grown");
        let mut tree = scan_with(&tmp.0, 1);
        let a = tree.find(&tmp.0.join("a")).expect("a");
        tree.remove(&tmp.0.join("a").join("x"), 150);
        assert_eq!((tree.files_size(a), tree.size(a), tree.size(Tree::ROOT)), (0, 50, 60));
        // Повторно — нічого.
        tree.remove(&tmp.0.join("a").join("x"), 150);
        assert_eq!((tree.files_size(a), tree.size(a), tree.size(Tree::ROOT)), (0, 50, 60));
    }

    #[cfg(windows)]
    #[test]
    fn unreadable_folder_is_counted_as_denied() {
        /// Повертає права за будь-якого результату, потім прибирає теку.
        struct Restore(PathBuf, String);
        impl Drop for Restore {
            fn drop(&mut self) {
                let _ = std::process::Command::new("icacls").arg(&self.0).arg("/remove:d").arg(&self.1).output();
            }
        }

        let tmp = Tmp::new("denied");
        tmp.file("open/f", 30);
        tmp.file("locked/secret", 99);
        let user = std::env::var("USERNAME").expect("USERNAME");
        let locked = tmp.0.join("locked");
        // Гарда оголошена після `tmp`, тому спрацює першою: права повернуться до прибирання.
        let _restore = Restore(locked.clone(), user.clone());
        let denied = std::process::Command::new("icacls")
            .arg(&locked)
            .arg("/deny")
            .arg(format!("{user}:(RX)"))
            .output()
            .is_ok_and(|o| o.status.success());
        assert!(denied, "icacls /deny не спрацював");
        let tree = scan_with(&tmp.0, 2);
        assert_eq!(tree.stats().denied, 1);
        assert_eq!(tree.size(Tree::ROOT), 30);
        assert!(tree.find(&locked).is_some());
    }

    #[test]
    fn find_ignores_case() {
        let tmp = Tmp::new("case");
        tmp.file("Тека/Вкладена/f", 1);
        let tree = scan_with(&tmp.0, 1);
        let id = tree.find(&tmp.0.join("тека").join("ВКЛАДЕНА")).expect("знайдено");
        assert_eq!(tree.name(id), "Вкладена");
        assert_eq!(tree.find(&tmp.0), Some(Tree::ROOT));
        assert_eq!(tree.find(&tmp.0.join("інша")), None);
    }

    #[test]
    fn largest_files_lists_only_this_folder() {
        let tmp = Tmp::new("largest");
        tmp.file("a", 5);
        tmp.file("b", 50);
        tmp.file("c", 20);
        tmp.file("sub/huge", 999);
        let list = largest_files(&tmp.0, 2);
        assert_eq!(list, [("b".to_string(), 50), ("c".to_string(), 20)]);
    }

    #[cfg(windows)]
    #[test]
    fn largest_files_skips_junctions() {
        let tmp = Tmp::new("largest-junction");
        let outside = Tmp::new("largest-junction-outside");
        tmp.file("real", 7);
        let link = tmp.0.join("link");
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&outside.0)
            .output()
            .is_ok_and(|o| o.status.success());
        assert!(made, "mklink /J не спрацював");
        let list = largest_files(&tmp.0, 10);
        let _ = fs::remove_dir(&link);
        assert_eq!(list, [("real".to_string(), 7)]);
    }
}
