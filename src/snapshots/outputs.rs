use super::*;
use serde::{Deserialize, Serialize};

use crate::assembly::ExecutedWorkspace;
use crate::documents::{cross_references, includes, prepare_document_with_resources};
use crate::execution::output_safety::*;
use crate::execution::validated::{
    DiagnosticEvidence, OutputProducer, OwnedRepresentation, SlotEvidence,
};
use crate::execution::{
    PageExecutionRecord, PageExecutionRequest, PreparedExecution, ValidatedPage,
    ValidatedRepresentationRef,
};
use crate::ir::{Block, CodeCell, PageKind};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StoredPage {
    record: PageExecutionRecord,
    diagnostics: Vec<ExecutionDiagnostic>,
    diagnostic_offset: usize,
    slots: Vec<StoredSlot>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    citation_inputs: Vec<String>,
    // Retain the original locator interpretation when replaying older pages.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    extended_citations: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredSlot {
    owning_cell: usize,
    slot: usize,
    origin: OutputProducer,
    representations: Vec<StoredRepresentation>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
enum StoredRepresentation {
    Text {
        text: String,
    },
    Markdown {
        content: DecodedMarkdown,
        origin: OutputOrigin,
    },
    Html {
        content: DecodedHtml,
    },
    Asset {
        asset: crate::execution::ExecutionAsset,
    },
}

impl StoredPage {
    pub(crate) fn assets(&self) -> &[crate::execution::ExecutionAsset] {
        &self.record.assets
    }

    pub(crate) fn restore(
        &self,
        prepared: &PreparedExecution,
        assets: &BTreeMap<String, crate::validation::ContentAsset>,
    ) -> Result<ValidatedPage, SnapshotError> {
        use super::validation::require;
        let mut verified = VerifiedAssets::new();
        for asset in &self.record.assets {
            let bytes = assets
                .get(&asset.reference.fingerprint.value)
                .ok_or(SnapshotError::Invalid("missing execution asset"))?;
            require(
                bytes.media_type == asset.media_type,
                "execution asset media",
            )?;
            verified
                .verify_bytes(prepared.context(), asset, &bytes.bytes)
                .map_err(|_| SnapshotError::Invalid("execution asset bytes"))?;
        }
        let mut slots = Vec::new();
        for slot in &self.slots {
            let mut representations = Vec::new();
            for value in &slot.representations {
                representations.push(match value {
                    StoredRepresentation::Text { text } => OwnedRepresentation::Text(text.clone()),
                    StoredRepresentation::Markdown { content, origin } => {
                        OwnedRepresentation::Markdown {
                            value: Box::new(
                                restore_markdown(
                                    content.clone(),
                                    origin,
                                    prepared.context(),
                                    &verified,
                                )
                                .map_err(|_| SnapshotError::Invalid("generated Markdown policy"))?,
                            ),
                            origin: origin.clone(),
                        }
                    }
                    StoredRepresentation::Html { content } => OwnedRepresentation::Html {
                        value: restore_html_content(content.clone(), prepared.context(), &verified)
                            .map_err(|_| SnapshotError::Invalid("generated HTML policy"))?,
                    },
                    StoredRepresentation::Asset { asset } => {
                        OwnedRepresentation::Asset(asset.clone())
                    }
                });
            }
            slots.push(SlotEvidence {
                owning_cell: slot.owning_cell,
                slot: slot.slot,
                origin: slot.origin.clone(),
                representations,
            });
        }
        let end = self
            .diagnostic_offset
            .checked_add(self.diagnostics.len())
            .ok_or(SnapshotError::Invalid("diagnostic indices"))?;
        require(end <= self.record.diagnostics.len(), "diagnostic indices")?;
        let diagnostics = DiagnosticEvidence {
            before: self.record.diagnostics[..self.diagnostic_offset].to_vec(),
            execution: self.diagnostics.clone(),
            after: self.record.diagnostics[end..].to_vec(),
        };
        ValidatedPage::restored(prepared, self.record.clone(), slots, diagnostics, verified)
            .map_err(|_| SnapshotError::Invalid("execution record association"))
    }

    pub(crate) fn capture(
        page: &ValidatedPage,
        citation_inputs: Vec<String>,
    ) -> Result<Self, SnapshotError> {
        let mut slots = Vec::new();
        for cell in &page.record().cells {
            for output in &cell.outputs {
                let mut representations = Vec::new();
                for index in 0..output.output.representations.len() {
                    let stored = match page
                        .representation(cell.ordinal, output.slot, index)
                        .ok_or(SnapshotError::Invalid("missing live output evidence"))?
                    {
                        ValidatedRepresentationRef::Text(text) => {
                            StoredRepresentation::Text { text: text.into() }
                        }
                        ValidatedRepresentationRef::Markdown(value) => {
                            StoredRepresentation::Markdown {
                                content: value.canonical_content().clone(),
                                origin: page
                                    .representation_origin(cell.ordinal, output.slot, index)
                                    .ok_or(SnapshotError::Invalid("missing fragment attribution"))?
                                    .clone(),
                            }
                        }
                        ValidatedRepresentationRef::Html(value) => StoredRepresentation::Html {
                            content: value.canonical_content().clone(),
                        },
                        ValidatedRepresentationRef::Asset(asset) => StoredRepresentation::Asset {
                            asset: asset.clone(),
                        },
                    };
                    representations.push(stored);
                }
                slots.push(StoredSlot {
                    owning_cell: cell.ordinal,
                    slot: output.slot,
                    origin: page
                        .output_origin(cell.ordinal, output.slot)
                        .ok_or(SnapshotError::Invalid("missing output attribution"))?
                        .clone(),
                    representations,
                });
            }
        }
        Ok(Self {
            record: page.portable_record(),
            diagnostics: page.diagnostics().to_vec(),
            diagnostic_offset: page.execution_diagnostic_offset(),
            slots,
            extended_citations: !citation_inputs.is_empty(),
            citation_inputs,
        })
    }
}

impl Snapshot {
    /// Copy an executed workspace, retaining all output alternatives and evidence.
    ///
    /// Sources and staged assets are rechecked before this portable owner is
    /// returned. The execution owner may then discard its staging directory.
    pub fn from_executed(
        executed: &ExecutedWorkspace,
        resolved: &ResolvedWorkspace,
    ) -> Result<Self, SnapshotError> {
        executed.sources().revalidate()?;
        resolved.revalidate()?;
        let mut workspace = executed.workspace().clone();
        workspace.diagnostics = resolved.diagnostics().clone();
        let capture_paths = crate::releases::CapturePaths::observe(executed.sources(), resolved)?;
        if let Some(paths) = &capture_paths {
            paths.set_source_prefixes(&mut workspace)?;
        }
        let mut executions = executed.sources().bundles.executions.clone();
        for (id, page) in executed.executed_pages() {
            let citation_inputs = executed.sources().prepared_pages()[id]
                .citation_inputs
                .clone();
            executions.insert(
                id.clone(),
                StoredPage::capture(page.validated(), citation_inputs)?,
            );
        }
        let mut snapshot = Self {
            bundle: false,
            capture_paths,
            workspace,
            presentation: resolved.presentation.clone(),
            package_mounts: executed.sources().bundles.mounts.clone(),
            public_assets: resolved.public_assets.clone(),
            logo: resolved.logo().cloned(),
            logo_dark: resolved.logo_dark().cloned(),
            header_logo: resolved.header_logo().cloned(),
            header_logo_dark: resolved.header_logo_dark().cloned(),
            open_graph: resolved.open_graph().cloned(),
            components: resolved.components.clone(),
            documents: resolved.records().to_vec(),
            assets: resolved.assets().clone(),
            producer: env!("CARGO_PKG_VERSION").into(),
            executions,
            validated_outputs: BTreeMap::new(),
        };
        snapshot.validated_outputs = snapshot.validate()?;
        Ok(snapshot)
    }

    /// Outputs revalidated against current policies and snapshot-owned bytes.
    pub fn executed_page(&self, page: &str) -> Option<&ValidatedPage> {
        self.validated_outputs.get(page)
    }

    pub(super) fn restore_outputs(&self) -> Result<BTreeMap<String, ValidatedPage>, SnapshotError> {
        use super::validation::require;
        let mut restored = BTreeMap::new();
        let source_maps: BTreeMap<_, _> = self
            .documents
            .iter()
            .filter_map(|record| match &record.document {
                crate::validation::DocumentIdentity::Page { page } => {
                    Some((page, record.source_ranges.as_slice()))
                }
                _ => None,
            })
            .collect();
        for (id, stored) in &self.executions {
            let page = self
                .workspace
                .pages
                .get(id)
                .ok_or(SnapshotError::Invalid("execution page identity"))?;
            let PageKind::Authored { collection } = &page.kind else {
                return Err(SnapshotError::Invalid("execution on non-authored page"));
            };
            let declaration = self
                .workspace
                .content_collections
                .get(collection)
                .ok_or(SnapshotError::Invalid("execution collection"))?;
            require(
                stored.record.page.collection == *collection
                    && page.document.source_location.as_ref() == Some(&stored.record.page.source)
                    && stored.record.page.mode == declaration.execution.mode
                    && stored.record.page.format == declaration.format,
                "execution page association",
            )?;
            require(
                declaration.execution.engine
                    == Some(crate::configuration::ExecutionEngine::Jupyter),
                "Jupyter execution collection",
            )?;
            let raw = page
                .document
                .raw_source
                .as_ref()
                .ok_or(SnapshotError::Invalid("missing authored source"))?;
            let configuration = crate::configuration::ContentConfiguration {
                id: collection.clone(),
                owner: "project".into(),
                repository: declaration.repository.clone(),
                path: ".".into(),
                generate: None,
                mount: declaration.mount.clone(),
                format: declaration.format,
                navigation: declaration.navigation,
                incremental: Default::default(),
                execution: crate::configuration::ExecutionConfiguration {
                    mode: declaration.execution.mode,
                    engine: declaration.execution.engine,
                    kernel: declaration.execution.kernel.clone(),
                    julia_project: declaration
                        .execution
                        .julia_project
                        .as_ref()
                        .map(|path| path.as_str().into()),
                    declared_environment_inputs: Vec::new(),
                },
            };
            let ranges = source_maps.get(id).copied().unwrap_or_default();
            let mode = cross_references::retained_mode(&page.document.document.blocks);
            let resource_target = includes::resource_targets(
                declaration.format,
                raw,
                &stored.record.page.source,
                ranges,
            );
            let parsed = prepare_document_with_resources(
                raw,
                &configuration,
                &|target, span| resource_target(target, span).unwrap_or_else(|| target.to_owned()),
                mode,
            )
            .map_err(|_| SnapshotError::Invalid("execution configuration"))?;
            let preparation = parsed
                .preparation
                .ok_or(SnapshotError::Invalid("authored preparation"))?;
            let context = AuthoredOutputContext::new(
                stored.record.page.source.clone(),
                collection.clone(),
                preparation.authored_anchors,
            );
            let request = PageExecutionRequest {
                page: stored.record.page.clone(),
                kernel: declaration
                    .execution
                    .kernel
                    .clone()
                    .ok_or(SnapshotError::Invalid("missing kernel declaration"))?,
                defaults: preparation.defaults,
                cells: preparation.cells,
                declared_environment_inputs: Vec::new(),
            };
            let prepared = PreparedExecution::checked_with_mode(
                request,
                raw.as_bytes().to_vec(),
                context,
                mode,
            )
            .map_err(|_| SnapshotError::Invalid("prepared execution inputs"))?;
            let mut projected = parsed.parsed.document;
            crate::assembly::citations::restore(
                &mut projected,
                &stored.citation_inputs,
                stored.extended_citations,
            )
            .map_err(|_| SnapshotError::Invalid("execution document citations"))?;
            let checked = stored.restore(&prepared, &self.assets)?;
            require(
                crate::documents::project_outputs(&mut projected.blocks, &checked)
                    && matches_projection(
                        projected,
                        &page.document.document,
                        stored.record.cells.iter().map(|cell| &cell.options),
                    ),
                "execution document projection",
            )?;
            restored.insert(id.clone(), checked);
        }
        for (id, page) in &self.workspace.pages {
            if !restored.contains_key(id) {
                require(
                    no_outputs(&page.document.document.blocks),
                    "outputs lack validation evidence",
                )?;
            }
        }
        for package in self.workspace.packages.values() {
            for item in package.items.values() {
                if let Some(document) = &item.documentation {
                    require(
                        no_outputs(&document.document.blocks),
                        "execution in API documentation",
                    )?;
                }
            }
        }
        for concept in self.workspace.concepts.values() {
            if let Some(document) = &concept.documentation {
                require(
                    no_outputs(&document.document.blocks),
                    "execution in concept documentation",
                )?;
            }
        }
        Ok(restored)
    }
}

// Older snapshots retained explicit captions but no panel identifiers.
// Only allow the complete pre-panel projection, never edited or partial IDs.
pub(super) fn matches_projection<'a>(
    mut projected: crate::ir::Document,
    stored: &crate::ir::Document,
    mut options: impl Iterator<Item = &'a crate::execution::EffectiveCellOptions>,
) -> bool {
    if projected == *stored {
        return true;
    }
    if options.any(|o| {
        o.presentation
            .as_ref()
            .is_some_and(|p| p.auto_subcaptions || p.table_subcaptions.is_some())
    }) {
        return false;
    }
    crate::documents::documenter::rewrite(&mut projected.blocks, &mut |block| match block {
        Block::CodeCell(cell) => cell.subfigures.clear(),
        Block::Container {
            kind: crate::ir::DocumentContainerKind::GeneratedOutput,
            blocks,
            ..
        } => {
            for block in blocks {
                if let Block::Paragraph { inlines, .. } = block
                    && let [crate::ir::Inline::Image { attributes, .. }] = inlines.as_mut_slice()
                {
                    attributes.identifier = None;
                }
            }
        }
        _ => {}
    });
    projected == *stored
}

