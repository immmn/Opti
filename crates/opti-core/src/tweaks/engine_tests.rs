//! Тести рушія оптимізацій на підставній системі: повний цикл «застосувати → відкотити».

use super::super::catalog::tweak;
use super::super::fake::FakeSys;
use super::*;

#[test]
fn secedit_dirs_are_unique() {
    assert_ne!(secedit_dir(), secedit_dir());
}

fn env() -> Env {
    Env { admin: true, battery: false, build: 26_100, hardware: Some(Hardware::default()), commands: true }
}

fn t(id: &str) -> &'static Tweak {
    tweak(id).expect("є в каталозі")
}

#[test]
fn registry_tweak_round_trip_restores_the_exact_previous_state() {
    let mut sys = FakeSys::new();
    // Користувач колись сам поставив 250 мс: відкат має повернути саме 250, а не стандарт 400.
    sys.set(Hive::CurrentUser, r"Control Panel\Desktop", "MenuShowDelay", RegValue::sz("250"));
    let before = sys.snapshot();
    let mut j = Journal::default();
    apply(t("menu_delay"), &mut sys, &env(), &mut j).expect("застосовано");
    assert!(is_applied(t("menu_delay"), &sys, &env()));
    assert!(j.has("menu_delay"));
    revert(t("menu_delay"), &mut sys, &env(), &mut j).expect("відкочено");
    assert_eq!(sys.snapshot(), before);
    assert!(!j.has("menu_delay"));
}

#[test]
fn revert_writes_only_the_values_of_the_tweak_itself() {
    // Журнал лежить у теці користувача: будь-яка його програма може дописати туди чужий ключ,
    // а відкат іде з правами адміністратора.
    let run = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run";
    let mut sys = FakeSys::new();
    sys.set(Hive::CurrentUser, r"Control Panel\Desktop", "MenuShowDelay", RegValue::sz("250"));
    let mut j = Journal::default();
    apply(t("menu_delay"), &mut sys, &env(), &mut j).expect("застосовано");
    let mut saved = j.get("menu_delay").and_then(Value::as_array).cloned().expect("збережено");
    saved.push(json!({ "hive": "HKLM", "key": run, "name": "Evil", "value": RegValue::sz(r"C:\evil.exe") }));
    j.set("menu_delay", Value::Array(saved));
    assert!(revert(t("menu_delay"), &mut sys, &env(), &mut j).is_err());
    assert!(sys.get(Hive::LocalMachine, run, "Evil").is_none(), "чужий ключ із журналу не записано");
    assert!(is_applied(t("menu_delay"), &sys, &env()));
}

#[test]
fn missing_values_are_deleted_again_on_revert() {
    let mut sys = FakeSys::new();
    let mut j = Journal::default();
    apply(t("web_search"), &mut sys, &env(), &mut j).expect("застосовано");
    assert!(sys
        .get(Hive::CurrentUser, r"Software\Microsoft\Windows\CurrentVersion\Search", "BingSearchEnabled")
        .is_some());
    revert(t("web_search"), &mut sys, &env(), &mut j).expect("відкочено");
    assert!(sys.snapshot().is_empty(), "{:?}", sys.snapshot());
}

#[test]
fn revert_without_a_journal_entry_restores_windows_defaults() {
    let mut sys = FakeSys::new();
    sys.set(Hive::CurrentUser, r"Control Panel\Desktop", "MenuShowDelay", RegValue::sz("100"));
    let mut j = Journal::default();
    revert(t("menu_delay"), &mut sys, &env(), &mut j).expect("відкочено");
    let value = sys.get(Hive::CurrentUser, r"Control Panel\Desktop", "MenuShowDelay");
    assert!(value.is_some_and(|v| v.matches(&Want::Sz("400"))));
}

#[test]
fn a_failed_write_rolls_back_what_was_already_written() {
    let mut sys = FakeSys::new();
    sys.denied.insert((Hive::CurrentUser, r"control panel\mouse".into(), "mousethreshold2".into()));
    let mut j = Journal::default();
    assert!(apply(t("mouse_accel"), &mut sys, &env(), &mut j).is_err());
    assert!(sys.snapshot().is_empty(), "записане до збою повернуто");
    assert!(!j.has("mouse_accel"), "без успіху запису в журналі немає");
}

#[test]
fn applying_twice_keeps_the_original_backup() {
    let mut sys = FakeSys::new();
    sys.set(Hive::CurrentUser, r"Control Panel\Desktop", "MenuShowDelay", RegValue::sz("250"));
    let mut j = Journal::default();
    apply(t("menu_delay"), &mut sys, &env(), &mut j).expect("1");
    apply(t("menu_delay"), &mut sys, &env(), &mut j).expect("2");
    revert(t("menu_delay"), &mut sys, &env(), &mut j).expect("відкат");
    let value = sys.get(Hive::CurrentUser, r"Control Panel\Desktop", "MenuShowDelay");
    assert!(value.is_some_and(|v| v.matches(&Want::Sz("250"))));
}

