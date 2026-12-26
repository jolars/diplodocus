//! Portable intermediate representation for extracted documentation.
//!
//! [`Workspace`] is the schema-versioned snapshot envelope. Map keys are the
//! authoritative entity IDs, with targets and items scoped to their package.
//! Maps and sets have deterministic order; vectors retain declaration, syntax,
//! or output-event order. [`SourcedDocument`] adds source context to the existing
//! [`Document`] tree, and signatures retain evidence independent of item prose.
//!
//! Paths name declared repositories and normalized relative locations, never
//! local checkout roots. Identity helpers assign canonical keys without extraction.
//! This model does not resolve source declarations, gather evidence,
//! or execute cells. Decoding output representations also grants no rendering
//! trust; serialized HTML remains an [`UnvalidatedHtml`] candidate.

use serde::{Deserialize, Serialize};

mod cpp;
mod identity;
mod languages;
mod outputs;
mod package_metadata;
mod provenance;
mod signatures;
mod workspace;

pub use cpp::*;
pub use identity::*;
pub use languages::*;
pub use outputs::*;
pub use package_metadata::*;
pub use provenance::*;
pub use signatures::*;
pub use workspace::*;

/// A zero-based, half-open byte range in one source file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceSpan {
    /// First byte included in the range.
    pub start: usize,
    /// First byte after the range.
    pub end: usize,
}

/// A string value and the source bytes that declared it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpannedString {
    /// Cooked semantic value.
    pub value: String,
    /// Source range of the value.
    pub span: SourceSpan,
}

/// Source-ordered attributes attached to a document construct.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attributes {
    /// Optional identifier.
    pub identifier: Option<SpannedString>,
    /// Classes in source order.
    pub classes: Vec<SpannedString>,
    /// Key-value attributes in source order.
    pub key_values: Vec<AttributeKeyValue>,
}

/// One key-value attribute.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttributeKeyValue {
    /// Attribute key.
    pub key: SpannedString,
    /// Attribute value.
    pub value: SpannedString,
}

/// Generic YAML value retained from document metadata or cell options.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum MetadataValue {
    /// An absent YAML value.
    Null {
        /// Source range of the empty value slot.
        span: SourceSpan,
    },
    /// A cooked scalar together with its raw spelling.
    Scalar {
        /// Raw scalar source.
        raw: String,
        /// Cooked scalar value.
        value: String,
        /// Source range of the scalar.
        span: SourceSpan,
    },
    /// A source-ordered mapping.
    Mapping {
        /// Mapping entries in source order, including duplicate keys.
        entries: Vec<MetadataEntry>,
        /// Source range of the mapping.
        span: SourceSpan,
    },
    /// A source-ordered sequence.
    Sequence {
        /// Sequence values in source order.
        items: Vec<MetadataValue>,
        /// Source range of the sequence.
        span: SourceSpan,
    },
    /// YAML syntax the portable model cannot interpret safely.
    Unsupported {
        /// Original source bytes.
        raw: String,
        /// Source range of the value.
        span: SourceSpan,
    },
}

/// One source-ordered metadata mapping entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MetadataEntry {
    /// Cooked key and its range.
    pub key: SpannedString,
    /// Entry value.
    pub value: MetadataValue,
    /// Full declaration range.
    pub span: SourceSpan,
}

/// A parsed authored document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Document {
    /// Full document range.
    pub span: SourceSpan,
    /// Optional authored-page YAML front matter.
    pub frontmatter: Option<MetadataValue>,
    /// Renderable blocks in source order.
    pub blocks: Vec<Block>,
}

/// Presentation of a standalone Quarto shortcode.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum EmbedKind {
    /// Embed an approved video player or a video file.
    Video {
        /// Title and Markdown link text.
        title: String,
        /// Accessible player name.
        label: String,
        /// Optional display width in pixels.
        width: Option<u32>,
        /// Optional display height in pixels.
        height: Option<u32>,
        /// Responsive width and height proportions.
        aspect: (u32, u32),
        /// Start time in seconds.
        start: Option<u32>,
    },
    /// Selected cells from a local QMD page or notebook.
    Cell {
        /// Whether to include source, defaulting to source when no outputs exist.
        echo: Option<bool>,
        /// Whether to show saved outputs.
        output: bool,
    },
}

