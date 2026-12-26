use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use super::{AssemblyError, diagnostic};
use crate::diagnostics::{Diagnostic, DiagnosticCode, DiagnosticSource, Severity};
use crate::documents::{AuthoredFormat, inline_text};
use crate::ir::{
    Attributes, Block, Document, DocumentContainerKind, Inline, InlineStyle, MetadataValue,
    SourceSpan, SpannedString,
};
use crate::paths::ResolvedRepositoryPaths;
use hayagriva::citationberg::taxonomy::Locator;
use hayagriva::citationberg::{
    FontStyle, FontVariant, FontWeight, IndependentStyle, VerticalAlign,
};
use hayagriva::{
    BibliographyDriver, BibliographyRequest, CitationItem, CitationRequest, CitePurpose, Elem,
    ElemChild, ElemChildren, ElemMeta, Formatted, Library, LocatorPayload, SpecificLocator,
};

pub(crate) fn metadata<'a>(document: &'a Document, key: &str) -> Option<&'a MetadataValue> {
    let MetadataValue::Mapping { entries, .. } = document.frontmatter.as_ref()? else {
        return None;
    };
    entries
        .iter()
        .find(|e| e.key.value == key)
        .map(|e| &e.value)
}

pub(crate) fn declared_files(document: &Document) -> Result<Vec<(&str, &str)>, String> {
    let mut files = Vec::new();
    let invalid = || {
        "Bibliography must name local files; csl must name one independent local style.".to_owned()
    };
    for key in ["bibliography", "csl"] {
        match metadata(document, key) {
            None => {}
            Some(MetadataValue::Scalar { value, .. }) => files.push((key, value.as_str())),
            Some(MetadataValue::Sequence { items, .. }) if key == "bibliography" => {
                for item in items {
                    let MetadataValue::Scalar { value, .. } = item else {
                        return Err(invalid());
                    };
                    files.push((key, value.as_str()));
                }
            }
            _ => return Err(invalid()),
        }
    }
    Ok(files)
}

pub(crate) fn needs_resolution(format: AuthoredFormat, document: &mut Document) -> bool {
    if !matches!(format, AuthoredFormat::Rmd | AuthoredFormat::Qmd) {
        return false;
    }
    if ["bibliography", "csl", "nocite"]
        .into_iter()
        .any(|key| metadata(document, key).is_some())
    {
        return true;
    }
    let mut has_citation = false;
    visit(&mut document.blocks, &mut |inline| {
        has_citation |= matches!(inline, Inline::Citation { .. });
    });
    has_citation
}

pub(super) fn inputs(
    document: &Document,
    path: &Path,
    repository: &ResolvedRepositoryPaths,
) -> Result<Vec<PathBuf>, AssemblyError> {
    inputs_from(document, path, repository, &[])
}

pub(super) fn inputs_from(
    document: &Document,
    path: &Path,
    repository: &ResolvedRepositoryPaths,
    dirs: &[PathBuf],
) -> Result<Vec<PathBuf>, AssemblyError> {
    declared_files(document)
        .map_err(|message| {
            AssemblyError::Diagnostics(vec![diagnostic(
                DiagnosticCode::UnsupportedAuthoredSyntax,
                message,
            )])
        })?
        .into_iter()
        .enumerate()
        .map(|(index, (key, value))| {
            Ok(crate::paths::resolve_input_file(
                &repository.path,
                key,
                Path::new(value),
                dirs.get(index)
                    .map(PathBuf::as_path)
                    .unwrap_or_else(|| path.parent().expect("document parent")),
            )?)
        })
        .collect()
}

pub(super) fn apply(
    document: &mut Document,
    inputs: &[String],
    origin: DiagnosticSource,
) -> Result<(), AssemblyError> {
    resolve(document, inputs, true).map_err(|message| {
        AssemblyError::Diagnostics(vec![
            Diagnostic::new(
                DiagnosticCode::UnresolvedDocumentReference,
                Severity::Error,
                message,
            )
            .with_source(origin),
        ])
    })
}

