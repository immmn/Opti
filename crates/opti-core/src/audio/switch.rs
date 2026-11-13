//! Швидке перемикання: гортання обраних пресетів по колу.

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

#[cfg(test)]
mod tests {
    use super::*;

    fn order() -> Vec<String> {
        ["a", "b", "c"].iter().map(|s| s.to_string()).collect()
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