fn cells(blocks: &[Block], visit: &mut impl FnMut(&CodeCell)) {
    for block in blocks {
        match block {
            Block::CodeCell(cell) => visit(cell),
            Block::BlockQuote { blocks, .. }
            | Block::Container { blocks, .. }
            | Block::Component { blocks, .. }
            | Block::Tabset { blocks, .. }
            | Block::Callout { blocks, .. } => cells(blocks, visit),
            Block::List { items, .. } => {
                for item in items {
                    cells(&item.blocks, visit);
                }
            }
            Block::Table { rows, .. } => {
                for row in rows {
                    for cell in &row.cells {
                        cells(&cell.blocks, visit);
                    }
                }
            }
            _ => {}
        }
    }
}
fn no_outputs(blocks: &[Block]) -> bool {
    let mut empty = true;
    cells(blocks, &mut |cell| {
        empty &= cell.outputs.is_empty() && cell.subfigures.is_empty() && cell.subtables.is_empty()
    });
    empty
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::documents::{AuthoredFormat, parse_authored_document};
    use crate::execution::EffectiveCellOptions;

    #[test]
    fn legacy_projection_allows_omitted_but_not_partial_or_changed_panel_ids() {
        let legacy = parse_authored_document(
            "```{python}\n#| label: fig-demo\n#| fig-subcap: [First, Second]\nplot()\n```\n",
            AuthoredFormat::Qmd,
        )
        .document;
        let projected = |ids: &[&str]| {
            let mut document = legacy.clone();
            let [Block::CodeCell(cell)] = document.blocks.as_mut_slice() else {
                panic!("expected executable cell");
            };
            cell.subfigures = ids.iter().map(|id| id.to_string()).collect();
            document
        };
        let current = projected(&["fig-demo-1", "fig-demo-2"]);
        let mut options = EffectiveCellOptions::default();
        options.fig_subcap.value = vec!["First".into(), "Second".into()];
        assert!(matches_projection(
            current.clone(),
            &legacy,
            [&options].into_iter()
        ));
        for invalid in [
            projected(&["fig-demo-1"]),
            projected(&["fig-demo-2", "fig-demo-1"]),
        ] {
            assert!(!matches_projection(
                current.clone(),
                &invalid,
                [&options].into_iter()
            ));
        }
        options.fig_subcap.value.clear();
        options
            .presentation
            .get_or_insert_default()
            .auto_subcaptions = true;
        assert!(!matches_projection(
            current,
            &legacy,
            [&options].into_iter()
        ));
    }
}
