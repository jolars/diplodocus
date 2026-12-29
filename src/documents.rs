//! Authored documents and their semantic structure.

use std::collections::HashMap;

use panache_parser::syntax::{
    AlertKind as PanacheAlertKind, AstNode, AttributeEntry, AttributeNode, BlockNode,
    CalloutKind as PanacheCalloutKind, CellOptionResolution as PanacheOptionResolution,
    ChunkOptionSource, CodeBlock, InlineHtml, InlineNode, ListKind, SyntaxKind,
    Table as PanacheTable, TableAlignment as PanacheTableAlignment, TextRange, YamlBlockMap,
    YamlBlockMapEntry, YamlBlockSequence, YamlFlowMap, YamlFlowMapEntry, YamlFlowSequence,
    YamlNode,
};
use panache_parser::{Flavor, ParserOptions, normalize_reference_label};
use serde::{Deserialize, Serialize};

use crate::configuration::{ContentConfiguration, ExecutionConfigurationError};
use crate::diagnostics::{
    Diagnostic, DiagnosticCode, DiagnosticEntity, DiagnosticSource, Severity,
};
use crate::ir::{
    AttributeKeyValue, Attributes, Block, CalloutKind, CellOption, CellOptionResolution, CodeCell,
    ContentVisibility, Document, DocumentContainerKind, Inline, ListItem, MetadataEntry,
    MetadataValue, ResolvedCellOption, SourceSegment, SourceSpan, SpannedString, TableAlignment,
    TableCell, TableRow,
};
pub(crate) mod cross_references;
pub(crate) mod crossref_options;
pub(crate) mod defaults;
pub(crate) mod documenter;
pub(crate) mod embeds;
pub(crate) mod figures;
pub(crate) mod footnotes;
mod fragments;
pub(crate) mod guide;
pub(crate) mod guide_examples;
pub(crate) mod includes;
mod layout;
mod preparation;
mod rmarkdown;
mod shortcodes;
pub(crate) mod spans;
pub(crate) mod tables;

pub use fragments::{MarkdownFragmentOrigin, MarkdownFragmentParse, parse_markdown_fragment};
pub(crate) use layout::PageLayout;
pub(crate) use preparation::prepare_collection_document_with_resources;
pub(crate) use preparation::prepare_document_with_resources;
pub use preparation::{FreezeMode, PreparedDocument, QmdPreparation, prepare_collection_document};
pub use rmarkdown::{RmdPreparation, parse_evaluated_rmd, prepare_rmd_document};

/// Authored Markdown profile selected by a content collection.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AuthoredFormat {
    /// Diplodocus's safe GitHub Flavored Markdown profile.
    Gfm,
    /// Diplodocus's documented Quarto Markdown profile.
    #[default]
    Qmd,
    /// R Markdown articles evaluated by native knitr.
    Rmd,
    /// Julia Markdown with Documenter references, assembly, and optional native examples.
    Documenter,
}

impl AuthoredFormat {
    /// Only automatic discovery treats underscore-prefixed paths as partials.
    pub(crate) fn is_partial(self, relative: &std::path::Path) -> bool {
        self == Self::Qmd
            && relative
                .components()
                .any(|part| part.as_os_str().as_encoded_bytes().starts_with(b"_"))
    }

    pub(crate) fn matches_path(self, path: &std::path::Path) -> bool {
        matches!(
            (
                self,
                path.extension().and_then(|extension| extension.to_str())
            ),
            (Self::Gfm | Self::Documenter, Some("md"))
                | (Self::Qmd, Some("md" | "qmd"))
                | (Self::Rmd, Some("rmd" | "Rmd"))
        )
    }
}

/// A retained document plus diagnostics produced during translation or validation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentParse {
    /// Portable authored-document IR.
    pub document: Document,
    /// Parser, adapter, and requested validation diagnostics in source order.
    pub diagnostics: Vec<Diagnostic>,
}

impl DocumentParse {
    /// Attach known context to every parser and validation diagnostic.
    ///
    /// Call this after parsing or collection validation when the source's
    /// portable path and owning entity are known. It preserves the document,
    /// primary spans, and related spans and restores diagnostic ordering.
    pub fn with_context(mut self, source: DiagnosticSource, entity: DiagnosticEntity) -> Self {
        for diagnostic in &mut self.diagnostics {
            diagnostic.source = Some(source.clone());
            diagnostic.related_entity = Some(entity.clone());
        }
        self.diagnostics.sort();
        self
    }
}

