//! The person's language. The agents' prompts are always in English: this only decides which
//! language the agent is asked to respond in (and, from 14g on, the language of the CLI and the API).

use serde::{Deserialize, Serialize};

use crate::{Discard, Discardable};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Locale {
    En,
    Es,
}

impl Locale {
    /// Every language orquesta speaks.
    pub const ALL: [Locale; 2] = [Locale::En, Locale::Es];

    /// The language's name in English, for the prompt ("Respond in Spanish.").
    pub fn english_name(self) -> &'static str {
        match self {
            Locale::En => "English",
            Locale::Es => "Spanish",
        }
    }

    /// The text of each language, side by side: a message that has only one of them does not compile.
    pub fn pick<T>(self, en: T, es: T) -> T {
        match self {
            Locale::En => en,
            Locale::Es => es,
        }
    }

    /// The tag that `parse` reads back (`en`, `es`).
    pub fn tag(self) -> &'static str {
        match self {
            Locale::En => "en",
            Locale::Es => "es",
        }
    }

    /// A language tag as `--lang`, `LANG` or `Accept-Language` write it (`es`, `es_CO.UTF-8`,
    /// `en-US`): only the primary subtag counts.
    pub fn parse(tag: &str) -> Option<Locale> {
        let primary = tag.trim().split(['-', '_', '.', '@']).next()?;
        match primary.to_ascii_lowercase().as_str() {
            "en" => Some(Locale::En),
            "es" => Some(Locale::Es),
            _ => None,
        }
    }

    /// The first supported language of an `Accept-Language` header, by weight (`q`, 1 by default);
    /// at equal weight, the order it is written in. A weight of 0 means "not acceptable".
    pub fn from_accept_language(header: &str) -> Option<Locale> {
        let mut best: Option<(f32, Locale)> = None;
        for item in header.split(',') {
            let mut parts = item.split(';');
            let tag = parts.next().unwrap_or_default();
            // A weight that is not a number counts as 0: "not acceptable".
            let weight = parts
                .find_map(|p| p.trim().strip_prefix("q="))
                .map_or(Some(1.0), |q| {
                    q.trim().parse::<f32>().discard(Discard::NotTheShape)
                })
                .unwrap_or_default();
            let Some(locale) = Locale::parse(tag) else {
                continue;
            };
            if weight > 0.0 && best.is_none_or(|(w, _)| weight > w) {
                best = Some((weight, locale));
            }
        }
        best.map(|(_, l)| l)
    }

    /// The CLI's language: `--lang`, else `language` in the config, else `LANG`, else English.
    /// A `--lang` that is not supported is the caller's error to report, not ignored here.
    pub fn detect(flag: Option<Locale>, config: Option<Locale>, env_lang: Option<&str>) -> Locale {
        flag.or(config)
            .or_else(|| env_lang.and_then(Locale::parse))
            .unwrap_or(Locale::En)
    }
}

/// A text written in every language at once: whoever builds it has to give both, and whoever shows
/// it picks. It is for what the engine derives long before it knows who will read it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Text {
    en: String,
    es: String,
}

impl Text {
    pub fn new(en: impl Into<String>, es: impl Into<String>) -> Self {
        Self {
            en: en.into(),
            es: es.into(),
        }
    }

    /// What a message says in every language, to keep it (a halt reason saved on disk) and show it
    /// later in whichever language is asked for.
    pub fn of(message: &(impl crate::Message + ?Sized)) -> Self {
        Self::new(message.message(Locale::En), message.message(Locale::Es))
    }

    /// The same text in both languages: a name, a path or a message that has no translation yet.
    pub fn same(text: impl Into<String>) -> Self {
        let text = text.into();
        Self {
            en: text.clone(),
            es: text,
        }
    }

    pub fn get(&self, locale: Locale) -> &str {
        locale.pick(&self.en, &self.es)
    }
}

/// The English text: for the places that only speak one language (logs, agent prompts, `{}` in an
/// error's English message).
impl std::fmt::Display for Text {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.en)
    }
}

#[cfg(test)]
mod tests {
    use super::Locale::{self, En, Es};

    #[test]
    fn a_tag_counts_by_its_primary_subtag() {
        assert_eq!(Locale::parse("es_CO.UTF-8"), Some(Es));
        assert_eq!(Locale::parse("EN-us"), Some(En));
        assert_eq!(Locale::parse(" es "), Some(Es));
        assert_eq!(Locale::parse("C"), None);
        assert_eq!(Locale::parse("fr"), None);
        assert_eq!(Locale::parse(""), None);
    }

    #[test]
    fn accept_language_picks_the_heaviest_supported_tag() {
        assert_eq!(Locale::from_accept_language("es"), Some(Es));
        assert_eq!(
            Locale::from_accept_language("fr, es;q=0.8, en;q=0.5"),
            Some(Es)
        );
        assert_eq!(Locale::from_accept_language("es;q=0.4, en;q=0.9"), Some(En));
        assert_eq!(Locale::from_accept_language("en, es"), Some(En));
        assert_eq!(Locale::from_accept_language("es;q=0, fr"), None);
        assert_eq!(Locale::from_accept_language("*"), None);
        assert_eq!(Locale::from_accept_language("es;q=bad"), None);
    }

    #[test]
    fn a_text_gives_each_language_its_own() {
        let t = super::Text::new("hi", "hola");
        assert_eq!((t.get(En), t.get(Es)), ("hi", "hola"));
        assert_eq!(super::Text::same("x").get(Es), "x");
    }

    #[test]
    fn the_tag_parses_back_to_its_language() {
        for l in Locale::ALL {
            assert_eq!(Locale::parse(l.tag()), Some(l));
        }
    }

    #[test]
    fn detect_follows_the_order_flag_config_env_english() {
        assert_eq!(Locale::detect(Some(En), Some(Es), Some("es_CO")), En);
        assert_eq!(Locale::detect(None, Some(Es), Some("en_US")), Es);
        assert_eq!(Locale::detect(None, None, Some("es_CO.UTF-8")), Es);
        assert_eq!(Locale::detect(None, None, Some("C")), En);
        assert_eq!(Locale::detect(None, None, None), En);
    }
}