/// A block in an authored document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Block {
    /// A standalone Quarto video or selected notebook content.
    Embed {
        /// Resource path or URL including any cell selector.
        target: String,
        /// Display settings for this occurrence.
        kind: Box<EmbedKind>,
        /// Authored shortcode range.
        span: SourceSpan,
    },
    /// API documentation embedded by a static authored assembly directive.
    ApiDocumentation {
        /// Canonical item whose signatures and documentation are presented.
        item: ItemReference,
        /// Exact item and member documents selected by the authored directive.
        selection: Vec<ItemReference>,
        /// Page-local anchor used by the generated index.
        identifier: String,
        /// Authored directive range, independent of the item's source ranges.
        span: SourceSpan,
    },
    /// An explicitly declared browser component with ordinary Markdown fallback.
    Component {
        /// Component name, optional instance props, and optional local anchor.
        attributes: Attributes,
        /// Content retained when scripting is unavailable.
        blocks: Vec<Block>,
        /// Range in the enclosing document.
        span: SourceSpan,
    },
    /// Heading-delimited panels presented as an interactive tabset in HTML.
    Tabset {
        /// Tabset identifier, classes, and optional synchronization group.
        attributes: Attributes,
        /// Tab headings and their content in source order.
        blocks: Vec<Block>,
        /// Range in the enclosing document.
        span: SourceSpan,
    },
    /// A semantic article container with an optional local anchor.
    Container {
        /// Presentation of the contained content.
        kind: DocumentContainerKind,
        /// Local anchor, when present.
        identifier: Option<String>,
        /// Contained document blocks.
        blocks: Vec<Block>,
        /// Range in the enclosing document.
        span: SourceSpan,
    },
    /// A display equation with an optional plain-text alternative.
    DisplayMath {
        /// Verbatim LaTeX source.
        latex: String,
        /// Author-supplied plain-text alternative.
        fallback: Option<String>,
        /// Full source range.
        span: SourceSpan,
    },
    /// Paragraph content.
    Paragraph {
        /// Inline children.
        inlines: Vec<Inline>,
        /// Full source range.
        span: SourceSpan,
    },
    /// Heading content.
    Heading {
        /// Heading level from one through six.
        level: usize,
        /// Heading attributes.
        attributes: Attributes,
        /// Inline heading children.
        inlines: Vec<Inline>,
        /// Full source range.
        span: SourceSpan,
    },
    /// Nested quotation.
    BlockQuote {
        /// Nested blocks.
        blocks: Vec<Block>,
        /// Full source range.
        span: SourceSpan,
    },
    /// Ordered, unordered, or task list.
    List {
        /// Whether the list uses ordered markers.
        ordered: bool,
        /// List items.
        items: Vec<ListItem>,
        /// Full source range.
        span: SourceSpan,
    },
    /// Thematic break.
    ThematicBreak {
        /// Full source range.
        span: SourceSpan,
    },
    /// Non-executable fenced code.
    CodeBlock {
        /// Optional display settings for an authored fence.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        presentation: Option<Box<CodePresentation>>,
        /// Optional language identifier.
        language: Option<String>,
        /// Code with container prefixes removed.
        source: String,
        /// Source segments used to construct `source`.
        source_segments: Vec<SourceSegment>,
        /// Full source range.
        span: SourceSpan,
    },
    /// Executable QMD cell, extracted but not executed.
    CodeCell(CodeCell),
    /// A table with structured Markdown cells.
    Table {
        /// Optional caption.
        caption: Vec<Inline>,
        /// Column alignments.
        alignments: Vec<TableAlignment>,
        /// Layout retained from a QMD table.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        layout: Option<TableLayout>,
        /// Header and body rows.
        rows: Vec<TableRow>,
        /// Full source range.
        span: SourceSpan,
    },
    /// GFM alert or QMD callout.
    Callout {
        /// Callout category.
        kind: CalloutKind,
        /// Callout attributes.
        attributes: Attributes,
        /// Nested block content.
        blocks: Vec<Block>,
        /// Full source range.
        span: SourceSpan,
    },
    /// Retained syntax outside Diplodocus's supported documentation profiles.
    Unsupported {
        /// Source syntax-kind name.
        source_kind: String,
        /// Original source fragment, or empty when exact node ranges are unavailable.
        /// The enclosing sourced document retains the complete input.
        raw: String,
        /// Full source range.
        span: SourceSpan,
    },
}

