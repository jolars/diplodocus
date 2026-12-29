//! Literal option values and precedence; declarations remain in authored IR.

use std::collections::BTreeMap;

use crate::configuration::ExecutionEngine;
use crate::diagnostics::{Diagnostic, DiagnosticCode};
use crate::execution::{
    EffectiveCellOptions, EffectiveOption, OptionOrigin, OutputLayout, OutputVisibility,
};
use crate::ir::{CellOption, CellOptionSource, CodeCell, MetadataEntry, MetadataValue};

use super::scalars::Value;
use super::{FreezeMode, error};

pub(super) fn document_defaults(
    source: &str,
    metadata: Option<&MetadataValue>,
    engine: Option<ExecutionEngine>,
    diagnostics: &mut Vec<Diagnostic>,
) -> (EffectiveCellOptions, bool, FreezeMode) {
    let mut options = EffectiveCellOptions::default();
    let mut veto = false;
    let mut freeze = FreezeMode::Off;
    let Some(MetadataValue::Mapping { entries, .. }) = metadata else {
        // The authority validator already diagnoses a non-mapping document.
        return (options, veto, freeze);
    };
    duplicate_metadata(entries, diagnostics);
    let (figure, table) = crate::documents::guide::caption_locations(entries, source, |_| {});
    if figure.is_some() || table.is_some() {
        let settings = options.presentation.get_or_insert_default();
        settings.figure_location = figure;
        settings.table_location = table;
    }
    for entry in entries {
        match entry.key.value.as_str() {
            "bread-crumbs" | "page-navigation" | "crossref" | "cap-location"
            | "fig-cap-location" | "tbl-cap-location" => {}
            // Shared page metadata is validated for every authored format.
            "variables" => {
                if matches!(entry.value, MetadataValue::Mapping { .. }) {
                    variable_diagnostics(&entry.value, diagnostics);
                } else {
                    diagnostics.push(error(
                        DiagnosticCode::InvalidQmdMetadata,
                        "Expected a mapping of variables.",
                        entry.span,
                    ));
                }
            }
            "params" | "layout" | "bibliography" | "csl" | "nocite" | "tbl-colwidths"
            | "subtitle" | "description" | "author" | "date" | "toc" | "toc-depth"
            | "number-sections" | "number-depth" | "code-overflow" | "code-tools" => {}
            key @ ("fig-width" | "fig-height" | "fig-align" | "out-width" | "out-height") => {
                if let Some(value) = parse_option(key, Value::Yaml(&entry.value, source), engine) {
                    apply(
                        &mut options,
                        value,
                        OptionOrigin::Document { span: entry.span },
                    );
                } else {
                    diagnostics.push(error(
                        DiagnosticCode::InvalidQmdMetadata,
                        format!("Invalid value for `{key}`."),
                        entry.span,
                    ));
                }
            }
            key @ ("code-fold" | "code-summary" | "code-annotations") => {
                if parse_option(key, Value::Yaml(&entry.value, source), engine).is_none() {
                    diagnostics.push(error(
                        DiagnosticCode::InvalidQmdMetadata,
                        format!("Invalid value for `{key}`."),
                        entry.span,
                    ));
                }
            }
            "include-paths" => {
                if !matches!(
                    Value::Yaml(&entry.value, source).string().as_deref(),
                    Some("document" | "partial")
                ) {
                    diagnostics.push(error(
                        DiagnosticCode::InvalidQmdMetadata,
                        "Include paths must be document or partial.",
                        entry.span,
                    ));
                }
            }
            "code-line-numbers" => {
                if Value::Yaml(&entry.value, source).boolean().is_none() {
                    diagnostics.push(error(
                        DiagnosticCode::InvalidQmdMetadata,
                        "Code line numbers must be true or false.",
                        entry.span,
                    ));
                }
            }
            "callout-appearance" => {
                if !matches!(
                    Value::Yaml(&entry.value, source).string().as_deref(),
                    Some("default" | "simple" | "minimal")
                ) {
                    diagnostics.push(error(
                        DiagnosticCode::InvalidQmdMetadata,
                        "Callout appearance must be default, simple, or minimal.",
                        entry.span,
                    ));
                }
            }
            "callout-icon" => {
                if Value::Yaml(&entry.value, source).boolean().is_none() {
                    diagnostics.push(error(
                        DiagnosticCode::InvalidQmdMetadata,
                        "Callout icon must be true or false.",
                        entry.span,
                    ));
                }
            }
            "lightbox" => {
                let value = Value::Yaml(&entry.value, source);
                if value.boolean().is_none() && value.string().as_deref() != Some("auto") {
                    diagnostics.push(error(
                        DiagnosticCode::InvalidQmdMetadata,
                        "Document lightbox must be true, false, or auto.",
                        entry.span,
                    ));
                }
            }
            "title" => {
                if Value::Yaml(&entry.value, source)
                    .string()
                    .is_none_or(|s| s.trim().is_empty())
                {
                    diagnostics.push(error(
                        DiagnosticCode::InvalidQmdMetadata,
                        "Document title must be a nonempty string.",
                        entry.span,
                    ));
                }
            }
            "audience" => {
                let value = Value::Yaml(&entry.value, source);
                if value.string().is_none() && value.strings().is_none() {
                    diagnostics.push(error(
                        DiagnosticCode::InvalidQmdMetadata,
                        "Document audience must be a string or a sequence of strings.",
                        entry.span,
                    ));
                }
            }
            "execute" => match &entry.value {
                MetadataValue::Mapping { entries, .. } => {
                    duplicate_metadata(entries, diagnostics);
                    for option in entries {
                        let key = option.key.value.as_str();
                        if matches!(key, "mode" | "engine" | "kernel" | "<<") {
                            continue;
                        }
                        if key == "freeze" {
                            let value = Value::Yaml(&option.value, source);
                            match value.boolean() {
                                Some(true) => freeze = FreezeMode::Manual,
                                Some(false) => freeze = FreezeMode::Off,
                                None if value.string().as_deref() == Some("auto") => {
                                    freeze = FreezeMode::Auto
                                }
                                None => diagnostics.push(error(
                                    DiagnosticCode::InvalidQmdMetadata,
                                    "Document `execute.freeze` must be true, false, or auto.",
                                    option.span,
                                )),
                            }
                            continue;
                        }
                        if !inheritable(key) || !engine_supports(engine, key) {
                            diagnostics.push(error(
                                DiagnosticCode::UnsupportedQmdMetadata,
                                format!("Unsupported document execution option `{key}`."),
                                option.span,
                            ));
                        } else if let Some(value) =
                            parse_option(key, Value::Yaml(&option.value, source), engine)
                        {
                            apply(
                                &mut options,
                                value,
                                OptionOrigin::Document { span: option.span },
                            );
                        } else {
                            diagnostics.push(error(
                                DiagnosticCode::InvalidQmdMetadata,
                                format!("Invalid value for document execution option `{key}`."),
                                option.span,
                            ));
                        }
                    }
                }
                value => veto |= Value::Yaml(value, source).boolean() == Some(false),
            },
            // Authority checks own these diagnostics, including their grouping.
            "jupyter" | "engine" | "kernel" | "execution" | "<<" => {}
            key => diagnostics.push(error(
                DiagnosticCode::UnsupportedQmdMetadata,
                format!("Unsupported document metadata `{key}`."),
                entry.span,
            )),
        }
    }
    (options, veto, freeze)
}

