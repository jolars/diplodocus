//! Quarto cross-reference formatting, shared by the target index and renderers.
use std::collections::{BTreeMap, BTreeSet};

use super::{
    cross_references::{Kind, panel_letter},
    preparation::scalars::Value,
};
use crate::diagnostics::{Diagnostic, DiagnosticCode, Severity};
use crate::ir::{MetadataValue, SourceSpan};

#[derive(Debug, Clone, Copy, Default)]
enum Scheme {
    #[default]
    Arabic,
    Roman {
        lower: bool,
    },
    Alpha(u8),
}

impl Scheme {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "arabic" => Some(Self::Arabic),
            "roman" | "roman I" => Some(Self::Roman { lower: false }),
            "roman i" => Some(Self::Roman { lower: true }),
            "alpha" => Some(Self::Alpha(b'A')),
            _ => match value.strip_prefix("alpha ")?.as_bytes() {
                [start] if start.is_ascii_alphabetic() => Some(Self::Alpha(*start)),
                _ => None,
            },
        }
    }

    fn format(self, mut n: usize) -> String {
        if n == 0 {
            return "0".into();
        }
        match self {
            Self::Arabic => n.to_string(),
            Self::Alpha(start) => {
                let offset = usize::from(start.to_ascii_lowercase() - b'a');
                let mut text = panel_letter(n - 1 + offset);
                if start.is_ascii_uppercase() {
                    text.make_ascii_uppercase();
                }
                text
            }
            Self::Roman { lower } => {
                let mut text = String::new();
                for (value, digit) in [
                    (1000, "M"),
                    (900, "CM"),
                    (500, "D"),
                    (400, "CD"),
                    (100, "C"),
                    (90, "XC"),
                    (50, "L"),
                    (40, "XL"),
                    (10, "X"),
                    (9, "IX"),
                    (5, "V"),
                    (4, "IV"),
                    (1, "I"),
                ] {
                    while n >= value {
                        text.push_str(digit);
                        n -= value;
                    }
                }
                if lower {
                    text.make_ascii_lowercase();
                }
                text
            }
        }
    }
}

#[derive(Clone, Debug, Default)]
struct Overrides {
    title: Option<String>,
    prefix: Option<String>,
    labels: Option<Scheme>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Crossref {
    kinds: BTreeMap<Kind, Overrides>,
    labels: Scheme,
    subrefs: Option<Scheme>,
    pub delimiter: Option<String>,
    pub hyperlink: Option<bool>,
}

impl Crossref {
    pub fn read(
        &mut self,
        value: &MetadataValue,
        source: &str,
        span: SourceSpan,
        mut invalid: impl FnMut(Diagnostic),
    ) {
        let mut report = |span, message| {
            let mut diagnostic =
                Diagnostic::new(DiagnosticCode::InvalidQmdMetadata, Severity::Error, message);
            diagnostic.span = Some(span);
            invalid(diagnostic);
        };
        let MetadataValue::Mapping { entries, .. } = value else {
            report(span, "Document crossref must be a mapping.".to_owned());
            return;
        };
        let mut seen = BTreeSet::new();
        for entry in entries {
            let key = entry.key.value.as_str();
            if !seen.insert(key) {
                report(entry.span, format!("Duplicate crossref option `{key}`."));
                continue;
            }
            if let Err(message) = self.set(key, Value::Yaml(&entry.value, source)) {
                report(entry.span, format!("Crossref option `{key}` {message}."));
            }
        }
    }

    fn set(&mut self, key: &str, value: Value<'_>) -> Result<(), &'static str> {
        let text = || value.string().ok_or("must be text");
        let scheme = || {
            Scheme::parse(&text()?)
                .ok_or("must be arabic, roman, roman i, or alpha followed by a letter")
        };
        match key {
            "ref-hyperlink" => {
                self.hyperlink = Some(value.boolean().ok_or("must be true or false")?)
            }
            "title-delim" => self.delimiter = Some(text()?),
            "labels" => self.labels = scheme()?,
            "subref-labels" => self.subrefs = Some(scheme()?),
            _ => {
                let kind = Kind::of(key).ok_or("is unsupported")?;
                let settings = self.kinds.entry(kind).or_default();
                match key.split_once('-').map(|(_, opt)| opt) {
                    Some("prefix") => settings.prefix = Some(text()?),
                    Some("title") => settings.title = Some(text()?),
                    Some("labels") => settings.labels = Some(scheme()?),
                    _ => return Err("is unsupported"),
                }
            }
        }
        Ok(())
    }

    pub fn delimiter(&self) -> &str {
        self.delimiter.as_deref().unwrap_or(":")
    }

    pub fn number(&self, kind: Kind, ordinal: usize) -> String {
        self.kinds
            .get(&kind)
            .and_then(|s| s.labels)
            .unwrap_or(self.labels)
            .format(ordinal)
    }

    pub fn panel(&self, index: usize) -> String {
        self.subrefs
            .unwrap_or(Scheme::Alpha(b'a'))
            .format(index + 1)
    }

    pub fn label(&self, kind: Kind, number: &str, caption: bool) -> String {
        let name = self
            .kinds
            .get(&kind)
            .and_then(|s| {
                if caption {
                    s.title.as_deref()
                } else {
                    s.prefix.as_deref()
                }
            })
            .unwrap_or(kind.name());
        if name.is_empty() {
            number.to_owned()
        } else {
            format!("{name} {number}")
        }
    }
}