/// A term and its explanatory content before conversion to document blocks.
#[derive(Clone)]
pub(crate) struct DescriptionEntry {
    pub term: Vec<Block>,
    pub description: Vec<Block>,
    pub span: SourceSpan,
}

impl Block {
    pub(crate) fn description_list(entries: Vec<DescriptionEntry>, span: SourceSpan) -> Self {
        Self::Container {
            kind: DocumentContainerKind::DefinitionList,
            identifier: None,
            blocks: entries
                .into_iter()
                .flat_map(|entry| {
                    [
                        Self::Container {
                            kind: DocumentContainerKind::DefinitionTerm,
                            identifier: None,
                            blocks: entry.term,
                            span: entry.span,
                        },
                        Self::Container {
                            kind: DocumentContainerKind::Definition,
                            identifier: None,
                            blocks: entry.description,
                            span: entry.span,
                        },
                    ]
                })
                .collect(),
            span,
        }
    }
}

/// Placement of a figure or table caption in a Quarto guide.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CaptionLocation {
    /// Above the content.
    Top,
    /// Below the content.
    Bottom,
    /// In the article margin when there is room.
    Margin,
}

impl CaptionLocation {
    pub(crate) fn parse(text: &str) -> Option<Self> {
        match text {
            "top" => Some(Self::Top),
            "bottom" => Some(Self::Bottom),
            "margin" => Some(Self::Margin),
            _ => None,
        }
    }
}

/// Semantic containers shared by extracted documentation and articles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DocumentContainerKind {
    /// A block note beside the article when space permits.
    MarginNote,
    /// A block extending partway into the article gutters.
    PageColumn,
    /// A block spanning the available article width.
    ScreenColumn,
    /// A grid of arbitrary blocks in reading order.
    LayoutGrid {
        /// Number of equal-width columns on wide screens.
        columns: std::num::NonZeroU8,
    },
    /// Several blocks grouped in one grid cell.
    LayoutCell,
    /// Visibility of a Quarto conditional div in each generated output.
    Conditional {
        /// Show this div in HTML.
        html: bool,
        /// Show this div in the Markdown companion.
        markdown: bool,
    },
    /// An authored block with a typed Quarto cross-reference identifier.
    CrossReference,
    /// A numbered QMD statement or an unnumbered proof.
    Theorem {
        /// Proofs never receive a number.
        proof: bool,
        /// The first paragraph contains the name, separate from the body.
        named: bool,
    },
    /// A disclosure whose first paragraph is its summary and remaining blocks are its body.
    Disclosure {
        /// Whether the disclosure is initially expanded in HTML.
        open: bool,
    },
    /// Terms and their definitions.
    DefinitionList,
    /// One definition-list term.
    DefinitionTerm,
    /// One definition-list body.
    Definition,
    /// An image or image group followed by caption content.
    Figure,
    /// A QMD figure or panel with an optional final caption paragraph.
    AuthoredFigure {
        /// Local override for the figure caption.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        location: Option<CaptionLocation>,
        /// Explicit number of panel columns after applying layout options.
        columns: Option<std::num::NonZeroU8>,
        /// Figure alignment within the available column.
        alignment: FigureAlignment,
        /// Whether the last child is the caption.
        caption: bool,
    },
    /// Tables sharing a number, followed by an optional caption paragraph.
    TablePanel {
        /// Local override for the group caption.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        location: Option<CaptionLocation>,
        /// Number of columns before stacking on narrow screens.
        columns: std::num::NonZeroU8,
    },
    /// A table div with a final caption paragraph, possibly containing inline code.
    CaptionedTable {
        /// Local override for the table caption.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        location: Option<CaptionLocation>,
    },
    /// The article's endnotes.
    Footnotes,
    /// One addressable endnote.
    Footnote,
    /// Endnotes collected from a QMD page.
    QmdFootnotes,
    /// A QMD endnote with a display number independent of its anchor.
    QmdFootnote {
        /// Position in first-reference order.
        number: usize,
    },
    /// An authored location for a page's bibliography.
    Bibliography,
    /// One addressable bibliography entry.
    BibliographyEntry,
    /// Inert content produced by one executable chunk.
    GeneratedChunk,
    /// Literal console output kept separate from its generating source.
    GeneratedOutput,
}

/// Horizontal alignment of a QMD figure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FigureAlignment {
    /// Align to the left.
    Left,
    /// Center the figure.
    Center,
    /// Align to the right.
    Right,
}

