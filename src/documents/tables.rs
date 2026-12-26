//! Lower Quarto grid and list tables into the shared table representation.

use std::{mem, num::NonZeroUsize};

use panache_parser::grid_layout::grid_column_slice;
use panache_parser::syntax::{
    AstNode, AttributeNode, BlockNode, FencedDiv, GridTable, ListKind, SyntaxKind, TableCaption,
};

use crate::diagnostics::{Diagnostic, DiagnosticCode, Severity};
use crate::ir::{
    Attributes, Block, DocumentContainerKind, Inline, MetadataValue, SourceSpan, SpannedString,
    TableAlignment, TableCell, TableCellLayout, TableLayout, TableRow,
};

use super::{
    AdapterContext, AuthoredFormat, ParseMode, attributes, cross_references, parse_with_metadata,
    span, spans, table_alignment,
};

pub(super) fn has_table_id(attributes: &Attributes) -> bool {
    attributes.identifier.as_ref().is_some_and(|id| {
        cross_references::Kind::of(&id.value) == Some(cross_references::Kind::Table)
    })
}

/// Only direct tables participate. A table inside a cell has its own numbering.
pub(crate) fn subtable(block: &Block) -> Option<(Option<&str>, &Block)> {
    match block {
        Block::Table { .. } => Some((None, block)),
        Block::Container {
            kind: DocumentContainerKind::CrossReference,
            identifier: Some(id),
            blocks,
            ..
        } if cross_references::Kind::of(id) == Some(cross_references::Kind::Table)
            && matches!(blocks.as_slice(), [Block::Table { .. }]) =>
        {
            Some((Some(id), &blocks[0]))
        }
        _ => None,
    }
}

pub(crate) fn split_panel(blocks: &[Block]) -> (&[Block], &[Inline]) {
    match blocks.split_last() {
        Some((Block::Paragraph { inlines, .. }, tables)) => (tables, inlines),
        _ => (blocks, &[]),
    }
}

pub(super) fn is_panel(blocks: &[Block]) -> bool {
    let (tables, _) = split_panel(blocks);
    !tables.is_empty()
        && tables.iter().all(|block| subtable(block).is_some())
        && (tables.len() > 1 || matches!(tables[0], Block::Container { .. }))
}

/// Keep the final paragraph outside the grid so it describes the entire result.
pub(super) fn captioned_table(
    attributes: Attributes,
    mut blocks: Vec<Block>,
    span: SourceSpan,
    diagnostics: &mut Vec<Diagnostic>,
) -> Block {
    let location = super::figures::caption_location(&attributes, "tbl-cap-location", diagnostics);
    if let Some(columns) = super::figures::panel_columns(&attributes, blocks.len() - 1, diagnostics)
        && let Some(caption) = blocks.pop()
    {
        blocks = vec![
            Block::Container {
                kind: DocumentContainerKind::LayoutGrid { columns },
                identifier: None,
                blocks,
                span,
            },
            caption,
        ];
    }
    Block::Container {
        kind: DocumentContainerKind::CaptionedTable { location },
        identifier: attributes.identifier.map(|id| id.value),
        blocks,
        span,
    }
}

pub(super) fn panel(
    attributes: Attributes,
    mut blocks: Vec<Block>,
    span: SourceSpan,
    diagnostics: &mut Vec<Diagnostic>,
) -> Block {
    let columns =
        super::figures::panel_columns(&attributes, split_panel(&blocks).0.len(), diagnostics)
            .unwrap_or(std::num::NonZeroU8::MIN);
    // Caption attributes and line endings can leave only whitespace after
    // removing an ID. Such a panel needs a letter without a text caption.
    for block in &mut blocks {
        let block = match block {
            Block::Container { blocks, .. } => {
                let [table] = blocks.as_mut_slice() else {
                    continue;
                };
                table
            }
            other => other,
        };
        if let Block::Table { caption, .. }
        | Block::Paragraph {
            inlines: caption, ..
        } = block
        {
            while caption.last().is_some_and(super::figures::whitespace) {
                caption.pop();
            }
        }
    }
    Block::Container {
        kind: DocumentContainerKind::TablePanel {
            columns,
            location: super::figures::caption_location(
                &attributes,
                "tbl-cap-location",
                diagnostics,
            ),
        },
        identifier: attributes.identifier.map(|id| id.value),
        blocks,
        span,
    }
}

