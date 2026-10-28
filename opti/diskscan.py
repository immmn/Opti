"""Аналіз диска: дерево тек із розмірами, розкладка treemap, найбільші файли, дублікати."""

import ctypes
import hashlib
import heapq
import os
import stat
from collections import defaultdict
from ctypes import wintypes

from .i18n import t as tr

REPARSE_POINT = 0x400
TOP_FILES_PER_DIR = 25
TOP_FILES_TOTAL = 100


class Node:
    """Тека: розмір усього вмісту, підтеки, найбільші файли (решта — сумою)."""
    __slots__ = ("name", "path", "size", "dirs", "files", "other_files", "file_count", "parent")

    def __init__(self, name, path, parent=None):
        self.name, self.path, self.parent = name, path, parent
        self.size = 0
        self.dirs = []
        self.files = []        # [(розмір, ім'я)] — найбільші
        self.other_files = 0   # сума решти файлів
        self.file_count = 0

    def items(self, limit=40):
        """Елементи для відображення: (назва, розмір, Node|None, шлях), від більших до менших."""
        entries = [(d.name, d.size, d, d.path) for d in self.dirs if d.size > 0]
        entries += [(name, size, None, os.path.join(self.path, name)) for size, name in self.files if size > 0]
        entries.sort(key=lambda e: -e[1])
        rest = sum(e[1] for e in entries[limit:]) + self.other_files
        entries = entries[:limit]
        if rest > 0:
            entries.append((tr("dk.other_files"), rest, None, None))
        return entries


class ScanStats:
    def __init__(self):
        self.files = 0
        self.dirs = 0
        self.denied = 0
        self.top = []  # купа (розмір, шлях) найбільших файлів на всьому диску


def scan(root, progress=None, cancel=None):
    """Сканує теку; повертає (Node, ScanStats). Симлінки й junction-и не обходить."""
    stats = ScanStats()
    top_node = Node(os.path.basename(root.rstrip("\\/")) or root, root)

    def walk(node):
        if cancel and cancel():
            return
        try:
            it = os.scandir(node.path)
        except OSError:
            stats.denied += 1
            return
        files = []
        with it:
            for e in it:
                try:
                    st = e.stat(follow_symlinks=False)
                except OSError:
                    stats.denied += 1  # файл є, але доступу немає — це теж «тек без доступу»
                    continue
                if getattr(st, "st_file_attributes", 0) & REPARSE_POINT:
                    continue
                if stat.S_ISDIR(st.st_mode):
                    child = Node(e.name, e.path, node)
                    node.dirs.append(child)
                else:
                    size = st.st_size
                    files.append((size, e.name))
                    node.size += size
                    stats.files += 1
                    if len(stats.top) < TOP_FILES_TOTAL:
                        heapq.heappush(stats.top, (size, e.path))
                    elif size > stats.top[0][0]:
                        heapq.heapreplace(stats.top, (size, e.path))
        node.file_count = len(files)
        files.sort(reverse=True)
        node.files = files[:TOP_FILES_PER_DIR]
        node.other_files = sum(s for s, _ in files[TOP_FILES_PER_DIR:])
        stats.dirs += 1
        if progress and stats.dirs % 200 == 0:
            progress(stats, node.path)
        for child in node.dirs:
            if cancel and cancel():
                return
            walk(child)
            node.size += child.size
        node.dirs.sort(key=lambda d: -d.size)

    walk(top_node)
    stats.top = sorted(stats.top, reverse=True)
    return top_node, stats


# ---------------------------------------------------------------- treemap

def _worst(row, side):
    s = sum(row)
    if s <= 0 or side <= 0:
        return float("inf")
    return max(max(side * side * r / (s * s), (s * s) / (side * side * r)) for r in row if r > 0)


def squarify(sizes, x, y, w, h):
    """Розкладка «squarified treemap»: список прямокутників (x, y, w, h) для кожного розміру
    (розміри мають бути відсортовані за спаданням)."""
    total = sum(sizes)
    if total <= 0 or w <= 0 or h <= 0:
        return [(x, y, 0, 0) for _ in sizes]
    areas = [s * w * h / total for s in sizes]
    rects = []
    i = 0
    while i < len(areas):
        side = min(w, h)
        row = [areas[i]]
        i += 1
        while i < len(areas) and _worst(row + [areas[i]], side) <= _worst(row, side):
            row.append(areas[i])
            i += 1
        row_sum = sum(row)
        if w >= h:  # ряд — вертикальна смуга зліва
            col_w = row_sum / h if h else 0
            cy = y
            for a in row:
                rh = a / col_w if col_w else 0
                rects.append((x, cy, col_w, rh))
                cy += rh
            x, w = x + col_w, w - col_w
        else:       # ряд — горизонтальна смуга зверху
            row_h = row_sum / w if w else 0
            cx = x
            for a in row:
                rw = a / row_h if row_h else 0
                rects.append((cx, y, rw, row_h))
                cx += rw
            y, h = y + row_h, h - row_h
    return rects


# ---------------------------------------------------------------- дублікати

