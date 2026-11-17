//! Кільця «Диска»: елементи теки, розкладка трьох кілець, розгортання, контури секторів і влучання.

use super::tree::{DirId, Tree};

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Dir(DirId),
    File {
        name: String,
        size: u64,
    },
    /// Файли, що лежать прямо в теці (кільця 2 і 3).
    Files(DirId),
    /// Решта: `count` — кількість елементів, що не влізли (байти без списку лічильника не мають).
    Rest {
        size: u64,
        count: usize,
    },
    Unseen(u64),
}

/// Елементи теки для першого кільця й списку праворуч: підтеки й `files` (з `largest_files`), від
/// більших, не більш як `limit`. Далі, окремо від ліміту, — `Rest` (те, що не влізло, і файли поза
/// `files`: `files_size − сума files`; його `count` рахує лише елементи, що не влізли, — байти
/// без списку лічильника не мають; без байтів `Rest` немає) і, якщо `unseen > 0`, `Unseen` наприкінці.
pub fn items(tree: &Tree, dir: DirId, files: Vec<(String, u64)>, limit: usize, unseen: u64) -> Vec<(Item, u64)> {
    let listed: u64 = files.iter().map(|f| f.1).sum();
    let mut all: Vec<(Item, u64)> = tree.children(dir).into_iter().map(|d| (Item::Dir(d), tree.size(d))).collect();
    all.extend(files.into_iter().map(|(name, size)| (Item::File { name, size }, size)));
    all.sort_by_key(|a| std::cmp::Reverse(a.1)); // стабільно: за рівних розмірів теки йдуть перед файлами
    let overflow = all.split_off(limit.min(all.len()));
    let rest_size = overflow.iter().map(|o| o.1).sum::<u64>() + tree.files_size(dir).saturating_sub(listed);
    let mut out = all;
    if rest_size > 0 {
        out.push((Item::Rest { size: rest_size, count: overflow.len() }, rest_size));
    }
    if unseen > 0 {
        out.push((Item::Unseen(unseen), unseen));
    }
    out
}

#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    /// 1..=3.
    pub ring: u8,
    /// Кут початку, градуси від 12-ї години за годинниковою стрілкою, 0..360.
    pub start: f32,
    /// Ширина в градусах, без проміжку.
    pub sweep: f32,
    pub item: Item,
    pub size: u64,
    /// Індекс у `items` для кільця 1 (зв'язок зі списком праворуч); для глибших — індекс предка в кільці 1.
    pub first: usize,
}

/// Вужчі за стільки градусів сектори зливаються в «інше» свого батька.
const MIN_SWEEP: f32 = 1.0;

/// Розкладка трьох кілець (ruling 3). `first_ring` — результат `items`.
pub fn layout(tree: &Tree, first_ring: &[(Item, u64)]) -> Vec<Segment> {
    let total: u64 = first_ring.iter().map(|i| i.1).sum();
    let mut out = Vec::new();
    if total == 0 {
        return out;
    }
    let mut start = 0.0_f32;
    for (index, (item, size)) in first_ring.iter().enumerate() {
        let sweep = *size as f32 / total as f32 * 360.0;
        out.push(Segment { ring: 1, start, sweep, item: item.clone(), size: *size, first: index });
        if let Item::Dir(dir) = item {
            expand(tree, *dir, start, sweep, 2, index, &mut out);
        }
        start += sweep;
    }
    out
}