pub(super) fn document_widths(
    metadata: Option<&MetadataValue>,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Vec<String>> {
    let Some(MetadataValue::Mapping { entries, .. }) = metadata else {
        return None;
    };
    let entry = entries
        .iter()
        .find(|entry| entry.key.value == "tbl-colwidths")?;
    if let MetadataValue::Sequence { items, .. } = &entry.value
        && !items.is_empty()
        && let Some(widths) = items
            .iter()
            .map(|item| match item {
                MetadataValue::Scalar { raw, .. } => weight(raw),
                _ => None,
            })
            .collect()
    {
        return Some(widths);
    }
    diagnostics.push(error(
        "tbl-colwidths must be a nonempty sequence of positive numbers.",
        entry.span,
    ));
    None
}

fn weight(value: &str) -> Option<String> {
    let value = value.trim();
    let number: f64 = value.parse().ok()?;
    (number.is_finite() && number > 0.0).then(|| value.to_owned())
}

pub(super) fn caption_attributes(caption: Option<&TableCaption>) -> Option<Attributes> {
    caption?
        .syntax()
        .children()
        .find_map(AttributeNode::cast)
        .map(attributes)
}

pub(super) fn width_attribute(attributes: &Attributes) -> Option<&SpannedString> {
    attributes
        .key_values
        .iter()
        .find(|pair| pair.key.value == "tbl-colwidths")
        .map(|pair| &pair.value)
}

impl AdapterContext<'_> {
    pub(super) fn table_layout(
        &mut self,
        attributes: Option<&Attributes>,
        columns: usize,
    ) -> TableLayout {
        let column_widths = if let Some(local) = attributes.and_then(width_attribute) {
            let value = local.value.trim();
            let widths = value
                .strip_prefix('[')
                .and_then(|value| value.strip_suffix(']'))
                .and_then(|values| values.split(',').map(weight).collect::<Option<Vec<_>>>());
            match widths {
                Some(widths) if widths.len() == columns => widths,
                _ => {
                    self.diagnostics.push(error(
                        format!("tbl-colwidths must give one positive width for each of the {columns} columns."),
                        local.span,
                    ));
                    Vec::new()
                }
            }
        } else {
            self.table_widths
                .as_ref()
                .filter(|widths| widths.len() == columns)
                .cloned()
                .unwrap_or_default()
        };
        let location = attributes.and_then(|attrs| {
            super::figures::caption_location(attrs, "tbl-cap-location", &mut self.diagnostics)
        });
        TableLayout {
            column_widths,
            location,
        }
    }

    pub(super) fn list_table(&mut self, div: &FencedDiv, attributes: &Attributes) -> Block {
        let range = span(div.syntax().text_range());
        let mut contents = div
            .block_nodes()
            .filter(|block| !matches!(block, BlockNode::Trivia(_)))
            .peekable();
        let caption = if matches!(contents.peek(), Some(BlockNode::Paragraph(_))) {
            match contents.next() {
                Some(BlockNode::Paragraph(paragraph)) => self.inlines(paragraph.inline_nodes()),
                _ => unreachable!("peeked caption"),
            }
        } else {
            Vec::new()
        };
        let Some(BlockNode::List(list)) = contents.next() else {
            return self.invalid_list_table(div);
        };
        if list.kind() != Some(ListKind::Bullet) || contents.next().is_some() {
            return self.invalid_list_table(div);
        }
        let header_rows = super::figures::attribute(attributes, "header-rows")
            .map_or(Some(1), |value| value.parse::<usize>().ok());
        let Some(header_rows) = header_rows else {
            self.diagnostics
                .push(error("header-rows must be a nonnegative integer.", range));
            return self.unsupported_syntax(div.syntax());
        };
        let mut rows = Vec::new();
        for (index, item) in list.items().enumerate() {
            let mut blocks = item
                .block_nodes()
                .filter(|block| !matches!(block, BlockNode::Trivia(_)));
            let Some(BlockNode::List(cells)) = blocks.next() else {
                return self.invalid_list_table(div);
            };
            if cells.kind() != Some(ListKind::Bullet) || blocks.next().is_some() {
                return self.invalid_list_table(div);
            }
            rows.push(TableRow {
                span: span(item.syntax().text_range()),
                header: index < header_rows,
                cells: cells
                    .items()
                    .map(|cell| TableCell {
                        layout: None,
                        blocks: cell
                            .block_nodes()
                            .filter_map(|block| self.block(block))
                            .collect(),
                        span: span(cell.syntax().text_range()),
                    })
                    .collect(),
            });
        }
        let columns = rows.first().map_or(0, |row| row.cells.len());
        if columns == 0 || rows.iter().any(|row| row.cells.len() != columns) {
            self.diagnostics.push(error(
                "Each list-table row must have the same number of cells.",
                range,
            ));
            return self.unsupported_syntax(div.syntax());
        }
        if header_rows > rows.len() {
            self.diagnostics.push(error(
                "header-rows exceeds the number of list-table rows.",
                range,
            ));
        }
        let mut alignments = Vec::new();
        if let Some(aligns) = super::figures::attribute(attributes, "aligns") {
            let parsed: Option<Vec<_>> = aligns
                .split(',')
                .map(|value| {
                    Some(match value.trim() {
                        "d" => TableAlignment::Default,
                        "l" => TableAlignment::Left,
                        "c" => TableAlignment::Center,
                        "r" => TableAlignment::Right,
                        _ => return None,
                    })
                })
                .collect();
            if let Some(parsed) = parsed.filter(|parsed| parsed.len() == columns) {
                alignments = parsed;
            } else {
                self.diagnostics.push(error(
                    "aligns must give one of d, l, c, or r for each column.",
                    range,
                ));
            }
        }
        let layout = self.table_layout(Some(attributes), columns);
        table(
            caption,
            alignments,
            rows,
            layout,
            attributes.identifier.as_ref().map(|id| id.value.as_str()),
            range,
        )
    }

    fn invalid_list_table(&mut self, div: &FencedDiv) -> Block {
        self.diagnostics.push(error(
            "A list table needs a bullet list of rows, each containing a bullet list of cells, and may start with a caption paragraph.",
            span(div.syntax().text_range()),
        ));
        self.unsupported_syntax(div.syntax())
    }

    pub(super) fn grid_table(&mut self, grid: &GridTable) -> Block {
        let range = span(grid.syntax().text_range());
        let lines: Vec<_> = grid
            .syntax()
            .children()
            .filter(|child| child.kind() != SyntaxKind::TABLE_CAPTION)
            .flat_map(grid_lines)
            .collect();
        let text: Vec<_> = lines.iter().map(|line| line.text.as_str()).collect();
        let Some(geometry) = panache_parser::analyze_grid(&text) else {
            return self.unsupported_syntax(grid.syntax());
        };
        let columns = geometry.cols_pos.len() - 1;
        if geometry
            .cells
            .iter()
            .map(|cell| cell.row_span * cell.col_span)
            .sum::<usize>()
            != columns * (geometry.row_seps.len() - 1)
        {
            self.diagnostics
                .push(error("Grid table borders must enclose every cell.", range));
            return self.unsupported_syntax(grid.syntax());
        }
        let caption_node = grid.caption();
        let attributes = caption_attributes(caption_node.as_ref()).unwrap_or_default();
        let caption = caption_node
            .map(|caption| {
                self.inlines(caption.inline_nodes().filter(|node| {
                    !matches!(
                        node.syntax_kind(),
                        SyntaxKind::ATTRIBUTE | SyntaxKind::TABLE_CAPTION_PREFIX
                    )
                }))
            })
            .unwrap_or_default();
        let layout = self.table_layout(Some(&attributes), columns);
        let mut rows: Vec<_> = geometry
            .row_seps
            .windows(2)
            .map(|bounds| {
                let band = &lines[bounds[0] + 1..bounds[1]];
                TableRow {
                    header: band.iter().any(|line| line.header),
                    span: SourceSpan {
                        start: lines[bounds[0]].start,
                        end: lines[bounds[1]].start + lines[bounds[1]].text.len(),
                    },
                    cells: Vec::new(),
                }
            })
            .collect();
        for cell in &geometry.cells {
            let row = &mut rows[cell.start_row];
            let top = geometry.row_seps[cell.start_row] + 1;
            let bottom = geometry.row_seps[cell.start_row + cell.row_span];
            let left = geometry.cols_pos[cell.start_col] + 1;
            let right = geometry.cols_pos[cell.start_col + cell.col_span];
            let (blocks, span) =
                self.grid_cell(&cell.content, &lines[top..bottom], left, right, row.span);
            row.cells.push(TableCell {
                layout: Some(TableCellLayout {
                    column: cell.start_col,
                    row_span: NonZeroUsize::new(cell.row_span).expect("positive grid rowspan"),
                    column_span: NonZeroUsize::new(cell.col_span).expect("positive grid colspan"),
                }),
                blocks,
                span,
            });
        }
        table(
            caption,
            grid.alignments().into_iter().map(table_alignment).collect(),
            rows,
            layout,
            attributes.identifier.as_ref().map(|id| id.value.as_str()),
            range,
        )
    }

    fn grid_cell(
        &mut self,
        content: &str,
        lines: &[GridLine],
        left: usize,
        right: usize,
        fallback: SourceSpan,
    ) -> (Vec<Block>, SourceSpan) {
        if content.is_empty() {
            return (Vec::new(), fallback);
        }
        let lines: Vec<_> = lines
            .iter()
            .map(|line| {
                let raw = grid_column_slice(&line.text, left, right);
                let start = line.start
                    + grid_column_slice(&line.text, 0, left).len()
                    + usize::from(raw.starts_with(' '));
                (raw.strip_prefix(' ').unwrap_or(raw).trim_end(), start)
            })
            .collect();
        let first = lines
            .iter()
            .position(|(text, _)| !text.is_empty())
            .unwrap_or(0);
        let last = lines
            .iter()
            .rposition(|(text, _)| !text.is_empty())
            .unwrap_or(first);
        let mut offsets = Vec::with_capacity(content.len() + 1);
        for (text, start) in &lines[first..=last] {
            offsets.extend(*start..=*start + text.len());
        }
        debug_assert_eq!(offsets.len(), content.len() + 1);
        let target = |value: &str, mut range: SourceSpan| {
            spans::remap(&mut range, &offsets);
            (self.resource_target)(value, range)
        };
        let parsed = parse_with_metadata(
            content,
            AuthoredFormat::Qmd,
            ParseMode::TableCell,
            &target,
            self.metadata,
        );
        let mut blocks = parsed.document.blocks;
        for block in &mut blocks {
            spans::remap_block(block, &offsets);
        }
        self.diagnostics
            .extend(parsed.diagnostics.into_iter().map(|mut diagnostic| {
                if let Some(span) = &mut diagnostic.span {
                    spans::remap(span, &offsets);
                }
                for span in &mut diagnostic.related_spans {
                    spans::remap(span, &offsets);
                }
                diagnostic
            }));
        let range = SourceSpan {
            start: offsets[0],
            end: offsets[content.len()],
        };
        (blocks, range)
    }
}