#[test]
fn values_written_as_another_type_still_count() {
    let mut sys = FakeSys::new();
    sys.set(
        Hive::CurrentUser,
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced",
        "HideFileExt",
        RegValue::sz("0"),
    );
    assert!(is_applied(t("show_ext"), &sys, &env()));
}

#[test]
fn ucpd_protected_value_falls_back_to_secedit() {
    let mut sys = FakeSys::new();
    sys.denied.insert((Hive::LocalMachine, r"software\policies\microsoft\dsh".into(), "allownewsandinterests".into()));
    let mut j = Journal::default();
    apply(t("widgets"), &mut sys, &env(), &mut j).expect("через secedit");
    assert!(sys.commands.iter().any(|c| c.starts_with("secedit /configure")), "{:?}", sys.commands);
}

#[test]
fn ucpd_revert_falls_back_to_secedit_when_denied() {
    let key = r"software\policies\microsoft\dsh";
    let mut sys = FakeSys::new();
    sys.denied.insert((Hive::LocalMachine, key.into(), "allownewsandinterests".into()));
    let mut j = Journal::default();
    apply(t("widgets"), &mut sys, &env(), &mut j).expect("через secedit");
    let before = sys.commands.iter().filter(|c| c.starts_with("secedit /configure")).count();
    // Значення раніше не було (журнал null): драйвер не дає ні записати, ні видалити.
    revert(t("widgets"), &mut sys, &env(), &mut j).expect("відкат через secedit");
    let after = sys.commands.iter().filter(|c| c.starts_with("secedit /configure")).count();
    assert_eq!(after, before + 1, "{:?}", sys.commands);
    assert!(!j.has("widgets"));
}

#[test]
fn power_plan_switches_and_returns_to_the_previous_scheme() {
    let mut sys = FakeSys::new();
    let mut j = Journal::default();
    let tw = t("power_plan");
    assert!(!state(tw, &mut sys, &env(), &j));
    apply(tw, &mut sys, &env(), &mut j).expect("застосовано");
    assert_eq!(sys.active_scheme, HIGH);
    assert!(state(tw, &mut sys, &env(), &j));
    revert(tw, &mut sys, &env(), &mut j).expect("відкочено");
    assert_eq!(sys.active_scheme, BALANCED);
}

#[test]
fn hidden_high_performance_plan_is_created_and_removed_again() {
    let mut sys = FakeSys::new();
    sys.schemes = vec![BALANCED.into()]; // ноутбук із Modern Standby
    let mut j = Journal::default();
    apply(t("power_plan"), &mut sys, &env(), &mut j).expect("застосовано");
    assert_eq!(sys.schemes.len(), 2);
    revert(t("power_plan"), &mut sys, &env(), &mut j).expect("відкочено");
    assert_eq!(sys.schemes, vec![BALANCED.to_string()], "створена Opti схема прибрана");
    assert!(!j.has("_created_power_plans"));
}

#[test]
fn services_return_to_their_previous_start_mode() {
    let mut sys = FakeSys::new();
    sys.service("Fax", 3);
    sys.service("MapsBroker", 2);
    sys.set(
        Hive::LocalMachine,
        r"SYSTEM\CurrentControlSet\Services\MapsBroker",
        "DelayedAutostart",
        RegValue::dword(1),
    );
    sys.service("TrkWks", 4); // вимкнули ще до Opti
    let mut j = Journal::default();
    let tw = t("svc_rare");
    apply(tw, &mut sys, &env(), &mut j).expect("застосовано");
    assert!(is_applied(tw, &sys, &env()));
    revert(tw, &mut sys, &env(), &mut j).expect("відкочено");
    let start = |s: &str| {
        sys.read(Hive::LocalMachine, &format!(r"SYSTEM\CurrentControlSet\Services\{s}"), "Start")
            .and_then(|v| v.as_dword())
    };
    assert_eq!((start("Fax"), start("MapsBroker"), start("TrkWks")), (Some(3), Some(2), Some(4)));
    assert!(sys.commands.iter().any(|c| c == "sc config MapsBroker start= delayed-auto"), "{:?}", sys.commands);
    assert!(!sys.commands.iter().any(|c| c == "sc start TrkWks"), "вимкнену до Opti службу не запускаємо");
}

#[test]
fn missing_services_make_the_tweak_unavailable() {
    let sys = FakeSys::new();
    assert_eq!(available(t("diagtrack"), &sys, &env()), Err(Reason::NotFound));
}