pub(crate) fn restore(
    document: &mut Document,
    inputs: &[String],
    extended: bool,
) -> Result<(), String> {
    if inputs.is_empty() && declared_files(document)?.is_empty() {
        // Older QMD snapshots retained citation syntax as unsupported inlines.
        visit(&mut document.blocks, &mut |inline| {
            if let Inline::Citation { raw, span, .. } = inline {
                *inline = Inline::Unsupported {
                    source_kind: "CITATION".into(),
                    raw: std::mem::take(raw),
                    span: *span,
                };
            }
        });
        return Ok(());
    }
    resolve(document, inputs, extended)
}

fn resolve(document: &mut Document, inputs: &[String], extended: bool) -> Result<(), String> {
    if declared_files(document)?.len() != inputs.len() {
        return Err("Missing citation inputs.".into());
    }
    let mut library = Library::new();
    let custom_style = metadata(document, "csl").is_some();
    let mut style = None;
    for (i, text) in inputs.iter().enumerate() {
        if custom_style && i == inputs.len() - 1 {
            style = Some(
                IndependentStyle::from_xml(text)
                    .map_err(|e| format!("Invalid independent CSL style: {e}"))?,
            );
        } else {
            let parsed = hayagriva::io::from_biblatex_str(text)
                .map_err(|e| format!("Invalid BibTeX bibliography: {e:?}"))?;
            for entry in parsed.iter() {
                if library.get(entry.key()).is_some() {
                    return Err(format!("Duplicate bibliography key: {}", entry.key()));
                }
                library.push(entry);
            }
        }
    }
    let style = style.unwrap_or_else(
        || match hayagriva::archive::ArchivedStyle::ChicagoAuthorDate.get() {
            hayagriva::citationberg::Style::Independent(style) => style,
            _ => unreachable!(),
        },
    );
    let locales = hayagriva::archive::locales();
    let mut specs = Vec::new();
    visit(&mut document.blocks, &mut |inline| {
        if let Inline::Citation {
            raw, keys, span, ..
        } = inline
        {
            specs.push((raw.clone(), keys.clone(), *span));
        }
    });
    let uncited = if extended {
        uncited_entries(
            document,
            &library,
            specs.iter().flat_map(|(_, keys, _)| keys),
        )?
    } else {
        Vec::new()
    };
    if specs.is_empty() && uncited.is_empty() {
        return Ok(());
    }
    let mut driver = BibliographyDriver::new();
    for (i, (raw, keys, _)) in specs.iter().enumerate() {
        let parts = citation_parts(raw, keys, extended);
        let mut items = Vec::new();
        for (key, (locator, suppress_author)) in keys.iter().zip(parts) {
            let entry = library
                .get(key)
                .ok_or_else(|| format!("Unknown bibliography key: {key}"))?;
            let mut item = CitationItem::with_entry(entry);
            if suppress_author {
                item.purpose = Some(CitePurpose::Year);
            } else if !raw.starts_with('[') {
                item.purpose = Some(CitePurpose::Prose);
            }
            item.locator = locator;
            items.push(item);
        }
        driver.citation(CitationRequest::new(
            items,
            &style,
            None,
            &locales,
            Some(i + 1),
        ));
    }
    if !uncited.is_empty() {
        driver.citation(CitationRequest::new(uncited, &style, None, &locales, None));
    }
    let result = driver.finish(BibliographyRequest {
        style: &style,
        locale: None,
        locale_files: &locales,
    });
    let mut rendered = result
        .citations
        .into_iter()
        .zip(&specs)
        .map(|(citation, (raw, keys, span))| {
            let mut children = elements(&citation.citation, keys, *span);
            if raw.starts_with('[') && raw.contains("-@") {
                children.insert(
                    0,
                    Inline::Text {
                        value: style.citation.layout.prefix.clone().unwrap_or_default(),
                        span: *span,
                    },
                );
                children.push(Inline::Text {
                    value: style.citation.layout.suffix.clone().unwrap_or_default(),
                    span: *span,
                });
            }
            if let Some(number) = citation.note_number {
                let note = Block::Container {
                    kind: DocumentContainerKind::Footnote,
                    identifier: Some(format!("cite-note-{number}")),
                    blocks: vec![Block::Paragraph {
                        inlines: children,
                        span: *span,
                    }],
                    span: *span,
                };
                (
                    vec![Inline::Styled {
                        style: InlineStyle::Superscript,
                        inlines: vec![link(
                            format!("#cite-note-{number}"),
                            vec![Inline::Text {
                                value: number.to_string(),
                                span: *span,
                            }],
                            *span,
                        )],
                        span: *span,
                    }],
                    Some(note),
                )
            } else {
                (children, None)
            }
        })
        .collect::<Vec<_>>()
        .into_iter();
    let mut notes = Vec::new();
    visit(&mut document.blocks, &mut |inline| {
        if let Inline::Citation { inlines, .. } = inline
            && let Some((children, note)) = rendered.next()
        {
            *inlines = children;
            if let Some(note) = note {
                notes.push(note);
            }
        }
    });
    if !notes.is_empty() {
        document.blocks.push(Block::Container {
            kind: DocumentContainerKind::Footnotes,
            identifier: None,
            blocks: notes,
            span: document.span,
        });
    }
    if let Some(bibliography) = result.bibliography
        && !bibliography.items.is_empty()
    {
        let mut entries = Vec::new();
        for entry in bibliography.items {
            let mut content = entry.content;
            if let Some(first) = entry.first_field {
                content.0.insert(0, first);
            }
            entries.push(Block::Container {
                kind: DocumentContainerKind::BibliographyEntry,
                identifier: Some(reference_id(&entry.key)),
                blocks: vec![Block::Paragraph {
                    inlines: elements(&content, &[], document.span),
                    span: document.span,
                }],
                span: document.span,
            });
        }
        if let Some(slot) = bibliography_slot(&mut document.blocks) {
            slot.extend(entries);
        } else {
            let insertion = reference_section(document);
            document.blocks.splice(insertion..insertion, entries);
        }
    }
    Ok(())
}

