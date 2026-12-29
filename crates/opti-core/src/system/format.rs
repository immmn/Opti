//! Числа для людей: розміри, швидкість мережі, тривалість. Одиниці — з перекладу.

use crate::i18n;

/// «1,2 ГБ». Одиниці й роздільник — з поточної мови.
pub fn bytes(n: u64) -> String {
    bytes_in(n, i18n::language())
}

/// Те саме вказаною мовою.
pub fn bytes_in(n: u64, lang: &str) -> String {
    let units = ["size.b", "size.kb", "size.mb", "size.gb", "size.tb"];
    let mut value = n as f64;
    for (i, unit) in units.iter().enumerate() {
        if value < 1024.0 || i == units.len() - 1 {
            let unit = i18n::tl(lang, unit);
            return if i == 0 {
                format!("{value:.0} {unit}")
            } else {
                format!("{} {unit}", decimal_in(&one_decimal_plain(value), lang))
            };
        }
        value /= 1024.0;
    }
    unreachable!("цикл завжди повертає значення на останній одиниці")
}

/// Один знак після коми, але без «.0» і без знака для великих чисел: «12», «1,5», «240».
/// Роздільник — за поточною мовою.
pub fn one_decimal(value: f64) -> String {
    decimal_in(&one_decimal_plain(value), i18n::language())
}

fn one_decimal_plain(value: f64) -> String {
    if value >= 100.0 {
        return format!("{value:.0}");
    }
    let text = format!("{value:.1}");
    text.strip_suffix(".0").map(str::to_string).unwrap_or(text)
}

/// Десяткова крапка в числовому тексті → роздільник мови: українською кома.
pub fn decimal_in(text: &str, lang: &str) -> String {
    if lang == "uk" {
        text.replace('.', ",")
    } else {
        text.to_string()
    }
}

/// Ціле число з розділювачем розрядів: «46 983». Розділювач — вузький нерозривний пробіл,
/// щоб число не розривалося між рядками.
pub fn count(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push('\u{202F}');
        }
        out.push(c);
    }
    out
}

/// Швидкість мережі з байтів за секунду: «12.4 Мбіт/с».
pub fn speed(bytes_per_sec: f64) -> String {
    let bits = bytes_per_sec.max(0.0) * 8.0;
    let (value, unit) = if bits >= 1e9 {
        (bits / 1e9, "speed.gbit")
    } else if bits >= 1e6 {
        (bits / 1e6, "speed.mbit")
    } else {
        (bits / 1e3, "speed.kbit")
    };
    format!("{} {}", one_decimal(value), i18n::t(unit))
}

/// Тривалість: «2 дн 3 год», «5 год 12 хв», «7 хв».
pub fn duration(secs: u64) -> String {
    let (days, hours, minutes) = (secs / 86_400, secs % 86_400 / 3600, secs % 3600 / 60);
    let (d, h, m) = (i18n::t("unit.day"), i18n::t("unit.hour"), i18n::t("unit.minute"));
    if days > 0 {
        format!("{days} {d} {hours} {h}")
    } else if hours > 0 {
        format!("{hours} {h} {minutes} {m}")
    } else {
        format!("{minutes} {m}")
    }
}

/// Як давно: «щойно», «12 хв тому», «3 год тому», «5 дн тому».
pub fn ago(secs: u64) -> String {
    let (n, unit) = match secs {
        0..60 => return i18n::t("ago.now"),
        60..3600 => (secs / 60, "unit.minute"),
        3600..86_400 => (secs / 3600, "unit.hour"),
        _ => (secs / 86_400, "unit.day"),
    };
    i18n::t("ago.fmt").replace("{n}", &n.to_string()).replace("{unit}", &i18n::t(unit))
}

/// Коротка назва процесора без маркетингового шуму:
/// «12th Gen Intel(R) Core(TM) i5-12400F» → «Intel Core i5-12400F».
pub fn short_cpu(name: &str) -> String {
    let cleaned = name.replace("(R)", "").replace("(TM)", "").replace("(tm)", "").replace(['®', '™'], "");
    let cleaned = cleaned.split(" @ ").next().unwrap_or("").to_string();
    let words: Vec<&str> = cleaned.split_whitespace().collect();
    let mut out: Vec<&str> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let w = words[i];
        let low = w.to_lowercase();
        // «12th Gen», «13th Gen»
        if low.ends_with("th")
            && low.trim_end_matches("th").chars().all(|c| c.is_ascii_digit())
            && !low.starts_with("th")
            && words.get(i + 1).is_some_and(|n| n.eq_ignore_ascii_case("gen"))
        {
            i += 2;
            continue;
        }
        if low == "cpu" || low == "processor" {
            i += 1;
            continue;
        }
        // «with Radeon Graphics», «w/ Radeon Graphics»
        if low == "with" || low == "w/" {
            break;
        }
        out.push(w);
        i += 1;
    }
    let short = out.join(" ");
    let short = short.trim_end_matches(|c: char| c == '-' || c.is_whitespace());
    if short.is_empty() {
        name.trim().to_string()
    } else {
        short.to_string()
    }
}