#[test]
fn hardware_dependent_services_follow_the_hardware() {
    let mut sys = FakeSys::new();
    sys.service("Spooler", 2);
    let mut e = env();
    assert_eq!(available(t("svc_print"), &sys, &e), Ok(()));
    e.hardware = Some(Hardware { printer: true, ..Default::default() });
    assert_eq!(available(t("svc_print"), &sys, &e), Err(Reason::HasPrinter));
    e.hardware = None;
    assert_eq!(available(t("svc_print"), &sys, &e), Err(Reason::HardwareUnknown));
    // Уже вимкнену службу завжди можна повернути.
    sys.service("Spooler", 4);
    assert_eq!(available(t("svc_print"), &sys, &e), Ok(()));
}

#[test]
fn hibernation_disabled_before_opti_stays_disabled() {
    let mut sys = FakeSys::new();
    sys.set(Hive::LocalMachine, POWER_KEY, "HibernateEnabled", RegValue::dword(0));
    let mut j = Journal::default();
    apply(t("hibernation"), &mut sys, &env(), &mut j).expect("застосовано");
    revert(t("hibernation"), &mut sys, &env(), &mut j).expect("відкочено");
    assert!(sys.commands.iter().any(|c| c == "powercfg /hibernate off"));
    assert!(!sys.commands.iter().any(|c| c == "powercfg /hibernate on"));
}

#[test]
fn directx_setting_keeps_the_other_settings() {
    let mut sys = FakeSys::new();
    sys.set(Hive::CurrentUser, DX_KEY, DX_VALUE, RegValue::sz("AutoHDREnable=1;VRROptimizeEnable=0;"));
    let mut j = Journal::default();
    let tw = t("windowed_opt");
    apply(tw, &mut sys, &env(), &mut j).expect("застосовано");
    let read = |sys: &FakeSys| sys.read(Hive::CurrentUser, DX_KEY, DX_VALUE).and_then(|v| v.as_string());
    assert_eq!(read(&sys).as_deref(), Some("AutoHDREnable=1;VRROptimizeEnable=0;SwapEffectUpgradeEnable=1;"));
    revert(tw, &mut sys, &env(), &mut j).expect("відкочено");
    assert_eq!(read(&sys).as_deref(), Some("AutoHDREnable=1;VRROptimizeEnable=0;"));
}

#[test]
fn classic_menu_creates_and_removes_its_key() {
    let mut sys = FakeSys::new();
    let mut j = Journal::default();
    apply(t("classic_menu"), &mut sys, &env(), &mut j).expect("застосовано");
    assert!(is_applied(t("classic_menu"), &sys, &env()));
    revert(t("classic_menu"), &mut sys, &env(), &mut j).expect("відкочено");
    assert!(!is_applied(t("classic_menu"), &sys, &env()));
    assert!(sys.snapshot().is_empty());
}

#[test]
fn windows_version_and_test_mode_limit_availability() {
    let sys = FakeSys::new();
    let mut e = env();
    e.build = 19_045; // Windows 10
    assert_eq!(available(t("classic_menu"), &sys, &e), Err(Reason::Win11Only));
    assert_eq!(available(t("recall"), &sys, &e), Err(Reason::Win11Only));
    e.build = 22_631; // Windows 11 23H2: Recall лише з 24H2
    assert_eq!(available(t("classic_menu"), &sys, &e), Ok(()));
    assert_eq!(available(t("recall"), &sys, &e), Err(Reason::NewerWindows));
    e.build = 26_100;
    e.commands = false;
    assert_eq!(available(t("power_plan"), &sys, &e), Err(Reason::TestMode));
    assert_eq!(available(t("menu_delay"), &sys, &e), Ok(()));
}

#[test]
fn guid_is_found_in_localized_output() {
    let out = "GUID схеми живлення: 381B4222-F694-41F0-9685-FF5BB260DF2E  (Збалансований)";
    assert_eq!(find_guid(out).as_deref(), Some(BALANCED));
    assert_eq!(find_guid("немає"), None);
}

#[test]
fn recommendation_depends_on_the_battery() {
    let mut e = env();
    assert!(is_recommended(t("power_plan"), &e));
    e.battery = true;
    assert!(!is_recommended(t("power_plan"), &e));
}

#[test]
fn unreadable_values_stop_changes_but_missing_values_can_be_created() {
    let mut sys = FakeSys::new();
    let mut j = Journal::default();
    sys.unreadable = true;
    for id in ["menu_delay", "windowed_opt", "hibernation"] {
        assert!(apply(t(id), &mut sys, &env(), &mut j).is_err());
        assert!(!j.has(id));
    }
    assert!(sys.snapshot().is_empty() && sys.commands.is_empty());
    sys.unreadable = false;
    apply(t("menu_delay"), &mut sys, &env(), &mut j).expect("відсутнє");
}

#[test]
fn backup_failure_prevents_the_first_write() {
    let dir = crate::testutil::TempDir::new("prewrite");
    let path = dir.path().join("backup.json");
    std::fs::create_dir(dir.path().join("backup.json.tmp")).expect("тека");
    let mut j = Journal::load_checked(&path).expect("журнал");
    let mut sys = FakeSys::new();
    assert!(apply(t("menu_delay"), &mut sys, &env(), &mut j).is_err());
    assert!(sys.snapshot().is_empty() && !path.exists());
    assert!(!j.has("menu_delay"));
}