/// Visibility resolved from a QMD condition during document preparation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContentVisibility {
    /// Include in HTML.
    pub html: bool,
    /// Include in the Markdown companion.
    pub markdown: bool,
}

/// Inline formatting required by articles and citation styles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum InlineStyle {
    /// An inline passage selected independently for each output format.
    Conditional(ContentVisibility),
    /// A note attached to a passage of prose.
    Aside,
    /// A keyboard shortcut.
    Keyboard,
    /// Raised inline content.
    Superscript,
    /// Lowered inline content.
    Subscript,
    /// Small capital letters.
    SmallCaps,
}

/// One list item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListItem {
    /// Task state when the item has a checkbox.
    pub checked: Option<bool>,
    /// Nested block content.
    pub blocks: Vec<Block>,
    /// Full source range.
    pub span: SourceSpan,
}

/// One source segment of code after container framing is removed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceSegment {
    /// Segment text.
    pub text: String,
    /// Exact range in the authored document.
    pub span: SourceSpan,
}

/// Extracted executable cell.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeCell {
    /// Optional engine or language name.
    pub language: Option<String>,
    /// Optional fenced-cell identifier.
    pub identifier: Option<SpannedString>,
    /// Cell classes in source order.
    pub classes: Vec<SpannedString>,
    /// Cell labels in source order.
    pub labels: Vec<SpannedString>,
    /// Executable code with hashpipe and container framing removed.
    pub source: String,
    /// Exact source segments used to construct `source`.
    pub source_segments: Vec<SourceSegment>,
    /// Every inline and hashpipe option declaration.
    pub options: Vec<CellOption>,
    /// Resolutions for canonical option keys.
    pub resolved_options: Vec<ResolvedCellOption>,
    /// Execution outputs in event order; absent for unexecuted authored cells.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outputs: Vec<CellOutput>,
    /// Addressable panels in visible figure order after execution.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub subfigures: Vec<String>,
    /// Addressable panels in visible table order after execution.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub subtables: Vec<String>,
    /// Envelope around the executable source segments.
    pub code_span: Option<SourceSpan>,
    /// Full fenced-cell range.
    pub span: SourceSpan,
}

/// How long source lines fit within a guide.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CodeOverflow {
    /// Break long lines visually without changing their text.
    Wrap,
    /// Keep each line intact and allow horizontal scrolling.
    Scroll,
}

impl CodeOverflow {
    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "wrap" => Some(Self::Wrap),
            "scroll" => Some(Self::Scroll),
            _ => None,
        }
    }
}

/// Display options for code, independent of execution.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodePresentation {
    /// Conditional visibility of a static fence and its listing caption.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visibility: Option<ContentVisibility>,
    /// Render this source as a diagram in HTML.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagram: Option<DiagramOptions>,
    /// Presentation mode for numbered code explanations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub annotations: Option<String>,
    /// Filename shown above the source.
    pub filename: Option<String>,
    /// Override the page's handling of long source lines.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overflow: Option<CodeOverflow>,
    /// Override page-wide line numbering.
    pub line_numbers: Option<bool>,
    /// First displayed line number.
    pub start: Option<usize>,
    /// One-based source lines or inclusive ranges to emphasize.
    pub highlight: Vec<std::ops::RangeInclusive<usize>>,
}

/// Presentation of a Mermaid or Graphviz figure.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagramOptions {
    /// Alternative text for the diagram image.
    pub alt: String,
    /// Whether to show the diagram source above the image.
    pub echo: bool,
}

impl CodePresentation {
    pub(crate) fn line_ranges(value: &str) -> Option<Vec<std::ops::RangeInclusive<usize>>> {
        value
            .split(',')
            .map(|part| {
                let (first, last) = part.split_once('-').unwrap_or((part, part));
                let first = first.trim().parse().ok()?;
                let last = last.trim().parse().ok()?;
                (first > 0 && first <= last).then_some(first..=last)
            })
            .collect()
    }

    /// Return whether this key belongs to code presentation.
    pub(crate) fn set(&mut self, key: &str, value: &str) -> bool {
        match key {
            "code-overflow" => self.overflow = CodeOverflow::parse(value),
            "code-annotations" => self.annotations = Some(value.to_owned()),
            "filename" => self.filename = Some(value.to_owned()),
            "code-line-numbers" => self.line_numbers = value.parse().ok(),
            "startFrom" | "start-from" => self.start = value.parse().ok(),
            "code-highlight-lines" | "highlight-lines" => {
                self.highlight = Self::line_ranges(value).unwrap_or_default()
            }
            _ => return false,
        }
        true
    }
}