pub(in crate::documents) fn variable_diagnostics(
    value: &MetadataValue,
    diagnostics: &mut Vec<Diagnostic>,
) {
    match value {
        MetadataValue::Mapping { entries, .. } => {
            duplicate_metadata(entries, diagnostics);
            for entry in entries {
                variable_diagnostics(&entry.value, diagnostics);
            }
        }
        MetadataValue::Sequence { items, .. } => {
            for item in items {
                variable_diagnostics(item, diagnostics);
            }
        }
        _ => {}
    }
}

fn duplicate_metadata(entries: &[MetadataEntry], diagnostics: &mut Vec<Diagnostic>) {
    let mut seen = BTreeMap::new();
    for entry in entries {
        if let Some(first) = seen.insert(&entry.key.value, entry.span) {
            let mut diagnostic = error(
                DiagnosticCode::InvalidQmdMetadata,
                "Document metadata keys must be unique within each mapping.",
                first,
            );
            diagnostic.related_spans.push(entry.span);
            diagnostics.push(diagnostic);
        }
    }
}

pub(super) fn cell_options(
    source: &str,
    cell: &CodeCell,
    defaults: &EffectiveCellOptions,
    engine: Option<ExecutionEngine>,
    diagnostics: &mut Vec<Diagnostic>,
) -> EffectiveCellOptions {
    let mut options = defaults.clone();
    for tier in [CellOptionSource::InlineInfo, CellOptionSource::HashpipeYaml] {
        let mut declarations = BTreeMap::<&str, Vec<&CellOption>>::new();
        for declaration in cell.options.iter().filter(|d| d.source == tier) {
            let Some(key) = declaration.canonical_key.as_deref() else {
                diagnostics.push(error(
                    DiagnosticCode::InvalidCellOption,
                    "A cell option must have a scalar key and a value.",
                    declaration.span,
                ));
                continue;
            };
            declarations.entry(key).or_default().push(declaration);
        }
        let mut layouts = declarations
            .iter()
            .filter(|(key, _)| matches!(**key, "layout" | "layout-ncol" | "layout-nrow"));
        if layouts.next().is_some()
            && let Some((_, group)) = layouts.next()
        {
            diagnostics.push(error(
                DiagnosticCode::InvalidCellOption,
                "Choose one of `layout`, `layout-ncol`, or `layout-nrow`.",
                group[0].span,
            ));
        }
        for (key, group) in declarations {
            if group.len() > 1 {
                let mut diagnostic = error(
                    DiagnosticCode::AmbiguousCellOption,
                    format!(
                        "Cell option `{key}` has multiple declarations in the same precedence tier."
                    ),
                    group[0].span,
                );
                diagnostic
                    .related_spans
                    .extend(group[1..].iter().map(|d| d.span));
                diagnostics.push(diagnostic);
            }
            for declaration in &group {
                // Only Quarto's parameter marker has semantics here. Other
                // notebook tags still receive the unsupported-option diagnostic.
                if key == "tags"
                    && engine != Some(ExecutionEngine::Native)
                    && declaration.value.as_ref().is_some_and(|value| {
                        Value::Yaml(value, source)
                            .strings()
                            .is_some_and(|tags| tags == ["parameters"])
                    })
                {
                    continue;
                }
                if !supported(key)
                    || !engine_supports(engine, key)
                    || (key == "message"
                        && cell
                            .language
                            .as_deref()
                            .is_none_or(|language| !language.eq_ignore_ascii_case("r")))
                {
                    diagnostics.push(error(
                        DiagnosticCode::UnsupportedCellOption,
                        format!("Unsupported cell option `{key}`."),
                        declaration.span,
                    ));
                    continue;
                }
                let value = match tier {
                    CellOptionSource::InlineInfo => {
                        // Panache omits quote tokens from raw_value; recover them
                        // from the authored declaration to distinguish booleans.
                        let raw = source[declaration.span.start..declaration.span.end]
                            .split_once('=')
                            .map(|(_, value)| value.trim())
                            .unwrap_or("");
                        Value::Inline(raw)
                    }
                    CellOptionSource::HashpipeYaml => match &declaration.value {
                        Some(value) => Value::Yaml(value, source),
                        None => Value::Inline(""),
                    },
                };
                if let Some(value) = parse_option(key, value, engine) {
                    if group.len() == 1 {
                        let origin = match tier {
                            CellOptionSource::InlineInfo => OptionOrigin::Inline {
                                span: declaration.span,
                            },
                            CellOptionSource::HashpipeYaml => OptionOrigin::Hashpipe {
                                span: declaration.span,
                            },
                        };
                        apply(&mut options, value, origin);
                    }
                } else {
                    diagnostics.push(error(
                        DiagnosticCode::InvalidCellOption,
                        format!("Invalid value for cell option `{key}`."),
                        declaration.span,
                    ));
                }
            }
        }
    }
    options
}