#[test]
fn failed_rollback_keeps_the_backup_on_disk_and_reports_both_errors() {
    let dir = crate::testutil::TempDir::new("rollback");
    let path = dir.path().join("backup.json");
    let mut j = Journal::load_checked(&path).expect("журнал");
    let mut sys = FakeSys::new();
    sys.denied.insert((Hive::CurrentUser, r"control panel\mouse".into(), "mousethreshold2".into()));
    sys.fail_delete = true;
    let error = apply(t("mouse_accel"), &mut sys, &env(), &mut j).expect_err("збій");
    assert!(Journal::load(&path).has("mouse_accel"));
    assert!(error.contains("access denied") && error.contains("delete failed"));
    // Два значення лишилися нашими: зміну видно, і її можна вимкнути.
    let journal = Journal::load(&path);
    assert!(state(t("mouse_accel"), &mut sys, &env(), &journal));
    assert!(is_partial(t("mouse_accel"), &sys, &env(), &journal, true));
    sys.fail_delete = false;
    sys.denied.clear();
    revert(t("mouse_accel"), &mut sys, &env(), &mut Journal::load(&path)).expect("відкат");
    assert!(sys.snapshot().is_empty());
}

#[test]
fn reapply_rolls_back_to_the_state_before_the_retry() {
    let mut sys = FakeSys::new();
    let mut j = Journal::default();
    apply(t("mouse_accel"), &mut sys, &env(), &mut j).expect("перша зміна");
    let original = j.clone();
    sys.set(Hive::CurrentUser, r"Control Panel\Mouse", "MouseSpeed", RegValue::sz("2"));
    let before = sys.snapshot();
    sys.denied.insert((Hive::CurrentUser, r"control panel\mouse".into(), "mousethreshold2".into()));
    assert!(apply(t("mouse_accel"), &mut sys, &env(), &mut j).is_err());
    assert_eq!(sys.snapshot(), before);
    assert_eq!(j, original);
}

#[test]
fn reverting_a_service_that_already_runs_succeeds() {
    let mut sys = FakeSys::new();
    sys.service("MapsBroker", 2);
    let mut j = Journal::default();
    let tw = t("svc_rare");
    apply(tw, &mut sys, &env(), &mut j).expect("застосовано");
    sys.already_running = true;
    revert(tw, &mut sys, &env(), &mut j).expect("служба працює — відкат вдався");
    assert!(!j.has("svc_rare"));
    assert_eq!(service_start(&sys, "MapsBroker"), Some(2));
}

#[test]
fn partial_service_group_can_be_reverted() {
    let mut sys = FakeSys::new();
    let mut j = Journal::default();
    let tw = t("svc_rare");
    let services = ["Fax", "RetailDemo", "MapsBroker", "WMPNetworkSvc", "TrkWks"];
    for name in services {
        sys.service(name, 3);
    }
    sys.failing.push("sc config TrkWks".into());
    assert!(apply(tw, &mut sys, &env(), &mut j).is_err());
    assert!(!is_applied(tw, &sys, &env()));
    assert!(state(tw, &mut sys, &env(), &j));
    sys.failing.clear();
    revert(tw, &mut sys, &env(), &mut j).expect("відкат");
    for name in services {
        assert_eq!(service_start(&sys, name), Some(3));
    }
}

#[test]
fn a_start_mode_the_user_changed_after_opti_is_what_revert_returns() {
    let key = |s: &str| format!(r"SYSTEM\CurrentControlSet\Services\{s}");
    let mut sys = FakeSys::new();
    sys.service("Fax", 2);
    sys.service("MapsBroker", 2);
    sys.set(Hive::LocalMachine, &key("MapsBroker"), "DelayedAutostart", RegValue::dword(1));
    sys.service("TrkWks", 4); // вимкнули ще до Opti
    let mut j = Journal::default();
    let tw = t("svc_rare");
    apply(tw, &mut sys, &env(), &mut j).expect("1");
    // Одну службу користувач повернув сам, решта лишилися вимкненими.
    sys.service("Fax", 3);
    apply(tw, &mut sys, &env(), &mut j).expect("2");
    sys.commands.clear();
    revert(tw, &mut sys, &env(), &mut j).expect("відкат");
    assert_eq!(["Fax", "MapsBroker", "TrkWks"].map(|s| service_start(&sys, s)), [Some(3), Some(2), Some(4)]);
    assert_eq!(service_value(&sys, "MapsBroker", "DelayedAutostart"), Some(1));
    assert!(!sys.commands.iter().any(|c| c == "sc start Fax"), "{:?}", sys.commands);
}

