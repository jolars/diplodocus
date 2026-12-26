use super::*;

pub(crate) fn references(
    blocks: &[Block],
    generated: Option<SourceSpan>,
    visit: &mut impl FnMut(ReferenceKind, &str, SourceSpan, bool),
) {
    for block in blocks {
        match block {
            Block::Embed { target, kind, span } => visit(
                match kind.as_ref() {
                    EmbedKind::Video { .. } => ReferenceKind::Link,
                    EmbedKind::Cell { .. } => ReferenceKind::Embed,
                },
                target,
                *span,
                false,
            ),
            Block::Paragraph { inlines, .. } | Block::Heading { inlines, .. } => {
                inlines_references(inlines, generated, visit)
            }
            Block::BlockQuote { blocks, .. }
            | Block::Container { blocks, .. }
            | Block::Component { blocks, .. }
            | Block::Tabset { blocks, .. }
            | Block::Callout { blocks, .. } => references(blocks, generated, visit),
            Block::List { items, .. } => {
                for item in items {
                    references(&item.blocks, generated, visit);
                }
            }
            Block::Table { caption, rows, .. } => {
                inlines_references(caption, generated, visit);
                for row in rows {
                    for cell in &row.cells {
                        references(&cell.blocks, generated, visit);
                    }
                }
            }
            Block::CodeCell(cell) => {
                for output in &cell.outputs {
                    let mut origins = output.provenance.iter().filter(|p| {
                        matches!(p.activity, ProvenanceActivity::GeneratedMarkdown { .. })
                    });
                    for representation in &output.representations {
                        if let OutputRepresentation::MarkdownBlocks { blocks, .. } = representation
                        {
                            let origin = origins.next().and_then(|p| p.span).unwrap_or(cell.span);
                            references(blocks, Some(origin), visit);
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

fn inlines_references(
    inlines: &[Inline],
    generated: Option<SourceSpan>,
    visit: &mut impl FnMut(ReferenceKind, &str, SourceSpan, bool),
) {
    for inline in inlines {
        match inline {
            Inline::CrossReference { key, span, .. } => visit(
                ReferenceKind::CrossReference,
                key,
                generated.unwrap_or(*span),
                generated.is_some(),
            ),
            Inline::SemanticReference { target, span, .. } => visit(
                ReferenceKind::Semantic,
                target,
                generated.unwrap_or(*span),
                generated.is_some(),
            ),
            Inline::AutoLink { target, span } => visit(
                ReferenceKind::Link,
                target,
                generated.unwrap_or(*span),
                generated.is_some(),
            ),
            Inline::Link {
                target,
                inlines,
                span,
                ..
            } => {
                visit(
                    ReferenceKind::Link,
                    target,
                    generated.unwrap_or(*span),
                    generated.is_some(),
                );
                inlines_references(inlines, generated, visit);
            }
            Inline::Image {
                target, alt, span, ..
            } => {
                visit(
                    ReferenceKind::Image,
                    target,
                    generated.unwrap_or(*span),
                    generated.is_some(),
                );
                inlines_references(alt, generated, visit);
            }
            Inline::Emphasis { inlines, .. }
            | Inline::Strong { inlines, .. }
            | Inline::Styled { inlines, .. }
            | Inline::Citation { inlines, .. }
            | Inline::Strikeout { inlines, .. } => inlines_references(inlines, generated, visit),
            _ => {}
        }
    }
}

pub(crate) fn anchors(blocks: &[Block]) -> BTreeSet<String> {
    collect_document_anchors(blocks, false)
}

pub(crate) fn anchors_for(
    workspace: &Workspace,
    identity: &DocumentIdentity,
    blocks: &[Block],
) -> BTreeSet<String> {
    let native_qmd = match identity {
        DocumentIdentity::Page { page } => workspace.pages.get(page).is_some_and(|page| {
            let PageKind::Authored { collection } = &page.kind else {
                return false;
            };
            workspace
                .content_collections
                .get(collection)
                .is_some_and(|collection| {
                    collection.format == crate::documents::AuthoredFormat::Qmd
                        && crate::documents::guide_examples::enabled(collection)
                })
        }),
        _ => false,
    };
    collect_document_anchors(blocks, native_qmd)
}

fn collect_document_anchors(blocks: &[Block], effective_labels: bool) -> BTreeSet<String> {
    let mut anchors = BTreeSet::new();
    collect_anchors(blocks, &mut anchors, effective_labels);
    anchors
}
fn collect_anchors(blocks: &[Block], anchors: &mut BTreeSet<String>, effective_labels: bool) {
    for block in blocks {
        anchors.extend(
            crate::documents::cross_references::panels(block)
                .into_iter()
                .map(str::to_owned),
        );
        match block {
            Block::ApiDocumentation { identifier, .. } => {
                anchors.insert(identifier.clone());
            }
            Block::Container {
                kind,
                identifier,
                blocks,
                ..
            } => {
                if let Some(id) = identifier {
                    anchors.insert(id.clone());
                }
                if !matches!(
                    kind,
                    DocumentContainerKind::GeneratedChunk | DocumentContainerKind::GeneratedOutput
                ) {
                    collect_anchors(blocks, anchors, effective_labels);
                }
            }
            Block::Heading {
                attributes,
                inlines,
                ..
            } => {
                attribute(attributes, anchors);
                inline_anchors(inlines, anchors);
            }
            Block::Paragraph { inlines, .. } => inline_anchors(inlines, anchors),
            Block::Callout {
                attributes, blocks, ..
            }
            | Block::Component {
                attributes, blocks, ..
            }
            | Block::Tabset {
                attributes, blocks, ..
            } => {
                attribute(attributes, anchors);
                collect_anchors(blocks, anchors, effective_labels);
            }
            Block::BlockQuote { blocks, .. } => collect_anchors(blocks, anchors, effective_labels),
            Block::List { items, .. } => {
                for item in items {
                    collect_anchors(&item.blocks, anchors, effective_labels);
                }
            }
            Block::Table { caption, rows, .. } => {
                inline_anchors(caption, anchors);
                for row in rows {
                    for cell in &row.cells {
                        collect_anchors(&cell.blocks, anchors, effective_labels);
                    }
                }
            }
            Block::CodeCell(cell) => {
                anchors.extend(cell.scalar_option("lst-label").cloned());
                let label = cell.label();
                let identifier = cell.identifier.as_ref().map(|id| &id.value);
                if effective_labels {
                    anchors.extend(label.or(identifier).cloned());
                } else {
                    anchors.extend(identifier.cloned());
                    anchors.extend(cell.labels.iter().map(|label| label.value.clone()));
                    anchors.extend(label.cloned());
                }
            }
            _ => {}
        }
    }
}
fn attribute(attributes: &Attributes, anchors: &mut BTreeSet<String>) {
    if let Some(id) = &attributes.identifier {
        anchors.insert(id.value.clone());
    }
}
fn inline_anchors(inlines: &[Inline], anchors: &mut BTreeSet<String>) {
    for inline in inlines {
        match inline {
            Inline::Link {
                attributes,
                inlines,
                ..
            } => {
                attribute(attributes, anchors);
                inline_anchors(inlines, anchors);
            }
            Inline::Image {
                attributes, alt, ..
            } => {
                attribute(attributes, anchors);
                inline_anchors(alt, anchors);
            }
            Inline::Emphasis { inlines, .. }
            | Inline::Strong { inlines, .. }
            | Inline::Styled { inlines, .. }
            | Inline::Citation { inlines, .. }
            | Inline::Strikeout { inlines, .. } => inline_anchors(inlines, anchors),
            _ => {}
        }
    }
}