fn inheritable(key: &str) -> bool {
    matches!(
        key,
        "eval" | "echo" | "output" | "include" | "error" | "warning" | "message"
    )
}

fn supported(key: &str) -> bool {
    inheritable(key)
        || matches!(
            key,
            "code-annotations"
                | "code-overflow"
                | "code-fold"
                | "code-summary"
                | "filename"
                | "code-line-numbers"
                | "code-highlight-lines"
                | "highlight-lines"
                | "start-from"
                | "package"
                | "label"
                | "fig-alt"
                | "fig-cap"
                | "fig-subcap"
                | "cap-location"
                | "fig-cap-location"
                | "tbl-cap-location"
                | "fig-width"
                | "fig-height"
                | "out-width"
                | "out-height"
                | "fig-align"
                | "layout-align"
                | "layout-valign"
                | "layout-ncol"
                | "layout-nrow"
                | "layout"
                | "lst-label"
                | "lst-cap"
                | "tbl-cap"
                | "tbl-subcap"
        )
}

fn engine_supports(engine: Option<ExecutionEngine>, key: &str) -> bool {
    !matches!(
        (engine, key),
        (Some(ExecutionEngine::Jupyter), "package" | "message")
            | (
                Some(ExecutionEngine::Native),
                "error" | "tbl-cap" | "tbl-subcap"
            )
    )
}