/// Parse authored Markdown in-process and translate it into Diplodocus's IR.
///
/// This does not validate collection execution authority. Use
/// [`parse_collection_document`] when the owning collection is available.
pub fn parse_authored_document(source: &str, format: AuthoredFormat) -> DocumentParse {
    parse_document(source, format, ParseMode::Authored)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ParseMode {
    Authored,
    Fragment,
    JsDoc,
    Collection,
    TableCell,
    TableCollection,
    FootnoteCollection,
    FigureCollection,
    NumberedCollection,
    LegacyCollection,
    Evaluated,
}

fn parse_document(source: &str, format: AuthoredFormat, mode: ParseMode) -> DocumentParse {
    parse_document_with_resources(source, format, mode, &|target, _| target.to_owned())
}

pub(crate) fn parse_document_with_resources(
    source: &str,
    format: AuthoredFormat,
    mode: ParseMode,
    resource_target: &dyn Fn(&str, SourceSpan) -> String,
) -> DocumentParse {
    parse_with_metadata(source, format, mode, resource_target, None)
}

fn parse_with_metadata(
    source: &str,
    format: AuthoredFormat,
    mode: ParseMode,
    resource_target: &dyn Fn(&str, SourceSpan) -> String,
    inherited: Option<(&MetadataValue, &str)>,
) -> DocumentParse {
    if format == AuthoredFormat::Documenter {
        return crate::extractors::julia::docstrings::parse_documenter(source);
    }
    let fragment = matches!(mode, ParseMode::Fragment | ParseMode::JsDoc);
    let flavor = match format {
        AuthoredFormat::Gfm => Flavor::Gfm,
        AuthoredFormat::Qmd => Flavor::Quarto,
        AuthoredFormat::Rmd => Flavor::RMarkdown,
        AuthoredFormat::Documenter => unreachable!(),
    };
    let mut options = ParserOptions::for_flavor(flavor);
    options.preserve_unresolved_references = true;
    if !fragment {
        options.extensions.yaml_metadata_block = true;
        options.extensions.fenced_divs = true;
        options.extensions.header_attributes = true;
    }
    if matches!(mode, ParseMode::Evaluated | ParseMode::TableCell) {
        options.extensions.executable_code = false;
        options.extensions.rmarkdown_inline_code = false;
    }
    if mode == ParseMode::TableCell {
        options.extensions.yaml_metadata_block = false;
    }
    if fragment {
        options.extensions.executable_code = false;
        options.extensions.rmarkdown_inline_code = false;
        options.extensions.quarto_inline_code = false;
        options.extensions.auto_identifiers = false;
        options.extensions.gfm_auto_identifiers = false;
        options.extensions.implicit_header_references = false;
    }
    if mode == ParseMode::JsDoc {
        options.extensions.header_attributes = true;
    }
    let parsed = panache_parser::parse_document(source, Some(options.clone()));
    let fragment_sources = if fragment || mode == ParseMode::Evaluated {
        fragments::display_sources(source, parsed.document(), options)
    } else {
        HashMap::new()
    };

    let references = parsed
        .document()
        .reference_definitions()
        .filter_map(|definition| {
            let url = definition.url()?;
            Some((
                normalize_reference_label(&definition.label()),
                (
                    resource_target(&url, span(definition.syntax().text_range())),
                    definition.title(),
                ),
            ))
        })
        .collect();

    let footnote_definitions = parsed
        .document()
        .syntax()
        .descendants()
        .filter(|_| format == AuthoredFormat::Rmd)
        .filter_map(panache_parser::syntax::FootnoteDefinition::cast)
        .map(|note| (note.id(), note.content()))
        .collect();
    let frontmatter = parsed
        .document()
        .frontmatter()
        .and_then(|metadata| metadata.document())
        .map(|document| {
            document.as_node().map_or_else(
                || MetadataValue::Null {
                    span: span(document.syntax().text_range()),
                },
                |value| yaml_value(&value),
            )
        });
    let mut context = AdapterContext {
        source,
        metadata: inherited.or_else(|| frontmatter.as_ref().map(|value| (value, source))),
        qmd_syntax: format == AuthoredFormat::Qmd && !fragment && mode != ParseMode::Evaluated,
        format,
        cross_references: matches!(
            mode,
            ParseMode::Collection
                | ParseMode::TableCollection
                | ParseMode::FootnoteCollection
                | ParseMode::TableCell
                | ParseMode::FigureCollection
                | ParseMode::NumberedCollection
                | ParseMode::Authored
        ) && format == AuthoredFormat::Qmd,
        authored_figures: matches!(
            mode,
            ParseMode::Collection
                | ParseMode::TableCollection
                | ParseMode::FootnoteCollection
                | ParseMode::TableCell
                | ParseMode::FigureCollection
                | ParseMode::Authored
        ) && format == AuthoredFormat::Qmd,
        authored_tables: matches!(
            mode,
            ParseMode::Collection
                | ParseMode::TableCollection
                | ParseMode::Authored
                | ParseMode::TableCell
        ) && format == AuthoredFormat::Qmd,
        authored_bibliography: matches!(
            mode,
            ParseMode::Collection | ParseMode::Authored | ParseMode::Evaluated
        ) && matches!(format, AuthoredFormat::Qmd | AuthoredFormat::Rmd),
        table_widths: None,
        resource_target,
        fragment,
        fragment_sources,
        jsdoc: mode == ParseMode::JsDoc,
        references,
        evaluated: mode == ParseMode::Evaluated,
        footnotes: Vec::new(),
        footnote_definitions,
        footnote_numbers: HashMap::new(),
        qmd_footnotes: None,
        in_footnote: false,
        math_delimiters: if format == AuthoredFormat::Rmd {
            rmarkdown::math_delimiters(parsed.document().syntax())
        } else {
            Vec::new()
        },
        diagnostics: parsed
            .errors()
            .iter()
            .map(|error| Diagnostic {
                code: DiagnosticCode::InvalidEmbeddedYaml,
                severity: Severity::Error,
                message: error.message.clone(),
                span: Some(span(error.range)),
                related_spans: Vec::new(),
                related_entity: None,
                source: None,
            })
            .collect(),
    };
    if matches!(
        mode,
        ParseMode::Collection
            | ParseMode::TableCollection
            | ParseMode::FootnoteCollection
            | ParseMode::Authored
    ) && format == AuthoredFormat::Qmd
    {
        context.qmd_footnotes = Some(footnotes::Footnotes::new(
            parsed.document().syntax(),
            &mut context.diagnostics,
        ));
    }

    if !fragment && let Err(diagnostic) = PageLayout::from_metadata(frontmatter.as_ref()) {
        context.diagnostics.push(*diagnostic);
    }
    if format == AuthoredFormat::Qmd && !fragment {
        guide::GuideMetadata::read(frontmatter.as_ref(), source, |diagnostic| {
            context.diagnostics.push(diagnostic);
        });
    }
    if context.authored_tables {
        context.table_widths =
            tables::document_widths(frontmatter.as_ref(), &mut context.diagnostics);
    }
    let mut blocks: Vec<_> = parsed
        .document()
        .block_nodes()
        .filter_map(|block| context.block(block))
        .collect();
    if let Some(notes) = context.finish_qmd_footnotes(span(parsed.document().syntax().text_range()))
    {
        blocks.push(notes);
    }
    if !context.footnotes.is_empty() {
        blocks.push(Block::Container {
            kind: crate::ir::DocumentContainerKind::Footnotes,
            identifier: Some("footnotes".into()),
            blocks: std::mem::take(&mut context.footnotes),
            span: span(parsed.document().syntax().text_range()),
        });
    }
    if matches!(
        mode,
        ParseMode::Collection
            | ParseMode::TableCollection
            | ParseMode::FootnoteCollection
            | ParseMode::FigureCollection
            | ParseMode::NumberedCollection
            | ParseMode::LegacyCollection
    ) && format == AuthoredFormat::Qmd
    {
        context
            .diagnostics
            .extend(preparation::syntax_diagnostics(parsed.document().syntax()));
    }
    context.diagnostics.sort();

    let diagnostics = context.diagnostics;
    let mut document = Document {
        span: span(parsed.document().syntax().text_range()),
        frontmatter: if fragment { None } else { frontmatter },
        blocks,
    };
    if mode == ParseMode::JsDoc {
        assign_heading_identifiers(&mut document);
    }
    DocumentParse {
        document,
        diagnostics,
    }
}

/// Parse a collection's document and validate the supported QMD policy.
///
/// The document and its declarations are retained unchanged. Metadata errors are
/// returned in [`DocumentParse::diagnostics`], alongside parser diagnostics in
/// source order. This performs no filesystem access, kernel discovery, execution,
/// or cache operations. Validation includes disabled cells and collections.
/// Use [`prepare_collection_document`] to also retain typed effective options
/// and source-ordered cells for a future executor.
///
/// # Errors
///
/// Returns an error if the collection's execution configuration is invalid,
/// including a programmatically constructed GFM collection requesting execution.
pub fn parse_collection_document(
    source: &str,
    collection: &ContentConfiguration,
) -> Result<DocumentParse, ExecutionConfigurationError> {
    Ok(prepare_collection_document(source, collection)?.parsed)
}

struct AdapterContext<'a> {
    source: &'a str,
    metadata: Option<(&'a MetadataValue, &'a str)>,
    qmd_syntax: bool,
    resource_target: &'a dyn Fn(&str, SourceSpan) -> String,
    format: AuthoredFormat,
    cross_references: bool,
    authored_figures: bool,
    authored_tables: bool,
    authored_bibliography: bool,
    table_widths: Option<Vec<String>>,
    fragment: bool,
    jsdoc: bool,
    fragment_sources: HashMap<TextRange, Vec<SourceSegment>>,
    references: HashMap<String, (String, Option<String>)>,
    diagnostics: Vec<Diagnostic>,
    evaluated: bool,
    footnotes: Vec<Block>,
    footnote_definitions: HashMap<String, String>,
    footnote_numbers: HashMap<String, usize>,
    qmd_footnotes: Option<footnotes::Footnotes>,
    in_footnote: bool,
    math_delimiters: Vec<SourceSpan>,
}

