use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use panache_parser::syntax::{AstNode, SyntaxKind};
use panache_parser::{Flavor, ParserOptions};
use regex::Regex;

use crate::diagnostics::{Diagnostic, DiagnosticSource};
use crate::documents::{AuthoredFormat, ParseMode, parse_document_with_resources};
use crate::ir::*;

#[derive(Default)]
pub(super) struct Documentation {
    markdown: String,
    comments: Vec<SourceLocation>,
}

impl Documentation {
    pub(super) fn push(&mut self, markdown: &str, comment: SourceLocation) {
        if markdown.trim().is_empty() {
            return;
        }
        if !self.markdown.is_empty() {
            self.markdown.push_str("\n\n");
        }
        self.markdown.push_str(markdown);
        self.comments.push(comment);
    }

    pub(super) fn append(&mut self, other: Self) {
        if !self.markdown.is_empty() && !other.markdown.is_empty() {
            self.markdown.push_str("\n\n");
        }
        self.markdown.push_str(&other.markdown);
        self.comments.extend(other.comments);
    }
}

pub(super) fn decode(comment: &str) -> Option<String> {
    let content = comment.strip_prefix("/**")?.strip_suffix("*/")?;
    Some(
        content
            .lines()
            .map(|line| {
                let left = line.trim_start();
                left.strip_prefix('*')
                    .map(|content| content.strip_prefix(' ').unwrap_or(content))
                    .unwrap_or(line)
            })
            .collect::<Vec<_>>()
            .join("\n")
            .trim()
            .to_owned(),
    )
}

pub(super) fn internal(doc: &str) -> bool {
    sections(doc)
        .iter()
        .any(|(tag, _)| matches!(*tag, "internal" | "private"))
}

pub(super) fn markdown(doc: &str, language: &str) -> String {
    let mut markdown = Vec::new();
    for (tag, text) in sections(doc) {
        let text = text.trim();
        let section = match tag {
            "" | "description" | "remarks" => text.to_owned(),
            "param" | "arg" | "argument" => format!("**Parameter** {text}"),
            "returns" | "return" => format!("**Returns** {text}"),
            "throws" | "exception" => format!("**Throws** {text}"),
            "deprecated" => format!("**Deprecated.** {text}"),
            "since" => format!("**Since** {text}"),
            "see" => format!("**See also** {text}"),
            "example" if (text.starts_with("```") || text.starts_with("~~~")) => {
                format!("**Example**\n\n{text}")
            }
            "example" => {
                let max_run = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
                let fence = "`".repeat((max_run + 1).max(3));
                format!("**Example**\n\n{fence}{language}\n{text}\n{fence}")
            }
            "public" | "private" | "internal" => continue,
            _ => format!("`@{tag}` {text}"),
        };
        markdown.push(section);
    }
    markdown.join("\n\n")
}

fn sections(doc: &str) -> Vec<(&str, &str)> {
    let mut sections = Vec::new();
    let mut start = 0;
    let mut offset = 0;
    let mut tag = "";
    let mut fence = None;
    for line in doc.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if let Some(marker) = trimmed.chars().next().filter(|c| matches!(c, '`' | '~')) {
            let run = trimmed.chars().take_while(|c| *c == marker).count();
            if let Some((opening, length)) = fence {
                if opening == marker && run >= length && trimmed[run..].trim().is_empty() {
                    fence = None;
                }
            } else if run >= 3 {
                fence = Some((marker, run));
            }
        }
        if fence.is_none()
            && let Some(annotation) = trimmed.strip_prefix('@')
        {
            let end = annotation
                .find(char::is_whitespace)
                .unwrap_or(annotation.len());
            let name = &annotation[..end];
            if !name.is_empty()
                && name.bytes().all(|c| c.is_ascii_alphabetic())
                && (tag != "example" || is_jsdoc_tag(name))
            {
                sections.push((tag, &doc[start..offset]));
                tag = name;
                start = offset + line.len() - trimmed.len() + 1 + end;
            }
        }
        offset += line.len();
    }
    sections.push((tag, &doc[start..]));
    sections
}

// Within an unfenced example, an unknown @word can be a decorator.
fn is_jsdoc_tag(name: &str) -> bool {
    matches!(
        name,
        "example"
            | "description"
            | "remarks"
            | "param"
            | "arg"
            | "argument"
            | "returns"
            | "return"
            | "throws"
            | "exception"
            | "deprecated"
            | "since"
            | "see"
            | "public"
            | "private"
            | "internal"
            | "default"
            | "defaultValue"
            | "type"
            | "template"
            | "typeParam"
            | "author"
            | "version"
    )
}

pub(super) fn inline_code(code: &str) -> String {
    let run = code.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(run + 1);
    format!("{fence} {code} {fence}")
}