/// The model alone, without the maker: «NVIDIA GeForce RTX 4060» → «RTX 4060».
pub fn short_gpu(name: &str) -> String {
    let name = name.replace("(R)", "").replace("(TM)", "");
    let words: Vec<&str> = name.split_whitespace().collect();
    let rest = match words.as_slice() {
        ["NVIDIA", "GeForce", rest @ ..] | ["AMD", "Radeon", rest @ ..] | ["NVIDIA" | "AMD" | "Intel", rest @ ..] => {
            rest
        }
        all => all,
    };
    let rest: Vec<&str> = rest.iter().copied().filter(|w| !matches!(*w, "Laptop" | "GPU")).collect();
    // «AMD Radeon Graphics», «AMD Radeon(TM) Graphics»: nothing is left but the general word.
    if matches!(rest.as_slice(), [] | ["Graphics"]) {
        words.join(" ")
    } else {
        rest.join(" ")
    }
}

/// Ключ привітання за годиною доби (0–23).
pub fn greeting_key(hour: u32) -> &'static str {
    match hour {
        5..=11 => "home.morning",
        12..=17 => "home.day",
        18..=22 => "home.evening",
        _ => "home.night",
    }
}

/// Ключ підсумку «N речей варто виправити» за українськими правилами множини.
pub fn things_key(n: usize) -> &'static str {
    match (n % 10, n % 100) {
        (1, r) if r != 11 => "health.fix_one",
        (2..=4, r) if !(12..=14).contains(&r) => "health.fix_few",
        _ => "health.fix_many",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_use_the_largest_fitting_unit() {
        assert_eq!(bytes_in(512, "en"), "512 B");
        assert_eq!(bytes_in(1536, "en"), "1.5 KB");
        assert_eq!(bytes_in(5 * 1024 * 1024 * 1024, "en"), "5 GB");
        assert_eq!(bytes_in(476 * 1024 * 1024 * 1024, "en"), "476 GB");
        assert_eq!(bytes_in(1536, "uk"), "1,5 КБ");
    }

    #[test]
    fn decimal_follows_language() {
        assert_eq!(decimal_in("62.6", "uk"), "62,6");
        assert_eq!(decimal_in("62.6", "en"), "62.6");
        assert_eq!(decimal_in("120", "uk"), "120");
    }

    #[test]
    fn counts_are_grouped_by_thousands() {
        assert_eq!(count(0), "0");
        assert_eq!(count(999), "999");
        assert_eq!(count(46_983), "46\u{202F}983");
        assert_eq!(count(1_234_567), "1\u{202F}234\u{202F}567");
    }

    #[test]
    fn speed_is_shown_in_bits() {
        i18n::set_language("en");
        assert_eq!(speed(125_000.0), "1 Mbit/s");
        assert_eq!(speed(1_550.0), "12.4 kbit/s");
        assert_eq!(speed(0.0), "0 kbit/s");
        assert_eq!(speed(250_000_000.0), "2 Gbit/s");
    }

    #[test]
    fn durations_show_the_two_largest_units() {
        i18n::set_language("en");
        assert_eq!(duration(2 * 86_400 + 3 * 3600 + 59), "2 d 3 h");
        assert_eq!(duration(5 * 3600 + 12 * 60), "5 h 12 min");
        assert_eq!(duration(420), "7 min");
    }

    #[test]
    fn cpu_names_are_shortened() {
        assert_eq!(short_cpu("12th Gen Intel(R) Core(TM) i5-12400F"), "Intel Core i5-12400F");
        assert_eq!(short_cpu("Intel(R) Core(TM) i7-4790 CPU @ 3.60GHz"), "Intel Core i7-4790");
        assert_eq!(short_cpu("AMD Ryzen 7 5800X 8-Core Processor"), "AMD Ryzen 7 5800X 8-Core");
        assert_eq!(short_cpu("AMD Ryzen 5 5600G with Radeon Graphics"), "AMD Ryzen 5 5600G");
        assert_eq!(short_cpu("Intel(R) Pentium(R) CPU G4560 @ 3.50GHz"), "Intel Pentium G4560");
        assert_eq!(short_cpu("   "), "");
    }

    #[test]
    fn greeting_follows_the_clock() {
        assert_eq!(greeting_key(7), "home.morning");
        assert_eq!(greeting_key(13), "home.day");
        assert_eq!(greeting_key(20), "home.evening");
        assert_eq!(greeting_key(2), "home.night");
    }

    #[test]
    fn things_key_follows_ukrainian_plurals() {
        let keys: Vec<_> = [1, 2, 5, 11, 12, 21, 22, 25, 111].iter().map(|&n| things_key(n)).collect();
        assert_eq!(
            keys,
            [
                "health.fix_one",
                "health.fix_few",
                "health.fix_many",
                "health.fix_many",
                "health.fix_many",
                "health.fix_one",
                "health.fix_few",
                "health.fix_many",
                "health.fix_many"
            ]
        );
    }

    #[test]
    fn a_graphics_card_goes_by_its_model() {
        for (name, short) in [
            ("NVIDIA GeForce RTX 4060", "RTX 4060"),
            ("NVIDIA GeForce RTX 4060 Laptop GPU", "RTX 4060"),
            ("AMD Radeon RX 7800 XT", "RX 7800 XT"),
            ("AMD Radeon(TM) Graphics", "AMD Radeon Graphics"),
            ("Intel(R) UHD Graphics 770", "UHD Graphics 770"),
        ] {
            assert_eq!(short_gpu(name), short);
        }
    }
}
