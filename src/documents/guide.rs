//! Presentation options for an authored Quarto guide.

use crate::diagnostics::{Diagnostic, DiagnosticCode, Severity};
use crate::ir::{
    Attributes, Block, Document, DocumentFormat, MetadataEntry, MetadataValue, SourceSpan,
    SourcedDocument,
};

use super::{AuthoredFormat, inline_text, preparation::scalars::Value};

#[derive(Clone, Debug)]
pub(crate) struct GuideMetadata {
    pub crossref: super::crossref_options::Crossref,
    pub figure_location: Option<crate::ir::CaptionLocation>,
    pub table_location: Option<crate::ir::CaptionLocation>,
    pub subtitle: Option<String>,
    pub description: Option<String>,
    pub authors: Vec<String>,
    pub date: Option<String>,
    pub code_tools: bool,
    pub code_overflow: Option<crate::ir::CodeOverflow>,
    pub toc: bool,
    pub toc_depth: Option<usize>,
    pub bread_crumbs: Option<bool>,
    pub page_navigation: Option<bool>,
    pub number_sections: Option<bool>,
    pub number_depth: usize,
}

/// A type-specific setting takes precedence over the shared location,
/// independent of the order of the metadata keys.
pub(super) fn caption_locations(
    entries: &[MetadataEntry],
    source: &str,
    mut invalid: impl FnMut(Diagnostic),
) -> (
    Option<crate::ir::CaptionLocation>,
    Option<crate::ir::CaptionLocation>,
) {
    let (mut shared, mut figure, mut table) = (None, None, None);
    for entry in entries {
        let target = match entry.key.value.as_str() {
            "cap-location" => &mut shared,
            "fig-cap-location" => &mut figure,
            "tbl-cap-location" => &mut table,
            _ => continue,
        };
        *target = Value::Yaml(&entry.value, source)
            .string()
            .as_deref()
            .and_then(crate::ir::CaptionLocation::parse);
        if target.is_none() {
            let mut diagnostic = Diagnostic::new(
                DiagnosticCode::InvalidQmdMetadata,
                Severity::Error,
                format!(
                    "Document {} must be top, bottom, or margin.",
                    entry.key.value
                ),
            );
            diagnostic.span = Some(entry.span);
            invalid(diagnostic);
        }
    }
    (figure.or(shared), table.or(shared))
}

impl GuideMetadata {
    pub(crate) fn from_document(document: &SourcedDocument) -> Option<Self> {
        matches!(
            document.source_format,
            DocumentFormat::Authored {
                format: AuthoredFormat::Qmd
            }
        )
        .then(|| {
            Self::read(
                document.document.frontmatter.as_ref(),
                document.raw_source.as_deref().unwrap_or_default(),
                |_| {},
            )
        })
    }

    pub(crate) fn read(
        metadata: Option<&MetadataValue>,
        source: &str,
        mut invalid: impl FnMut(Diagnostic),
    ) -> Self {
        let mut guide = Self {
            crossref: Default::default(),
            figure_location: None,
            table_location: None,
            subtitle: None,
            description: None,
            authors: Vec::new(),
            date: None,
            code_tools: false,
            code_overflow: None,
            toc: true,
            toc_depth: None,
            bread_crumbs: None,
            page_navigation: None,
            number_sections: None,
            number_depth: 6,
        };
        let Some(MetadataValue::Mapping { entries, .. }) = metadata else {
            return guide;
        };
        (guide.figure_location, guide.table_location) =
            caption_locations(entries, source, &mut invalid);
        for MetadataEntry { key, value, span } in entries {
            let option = key.value.as_str();
            let scalar = Value::Yaml(value, source);
            let message = match option {
                "crossref" => {
                    guide.crossref.read(value, source, *span, &mut invalid);
                    continue;
                }
                "subtitle" | "description" | "date" => {
                    if let Some(value) = text(value, source) {
                        match option {
                            "subtitle" => guide.subtitle = Some(value),
                            "description" => guide.description = Some(value),
                            _ => guide.date = Some(value),
                        }
                        continue;
                    }
                    "must be nonempty text"
                }
                "author" => {
                    let values = match value {
                        MetadataValue::Sequence { items, .. } => items.as_slice(),
                        value => std::slice::from_ref(value),
                    };
                    if let Some(authors) =
                        values.iter().map(|value| author(value, source)).collect()
                    {
                        guide.authors = authors;
                        continue;
                    }
                    "must be a name or a list of names"
                }
                "code-overflow" => {
                    if let Some(overflow) = scalar
                        .string()
                        .as_deref()
                        .and_then(crate::ir::CodeOverflow::parse)
                    {
                        guide.code_overflow = Some(overflow);
                        continue;
                    }
                    "must be wrap or scroll"
                }
                "code-tools" | "toc" | "number-sections" | "bread-crumbs" | "page-navigation" => {
                    if let Some(enabled) = scalar.boolean() {
                        match option {
                            "code-tools" => guide.code_tools = enabled,
                            "toc" => guide.toc = enabled,
                            "bread-crumbs" => guide.bread_crumbs = Some(enabled),
                            "page-navigation" => guide.page_navigation = Some(enabled),
                            _ => guide.number_sections = Some(enabled),
                        }
                        continue;
                    }
                    "must be true or false"
                }
                "toc-depth" | "number-depth" => {
                    let minimum = usize::from(option == "toc-depth");
                    if let MetadataValue::Scalar { raw, .. } = value
                        && let Ok(depth) = raw.parse::<usize>()
                        && (minimum..=6).contains(&depth)
                    {
                        match option {
                            "toc-depth" => guide.toc_depth = Some(depth),
                            _ => guide.number_depth = depth,
                        }
                        continue;
                    }
                    if minimum == 1 {
                        "must be an integer from 1 to 6"
                    } else {
                        "must be an integer from 0 to 6"
                    }
                }
                _ => continue,
            };
            let mut diagnostic = Diagnostic::new(
                DiagnosticCode::InvalidQmdMetadata,
                Severity::Error,
                format!("Document {option} {message}."),
            );
            diagnostic.span = Some(*span);
            invalid(diagnostic);
        }
        guide
    }