impl AdapterContext<'_> {
    fn block(&mut self, block: BlockNode) -> Option<Block> {
        let fallback_kind = format!("{:?}", block.syntax_kind());
        let fallback_raw = block.source_text();
        let fallback_range = block.text_range();
        if self.authored_figures
            && matches!(block, BlockNode::Paragraph(_) | BlockNode::Plain(_))
            && let Some(result) = embeds::parse(
                fallback_raw.trim(),
                span(fallback_range),
                self.resource_target,
            )
        {
            return Some(match result {
                Ok(block) => block,
                Err(message) => {
                    let mut diagnostic = Diagnostic::new(
                        DiagnosticCode::UnsupportedAuthoredSyntax,
                        Severity::Error,
                        message,
                    );
                    diagnostic.span = Some(span(fallback_range));
                    self.diagnostics.push(diagnostic);
                    Block::Unsupported {
                        source_kind: fallback_kind,
                        raw: fallback_raw,
                        span: span(fallback_range),
                    }
                }
            });
        }
        match block {
            BlockNode::YamlMetadata(metadata) if self.fragment => {
                Some(self.unsupported_syntax(metadata.syntax()))
            }
            BlockNode::YamlMetadata(_)
            | BlockNode::ReferenceDefinition(_)
            | BlockNode::Trivia(_) => None,
            BlockNode::Paragraph(paragraph) => {
                if self.cross_references
                    && let Some(equation) = cross_references::equation(paragraph.syntax())
                {
                    return Some(equation);
                }
                // Panache retains GFM dollar display equations inside paragraphs.
                if self.format == AuthoredFormat::Gfm
                    && let Some(math) = paragraph
                        .syntax()
                        .children()
                        .find_map(panache_parser::syntax::DisplayMath::cast)
                    && paragraph.syntax().text().to_string().trim()
                        == math.syntax().text().to_string().trim()
                {
                    return Some(Block::DisplayMath {
                        latex: math.content(),
                        fallback: None,
                        span: span(math.syntax().text_range()),
                    });
                }
                let range = span(paragraph.syntax().text_range());
                let inlines = self.inlines(paragraph.inline_nodes());
                if self.authored_figures && figures::standalone_image(&inlines) {
                    return Some(figures::image(inlines, range, &mut self.diagnostics));
                }
                Some(Block::Paragraph {
                    inlines,
                    span: range,
                })
            }
            BlockNode::Plain(plain) => Some(Block::Paragraph {
                inlines: self.inlines(plain.inline_nodes()),
                span: span(plain.syntax().text_range()),
            }),
            BlockNode::Heading(heading) => Some(Block::Heading {
                level: heading.level(),
                attributes: heading.attributes().map(attributes).unwrap_or_default(),
                inlines: self.inlines(heading.inline_nodes()),
                span: span(heading.syntax().text_range()),
            }),
            BlockNode::BlockQuote(quote) => {
                if let Some(alert) = quote.alert() {
                    return Some(self.alert(alert));
                }
                Some(Block::BlockQuote {
                    blocks: quote
                        .block_nodes()
                        .filter_map(|block| self.block(block))
                        .collect(),
                    span: span(quote.syntax().text_range()),
                })
            }
            BlockNode::Alert(alert) => Some(self.alert(alert)),
            BlockNode::List(list) => {
                let ordered = matches!(list.kind(), Some(ListKind::Ordered));
                let list_span = span(list.syntax().text_range());
                let items = list
                    .items()
                    .map(|item| ListItem {
                        checked: item.task_checked(),
                        blocks: item
                            .block_nodes()
                            .filter_map(|block| self.block(block))
                            .collect(),
                        span: span(item.syntax().text_range()),
                    })
                    .collect();
                Some(Block::List {
                    ordered,
                    items,
                    span: list_span,
                })
            }
            BlockNode::CodeBlock(code) => Some(self.code_block(code)),
            BlockNode::FencedDiv(div) => {
                if self.qmd_syntax
                    && let Some(attrs) = div.attributes().map(attributes)
                    && let Some(kind) = self
                        .column_kind(&attrs, span(fallback_range))
                        .or_else(|| self.conditional_div(&attrs, span(fallback_range)))
                {
                    return Some(Block::Container {
                        kind,
                        identifier: attrs.identifier.map(|id| id.value),
                        blocks: div.block_nodes().filter_map(|b| self.block(b)).collect(),
                        span: span(fallback_range),
                    });
                }
                if self.authored_bibliography
                    && div.attributes().and_then(|a| a.id()).as_deref() == Some("refs")
                {
                    return Some(Block::Container {
                        kind: DocumentContainerKind::Bibliography,
                        identifier: Some("refs".into()),
                        blocks: div.block_nodes().filter_map(|b| self.block(b)).collect(),
                        span: span(div.syntax().text_range()),
                    });
                }
                if !self.evaluated
                    && div
                        .attributes()
                        .is_some_and(|a| a.classes().iter().any(|c| c == "component"))
                {
                    return Some(Block::Component {
                        attributes: div.attributes().map(attributes).unwrap_or_default(),
                        blocks: div.block_nodes().filter_map(|b| self.block(b)).collect(),
                        span: span(div.syntax().text_range()),
                    });
                }
                if div
                    .attributes()
                    .is_some_and(|a| a.classes().iter().any(|c| c == "panel-tabset"))
                {
                    return Some(Block::Tabset {
                        attributes: div.attributes().map(attributes).unwrap_or_default(),
                        blocks: div.block_nodes().filter_map(|b| self.block(b)).collect(),
                        span: span(div.syntax().text_range()),
                    });
                }
                if self.evaluated {
                    let classes = div.attributes().map(|a| a.classes()).unwrap_or_default();
                    let kind = if classes.iter().any(|c| c == "diplodocus-rmd-output") {
                        Some(crate::ir::DocumentContainerKind::GeneratedOutput)
                    } else if classes.iter().any(|c| c == "diplodocus-rmd-chunk") {
                        Some(crate::ir::DocumentContainerKind::GeneratedChunk)
                    } else {
                        None
                    };
                    if let Some(kind) = kind {
                        let bibliography =
                            std::mem::replace(&mut self.authored_bibliography, false);
                        let blocks = div.block_nodes().filter_map(|b| self.block(b)).collect();
                        self.authored_bibliography = bibliography;
                        return Some(Block::Container {
                            kind,
                            identifier: None,
                            blocks,
                            span: span(div.syntax().text_range()),
                        });
                    }
                }
                let Some(callout) = div.quarto_callout() else {
                    if self.cross_references
                        && let Some(attrs) = div.attributes().map(attributes)
                        && let Some(statement) = cross_references::theorem(
                            attrs,
                            div.block_nodes().filter_map(|block| self.block(block)),
                            span(fallback_range),
                        )
                    {
                        return Some(statement);
                    }
                    if self.authored_tables
                        && let Some(attributes) = div.attributes().map(attributes)
                        && attributes
                            .classes
                            .iter()
                            .any(|class| class.value == "list-table")
                    {
                        return Some(self.list_table(&div, &attributes));
                    }
                    if self.authored_figures
                        && let Some(attributes) = div.attributes().map(attributes)
                        && (figures::is_panel(&attributes)
                            || self.authored_tables && tables::has_table_id(&attributes))
                    {
                        let grid = figures::is_panel(&attributes);
                        let blocks = div
                            .block_nodes()
                            .filter_map(|block| {
                                if grid {
                                    self.panel_child(block)
                                } else {
                                    self.block(block)
                                }
                            })
                            .collect::<Vec<_>>();
                        let range = span(div.syntax().text_range());
                        if self.authored_tables
                            && tables::has_table_id(&attributes)
                            && tables::is_panel(&blocks)
                        {
                            return Some(tables::panel(
                                attributes,
                                blocks,
                                range,
                                &mut self.diagnostics,
                            ));
                        }
                        if self.authored_tables
                            && tables::has_table_id(&attributes)
                            && matches!(blocks.as_slice(), [_, .., Block::Paragraph { .. }])
                        {
                            return Some(tables::captioned_table(
                                attributes,
                                blocks,
                                range,
                                &mut self.diagnostics,
                            ));
                        }
                        if !grid && let Some(id) = attributes.identifier {
                            return Some(cross_references::wrap(
                                DocumentContainerKind::CrossReference,
                                id.value,
                                blocks,
                                range,
                            ));
                        }
                        return Some(figures::panel(
                            attributes,
                            blocks,
                            range,
                            &mut self.diagnostics,
                        ));
                    }
                    if self.cross_references
                        && let Some(id) = div.attributes().and_then(|attributes| attributes.id())
                        && let Some(kind) = cross_references::Kind::of(&id)
                        && matches!(
                            kind,
                            cross_references::Kind::Figure
                                | cross_references::Kind::Table
                                | cross_references::Kind::Listing
                        )
                    {
                        let kind = if kind == cross_references::Kind::Figure {
                            DocumentContainerKind::Figure
                        } else {
                            DocumentContainerKind::CrossReference
                        };
                        return Some(cross_references::wrap(
                            kind,
                            id,
                            div.block_nodes().filter_map(|b| self.block(b)).collect(),
                            span(div.syntax().text_range()),
                        ));
                    }
                    return Some(self.unsupported(
                        format!("{:?}", div.syntax().kind()),
                        div.syntax().text().to_string(),
                        div.syntax().text_range(),
                    ));
                };
                Some(Block::Callout {
                    kind: callout_kind(callout.kind()),
                    attributes: callout.attributes().map(attributes).unwrap_or_default(),
                    blocks: callout
                        .block_nodes()
                        .filter_map(|block| self.block(block))
                        .collect(),
                    span: span(callout.syntax().text_range()),
                })
            }
            BlockNode::Table(table) => Some(self.table(table)),
            BlockNode::ThematicBreak(rule) => Some(Block::ThematicBreak {
                span: span(rule.text_range()),
            }),
            BlockNode::Figure(figure) => match figure.image() {
                Some(image) if self.format == AuthoredFormat::Rmd => {
                    let image = self.image(image);
                    let caption = match &image {
                        Inline::Image { alt, .. } => alt.clone(),
                        _ => Vec::new(),
                    };
                    let range = span(figure.syntax().text_range());
                    Some(Block::Container {
                        kind: crate::ir::DocumentContainerKind::Figure,
                        identifier: None,
                        blocks: vec![
                            Block::Paragraph {
                                inlines: vec![image],
                                span: range,
                            },
                            Block::Paragraph {
                                inlines: caption,
                                span: range,
                            },
                        ],
                        span: range,
                    })
                }
                Some(image) => {
                    let range = span(figure.syntax().text_range());
                    let mut image = self.image(image);
                    if self.authored_figures {
                        return Some(figures::image(vec![image], range, &mut self.diagnostics));
                    }
                    if self.cross_references
                        && let Inline::Image {
                            attributes, alt, ..
                        } = &mut image
                        && attributes.identifier.as_ref().is_some_and(|id| {
                            cross_references::Kind::of(&id.value)
                                == Some(cross_references::Kind::Figure)
                        })
                    {
                        let id = attributes
                            .identifier
                            .take()
                            .expect("figure identifier")
                            .value;
                        let caption = alt.clone();
                        let mut blocks = vec![Block::Paragraph {
                            inlines: vec![image],
                            span: range,
                        }];
                        if !caption.is_empty() {
                            // The caption renders the author markup, while the image consumes
                            // the same content as plain text.
                            blocks.push(Block::Paragraph {
                                inlines: caption,
                                span: range,
                            });
                        }
                        return Some(cross_references::wrap(
                            DocumentContainerKind::Figure,
                            id,
                            blocks,
                            range,
                        ));
                    }
                    Some(Block::Paragraph {
                        inlines: vec![image],
                        span: range,
                    })
                }
                None => Some(self.unsupported(
                    format!("{:?}", figure.syntax().kind()),
                    figure.syntax().text().to_string(),
                    figure.syntax().text_range(),
                )),
            },
            BlockNode::PandocTitleBlock(node) => Some(self.unsupported_syntax(node.syntax())),
            BlockNode::MmdTitleBlock(node) => Some(self.unsupported_syntax(node.syntax())),
            BlockNode::DefinitionList(node) => {
                let mut blocks = Vec::new();
                for item in node.items() {
                    for child in item.syntax().children() {
                        let range = span(child.text_range());
                        let (kind, content) = if child.kind()
                            == panache_parser::syntax::SyntaxKind::TERM
                        {
                            (
                                crate::ir::DocumentContainerKind::DefinitionTerm,
                                vec![Block::Paragraph {
                                    inlines: self.inlines(
                                        child.children_with_tokens().map(InlineNode::cast),
                                    ),
                                    span: range,
                                }],
                            )
                        } else if child.kind() == panache_parser::syntax::SyntaxKind::DEFINITION {
                            (
                                crate::ir::DocumentContainerKind::Definition,
                                child
                                    .children()
                                    .map(|n| BlockNode::cast(n.into()))
                                    .filter_map(|b| self.block(b))
                                    .collect(),
                            )
                        } else {
                            continue;
                        };
                        blocks.push(Block::Container {
                            kind,
                            identifier: None,
                            blocks: content,
                            span: range,
                        });
                    }
                }
                Some(Block::Container {
                    kind: crate::ir::DocumentContainerKind::DefinitionList,
                    identifier: None,
                    blocks,
                    span: span(node.syntax().text_range()),
                })
            }
            BlockNode::LineBlock(node) => Some(self.unsupported_syntax(node.syntax())),
            BlockNode::FootnoteDefinition(_)
                if self.format == AuthoredFormat::Rmd || self.qmd_footnotes.is_some() =>
            {
                None
            }
            BlockNode::FootnoteDefinition(node) => Some(self.unsupported_syntax(node.syntax())),
            BlockNode::DisplayMath(node) => Some(Block::DisplayMath {
                latex: node.content(),
                fallback: None,
                span: span(node.syntax().text_range()),
            }),
            BlockNode::TexBlock(node)
                if self.format == AuthoredFormat::Rmd
                    && rmarkdown::math_environment(&node.text()) =>
            {
                Some(Block::DisplayMath {
                    latex: node.text(),
                    fallback: None,
                    span: span(node.syntax().text_range()),
                })
            }
            BlockNode::TexBlock(node) => Some(self.unsupported_syntax(node.syntax())),
            BlockNode::MystDirective(node) => Some(self.unsupported_syntax(node.syntax())),
            // GFM includes any trailing content on the closing line in the HTML block.
            BlockNode::Unknown(node)
                if matches!(
                    node.syntax_kind(),
                    SyntaxKind::HTML_BLOCK | SyntaxKind::HTML_BLOCK_RAW
                ) && fallback_raw
                    .trim_start()
                    .strip_prefix("<!--")
                    .and_then(|comment| comment.split_once("-->"))
                    .is_some_and(|(_, trailing)| trailing.trim().is_empty()) =>
            {
                None
            }
            BlockNode::Unknown(node) => {
                Some(self.unsupported(node.syntax_name(), node.source_text(), node.text_range()))
            }
            _ => Some(self.unsupported(fallback_kind, fallback_raw, fallback_range)),
        }
    }

    fn alert(&mut self, alert: panache_parser::syntax::Alert) -> Block {
        let Some(kind) = alert.kind().map(alert_kind) else {
            return self.unsupported(
                format!("{:?}", alert.syntax().kind()),
                alert.syntax().text().to_string(),
                alert.syntax().text_range(),
            );
        };
        Block::Callout {
            kind,
            attributes: Attributes::default(),
            blocks: alert
                .block_nodes()
                .filter_map(|block| self.block(block))
                .collect(),
            span: span(alert.syntax().text_range()),
        }
    }

    fn code_block(&mut self, code: CodeBlock) -> Block {
        if self.fragment || self.evaluated {
            return fragments::display_code(&code, &mut self.fragment_sources)
                .unwrap_or_else(|| self.unsupported_syntax(code.syntax()));
        }
        // Diagram fences use Quarto cell syntax but never enter a kernel session.
        if self.authored_figures
            && let Some(diagram) = figures::diagram(&code, &mut self.diagnostics)
        {
            return diagram;
        }
        if !self.in_footnote
            && matches!(self.format, AuthoredFormat::Qmd | AuthoredFormat::Rmd)
            && let Some(cell) = code.executable_cell()
        {
            let declarations = cell.option_declarations();
            let mut options = declarations
                .iter()
                .map(|option| CellOption {
                    key: option.key().map(ToOwned::to_owned),
                    canonical_key: option.canonical_key(),
                    raw_value: option.raw_value().map(ToOwned::to_owned),
                    cooked_value: option.cooked_value().map(ToOwned::to_owned),
                    value: option.yaml_value().map(yaml_value),
                    source: match option.source() {
                        ChunkOptionSource::InlineInfo => crate::ir::CellOptionSource::InlineInfo,
                        ChunkOptionSource::HashpipeYaml => {
                            crate::ir::CellOptionSource::HashpipeYaml
                        }
                    },
                    key_span: option.key_range().map(span),
                    value_span: option.value_range().map(span),
                    span: span(option.declaration_range()),
                })
                .collect::<Vec<_>>();
            // Listing options are rendered directly from the portable cell. Cook
            // YAML block scalars while their original indentation is available.
            for option in &mut options {
                if matches!(
                    option.canonical_key.as_deref(),
                    Some("lst-label" | "lst-cap")
                ) && let Some(value) = &option.value
                {
                    option.cooked_value =
                        preparation::scalars::Value::Yaml(value, self.source).string();
                }
            }
            let resolved_options = cell
                .resolved_options()
                .into_iter()
                .map(|resolved| {
                    let resolution = match resolved.resolution() {
                        PanacheOptionResolution::Resolved(winner) => {
                            let declaration = declaration_index(&declarations, winner);
                            CellOptionResolution::Resolved { declaration }
                        }
                        PanacheOptionResolution::Ambiguous(winners) => {
                            let declarations = winners
                                .iter()
                                .map(|winner| declaration_index(&declarations, winner))
                                .collect::<Vec<_>>();
                            let first = declarations
                                .first()
                                .and_then(|index| options.get(*index))
                                .map(|option| option.span);
                            self.diagnostics.push(Diagnostic {
                                code: DiagnosticCode::AmbiguousCellOption,
                                severity: Severity::Warning,
                                message: format!(
                                    "cell option `{}` has multiple declarations at the winning precedence",
                                    resolved.key()
                                ),
                                span: first,
                                related_spans: Vec::new(),
                                related_entity: None,
                                source: None,
                            });
                            CellOptionResolution::Ambiguous { declarations }
                        }
                    };
                    ResolvedCellOption {
                        key: resolved.key().to_string(),
                        resolution,
                    }
                })
                .collect();
            return Block::CodeCell(CodeCell {
                language: cell.language(),
                identifier: cell.identifier().map(|(value, range)| SpannedString {
                    value,
                    span: span(range),
                }),
                classes: cell
                    .classes()
                    .into_iter()
                    .map(|(value, range)| SpannedString {
                        value,
                        span: span(range),
                    })
                    .collect(),
                labels: cell
                    .labels()
                    .into_iter()
                    .map(|label| SpannedString {
                        value: label.value().to_string(),
                        span: span(label.value_range()),
                    })
                    .collect(),
                source: cell.code_source(),
                source_segments: source_segments(cell.code_source_segments()),
                options,
                resolved_options,
                outputs: Vec::new(),
                subfigures: Vec::new(),
                subtables: Vec::new(),
                code_span: cell.code_range().map(span),
                span: span(cell.text_range()),
            });
        }

        let range = span(code.syntax().text_range());
        let mut presentation = crate::ir::CodePresentation::default();
        let mut language = code.language();
        if self.format == AuthoredFormat::Qmd
            && let Some(info) = code.info()
        {
            let mut attrs = structured_attributes(info.syntax());
            // Panache treats the first dot class of a static fence as its language.
            if let Some(first) = info
                .syntax()
                .children_with_tokens()
                .filter_map(|t| t.into_token())
                .find(|t| {
                    t.kind() == SyntaxKind::CODE_LANGUAGE
                        && t.prev_token().is_some_and(|p| p.text() == ".")
                })
            {
                attrs.classes.insert(
                    0,
                    SpannedString {
                        value: first.text().to_owned(),
                        span: span(first.text_range()),
                    },
                );
                language = None;
            }
            attrs.classes.retain(|class| {
                let name = class.value.as_str();
                if matches!(name, "content-visible" | "content-hidden") {
                    return true;
                }
                if name == "numberLines" {
                    presentation.line_numbers = Some(true);
                } else if let Some(overflow) = name
                    .strip_prefix("code-overflow-")
                    .and_then(crate::ir::CodeOverflow::parse)
                {
                    presentation.overflow = Some(overflow);
                } else if language.is_none() {
                    language = Some(name.to_owned());
                }
                false
            });
            attrs.key_values.retain(|attr| {
                let key = attr.key.value.as_str();
                // Let the condition checker diagnose misspellings after removing
                // the options owned by listing and code presentation.
                key != "lst-cap" && !presentation.set(key, &attr.value.value)
            });
            presentation.visibility = self.conditional(&attrs, range);
        }
        let block = Block::CodeBlock {
            presentation: (presentation != Default::default()).then(|| Box::new(presentation)),
            language,
            source: code.code_source(),
            source_segments: source_segments(code.code_source_segments()),
            span: range,
        };
        if self.cross_references
            && let Some(info) = code.info()
        {
            return cross_references::listing(block, &info, range);
        }
        block
    }

    fn table(&mut self, table: PanacheTable) -> Block {
        if self.authored_tables
            && let PanacheTable::Grid(grid) = &table
        {
            return self.grid_table(grid);
        }
        if self.format == AuthoredFormat::Rmd && !matches!(table, PanacheTable::Pipe(_)) {
            return self.rmd_table(table);
        }
        let PanacheTable::Pipe(table) = table else {
            return self.unsupported_syntax(table.syntax());
        };
        let caption_node = table.caption();
        let caption_node_present = caption_node.is_some();
        let authored_attributes = self
            .authored_tables
            .then(|| tables::caption_attributes(caption_node.as_ref()))
            .flatten();
        let identifier = caption_node
            .as_ref()
            .filter(|_| self.cross_references)
            .and_then(|caption| {
                caption
                    .syntax()
                    .children()
                    .find_map(panache_parser::syntax::AttributeNode::cast)
            })
            .and_then(|attribute| attribute.id())
            .filter(|id| cross_references::Kind::of(id) == Some(cross_references::Kind::Table));
        let strip_caption_attributes = self.authored_tables || identifier.is_some();
        let caption = caption_node
            .map(|caption| {
                self.inlines(caption.inline_nodes().filter(|node| {
                    !strip_caption_attributes
                        || !matches!(
                            node.syntax_kind(),
                            SyntaxKind::ATTRIBUTE | SyntaxKind::TABLE_CAPTION_PREFIX
                        )
                }))
            })
            .unwrap_or_default();
        let alignments: Vec<_> = table
            .alignments()
            .into_iter()
            .map(table_alignment)
            .collect();
        let rows = table
            .all_rows()
            .map(|row| TableRow {
                header: row.is_header(),
                cells: row
                    .cells()
                    .map(|cell| {
                        let cell_span = span(cell.syntax().text_range());
                        let typed_blocks = cell.block_nodes().collect::<Vec<_>>();
                        let has_semantic_blocks = typed_blocks.iter().any(|block| {
                            matches!(
                                block,
                                BlockNode::Paragraph(_)
                                    | BlockNode::Plain(_)
                                    | BlockNode::BlockQuote(_)
                                    | BlockNode::List(_)
                                    | BlockNode::CodeBlock(_)
                            )
                        });
                        let blocks = if has_semantic_blocks {
                            typed_blocks
                                .into_iter()
                                .filter_map(|block| self.block(block))
                                .collect()
                        } else {
                            vec![Block::Paragraph {
                                inlines: self.inlines(cell.inline_nodes()),
                                span: cell_span,
                            }]
                        };
                        TableCell {
                            layout: None,
                            blocks,
                            span: cell_span,
                        }
                    })
                    .collect(),
                span: span(row.syntax().text_range()),
            })
            .collect();
        let range = span(table.syntax().text_range());
        let layout = self
            .authored_tables
            .then(|| self.table_layout(authored_attributes.as_ref(), alignments.len()))
            .filter(|layout| {
                layout.location.is_some()
                    || !layout.column_widths.is_empty()
                    || identifier.is_none() && caption_node_present
            });
        let block = Block::Table {
            layout,
            caption,
            alignments,
            rows,
            span: range,
        };
        if let Some(id) = identifier {
            return cross_references::wrap(
                DocumentContainerKind::CrossReference,
                id,
                vec![block],
                range,
            );
        }
        block
    }

    fn inlines(&mut self, nodes: impl Iterator<Item = InlineNode>) -> Vec<Inline> {
        // Container prefixes retain source indentation and quote markers. The
        // parser emits separate breaks, which preserve continuation spacing.
        let mut inlines = Vec::new();
        for node in nodes.filter(|node| node.syntax_kind() != SyntaxKind::LINE_PREFIX) {
            if matches!(&node, InlineNode::Unknown(node) if node.syntax_element()
                .as_node()
                .cloned()
                .and_then(InlineHtml::cast)
                .is_some_and(|html| html.is_comment()))
            {
                continue;
            }
            if self.qmd_syntax
                && node.syntax_kind() == SyntaxKind::SHORTCODE
                && let Some(values) = self.shortcode(&node.source_text(), span(node.text_range()))
            {
                inlines.extend(values);
            } else if self.cross_references
                && node.syntax_kind() == SyntaxKind::CITATION
                && let Some(group) =
                    cross_references::reference_group(&node.source_text(), span(node.text_range()))
            {
                inlines.extend(group);
            } else {
                inlines.push(self.inline(node));
            }
        }
        inlines
    }

    fn inline(&mut self, inline: InlineNode) -> Inline {
        let fallback_kind = format!("{:?}", inline.syntax_kind());
        let fallback_raw = inline.source_text();
        let fallback_range = inline.text_range();
        match inline {
            InlineNode::Text(text) => Inline::Text {
                value: if self.math_delimiters.iter().any(|marker| {
                    marker.start < span(text.text_range()).end
                        && marker.end > span(text.text_range()).start
                }) {
                    text.decoded().replace('$', "")
                } else {
                    text.decoded()
                },
                span: span(text.text_range()),
            },
            InlineNode::Space(text) => Inline::Space {
                span: span(text.text_range()),
            },
            InlineNode::SoftBreak(text) => Inline::SoftBreak {
                span: span(text.text_range()),
            },
            InlineNode::HardBreak(text) => Inline::HardBreak {
                span: span(text.text_range()),
            },
            InlineNode::NonbreakingSpace(text) => Inline::NonbreakingSpace {
                span: span(text.text_range()),
            },
            InlineNode::Emphasis(container) => Inline::Emphasis {
                inlines: self.inlines(container.inline_nodes()),
                span: span(container.syntax().text_range()),
            },
            InlineNode::Strong(container) => Inline::Strong {
                inlines: self.inlines(container.inline_nodes()),
                span: span(container.syntax().text_range()),
            },
            InlineNode::Strikeout(container) => Inline::Strikeout {
                inlines: self.inlines(container.inline_nodes()),
                span: span(container.syntax().text_range()),
            },
            InlineNode::Code(code) => Inline::Code {
                value: code.content(),
                span: span(code.syntax().text_range()),
            },
            InlineNode::Link(link) => self.link(link),
            InlineNode::Image(image) => self.image(image),
            InlineNode::AutoLink(link) => Inline::AutoLink {
                target: link.target(),
                span: span(link.syntax().text_range()),
            },
            InlineNode::UnresolvedReference(reference) => {
                let mut children = reference.inline_nodes().collect::<Vec<_>>();
                if children.len() == 1
                    && let InlineNode::Code(code) = children.remove(0)
                {
                    if self.jsdoc {
                        return Inline::Code {
                            value: code.content(),
                            span: span(reference.syntax().text_range()),
                        };
                    }
                    return Inline::SemanticReference {
                        target: code.content(),
                        span: span(reference.syntax().text_range()),
                        target_span: span(
                            code.content_range()
                                .unwrap_or_else(|| code.syntax().text_range()),
                        ),
                    };
                }
                Inline::Text {
                    value: reference.syntax().text().to_string(),
                    span: span(reference.syntax().text_range()),
                }
            }
            InlineNode::Superscript(container) if self.format == AuthoredFormat::Rmd => {
                Inline::Styled {
                    style: crate::ir::InlineStyle::Superscript,
                    inlines: self.inlines(container.inline_nodes()),
                    span: span(container.syntax().text_range()),
                }
            }
            InlineNode::Subscript(container) if self.format == AuthoredFormat::Rmd => {
                Inline::Styled {
                    style: crate::ir::InlineStyle::Subscript,
                    inlines: self.inlines(container.inline_nodes()),
                    span: span(container.syntax().text_range()),
                }
            }
            InlineNode::Mark(container)
            | InlineNode::Superscript(container)
            | InlineNode::Subscript(container) => self.unsupported_inline(
                format!("{:?}", container.syntax().kind()),
                container.syntax().text().to_string(),
                container.syntax().text_range(),
            ),
            InlineNode::Math(math) => Inline::Math {
                latex: math.content(),
                fallback: None,
                span: span(math.syntax().text_range()),
            },
            InlineNode::Executable(code)
                if self.format == AuthoredFormat::Qmd && !self.fragment =>
            {
                Inline::Computed {
                    language: code.language().unwrap_or_default(),
                    expression: code.code_source().trim().to_owned(),
                    span: span(fallback_range),
                }
            }
            InlineNode::Executable(code) if self.format == AuthoredFormat::Rmd => Inline::Code {
                value: code.syntax().text().to_string(),
                span: span(code.syntax().text_range()),
            },
            InlineNode::Unknown(node) => {
                if self.qmd_syntax
                    && node.syntax_kind() == SyntaxKind::BRACKETED_SPAN
                    && let Some(syntax) = node.syntax_element().as_node()
                    && let Some(attrs) = syntax
                        .children()
                        .find(|c| c.kind() == SyntaxKind::SPAN_ATTRIBUTES)
                    && let Some(style) = match attrs.text().to_string().as_str() {
                        "{.aside}" | "{.column-margin}" => Some(crate::ir::InlineStyle::Aside),
                        _ => self
                            .conditional(&structured_attributes(&attrs), span(fallback_range))
                            .map(crate::ir::InlineStyle::Conditional),
                    }
                    && let Some(content) = syntax
                        .children()
                        .find(|c| c.kind() == SyntaxKind::SPAN_CONTENT)
                {
                    return Inline::Styled {
                        style,
                        inlines: self.inlines(content.children_with_tokens().map(InlineNode::cast)),
                        span: span(fallback_range),
                    };
                }
                if let Some(notes) = &mut self.qmd_footnotes
                    && let Some(syntax) = node.syntax_element().as_node()
                    && let Some(reference) = notes.reference(syntax, &mut self.diagnostics)
                {
                    return reference;
                }
                if self.cross_references
                    && matches!(
                        node.syntax_kind(),
                        SyntaxKind::CROSSREF | SyntaxKind::CITATION
                    )
                    && let Some(reference) =
                        cross_references::reference(&fallback_raw, span(fallback_range))
                {
                    return reference;
                }
                if (self.format == AuthoredFormat::Rmd
                    || (self.format == AuthoredFormat::Qmd && !self.fragment))
                    && let Some(syntax) = node.syntax_element().as_node()
                    && let Some(citation) = panache_parser::syntax::Citation::cast(syntax.clone())
                {
                    return Inline::Citation {
                        raw: syntax.text().to_string(),
                        keys: citation.key_texts(),
                        inlines: Vec::new(),
                        span: span(syntax.text_range()),
                    };
                }
                if self.format == AuthoredFormat::Gfm
                    && let Some(math) = node
                        .syntax_element()
                        .as_node()
                        .and_then(|node| panache_parser::syntax::DisplayMath::cast(node.clone()))
                {
                    return Inline::Math {
                        latex: math.content(),
                        fallback: None,
                        span: span(math.syntax().text_range()),
                    };
                }
                if self.format == AuthoredFormat::Rmd
                    && let Some(inline) = self.rmd_unknown(&node)
                {
                    return inline;
                }
                self.unsupported_inline(node.syntax_name(), node.source_text(), node.text_range())
            }
            _ => self.unsupported_inline(fallback_kind, fallback_raw, fallback_range),
        }
    }

    fn link(&mut self, link: panache_parser::syntax::Link) -> Inline {
        let (target, title) = self.link_target(
            link.dest().map(|destination| {
                (
                    (self.resource_target)(
                        &destination.url_content(),
                        span(destination.syntax().text_range()),
                    ),
                    destination.title(),
                )
            }),
            link.reference().map(|reference| reference.label()),
            link.text().map(|text| text.raw_label()),
        );
        Inline::Link {
            inlines: self.inlines(link.inline_nodes()),
            target,
            title,
            attributes: link.attributes().map(attributes).unwrap_or_default(),
            span: span(link.syntax().text_range()),
        }
    }

    fn image(&mut self, image: panache_parser::syntax::ImageLink) -> Inline {
        let (target, title) = self.link_target(
            image.dest().map(|destination| {
                (
                    (self.resource_target)(
                        &destination.url_content(),
                        span(destination.syntax().text_range()),
                    ),
                    destination.title(),
                )
            }),
            image.reference().map(|reference| reference.label()),
            image.alt().map(|alt| alt.syntax().text().to_string()),
        );
        Inline::Image {
            alt: self.inlines(image.inline_nodes()),
            target,
            title,
            attributes: image.attributes().map(attributes).unwrap_or_default(),
            span: span(image.syntax().text_range()),
        }
    }

    fn link_target(
        &self,
        inline: Option<(String, Option<String>)>,
        reference: Option<String>,
        fallback_label: Option<String>,
    ) -> (String, Option<String>) {
        if let Some(target) = inline {
            return target;
        }
        let label = reference
            .filter(|label| !label.is_empty())
            .or(fallback_label)
            .unwrap_or_default();
        self.references
            .get(&normalize_reference_label(&label))
            .cloned()
            .unwrap_or((String::new(), None))
    }

    fn unsupported_syntax(&mut self, syntax: &panache_parser::syntax::SyntaxNode) -> Block {
        self.unsupported(
            format!("{:?}", syntax.kind()),
            syntax.text().to_string(),
            syntax.text_range(),
        )
    }

    fn unsupported(&mut self, source_kind: String, raw: String, range: TextRange) -> Block {
        let source_span = span(range);
        self.diagnostics.push(Diagnostic {
            code: DiagnosticCode::UnsupportedAuthoredSyntax,
            severity: Severity::Warning,
            message: format!("unsupported authored syntax: {source_kind}"),
            span: Some(source_span),
            related_spans: Vec::new(),
            related_entity: None,
            source: None,
        });
        Block::Unsupported {
            source_kind,
            raw,
            span: source_span,
        }
    }

    fn unsupported_inline(&mut self, source_kind: String, raw: String, range: TextRange) -> Inline {
        let source_span = span(range);
        self.diagnostics.push(Diagnostic {
            code: DiagnosticCode::UnsupportedAuthoredSyntax,
            severity: Severity::Warning,
            message: format!("unsupported authored syntax: {source_kind}"),
            span: Some(source_span),
            related_spans: Vec::new(),
            related_entity: None,
            source: None,
        });
        Inline::Unsupported {
            source_kind,
            raw,
            span: source_span,
        }
    }
}

