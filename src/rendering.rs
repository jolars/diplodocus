//! Rendering of validated site models into static output.

pub(crate) mod anchors;
mod annotations;
mod callout;
pub(crate) mod cpp;
mod embeds;
mod footer;
mod fragment_images;
mod fragments;
mod highlighting;
mod home;
mod html;
mod images;
pub(crate) mod julia;
mod katex_assets;
mod markdown;
mod math;
pub(crate) mod members;
mod navigation;
mod outputs;
mod package_metadata;
mod publish;
pub(crate) mod python;
pub(crate) mod r_topics;
pub(crate) mod rust;
mod search_index;
mod signatures;
mod sitemap;
mod social;
mod tab_icons;
pub use fragments::{
    FragmentDocument, FragmentIndex, FragmentInventory, FragmentInventoryDocument,
    fragment_inventory,
};
pub(crate) use html::{
    PreviewAdditionInputs, PreviewPage, render_preview_addition, render_preview_page,
    render_reported, render_with_image_cache,
};
pub use html::{render_fragments, render_site};
pub(crate) use images::ImageCache;
pub(crate) use publish::is_generated_site;
pub use publish::{RenderedFile, RenderedSite};

pub(crate) const NOT_FOUND_PATH: &str = "404.html";

use crate::configuration::ExecutionMode;
use crate::execution::{
    CellExecutionResult, EffectiveCellOptions, ExecutionFailure, ExecutionOutput, ExecutionPage,
    PreparedCell, validate_figure_options,
};
use crate::ir::{Block, Inline, SourceSegment};

/// The optional name is a paragraph so links and math follow the same
/// rendering path as the body in both output formats.
fn theorem_parts(
    named: bool,
    blocks: &[Block],
) -> Result<(&[Inline], &[Block]), crate::site::SiteError> {
    if !named {
        return Ok((&[], blocks));
    }
    let Some((Block::Paragraph { inlines, .. }, body)) = blocks.split_first() else {
        return Err(crate::site::SiteError::Evidence);
    };
    Ok((inlines, body))
}

pub(crate) fn signature_title(
    name: &str,
    signature: &crate::ir::Signature,
    ecosystem: &str,
) -> String {
    signatures::signature(name, signature, ecosystem)
}

/// Render literal output as escaped, preformatted HTML without Markdown parsing.
///
/// Use this for `PlainText` representations, stderr, and normalized error text.
/// Keep the IR's original bytes and escape only at this final HTML boundary.
pub fn render_preformatted_text(text: &str) -> String {
    let mut html = String::from("<pre tabindex=\"0\"><code>");
    for ch in text.chars() {
        match ch {
            '&' => html.push_str("&amp;"),
            '<' => html.push_str("&lt;"),
            '>' => html.push_str("&gt;"),
            '"' => html.push_str("&quot;"),
            '\'' => html.push_str("&#39;"),
            _ => html.push(ch),
        }
    }
    html.push_str("</code></pre>");
    html
}

/// A borrowed presentation view that preserves the complete execution evidence.
///
/// This view applies visibility only. Text still requires escaping, and output
/// representations still require the active MIME, HTML, and asset validators.
/// Creating a view never grants rendering trust to decoded execution records.
#[derive(Debug, PartialEq, Eq)]
pub struct CellPresentation<'a> {
    /// Visible code segments; concatenate their text in order and escape it.
    pub source: Option<&'a [SourceSegment]>,
    /// Visible final outputs in slot order, including allowed errors.
    pub outputs: Vec<&'a ExecutionOutput>,
}

/// Present a prepared cell when no execution result exists.
///
/// Use the collection's mode, independently of page veto or cell eligibility.
/// In `never` collections, source remains visible even with `echo: false` or
/// `include: false`. In authorized collections, those options also apply to
/// cells skipped by evaluation, language matching, or a page veto. Unexecuted
/// cells have no output and require no runtime figure-count validation.
pub fn present_prepared_cell(mode: ExecutionMode, cell: &PreparedCell) -> CellPresentation<'_> {
    presentation(mode, &cell.cell.source_segments, &cell.options, &[])
}

/// Validate figure counts and apply visibility to a cell's completed result.
///
/// Call only after the entire page has finished and all display updates and
/// clearing have been applied. Hidden source and outputs remain in the original
/// record for validation and provenance. `output: asis` displays the converted
/// output unchanged; parsing stdout fragments belongs to output conversion.
/// This function does not replace output safety or record validation.
///
/// # Errors
///
/// Returns an output-validation failure for mismatched subcaptions, including
/// when `include: false` or `output: false` would hide the figures.
pub fn present_cell<'a>(
    page: &ExecutionPage,
    cell: &'a CellExecutionResult,
) -> Result<CellPresentation<'a>, ExecutionFailure> {
    validate_figure_options(page, std::slice::from_ref(cell))?;
    Ok(presentation(
        page.mode,
        &cell.source_segments,
        &cell.options,
        &cell.outputs,
    ))
}

fn presentation<'a>(
    mode: ExecutionMode,
    source: &'a [SourceSegment],
    options: &EffectiveCellOptions,
    outputs: &'a [ExecutionOutput],
) -> CellPresentation<'a> {
    if mode == ExecutionMode::Never {
        return CellPresentation {
            source: Some(source),
            outputs: Vec::new(),
        };
    }
    let execution = &options.execution;
    CellPresentation {
        source: execution.shows_source().then_some(source),
        outputs: if execution.shows_output() {
            outputs
                .iter()
                .filter(|output| {
                    execution.warning.value
                        || !matches!(
                            output.output.kind,
                            crate::ir::CellOutputKind::Stream {
                                stream: crate::ir::StreamName::Stderr
                            }
                        )
                })
                .collect()
        } else {
            Vec::new()
        },
    }
}

/// Inline expressions only contribute literal text. Never interpret kernel
/// output as markup, even if a rich alternative is available.
fn computed(
    page: &crate::site::PageModel<'_>,
    span: crate::ir::SourceSpan,
) -> Result<Option<String>, crate::site::SiteError> {
    use crate::execution::{CellOutcome, ValidatedRepresentationRef};
    let Some(executed) = page.executed else {
        return Ok(None);
    };
    let cell = executed
        .record()
        .cell_at(span)
        .ok_or(crate::site::SiteError::Evidence)?;
    if matches!(cell.outcome, CellOutcome::Skipped { .. }) {
        return Ok(None);
    }
    let view = present_cell(&executed.record().page, cell)
        .map_err(|_| crate::site::SiteError::Evidence)?;
    let mut value = String::new();
    for output in view.outputs {
        if let crate::ir::CellOutputKind::Error { name, message, .. } = &output.output.kind {
            value.push_str(&format!("{name}: {message}"));
        } else if let Some(ValidatedRepresentationRef::Text(text)) =
            executed.representation(cell.ordinal, output.slot, 0)
        {
            value.push_str(text);
        }
    }
    Ok(Some(
        value
            .trim_end_matches(['\r', '\n'])
            .lines()
            .collect::<Vec<_>>()
            .join(" "),
    ))
}
