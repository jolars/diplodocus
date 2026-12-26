//! Directory metadata for file-backed QMD collections. Materialize one effective
//! header so execution, snapshot replay and rendering see exactly the same page.

use super::includes::{Expanded, IncludeError};
use super::preparation::scalars::Value;
use super::{AuthoredFormat, parse_authored_document, prepare_collection_document};
use crate::configuration::ContentConfiguration;
use crate::diagnostics::{Diagnostic, DiagnosticCode, Severity};
use crate::ir::{IncludeSourceRange, MetadataValue, SourceLocation, SourceSpan};
use crate::paths::ResolvedRepositoryPaths;
use panache_parser::syntax::AstNode;
use std::fs;
use std::path::{Path, PathBuf};

fn layers(root: &Path, path: &Path) -> Vec<[PathBuf; 2]> {
    let mut dirs = path
        .parent()
        .into_iter()
        .flat_map(Path::ancestors)
        .take_while(|dir| dir.starts_with(root))
        .collect::<Vec<_>>();
    dirs.reverse();
    std::iter::once(["_variables.yml", "_variables.yaml"].map(|name| root.join(name)))
        .chain(
            dirs.into_iter()
                .map(|dir| ["_metadata.yml", "_metadata.yaml"].map(|name| dir.join(name))),
        )
        .collect()
}

pub(crate) fn candidates(root: &Path, path: &Path) -> impl Iterator<Item = PathBuf> {
    layers(root, path).into_iter().flatten()
}

fn error(location: &SourceLocation, message: impl Into<String>) -> IncludeError {
    IncludeError::Diagnostics(vec![
        Diagnostic::new(DiagnosticCode::InvalidQmdMetadata, Severity::Error, message)
            .with_source(super::includes::source(location)),
    ])
}

/// Frame a YAML file for the same parser used for page frontmatter. Return the
/// prefix length so validation spans can be translated back to file offsets.
pub(crate) fn frame(source: &str) -> (String, usize) {
    let prefix = if source.lines().next() == Some("---") {
        ""
    } else {
        "---\n"
    };
    let suffix = match source.trim_end().lines().last() {
        Some("---" | "...") => "\n",
        _ => "\n---\n",
    };
    (format!("{prefix}{source}{suffix}"), prefix.len())
}

pub(crate) fn header_end(text: &str) -> usize {
    let mut options = panache_parser::ParserOptions::for_flavor(panache_parser::Flavor::Quarto);
    options.extensions.yaml_metadata_block = true;
    panache_parser::parse_document(text, Some(options))
        .document()
        .frontmatter()
        .map_or(0, |header| usize::from(header.syntax().text_range().end()))
}

// Retain the declaring directory for each leaf. In particular, two entries
// named "references.bib" in different directories need distinct base paths.
enum Node {
    Map(Vec<(String, Node)>),
    List(Vec<Node>),
    Scalar(String, PathBuf),
}

impl Node {
    fn read(value: &MetadataValue, source: &str, dir: &Path) -> Self {
        match value {
            MetadataValue::Mapping { entries, .. } => Self::Map(
                entries
                    .iter()
                    .map(|entry| {
                        (
                            entry.key.value.clone(),
                            Self::read(&entry.value, source, dir),
                        )
                    })
                    .collect(),
            ),
            MetadataValue::Sequence { items, .. } => Self::List(
                items
                    .iter()
                    .map(|item| Self::read(item, source, dir))
                    .collect(),
            ),
            MetadataValue::Scalar { raw, .. } => {
                let literal = Value::Yaml(value, source)
                    .string()
                    .map(|s| serde_json::to_string(&s).unwrap())
                    .unwrap_or_else(|| raw.clone());
                Self::Scalar(literal, dir.to_owned())
            }
            _ => Self::Scalar("null".into(), dir.to_owned()),
        }
    }

