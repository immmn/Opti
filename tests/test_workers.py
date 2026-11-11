"""Автотести вибору кількості робочих потоків (opti/workers.py).

Числа ядер і вільної RAM підставляються, тож тест не залежить від машини,
на якій його виконують.
"""

import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from opti import workers  # noqa: E402

MB = 1024 * 1024


class PickWorkersTests(unittest.TestCase):
    """pick_workers() повертає від 1 до 4 потоків залежно від ядер і вільної RAM."""

    def test_weak_pc_few_cores_and_little_ram(self):
        # 2 ядра, 1,5 ГБ вільної пам'яті: після резерву лишається замало —
        # маємо вийти на мінімум, щоб не виїдати RAM в обмін.
        workers_pick = workers.pick_workers(cores=2, free_mb=1536)
        self.assertEqual(workers_pick, workers.MIN_WORKERS)
        self.assertGreaterEqual(workers_pick, 1)

    def test_medium_pc(self):
        # 4 ядра, 8 ГБ вільної RAM: вистачає на кілька процесів, але ядра обмежують.
        workers_pick = workers.pick_workers(cores=4, free_mb=8 * 1024)
        self.assertEqual(workers_pick, workers.MAX_WORKERS)
        self.assertLessEqual(workers_pick, 4)

    def test_powerful_pc_capped_at_max(self):
        # 32 ядра, 64 ГБ вільної RAM: без стелі було б 300+ потоків — має бути 4.
        workers_pick = workers.pick_workers(cores=32, free_mb=64 * 1024)
        self.assertEqual(workers_pick, workers.MAX_WORKERS)
        self.assertLessEqual(workers_pick, 4)

    def test_ram_limits_before_cpu(self):
        # 64 ядра, але мало RAM: визначає RAM, а не ядра.
        # 1,2 ГБ вільної RAM мінус резерв 2 ГБ — лишається менше, ніж один процес.
        workers_pick = workers.pick_workers(cores=64, free_mb=1200)
        self.assertEqual(workers_pick, workers.MIN_WORKERS)

    def test_ram_gives_fewer_than_cores(self):
        # 16 ядер, 4 ГБ вільної RAM: (4096 - 2048) / 200 = 10 процесів,
        # але й ядер лише 4 — беремо мінімум, стеля 4.
        workers_pick = workers.pick_workers(cores=16, free_mb=4 * 1024)
        self.assertEqual(workers_pick, workers.MAX_WORKERS)

    def test_memory_detection_failure_returns_fallback(self):
        # free_ram_mb() повернула None — визначити RAM не вдалося.
        workers_pick = workers.pick_workers(cores=8, free_mb=None)
        self.assertEqual(workers_pick, workers.FALLBACK_WORKERS)
        self.assertEqual(workers.FALLBACK_WORKERS, 2)

    def test_no_ram_at_all_returns_fallback(self):
        # free_mb=0: пам'яті немає взагалі, але визначення вдалося — має бути мінімум.
        workers_pick = workers.pick_workers(cores=8, free_mb=0)
        self.assertEqual(workers_pick, workers.MIN_WORKERS)

    def test_result_always_within_bounds(self):
        for cores in (None, 0, 1, 2, 4, 8, 64, 256):
            for free_mb in (None, 0, 512, 2048, 4096, 16 * 1024, 128 * 1024):
                workers_pick = workers.pick_workers(cores=cores, free_mb=free_mb)
                self.assertGreaterEqual(workers_pick, workers.MIN_WORKERS)
                self.assertLessEqual(workers_pick, workers.MAX_WORKERS)
    def test_reads_system_when_not_given(self):
        # Без аргументів читає реальні показники системи.
        workers_pick = workers.pick_workers()
        self.assertGreaterEqual(workers_pick, workers.MIN_WORKERS)
        self.assertLessEqual(workers_pick, workers.MAX_WORKERS)

    def test_free_ram_mb_returns_int_or_none(self):
        value = workers.free_ram_mb()
        self.assertTrue(value is None or isinstance(value, int))
        if value is not None:
            self.assertGreater(value, 0)

    def test_cpu_count_returns_positive_int_or_none(self):
        value = workers.cpu_count()
        self.assertTrue(value is None or (isinstance(value, int) and value > 0))


class RunParallelTests(unittest.TestCase):
    """run_parallel() виконує завдання паралельно, порядок результатів не змінює."""

    def test_results_keep_order(self):
        import time

        def job(n):
            # Завдання з різним часом виконання: якби порядок визначався часом,
            # результати перемішалися б.
            time.sleep(0.05 * (5 - n))
            return n

        results = workers.run_parallel([lambda n=n: job(n) for n in range(5)], workers=5)
        self.assertEqual(results, [0, 1, 2, 3, 4])

    def test_empty_list(self):
        self.assertEqual(workers.run_parallel([]), [])

    def test_single_job(self):
        self.assertEqual(workers.run_parallel([lambda: "ok"]), ["ok"])

    def test_one_failure_does_not_break_others(self):
        def boom():
            raise RuntimeError("помилка")

        results = workers.run_parallel([lambda: 1, boom, lambda: 3], workers=3)
        self.assertEqual(results[0], 1)
        self.assertIsInstance(results[1], RuntimeError)
        self.assertEqual(results[2], 3)

    def test_workers_limit_is_respected(self):
        import threading

        active = []
        peak = [0]
        lock = threading.Lock()

        def job():
            with lock:
                active.append(1)
                peak[0] = max(peak[0], len(active))
            import time
            time.sleep(0.05)
            with lock:
                active.pop()
            return 1

        workers.run_parallel([job] * 8, workers=3)
        self.assertLessEqual(peak[0], 3)

    def test_actually_runs_in_parallel(self):
        import time

        def job():
            time.sleep(0.2)
            return 1

        t0 = time.perf_counter()
        workers.run_parallel([job] * 4, workers=4)
        dt = time.perf_counter() - t0
        # послідовно було б 0,8 с; паралельно — близько 0,2 с
        self.assertLess(dt, 0.6)

    def test_single_worker_still_works(self):
        results = workers.run_parallel([lambda: "a", lambda: "b"], workers=1)
        self.assertEqual(results, ["a", "b"])


if __name__ == "__main__":
    unittest.main()
