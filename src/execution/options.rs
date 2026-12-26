//! Typed effective options; parsing and precedence resolution are separate.

use serde::{Deserialize, Serialize};

use crate::ir::SourceSpan;

/// An effective value and the declaration that supplied it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EffectiveOption<T> {
    /// Validated, normalized value.
    pub value: T,
    /// Winning declaration, with a page-relative UTF-8 range when authored.
    pub origin: OptionOrigin,
}

impl<T> EffectiveOption<T> {
    /// Record a policy default without inventing an authored source range.
    pub fn defaulted(value: T) -> Self {
        Self {
            value,
            origin: OptionOrigin::Default,
        }
    }
}

/// Origin of one effective option, independent of retained raw declarations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum OptionOrigin {
    /// The active QMD policy supplies the value.
    Default,
    /// A document-level execution default supplies the value.
    Document {
        /// Full declaration range in the authored page.
        span: SourceSpan,
    },
    /// An inline fence option supplies the value.
    Inline {
        /// Full declaration range in the authored page.
        span: SourceSpan,
    },
    /// A hashpipe YAML option supplies the value.
    Hashpipe {
        /// Full declaration range in the authored page.
        span: SourceSpan,
    },
    /// A fence identifier supplies an otherwise absent cell label.
    FenceIdentifier {
        /// Identifier range in the authored page.
        span: SourceSpan,
    },
}

/// Presentation of collected output; hiding output never suppresses validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OutputVisibility {
    /// Present supported output with its ordinary MIME semantics.
    Show,
    /// Collect and validate output but omit it from presentation.
    Hide,
    /// Parse adjacent stdout runs as inert Markdown; retain other MIME semantics.
    AsIs,
}

fn shown() -> EffectiveOption<bool> {
    EffectiveOption::defaulted(true)
}

fn default_shown(option: &EffectiveOption<bool>) -> bool {
    option.value && option.origin == OptionOrigin::Default
}

/// Options inherited from document execution defaults.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExecutionDefaults {
    /// Whether an eligible cell is submitted.
    pub eval: EffectiveOption<bool>,
    /// Whether cell source is presented in an authorized collection.
    pub echo: EffectiveOption<bool>,
    /// How collected output is presented.
    pub output: EffectiveOption<OutputVisibility>,
    /// Whether source and output are included in presentation.
    pub include: EffectiveOption<bool>,
    /// Show native warnings or the Jupyter standard error stream.
    #[serde(default = "shown", skip_serializing_if = "default_shown")]
    pub warning: EffectiveOption<bool>,
    /// Show native R messages.
    #[serde(default = "shown", skip_serializing_if = "default_shown")]
    pub message: EffectiveOption<bool>,
    /// Whether a language exception permits later cells to run.
    pub error: EffectiveOption<bool>,
}

impl ExecutionDefaults {
    pub(crate) fn shows_source(&self) -> bool {
        self.include.value && self.echo.value
    }

    pub(crate) fn shows_output(&self) -> bool {
        self.include.value && self.output.value != OutputVisibility::Hide
    }
}

impl Default for ExecutionDefaults {
    fn default() -> Self {
        Self {
            eval: EffectiveOption::defaulted(true),
            echo: EffectiveOption::defaulted(true),
            output: EffectiveOption::defaulted(OutputVisibility::Show),
            include: EffectiveOption::defaulted(true),
            warning: shown(),
            message: shown(),
            error: EffectiveOption::defaulted(false),
        }
    }
}

/// Arrangement of visible output slots, independent of the code listing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OutputLayout {
    /// Equal-width columns.
    Columns(std::num::NonZeroU8),
    /// Divide the results over this many rows.
    Rows(std::num::NonZeroU8),
    /// Relative column widths by row. Negative entries reserve space.
    Weighted(Vec<Vec<i16>>),
}

/// Vertical alignment within a row of outputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OutputVerticalAlignment {
    /// Align top edges.
    Top,
    /// Align centers.
    Center,
    /// Align bottom edges.
    Bottom,
}

/// Display settings for cell results. Plot device sizes are in CSS pixels
/// (96 pixels per inch). Display overrides preserve their CSS units.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutputPresentation {
    /// Placement of generated figure captions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub figure_location: Option<crate::ir::CaptionLocation>,
    /// Placement of generated table captions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table_location: Option<crate::ir::CaptionLocation>,
    /// Plot width.
    pub width: Option<u32>,
    /// Plot height.
    pub height: Option<u32>,
    /// Display width, overriding the plot width.
    pub out_width: Option<String>,
    /// Display height, overriding the plot height.
    pub out_height: Option<String>,
    /// Horizontal figure placement.
    pub alignment: Option<crate::ir::FigureAlignment>,
    /// Horizontal alignment within each layout column.
    pub layout_align: Option<crate::ir::FigureAlignment>,
    /// Vertical alignment within each layout row.
    pub layout_valign: Option<OutputVerticalAlignment>,
    /// Responsive arrangement of results.
    pub layout: Option<OutputLayout>,
    /// Letter each selected figure without requiring an explicit caption list.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub auto_subcaptions: bool,
    /// Literal caption for generated tables.
    pub table_caption: Option<String>,
    /// An empty list requests letters only. None leaves tables independent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table_subcaptions: Option<Vec<String>>,
}

/// Complete effective cell options under `qmd-mvp-v1`.
///
/// Constructing or decoding these records does not validate author input or
/// resolve precedence. The preparer retains every original declaration in the
/// corresponding [`crate::ir::CodeCell`], including overridden declarations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EffectiveCellOptions {
    /// Explicit package ID for native guide execution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    /// Effective inherited options after cell overrides.
    pub execution: ExecutionDefaults,
    /// Presentation only. The cache restores it from the prepared source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub presentation: Option<Box<OutputPresentation>>,
    /// Optional page-local cell anchor.
    pub label: EffectiveOption<Option<String>>,
    /// Optional plain-text alt text for selected figures.
    pub fig_alt: EffectiveOption<Option<String>>,
    /// Optional plain-text caption for the figure group.
    pub fig_cap: EffectiveOption<Option<String>>,
    /// Plain-text subcaptions in final figure order.
    pub fig_subcap: EffectiveOption<Vec<String>>,
}

impl Default for EffectiveCellOptions {
    fn default() -> Self {
        Self {
            package: None,
            presentation: None,
            execution: ExecutionDefaults::default(),
            label: EffectiveOption::defaulted(None),
            fig_alt: EffectiveOption::defaulted(None),
            fig_cap: EffectiveOption::defaulted(None),
            fig_subcap: EffectiveOption::defaulted(Vec::new()),
        }
    }
}