// Panache exposes structured tokens on spans and code fences, but neither
// node is an AttributeNode. Keep the token ranges for condition diagnostics.
fn structured_attributes(node: &panache_parser::syntax::SyntaxNode) -> Attributes {
    let mut attrs = Attributes::default();
    for token in node.children_with_tokens().filter_map(|t| t.into_token()) {
        if token.kind() == SyntaxKind::ATTR_CLASS {
            attrs.classes.push(SpannedString {
                value: token.text().trim_start_matches('.').to_owned(),
                span: span(token.text_range()),
            });
        }
    }
    for pair in node
        .children()
        .filter(|n| n.kind() == SyntaxKind::ATTR_KEY_VALUE)
    {
        let mut tokens = pair.children_with_tokens().filter_map(|t| t.into_token());
        if let Some(key) = tokens.find(|t| t.kind() == SyntaxKind::ATTR_KEY)
            && let Some(value) = tokens.find(|t| t.kind() == SyntaxKind::ATTR_VALUE)
        {
            attrs.key_values.push(AttributeKeyValue {
                key: SpannedString {
                    value: key.text().to_owned(),
                    span: span(key.text_range()),
                },
                value: SpannedString {
                    value: value.text().trim_matches(['\'', '"']).to_owned(),
                    span: span(value.text_range()),
                },
            });
        }
    }
    attrs
}