/// Сектори кільця `ring` усередині кута батька: підтеки й файли теки пропорційно розміру;
/// вужчі за `MIN_SWEEP` зливаються в один `Rest` у кінці.
fn expand(tree: &Tree, dir: DirId, start: f32, sweep: f32, ring: u8, first: usize, out: &mut Vec<Segment>) {
    if ring > 3 {
        return;
    }
    let mut entries: Vec<(Item, u64)> = tree.children(dir).into_iter().map(|d| (Item::Dir(d), tree.size(d))).collect();
    if tree.files_size(dir) > 0 {
        entries.push((Item::Files(dir), tree.files_size(dir)));
    }
    entries.sort_by_key(|a| std::cmp::Reverse(a.1));
    let total: u64 = entries.iter().map(|e| e.1).sum();
    if total == 0 {
        return;
    }
    let mut cursor = start;
    let (mut rest_size, mut rest_count) = (0_u64, 0_usize);
    for (item, size) in entries {
        let part = size as f32 / total as f32 * sweep;
        if part < MIN_SWEEP {
            rest_size += size;
            rest_count += 1;
            continue;
        }
        out.push(Segment { ring, start: cursor, sweep: part, item: item.clone(), size, first });
        if let Item::Dir(child) = item {
            expand(tree, child, cursor, part, ring + 1, first, out);
        }
        cursor += part;
    }
    if rest_count > 0 {
        let part = rest_size as f32 / total as f32 * sweep;
        out.push(Segment {
            ring,
            start: cursor,
            sweep: part,
            item: Item::Rest { size: rest_size, count: rest_count },
            size: rest_size,
            first,
        });
    }
}

/// Кадр розгортання, `t` ∈ [0, 1] (уже з ease-out): сектори розкриваються від 12-ї години, усі кільця
/// з одним множником (діти лишаються в куті батька). `t = 1` — без змін, `t = 0` — усі `sweep = 0`.
pub fn unfold(segments: &[Segment], t: f32) -> Vec<Segment> {
    let t = t.clamp(0.0, 1.0);
    segments.iter().map(|s| Segment { start: s.start * t, sweep: s.sweep * t, ..s.clone() }).collect()
}

/// Центр — частка 0,22, кожне кільце — 0,13 (ruling 3). Сума 0,61 — це радіус, тож усе множимо на
/// `size / 1,22`, щоб три кільця рівно влізли в квадрат `size`.
const CENTER: f32 = 0.22;
const RING: f32 = 0.13;
const FIT: f32 = 2.0 * (CENTER + 3.0 * RING);
/// Проміжок між секторами, градуси.
const GAP: f32 = 0.6;
/// Проміжок між кільцями — частка `size`.
const RING_GAP: f32 = 0.006;

fn unit(size: f32) -> f32 {
    size / FIT
}

/// Внутрішній і зовнішній радіус кільця (без урахування проміжку).
fn radii(ring: u8, size: f32) -> (f32, f32) {
    let inner = CENTER + RING * f32::from(ring - 1);
    (inner * unit(size) + RING_GAP * size, (inner + RING) * unit(size))
}

fn point(size: f32, radius: f32, angle: f32) -> (f32, f32) {
    let a = angle.to_radians();
    (size / 2.0 + radius * a.sin(), size / 2.0 - radius * a.cos())
}

/// SVG-команди `Path` сектора в квадраті `size`×`size` (центр — посередині). Від кута віднято проміжок
/// (півпроміжку з кожного боку); сектор не ширший за проміжок (ранні кадри розгортання) — порожній рядок.
pub fn path(segment: &Segment, size: f32) -> String {
    if segment.sweep <= GAP {
        return String::new();
    }
    let (inner, outer) = radii(segment.ring.clamp(1, 3), size);
    let sweep = segment.sweep - GAP;
    let from = segment.start + GAP / 2.0;
    let to = from + sweep;
    // Після віднімання проміжку кут ≤ 359,4°, тож одна дуга (з прапорцем великої) завжди коректна.
    let large = u8::from(sweep > 180.0);
    let (os, oe) = (point(size, outer, from), point(size, outer, to));
    let (ie, is) = (point(size, inner, to), point(size, inner, from));
    format!(
        "M {:.2} {:.2} A {outer:.2} {outer:.2} 0 {large} 1 {:.2} {:.2} L {:.2} {:.2} A {inner:.2} {inner:.2} 0 {large} 0 {:.2} {:.2} Z",
        os.0, os.1, oe.0, oe.1, ie.0, ie.1, is.0, is.1
    )
}

