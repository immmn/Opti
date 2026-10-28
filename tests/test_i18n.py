"""Тести системи перекладу: паритет ключів, збереження мови, миттєве перемикання вікна.

Ключова вимога — жодного «сирого» ключа не має потрапити в інтерфейс: якщо ключ
забули внести в словник, користувач побачить `some.key` замість тексту. Тому тест
перевіряє не лише наявність ключів у JSON, а й те, що сторінки, меню й твіки
справді показують перекладені рядки після `set_language()`.
"""

import json
import os
import sys
import unittest
from unittest import mock

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from opti import cleaner, i18n, tweaks  # noqa: E402
from tests import tkshare  # noqa: E402


def setUpModule():
    tkshare.shared_root()


def tearDownModule():
    tkshare.destroy_shared()
    i18n.set_language("uk")


class LanguageDataTests(unittest.TestCase):
    """Словники: однакові ключі, без порожніх значень, без «сирих» ключів у значеннях."""

    def test_both_languages_have_identical_keys(self):
        uk, en = i18n.load_dict("uk"), i18n.load_dict("en")
        self.assertEqual(sorted(uk), sorted(en), "набори ключів uk і en мають збігатися на 100%")

    def test_no_empty_values(self):
        for lang in i18n.LANGUAGES:
            empty = [key for key, value in i18n.load_dict(lang).items() if not str(value).strip()]
            self.assertEqual(empty, [], f"порожні значення в {lang}")

    def test_uk_is_default_language(self):
        self.assertEqual(i18n.DEFAULT_LANG, "uk", "мова за замовчуванням — українська")
        self.assertEqual(i18n.normalize(None), "uk")
        self.assertEqual(i18n.normalize(""), "uk")

    def test_unknown_language_falls_back_to_default(self):
        self.assertEqual(i18n.normalize("de"), "uk")

    def test_fallback_for_missing_key(self):
        """Невідомий ключ повертається як є: прогалину видно на екрані й у тестах."""
        self.assertEqual(i18n.t("no.such.key.at.all"), "no.such.key.at.all")

    def test_fallback_uses_ukrainian_value_when_provided(self):
        self.assertEqual(i18n.t("no.such.key.at.all", "Запасний текст"), "Запасний текст")

    def test_fallback_key_is_itself_in_other_language(self):
        i18n.set_language("en")
        self.addCleanup(i18n.set_language, "uk")
        self.assertEqual(i18n.t("no.such.key.at.all"), "no.such.key.at.all")

    def test_values_have_no_unexpanded_placeholders(self):
        """Значення не можуть містити `{name}` у вигляді, який не підставляється: лише узгоджені плейсхолдери."""
        import re
        allowed = re.compile(r"\{[a-z_]+\}")
        for lang in i18n.LANGUAGES:
            for key, value in i18n.load_dict(lang).items():
                stripped = allowed.sub("", str(value))
                self.assertNotIn("{", stripped, f"непідстановлений плейсхолдер у {lang}: {key}")

    def test_placeholders_match_between_languages(self):
        import re
        pattern = re.compile(r"\{([a-z_]+)\}")
        uk, en = i18n.load_dict("uk"), i18n.load_dict("en")
        for key in uk:
            self.assertEqual(sorted(pattern.findall(uk[key])), sorted(pattern.findall(en[key])),
                             f"плейсхолдери ключа {key} мають збігатися в обох мовах")

    def test_dict_is_cached_not_reparsed(self):
        first = i18n.load_dict("uk")
        self.assertIs(first, i18n.load_dict("uk"), "словник читається з диска один раз")