fn attributes(node: AttributeNode) -> Attributes {
    let mut attributes = Attributes::default();
    for entry in node.entries() {
        match entry {
            AttributeEntry::Identifier(value) => {
                attributes.identifier = Some(SpannedString {
                    value: value.value().to_string(),
                    span: span(value.text_range()),
                });
            }
            AttributeEntry::Class(value) => attributes.classes.push(SpannedString {
                value: value.value().to_string(),
                span: span(value.text_range()),
            }),
            AttributeEntry::KeyValue { key, value } => {
                attributes.key_values.push(AttributeKeyValue {
                    key: SpannedString {
                        value: key.value().to_string(),
                        span: span(key.text_range()),
                    },
                    value: SpannedString {
                        value: value.value().to_string(),
                        span: span(value.text_range()),
                    },
                });
            }
        }
    }
    attributes
}

fn yaml_value(value: &YamlNode) -> MetadataValue {
    match value {
        YamlNode::Scalar(scalar) => MetadataValue::Scalar {
            raw: scalar.raw(),
            value: scalar.value(),
            span: span(scalar.text_range()),
        },
        YamlNode::BlockMap(map) => yaml_block_map(map),
        YamlNode::FlowMap(map) => yaml_flow_map(map),
        YamlNode::BlockSequence(sequence) => yaml_block_sequence(sequence),
        YamlNode::FlowSequence(sequence) => yaml_flow_sequence(sequence),
    }
}