/// Який сектор під курсором (`x`, `y` у тому самому квадраті); `None` — центр, проміжок або порожнеча.
pub fn hit(segments: &[Segment], size: f32, x: f32, y: f32) -> Option<usize> {
    let (dx, dy) = (x - size / 2.0, y - size / 2.0);
    let radius = dx.hypot(dy);
    let angle = dx.atan2(-dy).to_degrees().rem_euclid(360.0);
    segments.iter().position(|s| {
        let (inner, outer) = radii(s.ring.clamp(1, 3), size);
        let width = s.sweep - GAP;
        if radius < inner || radius > outer || width <= 0.0 {
            return false;
        }
        (angle - (s.start + GAP / 2.0)).rem_euclid(360.0) <= width
    })
}

/// Центр кілець — там, де показано поточну теку.
pub fn is_center(size: f32, x: f32, y: f32) -> bool {
    (x - size / 2.0).hypot(y - size / 2.0) < CENTER * unit(size)
}

/// Плавне сповільнення: `1 − (1 − p)³`.
pub fn ease_out(p: f32) -> f32 {
    1.0 - (1.0 - p).powi(3)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::disk::tree::{scan, Progress};
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::AtomicBool;

    /// Тимчасова тека тесту; прибирається за будь-якого результату.
    struct Tmp(PathBuf);

    impl Tmp {
        fn new(name: &str) -> Tmp {
            let dir = std::env::temp_dir().join(format!("opti-sunburst-test-{}-{name}", std::process::id()));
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

    fn scan_dir(root: &Path) -> Tree {
        scan(root, 2, &AtomicBool::new(false), &Progress::default()).expect("дерево")
    }

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.01
    }

    #[test]
    fn items_group_the_rest() {
        let tmp = Tmp::new("rest");
        for i in 0..50 {
            tmp.file(&format!("d{i:02}/f"), 10 + i);
        }
        let tree = scan_dir(&tmp.0);
        let list = items(&tree, Tree::ROOT, Vec::new(), 40, 0);
        assert_eq!(list.len(), 41);
        let rest_sum: u64 = (0..10).map(|i| 10 + i as u64).sum();
        assert_eq!(list[40], (Item::Rest { size: rest_sum, count: 10 }, rest_sum));
        assert!(list[..40].windows(2).all(|w| w[0].1 >= w[1].1));
    }

    #[test]
    fn items_count_unlisted_files_into_rest() {
        let tmp = Tmp::new("unlisted");
        tmp.file("a", 100);
        tmp.file("b", 100);
        tmp.file("c", 100);
        let tree = scan_dir(&tmp.0);
        let files = vec![("a".to_string(), 100), ("b".to_string(), 100)];
        let list = items(&tree, Tree::ROOT, files, 40, 0);
        assert_eq!(list.len(), 3);
        assert_eq!(list[2], (Item::Rest { size: 100, count: 0 }, 100));
    }

    #[test]
    fn unseen_comes_last() {
        let tmp = Tmp::new("unseen");
        tmp.file("a/f", 10);
        let tree = scan_dir(&tmp.0);
        let list = items(&tree, Tree::ROOT, Vec::new(), 40, 77);
        assert_eq!(list.last(), Some(&(Item::Unseen(77), 77)));
        assert_eq!(list.len(), 2);
    }

    #[test]
    fn first_ring_angles_are_proportional() {
        let tmp = Tmp::new("angles");
        tmp.file("big/f", 300);
        tmp.file("small/f", 100);
        let tree = scan_dir(&tmp.0);
        let first = items(&tree, Tree::ROOT, Vec::new(), 40, 0);
        let segs = layout(&tree, &first);
        let ring1: Vec<_> = segs.iter().filter(|s| s.ring == 1).collect();
        assert_eq!(ring1.len(), 2);
        assert!(near(ring1[0].start, 0.0) && near(ring1[0].sweep, 270.0));
        assert!(near(ring1[1].start, 270.0) && near(ring1[1].sweep, 90.0));
    }

    #[test]
    fn child_ring_stays_inside_its_parent() {
        let tmp = Tmp::new("child");
        tmp.file("p/a/f", 200);
        tmp.file("p/b/f", 100);
        tmp.file("p/loose", 100);
        tmp.file("q/f", 100);
        let tree = scan_dir(&tmp.0);
        let first = items(&tree, Tree::ROOT, Vec::new(), 40, 0);
        let segs = layout(&tree, &first);
        let parent = segs.iter().find(|s| s.ring == 1 && s.first == 0).expect("p");
        let kids: Vec<_> = segs.iter().filter(|s| s.ring == 2 && s.first == 0).collect();
        assert_eq!(kids.len(), 3); // a, b і файли
        assert!(kids.iter().any(|k| matches!(k.item, Item::Files(_))));
        for k in &kids {
            assert!(k.start >= parent.start - 0.01 && k.start + k.sweep <= parent.start + parent.sweep + 0.01);
        }
        assert!(kids.iter().map(|k| k.sweep).sum::<f32>() <= parent.sweep + 0.01);
        assert!(segs.iter().filter(|s| s.ring == 2).all(|s| s.first < first.len()));
    }

    #[test]
    fn slivers_merge_into_rest() {
        let tmp = Tmp::new("slivers");
        tmp.file("p/big/f", 100_000);
        tmp.file("p/tiny/f", 100); // 0,1 % батька
        let tree = scan_dir(&tmp.0);
        let first = items(&tree, Tree::ROOT, Vec::new(), 40, 0);
        let segs = layout(&tree, &first);
        let tiny = tree.find(&tmp.0.join("p").join("tiny")).expect("tiny");
        assert!(!segs.iter().any(|s| s.item == Item::Dir(tiny)));
        assert!(segs.iter().any(|s| s.ring == 2 && matches!(s.item, Item::Rest { count: 1, .. })));
    }

    fn sample_segments(name: &str) -> Vec<Segment> {
        let tmp = Tmp::new(name);
        tmp.file("a/b/f", 300);
        tmp.file("c/f", 100);
        let tree = scan_dir(&tmp.0);
        let first = items(&tree, Tree::ROOT, Vec::new(), 40, 0);
        layout(&tree, &first)
    }

    #[test]
    fn unfold_grows_from_nothing() {
        let segs = sample_segments("unfold");
        assert!(unfold(&segs, 0.0).iter().all(|s| s.sweep == 0.0));
        assert_eq!(unfold(&segs, 1.0), segs);
        for (half, full) in unfold(&segs, 0.5).iter().zip(&segs) {
            assert!(half.sweep > 0.0 && half.sweep < full.sweep, "{half:?}");
        }
    }

    #[test]
    fn unfolded_children_stay_inside_their_ancestor() {
        let segs = sample_segments("children");
        for t in [0.25, 0.5, 0.9] {
            let frame = unfold(&segs, t);
            for (i, s) in frame.iter().enumerate().filter(|(_, s)| s.ring > 1) {
                let parent = frame.iter().find(|p| p.ring == 1 && p.first == s.first).expect("предок");
                assert!(s.start >= parent.start - 0.01, "{i} t={t}");
                assert!(s.start + s.sweep <= parent.start + parent.sweep + 0.01, "{i} t={t}");
            }
        }
    }

    const SIZE: f32 = 400.0;

    /// Точка за кутом (від 12-ї години за годинниковою) і відстанню від центру.
    fn point(angle: f32, radius: f32) -> (f32, f32) {
        let a = angle.to_radians();
        (SIZE / 2.0 + radius * a.sin(), SIZE / 2.0 - radius * a.cos())
    }

    fn seg(ring: u8, start: f32, sweep: f32) -> Segment {
        Segment { ring, start, sweep, item: Item::Unseen(1), size: 1, first: 0 }
    }

    /// Радіуси, на яких кільце `ring` влучається (перебором, щоб не дублювати формули).
    fn ring_span(ring: u8) -> (f32, f32) {
        let probe = vec![seg(ring, 10.0, 40.0)];
        let found: Vec<f32> = (0..2000)
            .map(|i| i as f32 * 0.1)
            .filter(|&r| {
                let (x, y) = point(30.0, r);
                hit(&probe, SIZE, x, y) == Some(0)
            })
            .collect();
        assert!(!found.is_empty(), "кільце {ring} не влучається");
        (found[0], found[found.len() - 1])
    }

    fn mid_radius(ring: u8) -> f32 {
        let (a, b) = ring_span(ring);
        (a + b) / 2.0
    }

    #[test]
    fn hit_finds_the_segment_under_the_cursor() {
        let segs = vec![seg(1, 0.0, 90.0), seg(1, 90.0, 270.0), seg(2, 0.0, 90.0)];
        let r1 = mid_radius(1);
        let r2 = mid_radius(2);
        let (x, y) = point(45.0, r1);
        assert_eq!(hit(&segs, SIZE, x, y), Some(0));
        let (x, y) = point(200.0, r1);
        assert_eq!(hit(&segs, SIZE, x, y), Some(1));
        let (x, y) = point(45.0, r2);
        assert_eq!(hit(&segs, SIZE, x, y), Some(2));
        // на 12-й годині: трохи лівіше нуля — другий сектор, трохи правіше — перший
        let (x, y) = point(359.0, r1);
        assert_eq!(hit(&segs, SIZE, x, y), Some(1));
        let (x, y) = point(1.0, r1);
        assert_eq!(hit(&segs, SIZE, x, y), Some(0));
        // у проміжку між кільцями
        let boundary = (ring_span(1).1 + ring_span(2).0) / 2.0;
        let (x, y) = point(45.0, boundary);
        assert_eq!(hit(&segs, SIZE, x, y), None);
        // поза колом
        assert_eq!(hit(&segs, SIZE, 0.0, 0.0), None);
        // у центрі
        assert_eq!(hit(&segs, SIZE, SIZE / 2.0, SIZE / 2.0), None);
    }

    #[test]
    fn is_center_only_in_the_middle() {
        assert!(is_center(SIZE, SIZE / 2.0, SIZE / 2.0));
        assert!(is_center(SIZE, SIZE / 2.0 + 10.0, SIZE / 2.0));
        let (x, y) = point(10.0, mid_radius(1));
        assert!(!is_center(SIZE, x, y));
        assert!(!is_center(SIZE, 0.0, 0.0));
    }

    #[test]
    fn path_is_a_closed_arc() {
        for sweep in [45.0, 200.0, 360.0] {
            let p = path(&seg(2, 0.0, sweep), SIZE);
            assert!(p.starts_with('M'), "{p}");
            assert!(p.ends_with('Z'), "{p}");
            assert!(p.matches('A').count() >= 2, "{p}");
            assert!(!p.contains("NaN") && !p.contains("inf"), "{p}");
        }
        assert_eq!(path(&seg(1, 0.0, 90.0), SIZE).matches('A').count(), 2);
        // сектор не ширший за проміжок — порожній контур
        assert_eq!(path(&seg(1, 0.0, 0.0), SIZE), "");
        assert_eq!(path(&seg(1, 0.0, 0.5), SIZE), "");
    }

    #[test]
    fn ease_out_is_monotonic() {
        assert_eq!(ease_out(0.0), 0.0);
        assert_eq!(ease_out(1.0), 1.0);
        let mut prev = 0.0;
        for i in 1..=100 {
            let v = ease_out(i as f32 / 100.0);
            assert!(v > prev);
            prev = v;
        }
    }
}
