//! Pair Quarto's trailing comment markers with the next ordered list.
//! Work on a display copy so execution, diagnostics and source spans stay intact.

use crate::documents::AuthoredFormat;
use crate::ir::{Block, DocumentFormat, SourcedDocument};

/// A listing's caption and label share the visibility of its source.
pub(super) fn visibility(block: &Block) -> Option<crate::ir::ContentVisibility> {
    let source = match block {
        Block::Container {
            kind: crate::ir::DocumentContainerKind::CrossReference,
            blocks,
            ..
        } => blocks.first()?,
        _ => block,
    };
    match source {
        Block::CodeBlock { presentation, .. } => presentation.as_ref()?.visibility,
        _ => None,
    }
}

pub(super) struct Annotations {
    pub source: String,
    pub markers: Vec<Option<usize>>,
    pub mode: &'static str,
}

pub(super) fn pair(
    document: Option<&SourcedDocument>,
    block: &Block,
    next: Option<&Block>,
) -> Option<Annotations> {
    let Block::List {
        ordered: true,
        items,
        ..
    } = next?
    else {
        return None;
    };
    let document = document?;
    if !matches!(
        document.source_format,
        DocumentFormat::Authored {
            format: AuthoredFormat::Qmd
        }
    ) {
        return None;
    }
    let (source, language, local) = match block {
        Block::CodeBlock {
            source,
            language,
            presentation,
            ..
        } => (
            source,
            language,
            presentation.as_ref().and_then(|p| p.annotations.as_deref()),
        ),
        Block::CodeCell(cell) => (
            &cell.source,
            &cell.language,
            cell.scalar_option("code-annotations").map(String::as_str),
        ),
        _ => return None,
    };
    let setting = local.or_else(|| {
        match crate::assembly::citations::metadata(&document.document, "code-annotations")? {
            crate::ir::MetadataValue::Scalar { value, .. } => Some(value.as_str()),
            _ => None,
        }
    });
    let mode = match setting {
        Some("false") => return None,
        Some("none") => "none",
        Some("hover") => "hover",
        Some("select") => "select",
        _ => "below",
    };
    let comment = match language.as_ref()?.to_ascii_lowercase().as_str() {
        "python" | "python3" | "py" | "r" | "julia" | "jl" | "sh" | "bash" | "zsh" | "yaml"
        | "toml" | "ruby" | "perl" | "powershell" => "#",
        "rust" | "rs" | "c" | "c++" | "cpp" | "csharp" | "java" | "javascript" | "js"
        | "typescript" | "ts" | "go" | "swift" | "scala" | "kotlin" => "//",
        "sql" | "lua" | "haskell" => "--",
        "matlab" | "tex" | "latex" => "%",
        _ => return None,
    };
    if !source.contains('<') || items.is_empty() || items.iter().any(|item| item.checked.is_some())
    {
        return None;
    }
    let mut seen = vec![false; items.len()];
    let mut clean = String::new();
    let mut markers = Vec::new();
    for line in source.split_inclusive('\n') {
        if let Some((code, number)) = marker(line, comment) {
            *seen.get_mut(number.checked_sub(1)?)? = true;
            clean.push_str(code);
            clean.push_str(&line[line.trim_end_matches(['\r', '\n']).len()..]);
            markers.push(Some(number));
        } else {
            clean.push_str(line);
            markers.push(None);
        }
    }
    if seen.contains(&false) {
        return None;
    }
    if mode == "none" {
        markers.clear();
    }
    Some(Annotations {
        source: clean,
        markers,
        mode,
    })
}

fn marker<'a>(line: &'a str, comment: &str) -> Option<(&'a str, usize)> {
    let (code, suffix) = line.trim_end().rsplit_once(comment)?;
    if !suffix.starts_with(char::is_whitespace) {
        return None;
    }
    let number = suffix
        .trim()
        .strip_prefix('<')?
        .strip_suffix('>')?
        .parse()
        .ok()?;
    Some((code.trim_end(), number))
}