impl CodeCell {
    pub(crate) fn presentation(&self) -> CodePresentation {
        let mut settings = CodePresentation::default();
        for option in &self.resolved_options {
            if let CellOptionResolution::Resolved { declaration } = option.resolution
                && let Some(value) = self
                    .options
                    .get(declaration)
                    .and_then(|d| d.cooked_value.as_deref())
            {
                settings.set(&option.key, value);
            }
        }
        settings
    }

    pub(crate) fn label(&self) -> Option<&String> {
        self.scalar_option("label")
    }

    pub(crate) fn scalar_option(&self, key: &str) -> Option<&String> {
        self.resolved_option(key)?.cooked_value.as_ref()
    }

    pub(crate) fn resolved_option(&self, key: &str) -> Option<&CellOption> {
        self.resolved_options.iter().find_map(|option| {
            if option.key == key
                && let CellOptionResolution::Resolved { declaration } = option.resolution
            {
                return self.options.get(declaration);
            }
            None
        })
    }
}

/// Origin of a cell-option declaration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CellOptionSource {
    /// Fence info string.
    InlineInfo,
    /// Hashpipe YAML preamble.
    HashpipeYaml,
}

/// One cell-option declaration, including overridden declarations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CellOption {
    /// Original key spelling.
    pub key: Option<String>,
    /// Canonical lower-case, hyphenated key.
    pub canonical_key: Option<String>,
    /// Raw value spelling when present.
    pub raw_value: Option<String>,
    /// Cooked scalar value when the value is scalar.
    pub cooked_value: Option<String>,
    /// Structured YAML value for hashpipe declarations.
    pub value: Option<MetadataValue>,
    /// Declaration origin.
    pub source: CellOptionSource,
    /// Key range.
    pub key_span: Option<SourceSpan>,
    /// Value range.
    pub value_span: Option<SourceSpan>,
    /// Full declaration range.
    pub span: SourceSpan,
}

/// Resolution of one canonical cell-option key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedCellOption {
    /// Canonical key.
    pub key: String,
    /// Winning declaration or ambiguity.
    pub resolution: CellOptionResolution,
}

/// Whether cell-option precedence selected one declaration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum CellOptionResolution {
    /// One declaration won precedence.
    Resolved {
        /// Index into [`CodeCell::options`].
        declaration: usize,
    },
    /// Multiple declarations occur in the winning precedence tier.
    Ambiguous {
        /// Indices into [`CodeCell::options`].
        declarations: Vec<usize>,
    },
}

/// Pipe-table column alignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TableAlignment {
    /// Renderer default.
    Default,
    /// Left aligned.
    Left,
    /// Centered.
    Center,
    /// Right aligned.
    Right,
}

/// One table row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableRow {
    /// Whether this is a header row.
    pub header: bool,
    /// Cells in source order.
    pub cells: Vec<TableCell>,
    /// Full source range.
    pub span: SourceSpan,
}

/// One table cell.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableCell {
    /// Cell content as blocks.
    pub blocks: Vec<Block>,
    /// Position and span in a grid table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<TableCellLayout>,
    /// Full source range.
    pub span: SourceSpan,
}

/// Presentation settings for an authored QMD table.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableLayout {
    /// Local override for the table caption.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<CaptionLocation>,
    /// Positive decimal column weights retained from `tbl-colwidths`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub column_widths: Vec<String>,
}

/// A cell's placement in the logical grid.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableCellLayout {
    /// Zero-based starting column.
    pub column: usize,
    /// Number of rows occupied by the cell.
    pub row_span: std::num::NonZeroUsize,
    /// Number of columns occupied by the cell.
    pub column_span: std::num::NonZeroUsize,
}

/// Supported alert and callout category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CalloutKind {
    /// Informational note.
    Note,
    /// Helpful tip.
    Tip,
    /// Important information.
    Important,
    /// Warning.
    Warning,
    /// Caution.
    Caution,
}