fn yaml_block_map(map: &YamlBlockMap) -> MetadataValue {
    MetadataValue::Mapping {
        entries: map.entries().map(yaml_block_entry).collect(),
        span: span(map.syntax().text_range()),
    }
}

fn yaml_block_entry(entry: YamlBlockMapEntry) -> MetadataEntry {
    let key_scalar = entry.key().and_then(|key| key.scalar());
    let key_span = key_scalar.as_ref().map_or_else(
        || span(entry.syntax().text_range()),
        |key| span(key.text_range()),
    );
    let value = entry.value();
    MetadataEntry {
        key: SpannedString {
            value: entry.key_text().unwrap_or_default(),
            span: key_span,
        },
        value: value
            .as_ref()
            .and_then(|value| value.as_node())
            .as_ref()
            .map_or_else(
                || MetadataValue::Null {
                    span: value
                        .as_ref()
                        .map_or(key_span, |value| span(value.syntax().text_range())),
                },
                yaml_value,
            ),
        span: span(entry.syntax().text_range()),
    }
}

fn yaml_flow_map(map: &YamlFlowMap) -> MetadataValue {
    MetadataValue::Mapping {
        entries: map.entries().map(yaml_flow_entry).collect(),
        span: span(map.syntax().text_range()),
    }
}

