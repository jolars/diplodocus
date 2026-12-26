use super::*;

pub(super) fn validate(
    record: &ResolvedDocument,
    document: &SourcedDocument,
    authored: bool,
) -> Result<(), SnapshotError> {
    if record.source_ranges.is_empty() {
        return Ok(());
    }
    require(
        authored
            && matches!(
                document.source_format,
                DocumentFormat::Authored {
                    format: crate::documents::AuthoredFormat::Gfm
                        | crate::documents::AuthoredFormat::Qmd
                }
            ),
        "source map document",
    )?;
    let text = document
        .raw_source
        .as_ref()
        .ok_or(SnapshotError::Invalid("source map source"))?;
    let source = document
        .source_location
        .as_ref()
        .ok_or(SnapshotError::Invalid("source map location"))?;
    let mut cursor = 0;
    for range in &record.source_ranges {
        let bytes = text
            .get(range.expanded.start..range.expanded.end)
            .ok_or(SnapshotError::Invalid("source map expanded range"))?;
        let Some(original) = range.original.span else {
            require(
                cursor == 0
                    && range.expanded.start == 0
                    && range.expanded.end > 0
                    && range.original == *source
                    && range.line == 1
                    && range.include_chain.is_empty()
                    && matches!(
                        document.source_format,
                        DocumentFormat::Authored {
                            format: crate::documents::AuthoredFormat::Qmd
                        }
                    )
                    && crate::documents::defaults::header_end(text) == range.expanded.end,
                "source map generated metadata header",
            )?;
            cursor = range.expanded.end;
            continue;
        };
        require(
            range.expanded.start == cursor
                && original.end.checked_sub(original.start) == Some(bytes.len())
                && range.line > 0
                && range.line - 1 <= original.start,
            "source map range association",
        )?;
        let mut paths = BTreeSet::new();
        require(range.include_chain.len() < 128, "source map include depth")?;
        for directive in &range.include_chain {
            require(
                directive.repository == source.repository
                    && directive.span.is_some_and(|span| span.start < span.end)
                    && paths.insert(&directive.path),
                "source map include chain",
            )?;
        }
        require(
            range.original.repository == source.repository
                && !paths.contains(&range.original.path)
                && range.include_chain.first().unwrap_or(&range.original).path == source.path,
            "source map origin",
        )?;
        cursor = range.expanded.end;
    }
    require(cursor == text.len(), "source map coverage")
}