    pub(crate) fn has_details(&self) -> bool {
        self.subtitle.is_some()
            || self.description.is_some()
            || !self.authors.is_empty()
            || self.date.is_some()
    }

    pub(crate) fn byline(&self) -> String {
        let authors = self.authors.join(", ");
        match (authors.is_empty(), &self.date) {
            (true, Some(date)) => date.clone(),
            (false, Some(date)) => format!("{authors} · {date}"),
            (_, None) => authors,
        }
    }

    pub(crate) fn heading_offset(&self, base: usize) -> usize {
        usize::from(
            base == 1
                && (self.has_details()
                    || self.number_sections.is_some()
                    || self.toc_depth.is_some()),
        )
    }
}

pub(super) fn text(value: &MetadataValue, source: &str) -> Option<String> {
    let value = Value::Yaml(value, source).string()?;
    let trimmed = value.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn field<'a>(entries: &'a [MetadataEntry], key: &str) -> Option<&'a MetadataValue> {
    entries
        .iter()
        .find(|entry| entry.key.value == key)
        .map(|entry| &entry.value)
}

fn author(value: &MetadataValue, source: &str) -> Option<String> {
    let MetadataValue::Mapping { entries, .. } = value else {
        return text(value, source);
    };
    let name = field(entries, "name")?;
    let MetadataValue::Mapping { entries, .. } = name else {
        return text(name, source);
    };
    field(entries, "literal")
        .and_then(|value| text(value, source))
        .or_else(|| {
            let parts: Vec<_> = ["given", "family"]
                .into_iter()
                .filter_map(|key| field(entries, key).and_then(|value| text(value, source)))
                .collect();
            (!parts.is_empty()).then(|| parts.join(" "))
        })
}

pub(crate) fn main_sections<'a>(document: &'a Document, title: &str) -> &'a [Block] {
    let blocks = &document.blocks;
    if matches!(blocks.first(), Some(Block::Heading { level: 1, inlines, .. }) if inline_text(inlines) == title)
    {
        &blocks[1..]
    } else {
        blocks
    }
}

pub(crate) fn section_base(blocks: &[Block]) -> usize {
    blocks
        .iter()
        .filter_map(|block| match block {
            Block::Heading { level, .. } => Some(*level),
            _ => None,
        })
        .min()
        .unwrap_or(2)
}

pub(crate) fn has_class(attributes: &Attributes, class: &str) -> bool {
    attributes.classes.iter().any(|value| value.value == class)
}

pub(crate) struct Section<'a> {
    pub span: SourceSpan,
    pub identifier: Option<&'a str>,
    pub number: Option<String>,
    pub title: String,
}

pub(crate) fn sections<'a>(
    document: &'a Document,
    title: &str,
    guide: Option<&GuideMetadata>,
) -> Vec<Section<'a>> {
    let Some(guide) = guide else {
        return Vec::new();
    };
    let Some(number_sections) = guide.number_sections else {
        return Vec::new();
    };
    let number_depth = if number_sections {
        guide.number_depth
    } else {
        0
    };
    let blocks = main_sections(document, title);
    let base = section_base(blocks);
    let mut counter = [0; 6];
    blocks
        .iter()
        .filter_map(|block| {
            let Block::Heading {
                level,
                attributes,
                inlines,
                span,
            } = block
            else {
                return None;
            };
            let index = level - base;
            let number = if index < number_depth.min(counter.len())
                && !has_class(attributes, "unnumbered")
            {
                counter[index] += 1;
                counter[index + 1..].fill(0);
                Some(
                    counter[..=index]
                        .iter()
                        .map(|n| {
                            guide
                                .crossref
                                .number(super::cross_references::Kind::Section, *n)
                        })
                        .collect::<Vec<_>>()
                        .join("."),
                )
            } else {
                None
            };
            Some(Section {
                span: *span,
                identifier: attributes.identifier.as_ref().map(|id| id.value.as_str()),
                number,
                title: inline_text(inlines),
            })
        })
        .collect()
}