fn inline_links(
    markdown: &str,
    package: &str,
    names: &BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    static LINKS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\{(@link(?:plain|code)?)[ \t]+([^\s|}]+)(?:[ \t|]+([^}\r\n]*))?\}")
            .expect("JSDoc inline link pattern")
    });
    let parsed =
        panache_parser::parse_document(markdown, Some(ParserOptions::for_flavor(Flavor::Gfm)));
    // Keep literal examples, inline code, HTML and existing links intact.
    let protected: Vec<_> = parsed
        .document()
        .syntax()
        .descendants()
        .filter(|node| {
            matches!(
                node.kind(),
                SyntaxKind::CODE_BLOCK
                    | SyntaxKind::INLINE_CODE
                    | SyntaxKind::HTML_BLOCK
                    | SyntaxKind::HTML_BLOCK_RAW
                    | SyntaxKind::LINK
            )
        })
        .map(|node| usize::from(node.text_range().start())..usize::from(node.text_range().end()))
        .collect();
    let mut result = String::new();
    let mut destinations = BTreeMap::new();
    let mut offset = 0;
    for capture in LINKS.captures_iter(markdown) {
        let whole = capture.get(0).expect("whole match");
        if protected
            .iter()
            .any(|span| span.start < whole.end() && whole.start() < span.end)
            || markdown[..whole.start()]
                .bytes()
                .rev()
                .take_while(|byte| *byte == b'\\')
                .count()
                % 2
                == 1
        {
            continue;
        }
        let target = &capture[2];
        let label = capture
            .get(3)
            .map(|part| part.as_str().trim())
            .filter(|label| !label.is_empty());
        let text = label.unwrap_or(target);
        let tag = &capture[1];
        let label = if tag == "@linkcode" || (tag == "@link" && label.is_none()) {
            inline_code(text)
        } else {
            let mut escaped = String::new();
            for ch in text.chars() {
                if ch.is_ascii_punctuation() {
                    escaped.push('\\');
                }
                escaped.push(ch);
            }
            escaped
        };
        result.push_str(&markdown[offset..whole.start()]);
        let destination = names
            .get(target)
            .map(|id| format!("@ref {package}::{id}"))
            .or_else(|| {
                url::Url::parse(target)
                    .ok()
                    .filter(|url| {
                        matches!(url.scheme(), "https" | "http")
                            && url.host_str().is_some()
                            && url.username().is_empty()
                            && url.password().is_none()
                    })
                    .map(|url| url.to_string())
            });
        if let Some(destination) = destination {
            let mut marker = format!("diplodocus-jsdoc-link-{}", destinations.len());
            while markdown.contains(&marker) {
                marker.push('-');
            }
            result.push_str(&format!("[{label}]({marker})"));
            destinations.insert(marker, destination);
        } else {
            result.push_str(&label);
        }
        offset = whole.end();
    }
    result.push_str(&markdown[offset..]);
    (result, destinations)
}

impl Documentation {
    pub(super) fn parse(
        &self,
        package: &str,
        names: &BTreeMap<String, String>,
    ) -> (Option<SourcedDocument>, Vec<Diagnostic>) {
        let Some(file) = self.comments.first() else {
            return (None, Vec::new());
        };
        let (markdown, destinations) = if self.markdown.contains("{@link") {
            inline_links(&self.markdown, package, names)
        } else {
            (self.markdown.clone(), BTreeMap::new())
        };
        let parsed = parse_document_with_resources(
            &markdown,
            AuthoredFormat::Gfm,
            ParseMode::JsDoc,
            &|target, _| {
                destinations
                    .get(target)
                    .cloned()
                    .unwrap_or_else(|| target.to_owned())
            },
        );
        let source = |file: &SourceLocation| DiagnosticSource::Repository {
            repository: file.repository.clone(),
            path: file.path.clone(),
        };
        let mut seen = BTreeSet::new();
        let provenance = self
            .comments
            .iter()
            .filter(|comment| {
                seen.insert((
                    &comment.repository,
                    &comment.path,
                    comment.span.map(|span| (span.start, span.end)),
                ))
            })
            .map(|comment| Provenance {
                activity: ProvenanceActivity::Declaration,
                source: Some(source(comment)),
                span: comment.span,
                tools: BTreeMap::from([(
                    "panache-parser".into(),
                    env!("DIPLODOCUS_PANACHE_VERSION").into(),
                )]),
            })
            .collect();
        let diagnostics = parsed
            .diagnostics
            .into_iter()
            .map(|mut diagnostic| {
                // Markdown spans address the normalized comment text.
                diagnostic.source = Some(source(file));
                diagnostic.span = None;
                diagnostic.related_spans.clear();
                diagnostic
            })
            .collect();
        (
            Some(SourcedDocument {
                document: parsed.document,
                source_format: DocumentFormat::Extracted {
                    name: "jsdoc".into(),
                },
                source_location: Some(SourceLocation {
                    span: None,
                    ..file.clone()
                }),
                generated_source: None,
                raw_source: Some(markdown),
                provenance,
            }),
            diagnostics,
        )
    }

    pub(super) fn is_empty(&self) -> bool {
        self.comments.is_empty()
    }
}