class TweakTranslationTests(unittest.TestCase):
    """Усі 31 оптимізація мають перекладені назву й опис у двох мовах."""

    def setUp(self):
        i18n.set_language("uk")
        self.addCleanup(i18n.set_language, "uk")

    def test_every_tweak_has_translated_name_and_desc(self):
        for tweak in tweaks.TWEAKS:
            for lang in i18n.LANGUAGES:
                i18n.set_language(lang)
                with self.subTest(tweak=tweak.id, lang=lang):
                    self.assertTrue(i18n.t(f"tweak.{tweak.id}.name").strip(), f"порожня назва {tweak.id}")
                    self.assertTrue(i18n.t(f"tweak.{tweak.id}.desc").strip(), f"порожній опис {tweak.id}")

    def test_tweak_key_matches_id(self):
        for tweak in tweaks.TWEAKS:
            with self.subTest(tweak=tweak.id):
                i18n.set_language("uk")
                self.assertNotIn(tweak.id, tweak.localized_name,
                                 "у значенні не має бути сирого ключа")

    def test_localized_helpers_follow_language(self):
        tweak = tweaks.TWEAK_BY_ID["game_dvr"]
        i18n.set_language("uk")
        self.assertEqual(tweak.localized_name, i18n.t("tweak.game_dvr.name"))
        i18n.set_language("en")
        self.assertEqual(tweak.localized_name, i18n.t("tweak.game_dvr.name"))
        self.assertEqual(tweak.localized_desc, i18n.t("tweak.game_dvr.desc"))
        i18n.set_language("uk")

    def test_translated_name_does_not_look_like_key(self):
        for lang in i18n.LANGUAGES:
            i18n.set_language(lang)
            for tweak in tweaks.TWEAKS:
                with self.subTest(tweak=tweak.id, lang=lang):
                    name = i18n.t(f"tweak.{tweak.id}.name")
                    self.assertNotRegex(name, r"^tweak\.", "у назві замість перекладу видно ключ")

    def test_categories_and_notes_translated(self):
        """Українські значення словника збігаються з текстом у коді (цим тримається сумісність),
        а в англійській — зовсім інші."""
        for category in tweaks.CATEGORY_ORDER:
            with self.subTest(category=category):
                i18n.set_language("uk")
                self.assertEqual(tweaks.category_title(category), category)
                i18n.set_language("en")
                title = tweaks.category_title(category)
                self.assertNotEqual(title, category)
                self.assertTrue(title.strip())
        for note in tweaks.NOTES:
            with self.subTest(note=note):
                i18n.set_language("uk")
                self.assertEqual(i18n.t(f"note.{note}", tweaks.NOTES[note]), tweaks.NOTES[note])
                i18n.set_language("en")
                self.assertNotEqual(i18n.t(f"note.{note}", tweaks.NOTES[note]), tweaks.NOTES[note])
        i18n.set_language("uk")

    def test_profiles_translated(self):
        for pid, profile in tweaks.PROFILES.items():
            i18n.set_language("uk")
            with self.subTest(profile=pid, lang="uk"):
                self.assertEqual(tweaks.profile_name(pid), profile["name"])
            i18n.set_language("en")
            with self.subTest(profile=pid, lang="en"):
                self.assertNotEqual(tweaks.profile_name(pid), profile["name"])
                self.assertNotEqual(tweaks.profile_desc(pid), profile["desc"])
                self.assertTrue(tweaks.profile_name(pid).strip())
        i18n.set_language("uk")

    def test_navigation_titles_translated(self):
        from opti.ui import app as app_module
        for key in ("overview", "cleaner", "tweaks", "settings", "network"):
            i18n.set_language("uk")
            with self.subTest(page=key, lang="uk"):
                self.assertEqual(app_module.page_title(key), app_module.TITLES[key][0])
            i18n.set_language("en")
            with self.subTest(page=key, lang="en"):
                title = app_module.page_title(key)
                self.assertNotEqual(title, app_module.TITLES[key][0])
                self.assertFalse(title.startswith("nav."))
        i18n.set_language("uk")

    def test_section_titles_translated(self):
        from opti.ui import app as app_module
        for section, _ in app_module.SECTIONS:
            with self.subTest(section=section):
                self.assertNotEqual(app_module.section_title(section), section)
                self.assertFalse(app_module.section_title(section).startswith("sec."))

    def test_unavailable_reason_translated(self):
        class _Ctx:
            build = 0
            admin = False
        reason = tweaks.TWEAKS[0].available(_Ctx())[1]
        self.assertTrue(reason)
        self.assertNotIn("tweak.", reason)
        self.assertNotIn("reason.", reason)


class CleanerTranslationTests(unittest.TestCase):
    """Назви категорій очищення — теж ключі, а не готові тексти."""

    def setUp(self):
        i18n.set_language("uk")
        self.addCleanup(i18n.set_language, "uk")

    def test_every_category_translated(self):
        for cat in cleaner.CATEGORIES:
            for lang in i18n.LANGUAGES:
                i18n.set_language(lang)
                with self.subTest(category=cat.key, lang=lang):
                    self.assertTrue(i18n.t(f"clean.{cat.key}.name").strip())
                    self.assertTrue(i18n.t(f"clean.{cat.key}.desc").strip())

    def test_category_localized_name_property(self):
        cat = cleaner.CATEGORY_BY_KEY["temp"]
        i18n.set_language("uk")
        self.assertEqual(cat.localized_name, i18n.t("clean.temp.name"))
        i18n.set_language("en")
        self.assertEqual(cat.localized_name, i18n.t("clean.temp.name"))
        self.assertNotEqual(cat.name, i18n.t("clean.temp.name"))


