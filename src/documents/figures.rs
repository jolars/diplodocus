//! Lower Quarto figures into blocks with separately addressable captions.

use std::num::NonZeroU8;

use crate::diagnostics::{Diagnostic, DiagnosticCode, Severity};
use crate::ir::{Attributes, Block, DocumentContainerKind, FigureAlignment, Inline, SourceSpan};

pub(crate) fn attribute<'a>(attributes: &'a Attributes, key: &str) -> Option<&'a str> {
    attributes
        .key_values
        .iter()
        .find(|pair| pair.key.value == key)
        .map(|pair| pair.value.value.as_str())
}

pub(super) fn caption_location(
    attributes: &Attributes,
    key: &str,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<crate::ir::CaptionLocation> {
    let pair = [key, "cap-location"]
        .into_iter()
        .find_map(|key| attributes.key_values.iter().find(|kv| kv.key.value == key))?;
    let location = crate::ir::CaptionLocation::parse(&pair.value.value);
    if location.is_none() {
        let mut diagnostic = Diagnostic::new(
            DiagnosticCode::InvalidPageLayout,
            Severity::Error,
            format!("{} must be top, bottom, or margin.", pair.key.value),
        );
        diagnostic.span = Some(pair.value.span);
        diagnostics.push(diagnostic);
    }
    location
}

fn alignment(value: Option<&str>) -> FigureAlignment {
    match value {
        Some("left") => FigureAlignment::Left,
        Some("right") => FigureAlignment::Right,
        _ => FigureAlignment::Center,
    }
}

pub(super) fn whitespace(inline: &Inline) -> bool {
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

pub(super) fn image(
    mut inlines: Vec<Inline>,
    span: SourceSpan,
    diagnostics: &mut Vec<Diagnostic>,
) -> Block {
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
    let alignment = alignment(attribute(attributes, "fig-align"));
    let location = caption_location(attributes, "fig-cap-location", diagnostics);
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
            location,
            alignment,
            caption: has_caption,
        },
        identifier,
        blocks,
        span,
    }
}

pub(super) fn diagram(code: &super::CodeBlock, diagnostics: &mut Vec<Diagnostic>) -> Option<Block> {
    use super::{AstNode, PanacheOptionResolution, source_segments, span};
    use crate::ir::{CodePresentation, DiagramOptions};

    let language = code.language()?;
    let description = match language.as_str() {
        "mermaid" => "Mermaid diagram",
        "dot" | "graphviz" => "Graphviz diagram",
        _ => return None,
    };
    let cell = code.executable_cell();
    let options = cell
        .as_ref()
        .map(|cell| cell.resolved_options())
        .unwrap_or_default();
    // These fences bypass execution preparation. Report unsupported and
    // ambiguous options here instead of silently dropping them from the figure.
    let range = span(code.syntax().text_range());
    let mut report = |code, message: String, at| {
        let mut diagnostic = Diagnostic::new(code, Severity::Error, message);
        diagnostic.span = Some(at);
        diagnostics.push(diagnostic);
    };
    let mut label = None;
    let mut caption = None;
    let mut alt = None;
    let mut align = None;
    let mut location = None;
    let mut shared_location = None;
    let mut echo = false;
    for item in &options {
        let key = item.key();
        let PanacheOptionResolution::Resolved(value) = item.resolution() else {
            report(
                DiagnosticCode::InvalidCellOption,
                format!("Ambiguous diagram option `{key}`."),
                range,
            );
            continue;
        };
        let at = span(value.declaration_range());
        match (key, value.cooked_value()) {
            (key @ ("fig-cap-location" | "cap-location"), Some(text))
                if crate::ir::CaptionLocation::parse(text).is_some() =>
            {
                let target = if key == "cap-location" {
                    &mut shared_location
                } else {
                    &mut location
                };
                *target = crate::ir::CaptionLocation::parse(text);
            }
            ("fig-alt", Some(text)) => alt = Some(text),
            ("fig-cap", Some(text)) => caption = (!text.is_empty()).then_some((text, at)),
            ("fig-align", Some(side @ ("left" | "center" | "right"))) => align = Some(side),
            ("label", Some(id)) if super::preparation::valid_label(id) => label = Some(id),
            ("echo", Some(flag @ ("true" | "false"))) if !value.is_quoted() => {
                echo = flag == "true"
            }
            (
                "fig-alt" | "fig-cap" | "fig-align" | "label" | "echo" | "fig-cap-location"
                | "cap-location",
                _,
            ) => report(
                DiagnosticCode::InvalidCellOption,
                format!("Invalid value for diagram option `{key}`."),
                at,
            ),
            _ => report(
                DiagnosticCode::UnsupportedCellOption,
                format!("Unsupported diagram option `{key}`."),
                at,
            ),
        }
    }
    let id = cell.as_ref().and_then(|cell| cell.identifier());
    if let Some((id, at)) = &id
        && (!super::preparation::valid_label(id) || label.is_some_and(|label| label != id))
    {
        report(
            DiagnosticCode::InvalidCellOption,
            "A diagram fence must have a valid identifier that agrees with its label.".into(),
            span(*at),
        );
    }
    let identifier = label
        .map(str::to_owned)
        .or_else(|| id.map(|(value, _)| value));
    let diagram = DiagramOptions {
        alt: alt
            .or_else(|| caption.map(|(text, _)| text))
            .unwrap_or(description)
            .to_owned(),
        echo,
    };
    let mut blocks = vec![Block::CodeBlock {
        presentation: Some(Box::new(CodePresentation {
            diagram: Some(diagram),
            ..Default::default()
        })),
        language: Some(language),
        source: code.code_source(),
        source_segments: source_segments(code.code_source_segments()),
        span: range,
    }];
    if let Some((text, at)) = caption {
        blocks.push(Block::Paragraph {
            inlines: vec![Inline::Text {
                value: text.to_owned(),
                span: at,
            }],
            span: at,
        });
    }
    Some(Block::Container {
        kind: DocumentContainerKind::AuthoredFigure {
            columns: None,
            location: location.or(shared_location),
            alignment: alignment(align),
            caption: caption.is_some(),
        },
        identifier,
        blocks,
        span: range,
    })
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
    has_figure_id(attributes)
        || attributes
            .key_values
            .iter()
            .any(|pair| matches!(pair.key.value.as_str(), "layout-ncol" | "layout-nrow"))
}