pub(in crate::documents) fn valid_label(label: &str) -> bool {
    label
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphabetic)
        && label
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.:-".contains(&b))
}

enum ParsedOption {
    // The renderer reads resolved declarations directly from the portable cell.
    Presentation,
    Package(String),
    Eval(bool),
    Echo(bool),
    Output(OutputVisibility),
    Include(bool),
    Error(bool),
    Warning(bool),
    Message(bool),
    Label(String),
    CaptionLocation {
        figure: bool,
        table: bool,
        location: crate::ir::CaptionLocation,
    },
    FigWidth(u32),
    FigHeight(u32),
    OutWidth(String),
    OutHeight(String),
    Alignment(crate::ir::FigureAlignment),
    LayoutAlign(crate::ir::FigureAlignment),
    LayoutValign(crate::execution::OutputVerticalAlignment),
    Layout(OutputLayout),
    TableCaption(String),
    TableSubcaptions(Vec<String>),
    FigAlt(String),
    FigCap(String),
    FigSubcap(Option<Vec<String>>),
}

fn parse_option(
    key: &str,
    value: Value<'_>,
    engine: Option<ExecutionEngine>,
) -> Option<ParsedOption> {
    Some(match key {
        "code-annotations"
            if value.boolean().is_some()
                || matches!(
                    value.string().as_deref(),
                    Some("below" | "hover" | "select" | "none")
                ) =>
        {
            ParsedOption::Presentation
        }
        "code-overflow" => {
            crate::ir::CodeOverflow::parse(&value.string()?)?;
            ParsedOption::Presentation
        }
        "code-fold" if value.boolean().is_some() || value.string().as_deref() == Some("show") => {
            ParsedOption::Presentation
        }
        "lst-label"
            if value
                .string()
                .is_some_and(|id| valid_label(&id) && id.starts_with("lst-") && id.len() > 4) =>
        {
            ParsedOption::Presentation
        }
        "code-summary" | "filename" | "lst-cap"
            if value.string().is_some_and(|s| !s.trim().is_empty()) =>
        {
            ParsedOption::Presentation
        }
        "code-line-numbers" if value.boolean().is_some() => ParsedOption::Presentation,
        "code-highlight-lines" | "highlight-lines" | "start-from" => {
            let scalar = match value {
                Value::Yaml(MetadataValue::Scalar { value, .. }, _) => value.as_str(),
                Value::Inline(raw) => raw.trim_matches(['\'', '"']),
                _ => return None,
            };
            if key == "start-from" {
                scalar.parse::<usize>().ok()?;
            } else {
                crate::ir::CodePresentation::line_ranges(scalar)?;
            }
            ParsedOption::Presentation
        }
        "package" => ParsedOption::Package(value.string().filter(|s| !s.trim().is_empty())?),
        "eval" => ParsedOption::Eval(value.boolean()?),
        "echo" => ParsedOption::Echo(value.boolean()?),
        "include" => ParsedOption::Include(value.boolean()?),
        "warning" => ParsedOption::Warning(value.boolean()?),
        "message" => ParsedOption::Message(value.boolean()?),
        "error" => ParsedOption::Error(value.boolean()?),
        "output" => ParsedOption::Output(match value.boolean() {
            Some(true) => OutputVisibility::Show,
            Some(false) => OutputVisibility::Hide,
            None if engine != Some(ExecutionEngine::Native)
                && value.string().as_deref() == Some("asis") =>
            {
                OutputVisibility::AsIs
            }
            None => return None,
        }),
        "label" => ParsedOption::Label(value.string().filter(|s| valid_label(s))?),
        "cap-location" | "fig-cap-location" | "tbl-cap-location" => ParsedOption::CaptionLocation {
            figure: key != "tbl-cap-location",
            table: key != "fig-cap-location",
            location: crate::ir::CaptionLocation::parse(scalar(value)?)?,
        },
        "fig-width" => ParsedOption::FigWidth(pixels(value)?),
        "fig-height" => ParsedOption::FigHeight(pixels(value)?),
        "out-width" => {
            ParsedOption::OutWidth(crate::documents::figures::dimension(scalar(value)?)?)
        }
        "out-height" => {
            ParsedOption::OutHeight(crate::documents::figures::dimension(scalar(value)?)?)
        }
        "fig-align" | "layout-align" => {
            use crate::ir::FigureAlignment;
            let align = match value.string()?.as_str() {
                "left" => FigureAlignment::Left,
                "center" | "default" => FigureAlignment::Center,
                "right" => FigureAlignment::Right,
                _ => return None,
            };
            if key == "fig-align" {
                ParsedOption::Alignment(align)
            } else {
                ParsedOption::LayoutAlign(align)
            }
        }
        "layout-valign" => {
            use crate::execution::OutputVerticalAlignment;
            ParsedOption::LayoutValign(match value.string()?.as_str() {
                "top" | "default" => OutputVerticalAlignment::Top,
                "center" => OutputVerticalAlignment::Center,
                "bottom" => OutputVerticalAlignment::Bottom,
                _ => return None,
            })
        }
        "layout-ncol" => ParsedOption::Layout(OutputLayout::Columns(scalar(value)?.parse().ok()?)),
        "layout-nrow" => ParsedOption::Layout(OutputLayout::Rows(scalar(value)?.parse().ok()?)),
        "layout" => ParsedOption::Layout(weighted(value)?),
        "tbl-cap" => ParsedOption::TableCaption(value.string()?),
        "tbl-subcap" if value.boolean() == Some(true) => ParsedOption::TableSubcaptions(vec![]),
        "tbl-subcap" => ParsedOption::TableSubcaptions(value.strings().filter(|v| !v.is_empty())?),
        "fig-alt" => ParsedOption::FigAlt(value.string()?),
        "fig-cap" => ParsedOption::FigCap(value.string()?),
        "fig-subcap" if value.boolean() == Some(true) => ParsedOption::FigSubcap(None),
        "fig-subcap" => ParsedOption::FigSubcap(Some(value.strings()?)),
        _ => return None,
    })
}