/// Збій посеред відкату: зміна лишається частково ввімкненою, і повтор доводить відкат до кінця.
#[test]
fn an_interrupted_registry_revert_can_be_finished() {
    let dir = crate::testutil::TempDir::new("revert-retry");
    let path = dir.path().join("backup.json");
    let search = r"Software\Microsoft\Windows\CurrentVersion\Search";
    let tw = t("web_search");
    let mut sys = FakeSys::new();
    sys.set(Hive::CurrentUser, search, "BingSearchEnabled", RegValue::dword(7));
    let before = sys.snapshot();
    apply(tw, &mut sys, &env(), &mut Journal::load_checked(&path).expect("журнал")).expect("застосовано");
    sys.denied.insert((Hive::CurrentUser, search.to_lowercase(), "bingsearchenabled".into()));
    // Журнал щоразу з диска: Opti могли закрити одразу після збою.
    for _ in 0..2 {
        assert!(revert(tw, &mut sys, &env(), &mut Journal::load_checked(&path).expect("журнал")).is_err());
        let j = Journal::load(&path);
        assert!(state(tw, &mut sys, &env(), &j), "вимкнути можна ще раз");
        assert!(is_partial(tw, &sys, &env(), &j, true));
    }
    sys.denied.clear();
    let mut j = Journal::load_checked(&path).expect("журнал");
    revert(tw, &mut sys, &env(), &mut j).expect("повтор");
    assert_eq!(sys.snapshot(), before);
    assert!(!j.has(tw.id));
    assert!(!state(tw, &mut sys, &env(), &j));
}

/// Одне зі значень стояло ще до Opti: збій посеред відкату не ховає решти, а повтор повертає все, як було.
#[test]
fn a_value_that_was_already_set_survives_an_interrupted_revert() {
    let key = r"Control Panel\Mouse";
    let tw = t("mouse_accel");
    let mut sys = FakeSys::new();
    for (name, value) in [("MouseSpeed", "0"), ("MouseThreshold1", "5"), ("MouseThreshold2", "9")] {
        sys.set(Hive::CurrentUser, key, name, RegValue::sz(value));
    }
    let before = sys.snapshot();
    let mut j = Journal::default();
    apply(tw, &mut sys, &env(), &mut j).expect("застосовано");
    sys.denied.insert((Hive::CurrentUser, key.to_lowercase(), "mousethreshold2".into()));
    assert!(revert(tw, &mut sys, &env(), &mut j).is_err());
    assert!(state(tw, &mut sys, &env(), &j));
    sys.denied.clear();
    revert(tw, &mut sys, &env(), &mut j).expect("повтор");
    assert_eq!(sys.snapshot(), before);
}

/// Журнал не пишеться посеред відкату: значення однаково повертаються, а про журнал кажемо.
#[test]
fn an_unsaved_journal_does_not_stop_a_revert_halfway() {
    let dir = crate::testutil::TempDir::new("revert-unsaved");
    let path = dir.path().join("backup.json");
    let mut j = Journal::load_checked(&path).expect("журнал");
    let mut sys = FakeSys::new();
    apply(t("mouse_accel"), &mut sys, &env(), &mut j).expect("застосовано");
    std::fs::create_dir(dir.path().join("backup.json.tmp")).expect("тека");
    assert!(revert(t("mouse_accel"), &mut sys, &env(), &mut j).is_err());
    assert!(j.save_failed && sys.snapshot().is_empty());
}

/// Значення, що стояли ще до Opti (або без журналу), відкат замінює стандартом Windows — і після збою теж.
#[test]
fn an_interrupted_return_to_windows_defaults_can_be_finished() {
    let tw = t("animations");
    let Kind::Reg(vals) = tw.kind else { panic!("реєстр") };
    for with_journal in [true, false] {
        let (mut sys, mut j) = (FakeSys::new(), Journal::default());
        for v in vals {
            sys.set(v.hive, v.key, v.name, v.on.value(None));
        }
        if with_journal {
            apply(tw, &mut sys, &env(), &mut j).expect("застосовано");
        }
        // Запис «як було» нічого не змінює, тож відмовляє лише запис стандарту.
        let last = vals.last().expect("є значення");
        sys.denied_value = Some((last.name.into(), last.default.expect("стандарт").value(None)));
        assert!(revert(tw, &mut sys, &env(), &mut j).is_err());
        assert!(state(tw, &mut sys, &env(), &j), "вимкнути можна ще раз ({with_journal})");
        sys.denied_value = None;
        revert(tw, &mut sys, &env(), &mut j).expect("повтор");
        for v in vals {
            assert_eq!(sys.get(v.hive, v.key, v.name).cloned(), v.default.map(|d| d.value(None)), "{}", v.name);
        }
        assert!(!j.has(tw.id));
    }
}