fn table(
    caption: Vec<Inline>,
    alignments: Vec<TableAlignment>,
    rows: Vec<TableRow>,
    layout: TableLayout,
    identifier: Option<&str>,
    span: SourceSpan,
) -> Block {
    let block = Block::Table {
        caption,
        alignments,
        rows,
        layout: Some(layout),
        span,
    };
    if let Some(id) = identifier
        .filter(|id| cross_references::Kind::of(id) == Some(cross_references::Kind::Table))
    {
        cross_references::wrap(
            DocumentContainerKind::CrossReference,
            id.into(),
            vec![block],
            span,
        )
    } else {
        block
    }
}

struct GridLine {
    text: String,
    start: usize,
    header: bool,
}

fn grid_lines(node: panache_parser::syntax::SyntaxNode) -> Vec<GridLine> {
    let mut lines = Vec::new();
    let mut text = String::new();
    let mut start = 0;
    let header = node.kind() == SyntaxKind::TABLE_HEADER;
    for token in node
        .descendants_with_tokens()
        .filter_map(|child| child.into_token())
    {
        if token.kind() == SyntaxKind::LINE_PREFIX {
            continue;
        }
        let mut offset = usize::from(token.text_range().start());
        for part in token.text().split_inclusive('\n') {
            if text.is_empty() {
                start = offset;
            }
            offset += part.len();
            if let Some(part) = part.strip_suffix('\n') {
                text.push_str(part.trim_end_matches('\r'));
                lines.push(GridLine {
                    text: mem::take(&mut text),
                    start,
                    header,
                });
            } else {
                text.push_str(part);
            }
        }
    }
    if !text.is_empty() {
        lines.push(GridLine {
            text,
            start,
            header,
        });
    }
    lines
}

fn error(message: impl Into<String>, span: SourceSpan) -> Diagnostic {
    let mut diagnostic = Diagnostic::new(
        DiagnosticCode::UnsupportedAuthoredSyntax,
        Severity::Error,
        message,
    );
    diagnostic.span = Some(span);
    diagnostic
}
