//! Lower Quarto expressions and literal parameters into page-scoped Jupyter requests.

use super::{PreparationContext, error, scalars::Value};
use crate::configuration::ExecutionEngine;
use crate::diagnostics::DiagnosticCode;
use crate::execution::{
    EffectiveCellOptions, EffectiveOption, ExecutionDefaults, OutputVisibility, PreparedCell,
};
use crate::ir::{CodeCell, MetadataValue, SourceSpan};

fn request(
    language: &str,
    source: String,
    span: SourceSpan,
    execution: ExecutionDefaults,
) -> PreparedCell {
    PreparedCell {
        ordinal: 0,
        cell: CodeCell {
            language: Some(language.into()),
            source,
            span,
            // Generated requests have no verbatim source to echo.
            source_segments: vec![],
            code_span: None,
            classes: vec![],
            labels: vec![],
            identifier: None,
            options: vec![],
            resolved_options: vec![],
            outputs: vec![],
            subfigures: vec![],
            subtables: vec![],
        },
        options: EffectiveCellOptions {
            execution,
            ..Default::default()
        },
    }
}

pub(super) fn inline(
    context: &mut PreparationContext<'_>,
    language: &str,
    expression: &str,
    span: SourceSpan,
) {
    if context.engine == Some(ExecutionEngine::Native)
        || expression.is_empty()
        || language.is_empty()
    {
        context.diagnostics.push(error(
            DiagnosticCode::UnsupportedAuthoredSyntax,
            "Use a Jupyter collection to run inline expressions.",
            span,
        ));
        return;
    }
    let mut execution = context.defaults.execution.clone();
    execution.echo = EffectiveOption::defaulted(false);
    if execution.output.value == OutputVisibility::AsIs {
        execution.output = EffectiveOption::defaulted(OutputVisibility::Show);
    }
    // Ask common kernels for the string value, without repr quotes, rich
    // displays, or automatic Markdown handling.
    let source = match language.to_ascii_lowercase().as_str() {
        "python" | "python3" | "julia" => format!("print(({expression}))"),
        "r" => format!("cat(({expression}))"),
        _ => expression.into(),
    };
    context
        .cells
        .push(request(language, source, span, execution));
}

fn literal(value: &MetadataValue, source: &str, language: &str) -> Option<String> {
    let scalar = Value::Yaml(value, source);
    if let Some(string) = scalar.string() {
        let quoted = serde_json::to_string(&string).ok()?;
        return Some(if language == "julia" {
            quoted.replace('$', "\\$")
        } else {
            quoted
        });
    }
    if let Some(boolean) = scalar.boolean() {
        return Some(match language {
            "python" | "python3" => if boolean { "True" } else { "False" }.into(),
            "r" => boolean.to_string().to_uppercase(),
            _ => boolean.to_string(),
        });
    }
    let MetadataValue::Scalar { raw, .. } = value else {
        return None;
    };
    let number = raw.trim();
    // Only emit canonical numbers. No YAML spelling is executable code.
    Some(
        serde_json::from_str::<serde_json::Number>(number)
            .ok()?
            .to_string(),
    )
}

pub(super) fn prepare(context: &mut PreparationContext<'_>, metadata: Option<&MetadataValue>) {
    // Footnotes move to the end of the document and a figure can reuse
    // the same inline span in its caption and alt text. Evaluate it once.
    context
        .cells
        .sort_by_key(|c| (c.cell.span.start, c.cell.span.end));
    context.cells.dedup_by_key(|c| c.cell.span);
    let mut tagged = None;
    for (index, cell) in context.cells.iter().enumerate() {
        if cell
            .cell
            .options
            .iter()
            .any(|o| o.canonical_key.as_deref() == Some("tags"))
        {
            if tagged.is_some() {
                context.diagnostics.push(error(
                    DiagnosticCode::InvalidCellOption,
                    "Only one parameters cell is allowed.",
                    cell.cell.span,
                ));
                return;
            }
            tagged = Some(index);
        }
    }
    if let Some(MetadataValue::Mapping { entries, .. }) = metadata
        && let Some(entry) = entries.iter().find(|e| e.key.value == "params")
    {
        parameters(context, &entry.value, entry.span, tagged);
    }
    for (ordinal, cell) in context.cells.iter_mut().enumerate() {
        cell.ordinal = ordinal;
    }
}

fn parameters(
    context: &mut PreparationContext<'_>,
    value: &MetadataValue,
    span: SourceSpan,
    tagged: Option<usize>,
) {
    let MetadataValue::Mapping { entries, .. } = value else {
        context.diagnostics.push(error(
            DiagnosticCode::InvalidQmdMetadata,
            "Expected a mapping of document parameters.",
            span,
        ));
        return;
    };
    if entries.is_empty() {
        return;
    }
    let active = context
        .cells
        .iter()
        .filter(|c| c.options.execution.eval.value);
    let mut languages = active.filter_map(|c| c.cell.language.as_deref()).map(|s| {
        match s.to_ascii_lowercase().as_str() {
            "python3" => "python".to_owned(),
            other => other.to_owned(),
        }
    });
    let lang = languages.next();
    let language = lang.as_deref().unwrap_or("python");
    if context.engine == Some(ExecutionEngine::Native)
        || !matches!(language, "python" | "r" | "julia")
        || languages.any(|other| other != language)
    {
        context.diagnostics.push(error(
            DiagnosticCode::UnsupportedQmdMetadata,
            "Document parameters require a single Python, R, or Julia Jupyter language.",
            span,
        ));
        return;
    }
    let mut names = std::collections::BTreeSet::new();
    let mut pairs = Vec::new();
    for entry in entries {
        let name = entry.key.value.as_str();
        let value = literal(&entry.value, context.source, language);
        if name == "params"
            || !name.starts_with(|c: char| c.is_ascii_alphabetic())
            || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
            || value.is_none()
            || !names.insert(name)
        {
            context.diagnostics.push(error(
                DiagnosticCode::InvalidQmdMetadata,
                "Each parameter needs a unique identifier and a string, number, or boolean value.",
                entry.span,
            ));
            continue;
        }
        let value = value.unwrap();
        pairs.push(match language {
            "python" => format!("\"{name}\": {value}"),
            "r" => format!("\"{name}\" = {value}"),
            _ => format!("\"{name}\" => {value}"),
        });
    }
    if lang.is_none() {
        return;
    }
    let pairs = pairs.join(", ");
    let source = match language {
        "python" => format!("params = {{{pairs}}}\nglobals().update(params)"),
        "r" => format!("params <- list({pairs})\ninvisible(list2env(params, envir = globalenv()))"),
        _ => {
            use std::fmt::Write;
            let mut source = format!("params = Dict{{String, Any}}({pairs});");
            for name in names {
                write!(source, "\nvar\"{name}\" = params[\"{name}\"];").unwrap();
            }
            source
        }
    };
    // A tagged cell supplies defaults. Apply the document overrides after it.
    let (position, location) = match tagged {
        Some(index) => {
            let end = context.cells[index].cell.span.end;
            (index + 1, SourceSpan { start: end, end })
        }
        None => (0, span),
    };
    let execution = ExecutionDefaults {
        include: EffectiveOption::defaulted(false),
        ..Default::default()
    };
    context
        .cells
        .insert(position, request(language, source, location, execution));
}