#[test]
fn malformed_backups_block_both_directions() {
    for id in ["svc_rare", "power_plan", "windowed_opt", "menu_delay", "hibernation", "classic_menu"] {
        let mut j = Journal::default();
        j.set(id, json!([]));
        let before = j.clone();
        let mut sys = FakeSys::new();
        sys.service("Fax", 3);
        let snapshot = sys.snapshot();
        assert!(apply(t(id), &mut sys, &env(), &mut j).is_err());
        assert!(revert(t(id), &mut sys, &env(), &mut j).is_err());
        assert_eq!(j, before);
        assert!(sys.commands.is_empty());
        assert_eq!(sys.snapshot(), snapshot);
    }
}

#[test]
fn power_queries_must_succeed_before_switching() {
    for command in ["powercfg /getactivescheme", "powercfg /list", "invalid GUID"] {
        let mut sys = FakeSys::new();
        if command == "invalid GUID" {
            sys.active_scheme.clear();
        } else {
            sys.failing.push(command.into());
        }
        let mut j = Journal::default();
        assert!(apply(t("power_plan"), &mut sys, &env(), &mut j).is_err());
        assert!(!sys.commands.iter().any(|s| s.contains("setactive") || s.contains("duplicate")));
    }
}

#[test]
fn failed_power_cleanup_can_be_retried() {
    let mut sys = FakeSys::new();
    sys.schemes = vec![BALANCED.into()];
    let mut j = Journal::default();
    let tw = t("power_plan");
    apply(tw, &mut sys, &env(), &mut j).expect("нова схема");
    for cmd in ["powercfg /getactivescheme", "powercfg /list", "powercfg /delete"] {
        sys.failing = vec![cmd.into()];
        assert!(revert(tw, &mut sys, &env(), &mut j).is_err());
        assert_eq!(created_plans(&j).len(), 1);
    }
    sys.failing.clear();
    // Схему повернуто, лишилася її копія: зміна ще діє частково, і вимкнути її можна знову.
    assert!(state(tw, &mut sys, &env(), &j) && is_partial(tw, &sys, &env(), &j, true));
    // Схему, яку користувач вибрав відтоді, повтор не чіпає.
    let mine = "aaaaaaaa-2222-3333-4444-555555555555";
    sys.schemes.push(mine.into());
    sys.active_scheme = mine.into();
    revert(tw, &mut sys, &env(), &mut j).expect("повтор");
    assert_eq!(
        (sys.schemes.as_slice(), sys.active_scheme.as_str()),
        (&[BALANCED.to_string(), mine.to_string()][..], mine)
    );
    assert!(!state(tw, &mut sys, &env(), &j) && created_plans(&j).is_empty());
}

#[test]
fn a_new_printer_blocks_apply_but_not_revert() {
    let mut sys = FakeSys::new();
    sys.service("Spooler", 2);
    let mut j = Journal::default();
    let mut e = env();
    let tw = t("svc_print");
    assert!(available(tw, &sys, &e).is_ok());
    e.hardware = Some(Hardware { printer: true, ..Default::default() });
    assert!(apply(tw, &mut sys, &e, &mut j).is_err());
    assert!(sys.commands.is_empty());
    sys.service("Spooler", 4);
    revert(tw, &mut sys, &e, &mut j).expect("відкат");
    assert_eq!(service_start(&sys, "Spooler"), Some(2));
}

#[test]
fn power_plan_is_off_once_the_user_picks_another_scheme() {
    let mut sys = FakeSys::new();
    sys.schemes = vec![BALANCED.into()];
    let mut j = Journal::default();
    let tw = t("power_plan");
    apply(tw, &mut sys, &env(), &mut j).expect("нова схема");
    assert!(state(tw, &mut sys, &env(), &j));
    sys.active_scheme = BALANCED.into();
    assert!(!state(tw, &mut sys, &env(), &j), "створена схема лишилась, але не активна");
}

#[test]
fn power_plan_without_a_known_previous_scheme_can_be_reverted() {
    let mut sys = FakeSys::new();
    let mut j = Journal::default();
    j.set("power_plan", json!({ "previous": null }));
    revert(t("power_plan"), &mut sys, &env(), &mut j).expect("відкат");
    assert_eq!(sys.active_scheme, BALANCED);
}

#[test]
fn a_value_the_user_changed_after_opti_is_what_revert_returns() {
    let (hive, key) = (Hive::CurrentUser, r"Control Panel\Desktop");
    let mut sys = FakeSys::new();
    sys.set(hive, key, "MenuShowDelay", RegValue::sz("400"));
    let mut j = Journal::default();
    apply(t("menu_delay"), &mut sys, &env(), &mut j).expect("1");
    sys.set(hive, key, "MenuShowDelay", RegValue::sz("200"));
    apply(t("menu_delay"), &mut sys, &env(), &mut j).expect("2");
    revert(t("menu_delay"), &mut sys, &env(), &mut j).expect("відкат");
    assert_eq!(sys.get(hive, key, "MenuShowDelay"), Some(&RegValue::sz("200")));

    let saver = "a1841308-3541-4fab-bc81-f71556f20b4a";
    sys.schemes.push(saver.into());
    apply(t("power_plan"), &mut sys, &env(), &mut j).expect("1");
    sys.active_scheme = saver.into();
    apply(t("power_plan"), &mut sys, &env(), &mut j).expect("2");
    revert(t("power_plan"), &mut sys, &env(), &mut j).expect("відкат");
    assert_eq!(sys.active_scheme, saver);
}

