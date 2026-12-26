//! Built-in QMD inlines and conditional content. Resolve values as text, never
//! as source code. Keep both output decisions in the portable document.
use super::{
    AdapterContext, Attributes, ContentVisibility, Diagnostic, DiagnosticCode, Inline,
    MetadataValue, Severity, SourceSpan,
};
use crate::ir::{DocumentContainerKind, InlineStyle};
use std::collections::BTreeSet;

fn lookup<'a>(mut value: &'a MetadataValue, path: &str) -> Option<&'a MetadataValue> {
    let mut key = String::new();
    let mut chars = path.chars();
    loop {
        let last = loop {
            match chars.next() {
                None => break true,
                Some('.') => break false,
                Some('\\') => key.push(chars.next()?),
                Some(c) => key.push(c),
            }
        };
        if key.is_empty() {
            return None;
        }
        value = match value {
            MetadataValue::Mapping { entries, .. } => {
                &entries.iter().find(|e| e.key.value == key)?.value
            }
            MetadataValue::Sequence { items, .. } => {
                items.get(key.parse::<usize>().ok()?.checked_sub(1)?)?
            }
            _ => return None,
        };
        if last {
            return Some(value);
        }
        key.clear();
    }
}

fn keyboard(args: &[String], span: SourceSpan) -> Option<Vec<Inline>> {
    let mut keys = Vec::new();
    let mut platforms = BTreeSet::new();
    for arg in args {
        let shortcut = if let Some((platform, shortcut)) = arg.split_once('=') {
            let label = match platform {
                "mac" => "macOS",
                "win" => "Windows",
                "linux" => "Linux",
                _ => return None,
            };
            if !platforms.insert(platform) {
                return None;
            }
            if !keys.is_empty() {
                keys.push(Inline::Text {
                    value: ", ".into(),
                    span,
                });
            }
            keys.push(Inline::Text {
                value: format!("{label} "),
                span,
            });
            shortcut
        } else if args.len() == 1 {
            arg
        } else {
            return None;
        };
        if shortcut.trim().is_empty() {
            return None;
        }
        keys.push(Inline::Styled {
            style: InlineStyle::Keyboard,
            inlines: vec![Inline::Text {
                value: shortcut.into(),
                span,
            }],
            span,
        });
    }
    (!keys.is_empty()).then_some(keys)
}

impl AdapterContext<'_> {
    fn syntax_error(&mut self, message: impl Into<String>, span: SourceSpan) {
        let mut diagnostic = Diagnostic::new(
            DiagnosticCode::UnsupportedAuthoredSyntax,
            Severity::Error,
            message,
        );
        diagnostic.span = Some(span);
        self.diagnostics.push(diagnostic);
    }

    pub(super) fn shortcode(&mut self, raw: &str, span: SourceSpan) -> Option<Vec<Inline>> {
        let literal = |value: &str| {
            vec![Inline::Text {
                value: value.into(),
                span,
            }]
        };
        if raw.starts_with("{{{<") && raw.ends_with(">}}}") {
            return Some(literal(&raw[1..raw.len() - 1]));
        }
        let args = panache_parser::syntax::split_shortcode_args(
            raw.strip_prefix("{{<")?.strip_suffix(">}}")?,
        );
        let (name, args) = args.split_first()?;
        match name.as_str() {
            "kbd" => {
                if let Some(keys) = keyboard(args, span) {
                    return Some(keys);
                }
                self.syntax_error(
                    "Expected a keyboard shortcut or unique mac, win, or linux shortcuts.",
                    span,
                );
            }
            "var" | "meta" => {
                if let [key] = args {
                    if let Some((metadata, source)) = self.metadata {
                        let data = if name == "var" {
                            lookup(metadata, "variables")
                        } else {
                            Some(metadata)
                        };
                        if let Some(scalar @ MetadataValue::Scalar { value, .. }) =
                            data.and_then(|m| lookup(m, key))
                        {
                            let cooked =
                                super::preparation::scalars::Value::Yaml(scalar, source).string();
                            return Some(literal(cooked.as_deref().unwrap_or(value)));
                        }
                    }
                    self.syntax_error(format!("Expected a scalar value for `{name} {key}`."), span);
                } else {
                    self.syntax_error(format!("Expected exactly one key for `{name}`."), span);
                }
            }
            _ => return None,
        }
        Some(literal(raw))
    }

    pub(super) fn conditional_div(
        &mut self,
        attrs: &Attributes,
        span: SourceSpan,
    ) -> Option<DocumentContainerKind> {
        let ContentVisibility { html, markdown } = self.conditional(attrs, span)?;
        Some(DocumentContainerKind::Conditional { html, markdown })
    }

    pub(super) fn conditional(
        &mut self,
        attrs: &Attributes,
        span: SourceSpan,
    ) -> Option<ContentVisibility> {
        let mut classes = attrs
            .classes
            .iter()
            .filter(|c| matches!(c.value.as_str(), "content-visible" | "content-hidden"));
        let hidden = classes.next()?.value == "content-hidden";
        if classes.next().is_some() || attrs.classes.len() != 1 {
            self.syntax_error(
                "Conditional content requires a single visibility class.",
                span,
            );
        }
        let mut seen = BTreeSet::new();
        let (mut html, mut markdown) = (true, true);
        for attr in &attrs.key_values {
            let key = attr.key.value.as_str();
            let value = attr.value.value.as_str();
            if !seen.insert(key) || value.is_empty() {
                self.syntax_error(
                    format!("Duplicate or empty condition `{key}`."),
                    attr.key.span,
                );
                continue;
            }
            let (web, md) = match key {
                "when-format" | "unless-format" => (
                    matches!(value, "html" | "html4" | "html5" | "html:js"),
                    matches!(
                        value,
                        "markdown" | "md" | "gfm" | "commonmark" | "commonmark_x"
                    ),
                ),
                "when-meta" | "unless-meta" => {
                    let flag = match self.metadata.and_then(|(m, _)| lookup(m, value)) {
                        Some(MetadataValue::Scalar { raw, .. }) if raw == "true" => true,
                        Some(MetadataValue::Scalar { raw, .. }) if raw == "false" => false,
                        None => false,
                        _ => {
                            self.syntax_error(
                                format!("Expected boolean metadata for `{value}`."),
                                attr.value.span,
                            );
                            false
                        }
                    };
                    (flag, flag)
                }
                _ => {
                    self.syntax_error(
                        format!("Unknown visibility condition `{key}`."),
                        attr.key.span,
                    );
                    continue;
                }
            };
            let unless = key.starts_with("unless-");
            html &= web != unless;
            markdown &= md != unless;
        }
        Some(ContentVisibility {
            html: html != hidden,
            markdown: markdown != hidden,
        })
    }
}