class LanguageSettingTests(unittest.TestCase):
    """Вибір мови зберігається в settings.json і не ламає білий список ключів."""

    def test_default_language_in_settings(self):
        from opti.settings import DEFAULTS
        self.assertEqual(DEFAULTS["language"], "uk")

    def test_language_roundtrip_through_settings_file(self):
        import tempfile
        from opti.settings import Settings
        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "settings.json")
            settings = Settings(path)
            self.assertEqual(settings["language"], "uk", "новий користувач має отримати українську")
            settings["language"] = "en"
            self.assertEqual(Settings(path)["language"], "en", "мова мусить пережити перезапуск")

    def test_unknown_language_from_file_falls_back(self):
        import tempfile
        from opti.settings import Settings
        with tempfile.TemporaryDirectory() as folder:
            path = os.path.join(folder, "settings.json")
            with open(path, "w", encoding="utf-8") as f:
                json.dump({"language": "fr"}, f)
            self.assertEqual(Settings(path)["language"], "uk")


class LanguageSwitchUiTests(unittest.TestCase):
    """Миттєве перемикання мови у відкритому вікні: меню, топбар, активна вкладка, кеш сторінок."""

    @classmethod
    def setUpClass(cls):
        from tests.isolation import redirect_user_data
        redirect_user_data()
        from opti.ui import app as app_module
        from opti.ui import widgets as w
        cls.app_module = app_module
        w.apply_theme(w.DARK)
        cls.orig_settings = app_module.Settings
        cls.orig_history = app_module.History
        cls.orig_heal = app_module.settings_module.heal_autostart
        app_module.Settings = lambda: cls._settings()
        app_module.History = lambda: cls.orig_history(path="")
        app_module.settings_module.heal_autostart = lambda reg, s: None
        with mock.patch("tkinter.Tk", return_value=tkshare.shared_root()):
            cls.app = app_module.App("overview", hidden=True)
        cls.app.stop_tray()

    @classmethod
    def tearDownClass(cls):
        i18n.set_language("uk")
        cls.app_module.Settings, cls.app_module.History = cls.orig_settings, cls.orig_history
        cls.app_module.settings_module.heal_autostart = cls.orig_heal
        tkshare.clear_dialogs(cls.app.root)

    @staticmethod
    def _settings():
        return {
            "theme": "dark", "accent": "brand", "animations": False, "tray": False,
            "minimize_to_tray": True, "tray_hint_shown": False, "autostart": False,
            "autostart_cmd": "", "run_as_admin": False, "auto_clean": "off",
            "last_auto_clean": 0, "low_disk_alert": True, "last_disk_alert": 0,
            "game_mode": False, "game_priority": True, "game_background": True,
            "game_power": True, "game_extra": [], "always_on_top": False,
            "always_on_top_combo": "win+ctrl+t", "first_run_done": True, "language": "uk",
        }

    def setUp(self):
        tkshare.clear_dialogs(self.app.root)
        i18n.set_language("uk")
        self.app.settings["language"] = "uk"
        self.app.show("overview")

    def _texts(self, widget):
        """Увесь видимий текст піддерева: без «сирих» ключів і без кирилиці після перемикання."""
        out = []
        stack = [widget]
        while stack:
            item = stack.pop()
            try:
                value = item.cget("text")
            except Exception:
                value = ""
            if value:
                out.append(str(value))
            stack.extend(item.winfo_children())
        return out

    def test_sidebar_follows_language(self):
        self.app.apply_language("en")
        self.addCleanup(self._back_to_uk)
        joined = " ".join(self.app.sidebar.labels())
        self.assertNotIn("tweak.", joined)
        self.assertIn("Optimization", joined)

    def test_sidebar_returns_to_ukrainian(self):
        self.app.apply_language("en")
        self.app.apply_language("uk")
        self.assertIn("Оптимізація", " ".join(self.app.sidebar.labels()))

    def test_topbar_and_page_title_are_translated(self):
        self.app.apply_language("en")
        self.addCleanup(self._back_to_uk)
        self.assertEqual(self.app.crumb_title.get(), "Overview")
        self.app.show("settings")
        self.assertEqual(self.app.crumb_title.get(), "Settings")

    def test_active_page_has_no_raw_keys(self):
        self.app.show("tweaks")
        self.app.apply_language("en")
        self.addCleanup(self._back_to_uk)
        texts = self._texts(self.app.pages["tweaks"])
        joined = " ".join(texts)
        self.assertNotIn("tweak.", joined, "у списку оптимізацій видно сирі ключі")
        self.assertNotIn("cat.", joined, " назви категорій видно сирими ключами")
        self.assertNotIn("settings.", joined)

    def test_active_page_returns_to_ukrainian_without_reopen(self):
        self.app.show("tweaks")
        self.app.apply_language("en")
        self.app.apply_language("uk")
        joined = " ".join(self._texts(self.app.pages["tweaks"]))
        self.assertNotIn("tweak.", joined)
        self.assertTrue(any("Оптимізація" in text or "Застосувати" in text for text in self._texts(self.app.pages["tweaks"])),
                        "після повернення на українську сторінка має показувати українські написи")

    def test_cached_pages_are_dropped(self):
        """Фонові сторінки зі старою мовою не залишаються в кеші."""
        self.app.show("cleaner")
        self.app.show("overview")
        self.assertIn("cleaner", self.app.pages)
        self.app.apply_language("en")
        self.assertNotIn("cleaner", self.app.pages,
                         "сторінка зі старою мовою має бути скинута, а не показуватися як є")

    def test_apply_language_reopens_active_page(self):
        self.app.show("settings")
        page_before = self.app.pages["settings"]
        self.app.apply_language("en")
        self.assertIsNot(self.app.pages["settings"], page_before)
        self.assertEqual(self.app.current, "settings")

    def test_apply_language_persists_choice(self):
        self.app.apply_language("en")
        self.assertEqual(self.app.settings["language"], "en")
        self.app.apply_language("uk")
        self.assertEqual(self.app.settings["language"], "uk")

    def test_english_interface_has_no_cyrillic_left(self):
        """Після перемикання на англійську в меню й топбарі не лишається кирилиці."""
        self.app.apply_language("en")
        self.addCleanup(self._back_to_uk)
        texts = list(self.app.sidebar.labels())
        texts.append(self.app.crumb_title.get())
        for text in texts:
            self.assertFalse(any("Ѐ" <= ch <= "ӿ" for ch in text), f"у англійському режимі лишилася кирилиця: {text}")

    def test_english_pages_have_no_cyrillic_in_localized_parts(self):
        """Жодна сторінка в англійській мові не має лишати кирилиці у видимому тексті."""
        from opti.ui import app as app_module
        self.app.apply_language("en")
        self.addCleanup(self._back_to_uk)
        checked = 0
        for key, _title, _icon in app_module.PAGES:
            with self.subTest(page=key):
                self.app.show(key)
                texts = self._texts(self.app.pages[key])
                self.assertTrue(texts, f"сторінка {key} порожня — перевіряти нічого")
                for text in texts:
                    checked += 1
                    self.assertFalse(any("Ѐ" <= ch <= "ӿ" for ch in text),
                                     f"на сторінці {key} лишилася кирилиця: {text}")
        self.assertGreater(checked, 400, "перевіряти треба реальний текст усіх сторінок")

    def test_no_raw_keys_anywhere_in_open_window(self):
        """Жоден ключ словника не має потрапити в видимий текст вікна."""
        self.app.apply_language("en")
        self.addCleanup(self._back_to_uk)
        checked = 0
        for key in ("overview", "tweaks", "settings", "cleaner"):
            self.app.show(key)
            for text in self._texts(self.app.pages[key]):
                checked += 1
                self.assertNotRegex(text, r"\b(nav|sec|cat|note|tweak|profile|clean|page|wz|tw|set|common)\.\w+",
                                    f"у вікні видно сирий ключ: {text}")
        self.assertGreater(checked, 100, "перевіряти треба реальний текст, а не порожні сторінки")

    def test_page_headers_translated(self):
        """Заголовки сторінок беруться зі словника й перемикаються разом із мовою."""
        cases = {"tweaks": ("Оптимізація", "Optimization"),
                 "settings": ("Налаштування", "Settings"),
                 "cleaner": ("Очищення", "Cleanup")}
        for key, (uk, en) in cases.items():
            with self.subTest(page=key):
                i18n.set_language("uk")
                self.app.apply_language("uk")
                self.app.show(key)
                self.assertIn(uk, self._page_title_texts(key))
                i18n.set_language("en")
                self.app.apply_language("en")
                self.app.show(key)
                self.assertIn(en, self._page_title_texts(key))
        self.app.apply_language("uk")

    def _page_title_texts(self, key):
        """Текст заголовка сторінки: підписи блоку, створеного в page_header."""
        head = self.app.pages[key].header_tile.master
        out = []
        stack = list(head.winfo_children())
        while stack:
            widget = stack.pop(0)
            try:
                value = widget.cget("text")
            except Exception:
                value = ""
            if value:
                out.append(str(value))
            stack.extend(widget.winfo_children())
        return out

    def _back_to_uk(self):
        self.app.apply_language("uk")