#[test]
fn a_journal_from_before_the_tweak_grew_still_works() {
    let key = r"SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU";
    let name = "NoAutoRebootWithLoggedOnUsers";
    let old = json!([{ "hive": "HKLM", "key": key, "name": name, "value": null }]);
    let tw = t("wu_no_reboot");
    for again in [false, true] {
        let mut sys = FakeSys::new();
        sys.set(Hive::LocalMachine, key, name, RegValue::dword(1));
        let mut j = Journal::default();
        j.set(tw.id, old.clone());
        assert!(!is_applied(tw, &sys, &env()), "нових значень ще немає");
        if again {
            apply(tw, &mut sys, &env(), &mut j).expect("доповнено");
            assert!(is_applied(tw, &sys, &env()));
        }
        revert(tw, &mut sys, &env(), &mut j).expect("відкат");
        assert!(sys.snapshot().is_empty(), "{:?}", sys.snapshot());
    }
}

/// Реєстр і журнал, які лишила стара версія Opti: діють лише перші `known` значень.
fn turned_on_by_an_older_opti(tw: &Tweak, known: usize) -> (FakeSys, Journal) {
    let (Kind::Reg(vals) | Kind::Ucpd(vals)) = tw.kind else { panic!("{}: не реєстр", tw.id) };
    let (mut sys, mut j) = (FakeSys::new(), Journal::default());
    for v in &vals[..known] {
        sys.set(v.hive, v.key, v.name, v.on.value(None));
    }
    j.set(tw.id, vals[..known].iter().map(|v| saved_entry(v, &None)).collect());
    (sys, j)
}

#[test]
fn a_tweak_turned_on_by_an_older_opti_is_shown_as_partly_on() {
    for (id, known) in [("wu_no_reboot", 1), ("startup_delay", 1), ("ads", 7)] {
        let tw = t(id);
        let (mut sys, mut j) = turned_on_by_an_older_opti(tw, known);
        assert!(!is_applied(tw, &sys, &env()), "{id}: нових значень ще немає");
        assert!(state(tw, &mut sys, &env(), &j), "{id}: старі значення діють");
        assert!(is_partial(tw, &sys, &env(), &j, true));

        // Доповнено: журнал охоплює все, і далі стан визначає лише реєстр.
        apply(tw, &mut sys, &env(), &mut j).expect("доповнено");
        assert!(state(tw, &mut sys, &env(), &j));
        assert!(!is_partial(tw, &sys, &env(), &j, true));
        let (Kind::Reg(vals) | Kind::Ucpd(vals)) = tw.kind else { unreachable!() };
        let last = vals.last().expect("є значення");
        sys.delete(last.hive, last.key, last.name).expect("прибрано");
        assert!(!state(tw, &mut sys, &env(), &j), "{id}: повний журнал");

        // Старе значення вже змінив користувач — оптимізація не діє.
        let (mut sys, j) = turned_on_by_an_older_opti(tw, known);
        sys.set(vals[0].hive, vals[0].key, vals[0].name, RegValue::dword(77));
        assert!(!state(tw, &mut sys, &env(), &j), "{id}: старе значення змінено");
    }
}

#[test]
fn reverting_an_older_tweak_leaves_the_new_values_alone() {
    let tw = t("ads");
    let Kind::Reg(vals) = tw.kind else { panic!("реєстр") };
    let old = &vals[0];
    let (mut sys, mut j) = turned_on_by_an_older_opti(tw, 1);
    // До Opti старе значення вже було «оптимізованим», а нові користувач поставив сам.
    j.set(tw.id, json!([saved_entry(old, &Some(RegValue::dword(0)))]));
    for v in &vals[1..] {
        sys.set(v.hive, v.key, v.name, RegValue::dword(0));
    }
    let mut expected = sys.snapshot();
    revert(tw, &mut sys, &env(), &mut j).expect("відкат");
    assert!(!state(tw, &mut sys, &env(), &j));
    for ((_, _, name), value) in &mut expected {
        if name.eq_ignore_ascii_case(old.name) {
            *value = RegValue::dword(1);
        }
    }
    assert_eq!(sys.snapshot(), expected, "стандарт — лише для значення, яке ставив Opti");
}