fn apply(options: &mut EffectiveCellOptions, value: ParsedOption, origin: OptionOrigin) {
    match value {
        ParsedOption::Presentation => {}
        ParsedOption::CaptionLocation {
            figure,
            table,
            location,
        } => {
            let settings = options.presentation.get_or_insert_default();
            if figure {
                settings.figure_location = Some(location);
            }
            if table {
                settings.table_location = Some(location);
            }
        }
        ParsedOption::FigWidth(v) => options.presentation.get_or_insert_default().width = Some(v),
        ParsedOption::FigHeight(v) => options.presentation.get_or_insert_default().height = Some(v),
        ParsedOption::OutWidth(v) => {
            options.presentation.get_or_insert_default().out_width = Some(v)
        }
        ParsedOption::OutHeight(v) => {
            options.presentation.get_or_insert_default().out_height = Some(v)
        }
        ParsedOption::Alignment(v) => {
            options.presentation.get_or_insert_default().alignment = Some(v)
        }
        ParsedOption::LayoutAlign(v) => {
            options.presentation.get_or_insert_default().layout_align = Some(v)
        }
        ParsedOption::LayoutValign(v) => {
            options.presentation.get_or_insert_default().layout_valign = Some(v)
        }
        ParsedOption::Layout(v) => options.presentation.get_or_insert_default().layout = Some(v),
        ParsedOption::TableSubcaptions(v) => {
            options
                .presentation
                .get_or_insert_default()
                .table_subcaptions = Some(v)
        }
        ParsedOption::TableCaption(v) => {
            options.presentation.get_or_insert_default().table_caption = Some(v)
        }
        ParsedOption::Package(value) => options.package = Some(value),
        ParsedOption::Eval(value) => options.execution.eval = EffectiveOption { value, origin },
        ParsedOption::Echo(value) => options.execution.echo = EffectiveOption { value, origin },
        ParsedOption::Output(value) => options.execution.output = EffectiveOption { value, origin },
        ParsedOption::Include(value) => {
            options.execution.include = EffectiveOption { value, origin }
        }
        ParsedOption::Warning(value) => {
            options.execution.warning = EffectiveOption { value, origin }
        }
        ParsedOption::Message(value) => {
            options.execution.message = EffectiveOption { value, origin }
        }
        ParsedOption::Error(value) => options.execution.error = EffectiveOption { value, origin },
        ParsedOption::Label(value) => {
            options.label = EffectiveOption {
                value: Some(value),
                origin,
            }
        }
        ParsedOption::FigAlt(value) => {
            options.fig_alt = EffectiveOption {
                value: Some(value),
                origin,
            }
        }
        ParsedOption::FigCap(value) => {
            options.fig_cap = EffectiveOption {
                value: Some(value),
                origin,
            }
        }
        ParsedOption::FigSubcap(captions) => {
            if captions.is_none() || options.presentation.is_some() {
                options
                    .presentation
                    .get_or_insert_default()
                    .auto_subcaptions = captions.is_none();
            }
            options.fig_subcap = EffectiveOption {
                value: captions.unwrap_or_default(),
                origin,
            };
        }
    }
}