fn uncited_entries<'a, 'b>(
    document: &Document,
    library: &'a Library,
    cited_keys: impl Iterator<Item = &'b String>,
) -> Result<Vec<CitationItem<'a, hayagriva::Entry>>, String> {
    let Some(value) = metadata(document, "nocite") else {
        return Ok(Vec::new());
    };
    let mut keys = Vec::new();
    match value {
        MetadataValue::Sequence { items, .. } => {
            for item in items {
                nocite_keys(item, &mut keys)?;
            }
        }
        value => nocite_keys(value, &mut keys)?,
    }

    let mut seen: HashSet<_> = cited_keys.map(String::as_str).collect();
    let mut entries = Vec::new();
    for key in keys {
        if key == "*" {
            entries.extend(library.iter().filter(|entry| seen.insert(entry.key())));
        } else {
            let entry = library
                .get(key)
                .ok_or_else(|| format!("Unknown bibliography key in nocite: {key}"))?;
            if seen.insert(entry.key()) {
                entries.push(entry);
            }
        }
    }
    Ok(entries
        .into_iter()
        .map(|entry| {
            let mut item = CitationItem::with_entry(entry);
            item.hidden = true;
            item
        })
        .collect())
}

fn nocite_keys<'a>(value: &'a MetadataValue, keys: &mut Vec<&'a str>) -> Result<(), String> {
    static KEY: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"^@(?:\{([^}\r\n]+)\}|([\w:.#$%&+?<>~/\-]+|\*))")
            .expect("nocite key pattern")
    });
    let invalid = || "nocite must contain citation keys such as @study or the wildcard @*.".into();
    let MetadataValue::Scalar { raw, value, .. } = value else {
        return Err(invalid());
    };
    // The metadata parser keeps block-scalar headers. Line breaks act as
    // separators here, so folding and chomping do not affect the keys.
    let text = if raw.starts_with(['|', '>']) {
        value.split_once('\n').map_or("", |(_, body)| body)
    } else {
        value
    }
    .trim();
    let mut rest = text
        .strip_prefix('[')
        .and_then(|text| text.strip_suffix(']'))
        .unwrap_or(text)
        .trim();
    while !rest.is_empty() {
        let captures = KEY.captures(rest).ok_or_else(invalid)?;
        keys.push(
            captures
                .get(1)
                .or_else(|| captures.get(2))
                .unwrap()
                .as_str(),
        );
        rest = &rest[captures.get(0).unwrap().end()..];
        if rest.starts_with(|c: char| !c.is_whitespace() && c != ',' && c != ';') {
            return Err(invalid());
        }
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == ',' || c == ';');
    }
    Ok(())
}