fn yaml_flow_entry(entry: YamlFlowMapEntry) -> MetadataEntry {
    let key_scalar = entry.key().and_then(|key| key.scalar());
    let key_span = key_scalar.as_ref().map_or_else(
        || span(entry.syntax().text_range()),
        |key| span(key.text_range()),
    );
    let value = entry.value();
    MetadataEntry {
        key: SpannedString {
            value: entry.key_text().unwrap_or_default(),
            span: key_span,
        },
        value: value
            .as_ref()
            .and_then(|value| value.as_node())
            .as_ref()
            .map_or_else(
                || MetadataValue::Null {
                    span: value
                        .as_ref()
                        .map_or(key_span, |value| span(value.syntax().text_range())),
                },
                yaml_value,
            ),
        span: span(entry.syntax().text_range()),
    }
}

fn yaml_block_sequence(sequence: &YamlBlockSequence) -> MetadataValue {
    MetadataValue::Sequence {
        items: sequence
            .items()
            .map(|item| {
                item.as_node().as_ref().map_or_else(
                    || MetadataValue::Null {
                        span: span(item.syntax().text_range()),
                    },
                    yaml_value,
                )
            })
            .collect(),
        span: span(sequence.syntax().text_range()),
    }
}

fn yaml_flow_sequence(sequence: &YamlFlowSequence) -> MetadataValue {
    MetadataValue::Sequence {
        items: sequence
            .items()
            .map(|item| {
                item.as_node().as_ref().map_or_else(
                    || MetadataValue::Null {
                        span: span(item.syntax().text_range()),
                    },
                    yaml_value,
                )
            })
            .collect(),
        span: span(sequence.syntax().text_range()),
    }
}