fn scalar(value: Value<'_>) -> Option<&str> {
    match value {
        Value::Yaml(MetadataValue::Scalar { value, .. }, _) => Some(value.trim()),
        Value::Inline(raw) => Some(raw.trim_matches(['\'', '"'])),
        _ => None,
    }
}

fn pixels(value: Value<'_>) -> Option<u32> {
    let px = (scalar(value)?.parse::<f64>().ok()? * 96.0).round();
    (1.0..=u32::MAX as f64).contains(&px).then_some(px as u32)
}

fn weighted(value: Value<'_>) -> Option<OutputLayout> {
    fn row(items: &[MetadataValue]) -> Option<Vec<i16>> {
        items
            .iter()
            .map(|item| scalar(Value::Yaml(item, ""))?.parse().ok())
            .collect()
    }
    let rows = match value {
        Value::Yaml(MetadataValue::Sequence { items, .. }, _) => {
            if matches!(items.first(), Some(MetadataValue::Sequence { .. })) {
                items
                    .iter()
                    .map(|item| match item {
                        MetadataValue::Sequence { items, .. } => row(items),
                        _ => None,
                    })
                    .collect::<Option<Vec<_>>>()?
            } else {
                vec![row(items)?]
            }
        }
        _ => {
            let text = value.string()?;
            serde_json::from_str::<Vec<Vec<i16>>>(&text)
                .or_else(|_| serde_json::from_str(&text).map(|row| vec![row]))
                .ok()?
        }
    };
    (!rows.is_empty()
        && rows
            .iter()
            .all(|row| !row.contains(&0) && row.iter().any(|&v| v > 0)))
    .then_some(OutputLayout::Weighted(rows))
}