fn citation_parts<'a>(
    raw: &'a str,
    keys: &[String],
    extended: bool,
) -> Vec<(Option<SpecificLocator<'a>>, bool)> {
    use panache_parser::syntax::{AstNode, Citation};

    static PAGE: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r",\s*(?:pp?\.|pages?)\s*([\d–—-]+)").expect("page locator pattern")
    });
    static LOCATOR: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(concat!(
            r"(?ix)^\s*(?:,|\[)\s*\{?\s*",
            r"(p\.|pp\.|pages?|ch\.|chs\.|chap\.|chaps\.|chapters?|sec\.|secs\.|sects?\.|sections?|§{1,2})\s*",
            r"((?:\d+(?:\.\d+)*[a-z]?|[ivxlcdm]+)(?:\s*[-–—]\s*(?:\d+(?:\.\d+)*[a-z]?|[ivxlcdm]+))*)",
            r"(?:\b|$)",
        ))
        .expect("citation locator pattern")
    });
    if extended {
        let tree = panache_parser::parse(
            raw,
            Some(panache_parser::ParserOptions::for_flavor(
                panache_parser::Flavor::Quarto,
            )),
        );
        if let Some(citation) = tree.descendants().find_map(Citation::cast)
            && citation.key_texts() == keys
        {
            return citation
                .keys()
                .into_iter()
                .map(|key| {
                    let range = key.marked_range();
                    let tail = &raw[usize::from(range.end())..];
                    let locator = LOCATOR.captures(tail).map(|capture| {
                        let label = capture[1].to_ascii_lowercase();
                        let kind = if label.starts_with("ch") {
                            Locator::Chapter
                        } else if label.starts_with("sec") || label.starts_with('§') {
                            Locator::Section
                        } else {
                            Locator::Page
                        };
                        SpecificLocator(kind, LocatorPayload::Str(capture.get(2).unwrap().as_str()))
                    });
                    (locator, raw[usize::from(range.start())..].starts_with("-@"))
                })
                .collect();
        }
    }
    keys.iter()
        .map(|key| {
            let locator = raw
                .split_once(&format!("@{key}"))
                .map(|(_, tail)| tail.split(';').next().unwrap_or(tail))
                .and_then(|tail| PAGE.captures(tail))
                .and_then(|capture| capture.get(1))
                .map(|value| SpecificLocator(Locator::Page, LocatorPayload::Str(value.as_str())));
            (locator, raw.contains(&format!("-@{key}")))
        })
        .collect()
}

fn bibliography_slot(blocks: &mut [Block]) -> Option<&mut Vec<Block>> {
    blocks.iter_mut().find_map(|block| match block {
        Block::Container {
            kind: DocumentContainerKind::Bibliography,
            blocks,
            ..
        } => Some(blocks),
        Block::Container { blocks, .. }
        | Block::Component { blocks, .. }
        | Block::Tabset { blocks, .. }
        | Block::BlockQuote { blocks, .. }
        | Block::Callout { blocks, .. } => bibliography_slot(blocks),
        Block::List { items, .. } => items
            .iter_mut()
            .find_map(|item| bibliography_slot(&mut item.blocks)),
        Block::Table { rows, .. } => rows
            .iter_mut()
            .flat_map(|row| &mut row.cells)
            .find_map(|cell| bibliography_slot(&mut cell.blocks)),
        _ => None,
    })
}

