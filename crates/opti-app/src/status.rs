//! Підсумок дії під заголовком сторінки: зберігається ключем і аргументами, а перекладається
//! під час заповнення, тож після зміни мови текст і числа в ньому одразу змінюються.

use opti_core::i18n;
use opti_core::system::format::bytes_in;

/// Значення для `{name}` у тексті. Розмір зберігається числом, бо одиниці залежать від мови.
#[derive(Clone, Debug, PartialEq)]
pub enum Arg {
    Text(String),
    Bytes(u64),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Status<T> {
    key: &'static str,
    args: Vec<(&'static str, Arg)>,
    pub tone: T,
}

impl<T> Status<T> {
    pub fn new(key: &'static str, tone: T) -> Self {
        Self { key, args: Vec::new(), tone }
    }

    pub fn with(mut self, name: &'static str, value: Arg) -> Self {
        self.args.push((name, value));
        self
    }

    /// Текст поточною мовою.
    pub fn text(&self) -> String {
        self.text_in(i18n::language())
    }

    /// Текст вказаною мовою (без звернення до глобальної).
    pub fn text_in(&self, lang: &str) -> String {
        let mut text = i18n::tl(lang, self.key);
        for (name, value) in &self.args {
            let value = match value {
                Arg::Text(s) => s.clone(),
                Arg::Bytes(n) => bytes_in(*n, lang),
            };
            text = text.replace(&format!("{{{name}}}"), &value);
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_translates_at_fill() {
        let status = Status::new("disk.recycling", ());
        assert_ne!(status.text_in("uk"), status.text_in("en"));
        assert_eq!(status.text_in("en"), i18n::tl("en", "disk.recycling"));
    }
}