fn source_segments(segments: Vec<panache_parser::syntax::CodeSourceSegment>) -> Vec<SourceSegment> {
    segments
        .into_iter()
        .map(|segment| SourceSegment {
            text: segment.text().to_string(),
            span: span(segment.text_range()),
        })
        .collect()
}

fn declaration_index(
    declarations: &[panache_parser::syntax::CellOptionDeclaration],
    needle: &panache_parser::syntax::CellOptionDeclaration,
) -> usize {
    declarations
        .iter()
        .position(|candidate| candidate.declaration_range() == needle.declaration_range())
        .expect("resolved declaration belongs to the cell")
}

fn alert_kind(kind: PanacheAlertKind) -> CalloutKind {
    match kind {
        PanacheAlertKind::Note | PanacheAlertKind::Info => CalloutKind::Note,
        PanacheAlertKind::Tip => CalloutKind::Tip,
        PanacheAlertKind::Important => CalloutKind::Important,
        PanacheAlertKind::Warning => CalloutKind::Warning,
        PanacheAlertKind::Caution | PanacheAlertKind::Danger => CalloutKind::Caution,
    }
}

fn callout_kind(kind: PanacheCalloutKind) -> CalloutKind {
    match kind {
        PanacheCalloutKind::Note => CalloutKind::Note,
        PanacheCalloutKind::Tip => CalloutKind::Tip,
        PanacheCalloutKind::Important => CalloutKind::Important,
        PanacheCalloutKind::Warning => CalloutKind::Warning,
        PanacheCalloutKind::Caution => CalloutKind::Caution,
    }
}

fn table_alignment(alignment: PanacheTableAlignment) -> TableAlignment {
    match alignment {
        PanacheTableAlignment::Default => TableAlignment::Default,
        PanacheTableAlignment::Left => TableAlignment::Left,
        PanacheTableAlignment::Center => TableAlignment::Center,
        PanacheTableAlignment::Right => TableAlignment::Right,
    }
}

fn span(range: TextRange) -> SourceSpan {
    SourceSpan {
        start: range.start().into(),
        end: range.end().into(),
    }
}

pub(crate) fn document_title(document: &Document) -> Option<String> {
    if let Some(MetadataValue::Mapping { entries, .. }) = &document.frontmatter {
        for entry in entries {
            if entry.key.value == "title"
                && let MetadataValue::Scalar { raw, value, .. } = &entry.value
            {
                return Some(if raw.starts_with(['|', '>']) {
                    guide::text(&entry.value, "").unwrap_or_else(|| value.clone())
                } else {
                    value.clone()
                });
            }
        }
    }
    document.blocks.iter().find_map(|block| match block {
        Block::Heading { inlines, .. } => Some(inline_text(inlines)),
        _ => None,
    })
}

pub(crate) fn assign_heading_identifiers(document: &mut Document) {
    let mut identifiers = crate::validation::document_anchors(&document.blocks);
    identifiers.extend(["main", "search", "search-results"].map(str::to_owned));
    heading_identifiers(&mut document.blocks, &mut identifiers);
}

fn heading_identifiers(blocks: &mut [Block], identifiers: &mut std::collections::BTreeSet<String>) {
    for block in blocks {
        match block {
            Block::Heading {
                inlines,
                attributes,
                span,
                ..
            } if attributes.identifier.is_none() => {
                let label = inline_text(inlines);
                let slug = label
                    .to_lowercase()
                    .split(|character: char| !character.is_alphanumeric())
                    .filter(|part| !part.is_empty())
                    .collect::<Vec<_>>()
                    .join("-");
                let base = if slug.is_empty() { "section" } else { &slug };
                let mut identifier = base.to_owned();
                let mut suffix = 2;
                while !identifiers.insert(identifier.clone()) {
                    identifier = format!("{base}-{suffix}");
                    suffix += 1;
                }
                attributes.identifier = Some(SpannedString {
                    value: identifier,
                    span: *span,
                });
            }
            Block::BlockQuote { blocks, .. }
            | Block::Container { blocks, .. }
            | Block::Component { blocks, .. }
            | Block::Tabset { blocks, .. }
            | Block::Callout { blocks, .. } => heading_identifiers(blocks, identifiers),
            Block::List { items, .. } => {
                for item in items {
                    heading_identifiers(&mut item.blocks, identifiers);
                }
            }
            Block::Table { rows, .. } => {
                for row in rows {
                    for cell in &mut row.cells {
                        heading_identifiers(&mut cell.blocks, identifiers);
                    }
                }
            }
            _ => {}
        }
    }
}

pub(crate) fn inline_text(inlines: &[Inline]) -> String {
    inlines
        .iter()
        .map(|inline| match inline {
            Inline::Styled {
                style: crate::ir::InlineStyle::Conditional(ContentVisibility { html: false, .. }),
                ..
            } => String::new(),
            Inline::Computed { expression, .. } => expression.clone(),
            Inline::Text { value, .. } | Inline::Code { value, .. } => value.clone(),
            Inline::Space { .. }
            | Inline::SoftBreak { .. }
            | Inline::HardBreak { .. }
            | Inline::NonbreakingSpace { .. } => " ".into(),
            Inline::Emphasis { inlines, .. }
            | Inline::Strong { inlines, .. }
            | Inline::Styled { inlines, .. }
            | Inline::Citation { inlines, .. }
            | Inline::Strikeout { inlines, .. }
            | Inline::Link { inlines, .. } => inline_text(inlines),
            Inline::Image { alt, .. } => inline_text(alt),
            Inline::AutoLink { target, .. } | Inline::SemanticReference { target, .. } => {
                target.clone()
            }
            Inline::Unsupported { raw, .. } => raw.clone(),
            Inline::CrossReference { key, .. } => format!("@{key}"),
            Inline::Math {
                latex, fallback, ..
            } => fallback.as_ref().unwrap_or(latex).clone(),
        })
        .collect()
}

/// Associate fenced outputs by source range. Inline expressions and parameter
/// initialization also occupy kernel ordinals, but have no block to populate.
pub(crate) fn project_outputs(
    blocks: &mut [Block],
    page: &crate::execution::ValidatedPage,
) -> bool {
    let mut valid = true;
    documenter::rewrite(blocks, &mut |block| {
        if let Block::CodeCell(cell) = block {
            let Some(record) = page.record().cell_at(cell.span) else {
                valid = false;
                return;
            };
            if let Some(parent) = cross_references::panel_parent(&record.options) {
                let (ids, count) =
                    if cross_references::Kind::of(parent) == Some(cross_references::Kind::Table) {
                        (&mut cell.subtables, page.table_count(record))
                    } else {
                        (
                            &mut cell.subfigures,
                            record
                                .outputs
                                .iter()
                                .filter(|output| crate::execution::selected_figure(output))
                                .count(),
                        )
                    };
                *ids = (0..count)
                    .filter_map(|index| cross_references::panel_id(&record.options, index))
                    .collect();
            }
            cell.outputs = record
                .outputs
                .iter()
                .map(|output| output.output.clone())
                .collect();
        }
    });
    valid
}
