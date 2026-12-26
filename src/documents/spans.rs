//! Remap Markdown parsed from a projection of the source back to its original bytes.

use crate::ir::{Attributes, Block, Inline, SourceSpan};

pub(crate) fn remap(span: &mut SourceSpan, offsets: &[usize]) {
    span.start = offsets[span.start];
    span.end = offsets[span.end];
}

fn remap_attributes(attributes: &mut Attributes, offsets: &[usize]) {
    if let Some(identifier) = &mut attributes.identifier {
        remap(&mut identifier.span, offsets);
    }
    for class in &mut attributes.classes {
        remap(&mut class.span, offsets);
    }
    for pair in &mut attributes.key_values {
        remap(&mut pair.key.span, offsets);
        remap(&mut pair.value.span, offsets);
    }
}

fn remap_inlines(inlines: &mut [Inline], offsets: &[usize]) {
    for inline in inlines {
        match inline {
            Inline::Emphasis { inlines, span }
            | Inline::Strong { inlines, span }
            | Inline::Styled { inlines, span, .. }
            | Inline::Citation { inlines, span, .. }
            | Inline::Strikeout { inlines, span } => {
                remap(span, offsets);
                remap_inlines(inlines, offsets);
            }
            Inline::Link {
                inlines,
                attributes,
                span,
                ..
            } => {
                remap(span, offsets);
                remap_attributes(attributes, offsets);
                remap_inlines(inlines, offsets);
            }
            Inline::Image {
                alt,
                attributes,
                span,
                ..
            } => {
                remap(span, offsets);
                remap_attributes(attributes, offsets);
                remap_inlines(alt, offsets);
            }
            Inline::SemanticReference {
                span, target_span, ..
            } => {
                remap(span, offsets);
                remap(target_span, offsets);
            }
            Inline::Text { span, .. }
            | Inline::Space { span }
            | Inline::SoftBreak { span }
            | Inline::HardBreak { span }
            | Inline::NonbreakingSpace { span }
            | Inline::Computed { span, .. }
            | Inline::Code { span, .. }
            | Inline::AutoLink { span, .. }
            | Inline::Math { span, .. }
            | Inline::Unsupported { span, .. }
            | Inline::CrossReference { span, .. } => remap(span, offsets),
        }
    }
}

pub(crate) fn remap_block(block: &mut Block, offsets: &[usize]) {
    match block {
        Block::Embed { span, .. } => remap(span, offsets),
        Block::Paragraph { inlines, span } => {
            remap(span, offsets);
            remap_inlines(inlines, offsets);
        }
        Block::Heading {
            attributes,
            inlines,
            span,
            ..
        } => {
            remap(span, offsets);
            remap_attributes(attributes, offsets);
            remap_inlines(inlines, offsets);
        }
        Block::List { items, span, .. } => {
            remap(span, offsets);
            for item in items {
                remap(&mut item.span, offsets);
                for block in &mut item.blocks {
                    remap_block(block, offsets);
                }
            }
        }
        Block::Callout {
            attributes,
            blocks,
            span,
            ..
        }
        | Block::Component {
            attributes,
            blocks,
            span,
        }
        | Block::Tabset {
            attributes,
            blocks,
            span,
        } => {
            remap(span, offsets);
            remap_attributes(attributes, offsets);
            for block in blocks {
                remap_block(block, offsets);
            }
        }
        Block::BlockQuote { blocks, span } | Block::Container { blocks, span, .. } => {
            remap(span, offsets);
            for block in blocks {
                remap_block(block, offsets);
            }
        }
        Block::CodeBlock {
            source_segments,
            span,
            ..
        } => {
            remap(span, offsets);
            for segment in source_segments {
                remap(&mut segment.span, offsets);
            }
        }
        Block::Table {
            caption,
            rows,
            span,
            ..
        } => {
            remap(span, offsets);
            remap_inlines(caption, offsets);
            for row in rows {
                remap(&mut row.span, offsets);
                for cell in &mut row.cells {
                    remap(&mut cell.span, offsets);
                    for block in &mut cell.blocks {
                        remap_block(block, offsets);
                    }
                }
            }
        }
        Block::ThematicBreak { span }
        | Block::DisplayMath { span, .. }
        | Block::Unsupported { span, .. } => remap(span, offsets),
        Block::ApiDocumentation { .. } | Block::CodeCell(_) => {
            unreachable!("static Markdown projections cannot create executable cells")
        }
    }
}
