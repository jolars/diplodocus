//! Lower Quarto figures into blocks with separately addressable captions.

use std::num::NonZeroU8;

use crate::ir::{Attributes, Block, DocumentContainerKind, FigureAlignment, Inline, SourceSpan};

pub(crate) fn attribute<'a>(attributes: &'a Attributes, key: &str) -> Option<&'a str> {
    attributes
        .key_values
        .iter()
        .find(|pair| pair.key.value == key)
        .map(|pair| pair.value.value.as_str())
}

fn alignment(attributes: &Attributes) -> FigureAlignment {
    match attribute(attributes, "fig-align") {
        Some("left") => FigureAlignment::Left,
        Some("right") => FigureAlignment::Right,
        _ => FigureAlignment::Center,
    }
}

fn whitespace(inline: &Inline) -> bool {
    matches!(
        inline,
        Inline::Space { .. } | Inline::SoftBreak { .. } | Inline::HardBreak { .. }
    ) || matches!(inline, Inline::Text { value, .. } if value.trim().is_empty())
}

pub(super) fn standalone_image(inlines: &[Inline]) -> bool {
    let mut content = inlines.iter().filter(|inline| !whitespace(inline));
    let image = match content.next() {
        Some(Inline::Image { .. }) => true,
        Some(Inline::Link { inlines, .. }) => matches!(inlines.as_slice(), [Inline::Image { .. }]),
        _ => false,
    };
    image && content.next().is_none()
}

pub(super) fn image(mut inlines: Vec<Inline>, span: SourceSpan) -> Block {
    inlines.retain(|inline| !whitespace(inline));
    let image = match &mut inlines[0] {
        Inline::Link { inlines, .. } => &mut inlines[0],
        image => image,
    };
    let Inline::Image {
        alt, attributes, ..
    } = image
    else {
        unreachable!("standalone image")
    };
    let identifier = attributes.identifier.take().map(|id| id.value);
    let alignment = alignment(attributes);
    let caption = std::mem::take(alt);
    let description = attribute(attributes, "fig-alt")
        .map_or_else(|| super::inline_text(&caption), str::to_owned);
    if !description.is_empty() {
        alt.push(Inline::Text {
            value: description,
            span,
        });
    }
    let has_caption = !caption.is_empty();
    let mut blocks = vec![Block::Paragraph { inlines, span }];
    if has_caption {
        blocks.push(Block::Paragraph {
            inlines: caption,
            span,
        });
    }
    Block::Container {
        kind: DocumentContainerKind::AuthoredFigure {
            columns: None,
            alignment,
            caption: has_caption,
        },
        identifier,
        blocks,
        span,
    }
}

fn columns(attributes: &Attributes) -> Option<NonZeroU8> {
    attribute(attributes, "layout-ncol")?.parse().ok()
}

fn rows(attributes: &Attributes) -> Option<NonZeroU8> {
    attribute(attributes, "layout-nrow")?.parse().ok()
}

fn has_figure_id(attributes: &Attributes) -> bool {
    attributes.identifier.as_ref().is_some_and(|id| {
        super::cross_references::Kind::of(&id.value) == Some(super::cross_references::Kind::Figure)
    })
}

pub(super) fn is_panel(attributes: &Attributes) -> bool {
    has_figure_id(attributes) || columns(attributes).is_some() || rows(attributes).is_some()
}

pub(super) fn panel(attributes: Attributes, blocks: Vec<Block>, span: SourceSpan) -> Block {
    let caption = has_figure_id(&attributes)
        && blocks.len() > 1
        && matches!(blocks.last(), Some(Block::Paragraph { .. }));
    let body_count = blocks.len() - usize::from(caption);
    let columns = columns(&attributes).or_else(|| {
        let count = body_count
            .div_ceil(usize::from(rows(&attributes)?.get()))
            .min(u8::MAX.into());
        NonZeroU8::new(count as u8)
    });
    let alignment = alignment(&attributes);
    Block::Container {
        kind: DocumentContainerKind::AuthoredFigure {
            columns,
            alignment,
            caption,
        },
        identifier: attributes.identifier.map(|id| id.value),
        blocks,
        span,
    }
}

/// A numeric CSS length with a known unit. Authored values never become
/// arbitrary style declarations.
pub(crate) fn dimension(value: &str) -> Option<String> {
    let value = value.trim();
    let (number, unit) = value.split_at(
        value
            .find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(value.len()),
    );
    let parsed = number.parse::<f64>().ok()?;
    if !parsed.is_finite() || parsed <= 0.0 {
        return None;
    }
    match unit {
        "" => Some(format!("{number}px")),
        "px" | "%" | "em" | "rem" | "in" | "cm" | "mm" | "pt" => Some(value.into()),
        _ => None,
    }
}