/// Прапорці залипання клавіш після «застосувати → користувач змінив → відкотити».
fn sticky_flags_after_revert(before: Option<&str>, user: &str, keep_journal: bool) -> Option<RegValue> {
    let (hive, key) = (Hive::CurrentUser, r"Control Panel\Accessibility\StickyKeys");
    let (mut sys, mut j) = (FakeSys::new(), Journal::default());
    if let Some(flags) = before {
        sys.set(hive, key, "Flags", RegValue::sz(flags));
    }
    let tw = t("sticky_keys");
    apply(tw, &mut sys, &env(), &mut j).expect("застосовано");
    sys.set(hive, key, "Flags", RegValue::sz(user));
    if !keep_journal {
        j = Journal::default();
    }
    revert(tw, &mut sys, &env(), &mut j).expect("відкат");
    sys.get(hive, key, "Flags").cloned()
}

#[test]
fn revert_gives_back_only_the_hotkey_bit() {
    let sz = |text| Some(RegValue::sz(text));
    // Після Opti користувач увімкнув саме залипання (біт 1).
    assert_eq!(sticky_flags_after_revert(Some("510"), "507", true), sz("511"));
    assert_eq!(sticky_flags_after_revert(Some("510"), "507", false), sz("511"), "без журналу");
    // Значення до Opti не було: біт беремо зі стандарту Windows.
    assert_eq!(sticky_flags_after_revert(None, "507", true), sz("511"));
    assert_eq!(sticky_flags_after_revert(None, "506", true), None, "лишилося тільки наше");
    // Нічого не змінено або число не читається — повертаємо записане.
    assert_eq!(sticky_flags_after_revert(Some(" 510 "), "506", true), sz(" 510 "));
    assert_eq!(sticky_flags_after_revert(Some("510"), "abc", true), sz("510"));
}

#[test]
fn default_flags_keep_the_other_bits_of_the_user() {
    let tw = t("sticky_keys");
    let Kind::Reg(vals) = tw.kind else { panic!("реєстр") };
    let (mut sys, mut j) = (FakeSys::new(), Journal::default());
    // Комбінації були вимкнені ще до Opti, тож відкат бере біт зі стандарту.
    for (v, flags) in vals.iter().zip(["506", "58", "122"]) {
        sys.set(v.hive, v.key, v.name, RegValue::sz(flags));
    }
    apply(tw, &mut sys, &env(), &mut j).expect("застосовано");
    sys.set(vals[0].hive, vals[0].key, vals[0].name, RegValue::sz("507"));
    revert(tw, &mut sys, &env(), &mut j).expect("відкат");
    let flags: Vec<_> = vals.iter().map(|v| sys.get(v.hive, v.key, v.name).and_then(RegValue::as_string)).collect();
    assert_eq!(flags, [Some("511".to_string()), Some("62".into()), Some("126".into())]);
}

#[test]
fn a_failed_apply_restores_the_exact_flags() {
    let (hive, key) = (Hive::CurrentUser, r"Control Panel\Accessibility\StickyKeys");
    let mut sys = FakeSys::new();
    sys.set(hive, key, "Flags", RegValue::sz(" 511 "));
    sys.denied.insert((hive, r"control panel\accessibility\togglekeys".into(), "flags".into()));
    assert!(apply(t("sticky_keys"), &mut sys, &env(), &mut Journal::default()).is_err());
    assert_eq!(sys.get(hive, key, "Flags"), Some(&RegValue::sz(" 511 ")));
}

#[test]
fn only_the_hotkey_bit_of_sticky_keys_changes() {
    let (hive, key) = (Hive::CurrentUser, r"Control Panel\Accessibility\StickyKeys");
    let mut sys = FakeSys::new();
    sys.set(hive, key, "Flags", RegValue::sz("511")); // залипанням користуються
    let mut j = Journal::default();
    let tw = t("sticky_keys");
    apply(tw, &mut sys, &env(), &mut j).expect("застосовано");
    assert_eq!(sys.get(hive, key, "Flags"), Some(&RegValue::sz("507")));
    assert!(is_applied(tw, &sys, &env()));
    revert(tw, &mut sys, &env(), &mut j).expect("відкат");
    assert_eq!(sys.get(hive, key, "Flags"), Some(&RegValue::sz("511")));
}

#[test]
fn game_mode_is_on_by_default_and_really_turns_off() {
    let mut sys = FakeSys::new();
    let tw = t("game_mode");
    assert!(is_applied(tw, &sys, &env()));
    revert(tw, &mut sys, &env(), &mut Journal::default()).expect("вимкнено");
    assert!(!is_applied(tw, &sys, &env()));
}

#[test]
fn copilot_policy_is_offered_only_where_it_works() {
    let mut sys = FakeSys::new();
    let tw = t("copilot");
    assert_eq!(available(tw, &sys, &env()), Err(Reason::Obsolete));
    assert_eq!(available(tw, &sys, &Env { build: 22_631, ..env() }), Ok(()));
    sys.set(
        Hive::CurrentUser,
        r"Software\Policies\Microsoft\Windows\WindowsCopilot",
        "TurnOffWindowsCopilot",
        RegValue::dword(1),
    );
    assert_eq!(available(tw, &sys, &env()), Ok(()), "поставлене раніше можна зняти");
}
