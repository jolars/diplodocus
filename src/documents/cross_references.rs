//! Typed identifiers shared by the QMD parser and the workspace reference index.

use std::collections::BTreeMap;

use super::span;
use panache_parser::syntax::{
    AstNode, AttributeNode, CodeInfo, DisplayMath, SyntaxKind, SyntaxNode,
};

use crate::ir::{Attributes, Block, CalloutKind, DocumentContainerKind, Inline, SourceSpan};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Kind {
    Figure,
    Table,
    Equation,
    Listing,
    Section,
    Note,
    Tip,
    Warning,
    Important,
    Caution,
    Theorem(&'static str),
}

impl Kind {
    pub(crate) fn of(key: &str) -> Option<Self> {
        let (prefix, identifier) = key.split_once('-')?;
        if identifier.is_empty()
            || identifier
                .chars()
                .any(|c| c.is_whitespace() || c.is_control())
        {
            return None;
        }
        Some(match prefix.to_ascii_lowercase().as_str() {
            "fig" => Self::Figure,
            "tbl" => Self::Table,
            "eq" => Self::Equation,
            "lst" => Self::Listing,
            "sec" => Self::Section,
            "nte" => Self::Note,
            "tip" => Self::Tip,
            "wrn" => Self::Warning,
            "imp" => Self::Important,
            "cau" => Self::Caution,
            "thm" => Self::Theorem("Theorem"),
            "lem" => Self::Theorem("Lemma"),
            "cor" => Self::Theorem("Corollary"),
            "prp" => Self::Theorem("Proposition"),
            "cnj" => Self::Theorem("Conjecture"),
            "def" => Self::Theorem("Definition"),
            "exm" => Self::Theorem("Example"),
            "exr" => Self::Theorem("Exercise"),
            "sol" => Self::Theorem("Solution"),
            "rem" => Self::Theorem("Remark"),
            "alg" => Self::Theorem("Algorithm"),
            _ => return None,
        })
    }

    fn callout(kind: CalloutKind) -> Self {
        match kind {
            CalloutKind::Note => Self::Note,
            CalloutKind::Tip => Self::Tip,
            CalloutKind::Warning => Self::Warning,
            CalloutKind::Important => Self::Important,
            CalloutKind::Caution => Self::Caution,
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Figure => "Figure",
            Self::Table => "Table",
            Self::Equation => "Equation",
            Self::Listing => "Listing",
            Self::Section => "Section",
            Self::Note => "Note",
            Self::Tip => "Tip",
            Self::Warning => "Warning",
            Self::Important => "Important",
            Self::Caution => "Caution",
            Self::Theorem(name) => name,
        }
    }
}

pub(super) fn theorem(
    attrs: Attributes,
    blocks: impl Iterator<Item = Block>,
    span: SourceSpan,
) -> Option<Block> {
    let proof = attrs.classes.iter().any(|class| class.value == "proof");
    if !proof
        && !matches!(
            Kind::of(&attrs.identifier.as_ref()?.value),
            Some(Kind::Theorem(_))
        )
    {
        return None;
    }
    let mut blocks: Vec<_> = blocks.collect();
    // Keep formatted names in the normal inline traversal without creating
    // a section, a heading slug, or an entry in the page navigation.
    let named = if let Some(Block::Heading { inlines, span, .. }) = blocks.first_mut() {
        let title = Block::Paragraph {
            inlines: std::mem::take(inlines),
            span: *span,
        };
        blocks[0] = title;
        true
    } else if let Some(name) = attrs
        .key_values
        .into_iter()
        .find(|kv| kv.key.value == "name" && !kv.value.value.trim().is_empty())
    {
        let span = name.value.span;
        blocks.insert(
            0,
            Block::Paragraph {
                inlines: vec![Inline::Text {
                    value: name.value.value,
                    span,
                }],
                span,
            },
        );
        true
    } else {
        false
    };
    Some(Block::Container {
        kind: DocumentContainerKind::Theorem { proof, named },
        identifier: attrs.identifier.map(|id| id.value),
        blocks,
        span,
    })
}

pub(super) fn equation(paragraph: &SyntaxNode) -> Option<Block> {
    let equation = paragraph.children().find_map(DisplayMath::cast)?;
    let attribute = paragraph.children().find_map(AttributeNode::cast)?;
    let source = paragraph.text().to_string();
    let math = equation.syntax().text().to_string();
    let trailing = source.trim().strip_prefix(math.trim())?.trim();
    if attribute.syntax().text() != trailing {
        return None;
    }
    let id = attribute
        .id()
        .filter(|id| Kind::of(id) == Some(Kind::Equation))?;
    let range = span(paragraph.text_range());
    Some(wrap(
        DocumentContainerKind::CrossReference,
        id,
        vec![Block::DisplayMath {
            latex: equation.content(),
            fallback: None,
            span: span(equation.syntax().text_range()),
        }],
        range,
    ))
}

pub(super) fn listing(block: Block, info: &CodeInfo, range: SourceSpan) -> Block {
    let Some(id) = info
        .syntax()
        .children_with_tokens()
        .filter_map(|element| element.into_token())
        .find(|token| token.kind() == SyntaxKind::ATTR_ID)
        .and_then(|id| id.text().strip_prefix('#').map(str::to_owned))
        .filter(|id| Kind::of(id) == Some(Kind::Listing))
    else {
        return block;
    };

    let mut blocks = vec![block];
    let caption = info.syntax().children().find_map(|node| {
        if node.kind() != SyntaxKind::ATTR_KEY_VALUE {
            return None;
        }
        let mut tokens = node
            .children_with_tokens()
            .filter_map(|child| child.into_token());
        let key = tokens.find(|token| token.kind() == SyntaxKind::ATTR_KEY)?;
        if key.text() != "lst-cap" {
            return None;
        }
        tokens.find(|token| token.kind() == SyntaxKind::ATTR_VALUE)
    });
    if let Some(caption) = caption {
        let raw = caption.text();
        let value = raw
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
            .or_else(|| raw.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
            .unwrap_or(raw)
            .to_owned();
        let span = span(caption.text_range());
        blocks.push(Block::Paragraph {
            inlines: vec![Inline::Text { value, span }],
            span,
        });
    }
    wrap(DocumentContainerKind::CrossReference, id, blocks, range)
}

pub(super) fn reference(raw: &str, span: SourceSpan) -> Option<Inline> {
    let (number_only, key) = raw.strip_prefix("-@").map_or_else(
        || raw.strip_prefix('@').map(|key| (false, key)),
        |key| Some((true, key)),
    )?;
    let key = key
        .strip_prefix('{')
        .and_then(|key| key.strip_suffix('}'))
        .unwrap_or(key);
    Kind::of(key)?;
    let (prefix, identifier) = key.split_once('-')?;
    Some(Inline::CrossReference {
        key: format!("{}-{identifier}", prefix.to_ascii_lowercase()),
        number_only,
        span,
    })
}

pub(super) fn reference_group(raw: &str, span: SourceSpan) -> Option<Vec<Inline>> {
    let inner = raw.strip_prefix('[')?.strip_suffix(']')?;
    let mut inlines = Vec::new();
    for part in inner.split(';') {
        let part = part.trim();
        // Leave ordinary citations and citation affixes to the bibliography resolver.
        if part.chars().any(char::is_whitespace) {
            return None;
        }
        if !inlines.is_empty() {
            inlines.push(Inline::Text {
                value: "; ".into(),
                span,
            });
        }
        inlines.push(reference(part, span)?);
    }
    Some(inlines)
}

pub(super) fn wrap(
    kind: DocumentContainerKind,
    identifier: String,
    blocks: Vec<Block>,
    span: SourceSpan,
) -> Block {
    Block::Container {
        kind,
        identifier: Some(identifier),
        blocks,
        span,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Number {
    kind: Kind,
    ordinal: usize,
    panel: Option<usize>,
}

impl Number {
    pub(crate) fn label(self, number_only: bool) -> String {
        let ordinal = self.panel.map_or_else(
            || self.ordinal.to_string(),
            |part| format!("{} ({})", self.ordinal, panel_letter(part)),
        );
        if number_only {
            return ordinal;
        }
        format!("{} {ordinal}", self.kind.name())
    }
}

pub(crate) fn panel_parent(options: &crate::execution::EffectiveCellOptions) -> Option<&str> {
    let label = options.label.value.as_deref()?;
    if Kind::of(label) == Some(Kind::Table) {
        return (options.execution.shows_output()
            && options.presentation.as_ref()?.table_subcaptions.is_some())
        .then_some(label);
    }
    (options.execution.shows_output()
        && Kind::of(label) == Some(Kind::Figure)
        && (!options.fig_subcap.value.is_empty()
            || options
                .presentation
                .as_ref()
                .is_some_and(|p| p.auto_subcaptions)))
    .then_some(label)
}

pub(crate) fn panel_count(options: &crate::execution::EffectiveCellOptions) -> usize {
    if options.label.value.as_deref().and_then(Kind::of) == Some(Kind::Table) {
        options
            .presentation
            .as_ref()
            .and_then(|p| p.table_subcaptions.as_ref())
            .map_or(0, Vec::len)
    } else {
        options.fig_subcap.value.len()
    }
}

pub(crate) fn panel_id(
    options: &crate::execution::EffectiveCellOptions,
    index: usize,
) -> Option<String> {
    panel_parent(options).map(|label| format!("{label}-{}", index + 1))
}

// Native figures carry their target on the image. Never descend into
// arbitrary generated content when collecting authored cross-references.
pub(crate) fn panels(block: &Block) -> Vec<&str> {
    match block {
        Block::CodeCell(cell) => cell
            .subfigures
            .iter()
            .chain(&cell.subtables)
            .map(String::as_str)
            .collect(),
        Block::Container {
            kind: DocumentContainerKind::GeneratedChunk,
            blocks,
            ..
        } => blocks
            .iter()
            .filter_map(|block| match block {
                Block::Container {
                    kind: DocumentContainerKind::GeneratedOutput,
                    blocks,
                    ..
                } => Some(blocks),
                _ => None,
            })
            .flatten()
            .filter_map(|block| {
                if let Block::Paragraph { inlines, .. } = block
                    && let [Inline::Image { attributes, .. }] = inlines.as_slice()
                {
                    return attributes.identifier.as_ref().map(|id| id.value.as_str());
                }
                None
            })
            .collect(),
        _ => vec![],
    }
}

pub(crate) fn panel_conflict(
    blocks: &[Block],
    plan: &super::QmdPreparation,
    executed: bool,
) -> Option<(String, SourceSpan)> {
    if !plan.execution_eligible {
        return None;
    }
    if !executed {
        return plan
            .cells
            .iter()
            .filter(|cell| cell.options.execution.eval.value)
            .find_map(|cell| {
                (0..panel_count(&cell.options))
                    .filter_map(|index| panel_id(&cell.options, index))
                    .find(|id| plan.authored_anchors.contains(id))
                    .map(|id| (id, cell.cell.span))
            });
    }
    let mut conflict = None;
    walk(blocks, &mut |block| {
        if conflict.is_some() {
            return;
        }
        let span = match block {
            Block::CodeCell(cell) => cell.span,
            Block::Container {
                kind: DocumentContainerKind::GeneratedChunk,
                span,
                ..
            } => *span,
            _ => return,
        };
        if let Some(id) = panels(block)
            .into_iter()
            .find(|id| plan.authored_anchors.contains(*id))
        {
            conflict = Some((id.to_owned(), span));
        }
    });
    conflict
}

pub(crate) fn panel_letter(mut index: usize) -> String {
    let mut letters = Vec::new();
    loop {
        letters.push(char::from(b'a' + (index % 26) as u8));
        if index < 26 {
            return letters.into_iter().rev().collect();
        }
        index = index / 26 - 1;
    }
}

/// Number typed anchors independently by type, in authored order on each page.
pub(crate) fn numbers(blocks: &[Block]) -> BTreeMap<String, Number> {
    let mut next = BTreeMap::<_, usize>::new();
    let mut result = BTreeMap::<String, Number>::new();
    walk(blocks, &mut |block| {
        if let Block::Container {
            kind: container,
            identifier: Some(id),
            blocks,
            ..
        } = block
            && matches!(
                container,
                DocumentContainerKind::AuthoredFigure { .. }
                    | DocumentContainerKind::TablePanel { .. }
            )
        {
            let kind = match container {
                DocumentContainerKind::TablePanel { .. } => Kind::Table,
                _ => Kind::Figure,
            };
            if Kind::of(id) != Some(kind) || result.contains_key(id) {
                return;
            }
            let ordinal = next.entry(kind).or_default();
            *ordinal += 1;
            let number = Number {
                kind,
                ordinal: *ordinal,
                panel: None,
            };
            result.insert(id.clone(), number);
            let children = blocks.iter().filter_map(|block| {
                if kind == Kind::Table {
                    return super::tables::subtable(block).map(|(id, _)| id);
                }
                match block {
                    Block::Container {
                        kind: DocumentContainerKind::AuthoredFigure { .. },
                        identifier,
                        ..
                    } => Some(identifier.as_deref()),
                    _ => None,
                }
            });
            for (index, child) in children.enumerate() {
                if let Some(id) = child.filter(|id| Kind::of(id) == Some(kind)) {
                    result.insert(
                        id.to_owned(),
                        Number {
                            panel: Some(index),
                            ..number
                        },
                    );
                }
            }
            return;
        }
        let target = match block {
            Block::Container {
                kind:
                    DocumentContainerKind::CrossReference
                    | DocumentContainerKind::Figure
                    | DocumentContainerKind::CaptionedTable { .. }
                    | DocumentContainerKind::Theorem { proof: false, .. },
                identifier: Some(id),
                ..
            } => Kind::of(id).map(|kind| (id, kind)),
            Block::Container {
                kind: DocumentContainerKind::GeneratedChunk,
                identifier: Some(id),
                ..
            } => cell_kind(id).map(|kind| (id, kind)),
            Block::Heading { attributes, .. } => attributes
                .identifier
                .as_ref()
                .filter(|id| Kind::of(&id.value) == Some(Kind::Section))
                .map(|id| (&id.value, Kind::Section)),
            Block::Callout {
                kind, attributes, ..
            } => attributes
                .identifier
                .as_ref()
                .filter(|id| Kind::of(&id.value) == Some(Kind::callout(*kind)))
                .map(|id| (&id.value, Kind::callout(*kind))),
            Block::CodeCell(cell) => cell
                .label()
                .or(cell.identifier.as_ref().map(|id| &id.value))
                .and_then(|id| cell_kind(id).map(|kind| (id, kind))),
            _ => None,
        };
        let listing = match block {
            Block::CodeCell(cell) => cell
                .scalar_option("lst-label")
                .map(|id| (id, Kind::Listing)),
            _ => None,
        };
        for (id, kind) in listing.into_iter().chain(target) {
            // The parent already assigned this child a letter.
            if result.get(id).is_some_and(|number| number.panel.is_some()) {
                continue;
            }
            let ordinal = next.entry(kind).or_default();
            *ordinal += 1;
            let number = Number {
                kind,
                ordinal: *ordinal,
                panel: None,
            };
            result.insert(id.clone(), number);
            if matches!(kind, Kind::Figure | Kind::Table) {
                for (index, panel) in panels(block).into_iter().enumerate() {
                    result.insert(
                        panel.to_owned(),
                        Number {
                            panel: Some(index),
                            ..number
                        },
                    );
                }
            }
        }
    });
    result
}

/// Reparse old execution evidence with the same treatment of unsupported
/// syntax it had at extraction time. An unchanged document works in either mode.
pub(crate) fn retained_mode(blocks: &[Block]) -> super::ParseMode {
    let mut typed = false;
    let mut figures = false;
    let mut footnotes = false;
    let mut tables = false;
    let mut current = false;
    walk(blocks, &mut |block| {
        current |= matches!(
            block,
            Block::Embed { .. }
                | Block::Container {
                    kind: DocumentContainerKind::Bibliography
                        | DocumentContainerKind::LayoutGrid { .. }
                        | DocumentContainerKind::TablePanel { .. }
                        | DocumentContainerKind::CaptionedTable { .. }
                        | DocumentContainerKind::Theorem { .. },
                    ..
                }
        );
        tables |= matches!(
            block,
            Block::Table {
                layout: Some(_),
                ..
            }
        );
        footnotes |= matches!(
            block,
            Block::Container {
                kind: DocumentContainerKind::QmdFootnotes,
                ..
            }
        );
        figures |= matches!(
            block,
            Block::Container {
                kind: DocumentContainerKind::AuthoredFigure { .. },
                ..
            }
        );
        typed |= matches!(
            block,
            Block::Container {
                kind: DocumentContainerKind::CrossReference | DocumentContainerKind::Figure,
                identifier: Some(_),
                ..
            }
        );
    });
    if current {
        return super::ParseMode::Collection;
    }
    if tables {
        return super::ParseMode::TableCollection;
    }
    if footnotes {
        return super::ParseMode::FootnoteCollection;
    }
    if figures {
        return super::ParseMode::FigureCollection;
    }
    if !typed {
        crate::validation::document_references(blocks, None, &mut |kind, _, _, _| {
            typed |= kind == crate::validation::ReferenceKind::CrossReference;
        });
    }
    if typed {
        super::ParseMode::NumberedCollection
    } else {
        super::ParseMode::LegacyCollection
    }
}

pub(crate) fn walk(blocks: &[Block], visit: &mut impl FnMut(&Block)) {
    for block in blocks {
        visit(block);
        match block {
            Block::Container {
                kind: DocumentContainerKind::GeneratedChunk | DocumentContainerKind::GeneratedOutput,
                ..
            } => {}
            Block::Container { blocks, .. }
            | Block::BlockQuote { blocks, .. }
            | Block::Callout { blocks, .. }
            | Block::Component { blocks, .. }
            | Block::Tabset { blocks, .. } => walk(blocks, visit),
            Block::List { items, .. } => {
                for item in items {
                    walk(&item.blocks, visit);
                }
            }
            Block::Table { rows, .. } => {
                for row in rows {
                    for cell in &row.cells {
                        walk(&cell.blocks, visit);
                    }
                }
            }
            _ => {}
        }
    }
}

fn cell_kind(id: &str) -> Option<Kind> {
    Kind::of(id).filter(|kind| matches!(kind, Kind::Figure | Kind::Table | Kind::Listing))
}