def _hash(path, limit=None, chunk=1 << 20):
    h = hashlib.blake2b(digest_size=20)
    read = 0
    with open(path, "rb") as f:
        while True:
            block = f.read(chunk if limit is None else min(chunk, limit - read))
            if not block:
                break
            h.update(block)
            read += len(block)
            if limit is not None and read >= limit:
                break
    return h.hexdigest()


def _is_link(path):
    try:
        return bool(getattr(os.lstat(path), "st_file_attributes", 0) & REPARSE_POINT)
    except OSError:
        return True  # недоступну теку пропускаємо


def find_duplicates(root, min_size=1 << 20, progress=None, cancel=None):
    """Групи однакових файлів: [(розмір, [шляхи])], від найбільшої втрати місця.

    Спочатку групуємо за розміром, потім за хешем перших 64 КБ, потім — за повним хешем.
    """
    by_size = defaultdict(list)
    count = 0
    for dirpath, dirnames, filenames in os.walk(root):
        if cancel and cancel():
            return []
        dirnames[:] = [d for d in dirnames if not _is_link(os.path.join(dirpath, d))]
        for name in filenames:
            path = os.path.join(dirpath, name)
            try:
                st = os.lstat(path)
            except OSError:
                continue
            if st.st_size >= min_size and not getattr(st, "st_file_attributes", 0) & REPARSE_POINT:
                by_size[st.st_size].append(path)
            count += 1
            if progress and count % 2000 == 0:
                progress(tr("dk.scanning_files"), count)
    groups = []
    candidates = [(size, paths) for size, paths in by_size.items() if len(paths) > 1]
    for i, (size, paths) in enumerate(candidates):
        if cancel and cancel():
            return []
        if progress:
            progress(tr("dk.comparing"), i + 1, len(candidates))
        for stage in (64 * 1024, None):
            buckets = defaultdict(list)
            for p in paths:
                try:
                    buckets[_hash(p, stage)].append(p)
                except OSError:
                    pass
            paths = [p for same in buckets.values() if len(same) > 1 for p in same]
            if stage is None:
                groups += [(size, sorted(same)) for same in buckets.values() if len(same) > 1]
            if not paths:
                break
    groups.sort(key=lambda g: -g[0] * (len(g[1]) - 1))
    return groups


# ---------------------------------------------------------------- старі файли

def find_old_files(root, days, now=None, min_size=0, limit=None, cancel=None):
    """Файли, які давно не змінювались і давно з'явились на диску: [(розмір, шлях, вік у днях)].

    Беремо новішу з двох дат — зміни та створення: файл зі старою датою зміни, який щойно розпакували
    або скопіювали, старим не вважається.
    """
    import time
    now = now if now is not None else time.time()
    cutoff = now - days * 86400
    found = []
    for dirpath, dirnames, filenames in os.walk(root):
        if cancel and cancel():
            break
        dirnames[:] = [d for d in dirnames if not _is_link(os.path.join(dirpath, d))]
        for name in filenames:
            path = os.path.join(dirpath, name)
            try:
                st = os.lstat(path)
            except OSError:
                continue
            if getattr(st, "st_file_attributes", 0) & REPARSE_POINT or st.st_size < min_size:
                continue
            newest = max(st.st_mtime, getattr(st, "st_birthtime", st.st_ctime))
            if newest < cutoff:
                found.append((st.st_size, path, int((now - newest) // 86400)))
    found.sort(key=lambda f: -f[0])
    return found[:limit] if limit else found


# ---------------------------------------------------------------- кошик

class SHFILEOPSTRUCTW(ctypes.Structure):
    _fields_ = [("hwnd", wintypes.HWND), ("wFunc", wintypes.UINT), ("pFrom", wintypes.LPCWSTR),
                ("pTo", wintypes.LPCWSTR), ("fFlags", ctypes.c_ushort), ("fAnyOperationsAborted", wintypes.BOOL),
                ("hNameMappings", ctypes.c_void_p), ("lpszProgressTitle", wintypes.LPCWSTR)]


def _recycle_chunk(paths):
    """Одна операція SHFileOperationW. Повертає False, лише якщо користувач перервав."""
    buffer = ctypes.create_unicode_buffer("\0".join(paths) + "\0\0")
    op = SHFILEOPSTRUCTW(wFunc=3, fFlags=0x40 | 0x10 | 0x4 | 0x400)  # DELETE; UNDO, без питань, тихо
    op.pFrom = ctypes.cast(buffer, wintypes.LPCWSTR)
    return ctypes.windll.shell32.SHFileOperationW(ctypes.byref(op)) == 0 and not op.fAnyOperationsAborted


# безпечний розмір частини: SHFileOperationW не приймає багаторядковий рядок без межі довжини
CHUNK = 200


def to_recycle_bin(paths):
    """Переміщує файли в кошик (їх можна відновити).

    Прапорці FOF_SILENT|FOF_NOERRORUI приховують помилки по окремих файлах, а fAnyOperationsAborted
    їх не бачить, тож після операції звіряємо фактичне зникнення шляхів.
    """
    if not paths:
        return True
    ok = True
    for start in range(0, len(paths), CHUNK):
        ok = _recycle_chunk(paths[start:start + CHUNK]) and ok
    return ok and all(not os.path.exists(p) for p in paths)
