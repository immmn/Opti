//! Швидке перемикання: гортання обраних пресетів по колу й обхід.

use super::FLAT;

/// Який пресет іде через `delta` кроків від `current` у списку `order`.
///
/// Якщо поточного в списку немає (наприклад, увімкнено не обраний пресет),
/// крок уперед веде на перший, крок назад — на останній.
pub fn step<'a>(order: &'a [String], current: Option<&str>, delta: i32) -> Option<&'a str> {
    if order.is_empty() {
        return None;
    }
    let len = order.len() as i32;
    let index = match current.and_then(|id| order.iter().position(|o| o == id)) {
        Some(pos) => (pos as i32 + delta).rem_euclid(len),
        None if delta >= 0 => 0,
        None => len - 1,
    };
    order.get(index as usize).map(String::as_str)
}

/// Місце пресета серед обраних, рахуючи з одиниці (для підпису «2 з 5»).
pub fn position(order: &[String], current: Option<&str>) -> Option<usize> {
    let current = current?;
    order.iter().position(|o| o == current).map(|i| i + 1)
}

/// Від якого пресета рахувати «наступний». В обході — від того, що грав перед ним:
/// інакше після обходу гортання щоразу починалося б із першого обраного.
/// Якщо «без обробки» сам є серед обраних, він звичайний учасник кола.
pub fn cycle_base<'a>(order: &[String], current: Option<&'a str>, last: Option<&'a str>) -> Option<&'a str> {
    match current {
        Some(FLAT) if !order.iter().any(|id| id == FLAT) => last,
        other => other,
    }
}

/// Куди веде клавіша «наступний / попередній» з огляду на обхід.
pub fn step_target<'a>(order: &'a [String], current: Option<&str>, last: Option<&str>, delta: i32) -> Option<&'a str> {
    step(order, cycle_base(order, current, last), delta)
}

/// Куди веде клавіша обходу: з пресета — на «без обробки», з обходу — назад на
/// останній пресет. Якщо останнього вже немає (`exists`), бере перший обраний.
pub fn bypass_target<'a>(
    order: &'a [String],
    current: Option<&str>,
    last: Option<&'a str>,
    exists: impl Fn(&str) -> bool,
) -> Option<&'a str> {
    if current != Some(FLAT) {
        return Some(FLAT);
    }
    last.filter(|id| exists(id)).or_else(|| order.iter().map(String::as_str).find(|id| *id != FLAT))
}

/// Куди веде A/B-порівняння: на пресет, що грав перед останнім. Повторне натискання
/// повертає назад, бо пара після перемикання міняється місцями.
pub fn compare_target<'a>(
    last: Option<&str>,
    previous: Option<&'a str>,
    exists: impl Fn(&str) -> bool,
) -> Option<&'a str> {
    previous.filter(|id| Some(*id) != last && exists(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compare_goes_to_the_preset_played_before_the_last_one() {
        assert_eq!(compare_target(Some("jazz"), Some("rock"), |_| true), Some("rock"));
    }

    #[test]
    fn compare_has_no_target_until_two_presets_were_played() {
        assert_eq!(compare_target(Some("jazz"), None, |_| true), None);
    }

    #[test]
    fn compare_ignores_a_deleted_preset() {
        assert_eq!(compare_target(Some("jazz"), Some("gone"), |id| id != "gone"), None);
    }

    #[test]
    fn compare_needs_two_different_presets() {
        assert_eq!(compare_target(Some("jazz"), Some("jazz"), |_| true), None);
    }

    fn order() -> Vec<String> {
        ["a", "b", "c"].iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn step_from_bypass_continues_from_the_preset_played_before_it() {
        let o = order();
        assert_eq!(step_target(&o, Some(FLAT), Some("b"), 1), Some("c"));
    }

    #[test]
    fn step_back_from_bypass_also_counts_from_the_last_preset() {
        let o = order();
        assert_eq!(step_target(&o, Some(FLAT), Some("b"), -1), Some("a"));
    }

    #[test]
    fn step_treats_flat_as_a_normal_member_when_it_is_a_favorite() {
        let o: Vec<String> = ["a", FLAT, "c"].iter().map(|s| s.to_string()).collect();
        assert_eq!(step_target(&o, Some(FLAT), Some("a"), 1), Some("c"));
    }

    #[test]
    fn step_from_bypass_without_history_starts_at_the_first_favorite() {
        let o = order();
        assert_eq!(step_target(&o, Some(FLAT), None, 1), Some("a"));
    }

    #[test]
    fn step_without_favorites_gives_nothing() {
        assert_eq!(step_target(&[], Some("a"), Some("a"), 1), None);
    }

    #[test]
    fn cycle_base_is_the_current_preset_outside_bypass() {
        assert_eq!(cycle_base(&order(), Some("b"), Some("a")), Some("b"));
    }

    #[test]
    fn cycle_base_in_bypass_is_the_last_preset() {
        assert_eq!(cycle_base(&order(), Some(FLAT), Some("c")), Some("c"));
    }

    #[test]
    fn bypass_from_a_preset_turns_processing_off() {
        let o = order();
        assert_eq!(bypass_target(&o, Some("b"), Some("b"), |_| true), Some(FLAT));
    }

    #[test]
    fn bypass_from_detached_state_turns_processing_off() {
        let o = order();
        assert_eq!(bypass_target(&o, None, None, |_| true), Some(FLAT));
    }

    #[test]
    fn second_bypass_returns_to_the_last_preset() {
        let o = order();
        assert_eq!(bypass_target(&o, Some(FLAT), Some("rock"), |_| true), Some("rock"));
    }

    #[test]
    fn bypass_falls_back_to_the_first_favorite_when_the_last_preset_was_deleted() {
        let o = order();
        assert_eq!(bypass_target(&o, Some(FLAT), Some("gone"), |id| id != "gone"), Some("a"));
    }

    #[test]
    fn bypass_fallback_skips_flat_among_favorites() {
        let o: Vec<String> = [FLAT, "c"].iter().map(|s| s.to_string()).collect();
        assert_eq!(bypass_target(&o, Some(FLAT), None, |_| true), Some("c"));
    }

    #[test]
    fn bypass_has_nowhere_to_return_without_history_and_favorites() {
        assert_eq!(bypass_target(&[], Some(FLAT), None, |_| true), None);
    }

    #[test]
    fn steps_forward_and_wraps_around() {
        let o = order();
        assert_eq!(step(&o, Some("a"), 1), Some("b"));
        assert_eq!(step(&o, Some("c"), 1), Some("a"));
    }

    #[test]
    fn steps_backward_and_wraps_around() {
        let o = order();
        assert_eq!(step(&o, Some("b"), -1), Some("a"));
        assert_eq!(step(&o, Some("a"), -1), Some("c"));
    }

    #[test]
    fn unknown_current_starts_from_the_matching_end() {
        let o = order();
        assert_eq!(step(&o, Some("zzz"), 1), Some("a"));
        assert_eq!(step(&o, None, -1), Some("c"));
    }

    #[test]
    fn empty_list_gives_nothing() {
        assert_eq!(step(&[], Some("a"), 1), None);
    }

    #[test]
    fn single_item_stays_in_place() {
        let o = vec!["only".to_string()];
        assert_eq!(step(&o, Some("only"), 1), Some("only"));
    }

    #[test]
    fn position_counts_from_one() {
        let o = order();
        assert_eq!(position(&o, Some("b")), Some(2));
        assert_eq!(position(&o, Some("zzz")), None);
        assert_eq!(position(&o, None), None);
    }
}