    fn merge(&mut self, next: Self) {
        match (self, next) {
            (Self::Map(entries), Self::Map(new)) => {
                for (key, value) in new {
                    if let Some((_, old)) = entries.iter_mut().find(|(k, _)| k == &key) {
                        old.merge(value);
                    } else {
                        entries.push((key, value));
                    }
                }
            }
            (Self::List(items), Self::List(new)) => items.extend(new),
            (Self::List(items), value) => items.push(value),
            (old, Self::List(mut items)) => {
                let first = std::mem::replace(old, Self::List(Vec::new()));
                items.insert(0, first);
                *old = Self::List(items);
            }
            (old, value) => *old = value,
        }
    }

    fn yaml(&self) -> String {
        match self {
            Self::Scalar(literal, _) => literal.clone(),
            Self::List(items) => format!(
                "[{}]",
                items.iter().map(Self::yaml).collect::<Vec<_>>().join(", ")
            ),
            Self::Map(entries) => format!(
                "{{{}}}",
                entries
                    .iter()
                    .map(|(key, value)| format!(
                        "{}: {}",
                        serde_json::to_string(key).unwrap(),
                        value.yaml()
                    ))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }

    fn directories(&self, dirs: &mut Vec<PathBuf>) {
        match self {
            Self::Scalar(_, dir) => dirs.push(dir.clone()),
            Self::List(items) => items.iter().for_each(|item| item.directories(dirs)),
            Self::Map(_) => {}
        }
    }
}

pub(crate) fn is_variables(file: &Path) -> bool {
    file.file_stem().is_some_and(|stem| stem == "_variables")
}

// Variable names such as "layout" or "author" are data, not page options.
fn variables(source: &str, location: &SourceLocation, dir: &Path) -> Result<Node, IncludeError> {
    use panache_parser::syntax::{parse_yaml_documents, validate_yaml_text};
    validate_yaml_text(source).map_err(|e| error(location, e.message()))?;
    let documents = parse_yaml_documents(source);
    let [document] = documents.as_slice() else {
        return Err(error(location, "Expected one YAML document of variables."));
    };
    let Some(value @ MetadataValue::Mapping { .. }) =
        document.as_node().as_ref().map(super::yaml_value)
    else {
        return Err(error(location, "Expected a YAML mapping of variables."));
    };
    let mut diagnostics = super::preparation::syntax_diagnostics(document.syntax());
    super::preparation::variable_diagnostics(&value, &mut diagnostics);
    if !diagnostics.is_empty() {
        for diagnostic in &mut diagnostics {
            diagnostic.source = Some(super::includes::source(location));
        }
        return Err(IncludeError::Diagnostics(diagnostics));
    }
    Ok(Node::Map(vec![(
        "variables".into(),
        Node::read(&value, source, dir),
    )]))
}

fn layer(
    text: &str,
    offset: usize,
    location: &SourceLocation,
    dir: &Path,
    collection: Option<&ContentConfiguration>,
) -> Result<Node, IncludeError> {
    let parsed = if let Some(collection) = collection {
        prepare_collection_document(text, collection)
            .map_err(|e| error(location, e.to_string()))?
            .parsed
    } else {
        parse_authored_document(text, AuthoredFormat::Qmd)
    };
    let mut errors = Vec::new();
    for mut diagnostic in parsed
        .diagnostics
        .into_iter()
        .filter(|d| d.severity == Severity::Error)
    {
        diagnostic.source = Some(super::includes::source(location));
        for span in diagnostic
            .span
            .iter_mut()
            .chain(&mut diagnostic.related_spans)
        {
            span.start = span.start.saturating_sub(offset);
            span.end = span.end.saturating_sub(offset);
        }
        errors.push(diagnostic);
    }
    if !errors.is_empty() {
        return Err(IncludeError::Diagnostics(errors));
    }
    let Some(value @ MetadataValue::Mapping { .. }) = &parsed.document.frontmatter else {
        return Err(error(location, "Expected a YAML mapping of QMD metadata."));
    };
    if !parsed.document.blocks.is_empty() {
        return Err(error(
            location,
            "A metadata file may contain only one YAML mapping.",
        ));
    }
    Ok(Node::read(value, text, dir))
}

/// Compute defaults before following nested directives, but replace the
/// header only after expansion so all original byte offsets remain valid.
pub(super) struct Header {
    pub text: String,
    end: usize,
}

pub(super) fn load(
    expanded: &mut Expanded,
    text: &str,
    path: &Path,
    root: &Path,
    repository: &ResolvedRepositoryPaths,
    collection: Option<&ContentConfiguration>,
) -> Result<Option<Header>, IncludeError> {
    let mut merged = Node::Map(vec![]);
    let page = expanded.inputs[0].0.clone();
    for pair in layers(root, path) {
        let mut found = false;
        for file in &pair {
            match fs::symlink_metadata(file) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Ok(m) if m.is_file() => {}
                _ => {
                    return Err(error(
                        &page,
                        format!("Expected a regular metadata file at {}.", file.display()),
                    ));
                }
            }
            let location = repository.source_location(file, None)?;
            if found {
                return Err(error(
                    &location,
                    format!(
                        "Choose either {} or {}.",
                        pair[0].file_name().unwrap().display(),
                        pair[1].file_name().unwrap().display()
                    ),
                ));
            }
            found = true;
            let source = fs::read_to_string(file)
                .map_err(|_| error(&location, "Expected UTF-8 metadata."))?;
            if !source
                .lines()
                .all(|l| l.trim().is_empty() || l.trim_start().starts_with('#'))
            {
                let dir = file.parent().unwrap();
                if is_variables(file) {
                    merged.merge(variables(&source, &location, dir)?);
                } else {
                    let (wrapped, offset) = frame(&source);
                    merged.merge(layer(&wrapped, offset, &location, dir, collection)?);
                }
            }
            expanded.metadata_paths.push(file.clone());
            expanded.inputs.push((location, source));
        }
    }
    if matches!(&merged, Node::Map(entries) if entries.is_empty()) {
        return Ok(None);
    }
    let end = header_end(text);
    if end > 0 {
        merged.merge(layer(
            &text[..end],
            0,
            &page,
            path.parent().unwrap(),
            collection,
        )?);
    }
    let Node::Map(entries) = merged else {
        unreachable!()
    };
    for name in ["bibliography", "csl"] {
        if let Some((_, node)) = entries.iter().find(|(key, _)| key == name) {
            node.directories(&mut expanded.citation_dirs);
        }
    }
    let mut header = String::from("---\n");
    for (key, value) in entries {
        header.push_str(&format!("{key}: {}\n", value.yaml()));
    }
    header.push_str("---\n");
    Ok(Some(Header { text: header, end }))
}

impl Header {
    pub fn apply(self, expanded: &mut Expanded, text: &str) {
        let Header { text: header, end } = self;
        let page = expanded.inputs[0].0.clone();
        // Only the generated header has no verbatim source span. Keep all body
        // ranges, including nested include chains, in original file coordinates.
        expanded.ranges.retain_mut(|range| {
            if range.expanded.end <= end {
                return false;
            }
            if range.expanded.start < end {
                range.original.span.as_mut().unwrap().start += end - range.expanded.start;
                range.line += text[range.expanded.start..end].matches('\n').count();
                range.expanded.start = end;
            }
            range.expanded.start = header.len() + (range.expanded.start - end);
            range.expanded.end = header.len() + (range.expanded.end - end);
            true
        });
        expanded.ranges.insert(
            0,
            IncludeSourceRange {
                original: page,
                expanded: SourceSpan {
                    start: 0,
                    end: header.len(),
                },
                line: 1,
                include_chain: vec![],
            },
        );
        expanded.text.replace_range(..end, &header);
    }
}