/// Inline authored content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Inline {
    /// An authored Quarto expression in the page kernel.
    Computed {
        /// Language requested by the author.
        language: String,
        /// Expression without the backticks and language marker.
        expression: String,
        /// The complete inline code span.
        span: SourceSpan,
    },
    /// A Quarto reference to a numbered block in an authored guide.
    CrossReference {
        /// Target identifier including its type prefix.
        key: String,
        /// Whether to omit the type name from the rendered link.
        number_only: bool,
        /// Full source range in the enclosing document.
        span: SourceSpan,
    },
    /// Additional semantic inline formatting.
    Styled {
        /// Requested formatting.
        style: InlineStyle,
        /// Inline children.
        inlines: Vec<Inline>,
        /// Range in the enclosing document.
        span: SourceSpan,
    },
    /// A citation whose formatted children are resolved from the bibliography.
    Citation {
        /// Original citation spelling.
        raw: String,
        /// Referenced bibliography keys in source order.
        keys: Vec<String>,
        /// Formatted, linked citation content.
        inlines: Vec<Inline>,
        /// Range in the enclosing document.
        span: SourceSpan,
    },
    /// An inline equation with an optional plain-text alternative.
    Math {
        /// Verbatim LaTeX source.
        latex: String,
        /// Author-supplied plain-text alternative.
        fallback: Option<String>,
        /// Full source range.
        span: SourceSpan,
    },
    /// Decoded text.
    Text {
        /// Decoded value.
        value: String,
        /// Source range.
        span: SourceSpan,
    },
    /// Collapsed whitespace.
    Space {
        /// Source range.
        span: SourceSpan,
    },
    /// Soft source line break.
    SoftBreak {
        /// Source range.
        span: SourceSpan,
    },
    /// Explicit hard line break.
    HardBreak {
        /// Source range.
        span: SourceSpan,
    },
    /// Nonbreaking space.
    NonbreakingSpace {
        /// Source range.
        span: SourceSpan,
    },
    /// Emphasized content.
    Emphasis {
        /// Nested content.
        inlines: Vec<Inline>,
        /// Full source range.
        span: SourceSpan,
    },
    /// Strongly emphasized content.
    Strong {
        /// Nested content.
        inlines: Vec<Inline>,
        /// Full source range.
        span: SourceSpan,
    },
    /// Struck-out content.
    Strikeout {
        /// Nested content.
        inlines: Vec<Inline>,
        /// Full source range.
        span: SourceSpan,
    },
    /// Inline code.
    Code {
        /// Literal code content.
        value: String,
        /// Full source range.
        span: SourceSpan,
    },
    /// Link.
    Link {
        /// Link label content.
        inlines: Vec<Inline>,
        /// Resolved target.
        target: String,
        /// Optional title.
        title: Option<String>,
        /// Link attributes.
        attributes: Attributes,
        /// Full source range.
        span: SourceSpan,
    },
    /// Image.
    Image {
        /// Alternative-text inlines.
        alt: Vec<Inline>,
        /// Resolved image target.
        target: String,
        /// Optional title.
        title: Option<String>,
        /// Image attributes.
        attributes: Attributes,
        /// Full source range.
        span: SourceSpan,
    },
    /// Automatic URL or email link.
    AutoLink {
        /// Target string.
        target: String,
        /// Full source range.
        span: SourceSpan,
    },
    /// Diplodocus's code-only unresolved-reference extension.
    SemanticReference {
        /// Package-qualified or unqualified semantic target.
        target: String,
        /// Full source range of the semantic reference.
        span: SourceSpan,
        /// Range of the code payload.
        target_span: SourceSpan,
    },
    /// Retained inline syntax outside the supported profile.
    Unsupported {
        /// Source syntax-kind name.
        source_kind: String,
        /// Original source fragment, or empty when exact node ranges are unavailable.
        /// The enclosing sourced document retains the complete input.
        raw: String,
        /// Full source range.
        span: SourceSpan,
    },
}

/// Portable, non-executable content selected from a Jupyter notebook.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NotebookCell {
    /// Validated code fence language.
    pub language: String,
    /// Source without the cell option preamble.
    pub source: String,
    /// Saved outputs in notebook order.
    pub outputs: Vec<NotebookOutput>,
}

/// A safe display alternative from a saved notebook output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
pub enum NotebookOutput {
    /// Literal text, never interpreted as markup.
    Text {
        /// Output text.
        text: String,
    },
    /// A validated raster image.
    Image {
        /// PNG or JPEG.
        media_type: String,
        /// Canonical base64 image payload.
        data: String,
    },
}