fn reference_section(document: &mut Document) -> usize {
    let heading = document.blocks.iter().position(|b| matches!(b, Block::Heading { inlines, .. } if inline_text(inlines).eq_ignore_ascii_case("references")));
    let heading = heading.unwrap_or_else(|| {
        document.blocks.push(Block::Heading {
            level: 2,
            attributes: Attributes {
                identifier: Some(SpannedString {
                    value: "references".into(),
                    span: document.span,
                }),
                ..Attributes::default()
            },
            inlines: vec![Inline::Text {
                value: "References".into(),
                span: document.span,
            }],
            span: document.span,
        });
        document.blocks.len() - 1
    });
    document
        .blocks
        .iter()
        .enumerate()
        .skip(heading + 1)
        .find(|(_, block)| {
            matches!(
                block,
                Block::Heading { .. }
                    | Block::Container {
                        kind: DocumentContainerKind::Footnotes,
                        ..
                    }
            )
        })
        .map(|(i, _)| i)
        .unwrap_or(document.blocks.len())
}

fn reference_id(key: &str) -> String {
    format!(
        "ref-{}",
        key.as_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    )
}
fn link(target: String, inlines: Vec<Inline>, span: SourceSpan) -> Inline {
    Inline::Link {
        target,
        inlines,
        title: None,
        attributes: Attributes::default(),
        span,
    }
}
fn elements(children: &ElemChildren, keys: &[String], span: SourceSpan) -> Vec<Inline> {
    children
        .0
        .iter()
        .flat_map(|child| match child {
            ElemChild::Text(text) => vec![formatted(text, span)],
            ElemChild::Link { text, url } => {
                vec![link(url.clone(), vec![formatted(text, span)], span)]
            }
            ElemChild::Elem(Elem { children, meta, .. }) => {
                let children = elements(children, keys, span);
                if let Some(ElemMeta::Entry(i)) = meta
                    && let Some(key) = keys.get(*i)
                {
                    vec![link(format!("#{}", reference_id(key)), children, span)]
                } else {
                    children
                }
            }
            ElemChild::Markup(text) => vec![Inline::Text {
                value: text.clone(),
                span,
            }],
            ElemChild::Transparent { .. } => Vec::new(),
        })
        .collect()
}
fn formatted(text: &Formatted, span: SourceSpan) -> Inline {
    let mut value = Inline::Text {
        value: text.text.clone(),
        span,
    };
    if matches!(text.formatting.font_style, FontStyle::Italic) {
        value = Inline::Emphasis {
            inlines: vec![value],
            span,
        };
    }
    if text.formatting.font_weight == FontWeight::Bold {
        value = Inline::Strong {
            inlines: vec![value],
            span,
        };
    }
    if text.formatting.font_variant == FontVariant::SmallCaps {
        value = Inline::Styled {
            style: InlineStyle::SmallCaps,
            inlines: vec![value],
            span,
        };
    }
    let style = match text.formatting.vertical_align {
        VerticalAlign::Sup => Some(InlineStyle::Superscript),
        VerticalAlign::Sub => Some(InlineStyle::Subscript),
        _ => None,
    };
    if let Some(style) = style {
        value = Inline::Styled {
            style,
            inlines: vec![value],
            span,
        };
    }
    value
}

fn visit(blocks: &mut [Block], f: &mut impl FnMut(&mut Inline)) {
    for block in blocks {
        match block {
            Block::Paragraph { inlines: nodes, .. } | Block::Heading { inlines: nodes, .. } => {
                inlines_visit(nodes, f)
            }
            Block::Container { blocks, .. }
            | Block::Component { blocks, .. }
            | Block::Tabset { blocks, .. }
            | Block::BlockQuote { blocks, .. }
            | Block::Callout { blocks, .. } => visit(blocks, f),
            Block::List { items, .. } => {
                for item in items {
                    visit(&mut item.blocks, f);
                }
            }
            Block::Table { rows, caption, .. } => {
                inlines_visit(caption, f);
                for row in rows {
                    for cell in &mut row.cells {
                        visit(&mut cell.blocks, f);
                    }
                }
            }
            _ => {}
        }
    }
}
fn inlines_visit(nodes: &mut [Inline], f: &mut impl FnMut(&mut Inline)) {
    for node in nodes {
        f(node);
        match node {
            Inline::Emphasis { inlines, .. }
            | Inline::Strong { inlines, .. }
            | Inline::Strikeout { inlines, .. }
            | Inline::Styled { inlines, .. }
            | Inline::Link { inlines, .. } => inlines_visit(inlines, f),
            Inline::Image { alt, .. } => inlines_visit(alt, f),
            _ => {}
        }
    }
}