pub(super) fn panel(
    attributes: Attributes,
    blocks: Vec<Block>,
    span: SourceSpan,
    diagnostics: &mut Vec<Diagnostic>,
) -> Block {
    let caption = has_figure_id(&attributes)
        && blocks.len() > 1
        && matches!(blocks.last(), Some(Block::Paragraph { .. }));
    let body_count = blocks.len() - usize::from(caption);
    let columns = panel_columns(&attributes, body_count, diagnostics);
    if let Some(columns) = columns
        && !has_figure_id(&attributes)
        && !blocks.iter().all(|block| {
            matches!(
                block,
                Block::Container {
                    kind: DocumentContainerKind::AuthoredFigure { .. },
                    ..
                }
            )
        })
    {
        return Block::Container {
            kind: DocumentContainerKind::LayoutGrid { columns },
            identifier: attributes.identifier.map(|id| id.value),
            blocks,
            span,
        };
    }
    let alignment = alignment(attribute(&attributes, "fig-align"));
    Block::Container {
        kind: DocumentContainerKind::AuthoredFigure {
            columns,
            location: caption_location(&attributes, "fig-cap-location", diagnostics),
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

pub(super) fn panel_columns(
    attributes: &Attributes,
    body_count: usize,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<NonZeroU8> {
    let mut dimensions = attributes
        .key_values
        .iter()
        .filter(|pair| matches!(pair.key.value.as_str(), "layout-ncol" | "layout-nrow"));
    if let Some(first) = dimensions.next()
        && (dimensions.next().is_some() || first.value.value.parse::<NonZeroU8>().is_err())
    {
        let mut diagnostic = Diagnostic::new(
            DiagnosticCode::InvalidPageLayout,
            Severity::Error,
            "Specify either layout-ncol or layout-nrow once, with an integer from 1 to 255.",
        );
        diagnostic.span = Some(first.key.span);
        diagnostics.push(diagnostic);
    }
    columns(attributes).or_else(|| {
        let count = body_count
            .div_ceil(usize::from(rows(attributes)?.get()))
            .min(u8::MAX.into());
        NonZeroU8::new(count as u8)
    })
}
