//! Verify that native guide results reproduce the published document.

use super::*;
use crate::configuration::{ContentConfiguration, ExecutionConfiguration};
use crate::documents::{guide_examples, includes, prepare_collection_document_with_resources};

pub(super) fn validate(
    snapshot: &Snapshot,
    documents: &BTreeMap<DocumentIdentity, &crate::validation::ResolvedDocument>,
    used_assets: &mut BTreeSet<String>,
) -> Result<(), SnapshotError> {
    let workspace = &snapshot.workspace;
    for (id, page) in &workspace.pages {
        let records: Vec<_> = page
            .document
            .provenance
            .iter()
            .filter_map(|record| match &record.activity {
                ProvenanceActivity::GuideExamples { input, examples } => Some((input, examples)),
                _ => None,
            })
            .collect();
        let declaration = match &page.kind {
            PageKind::Authored { collection } => {
                workspace.content_collections.get_key_value(collection)
            }
            _ => None,
        };
        let Some((collection_id, collection)) =
            declaration.filter(|(_, collection)| guide_examples::enabled(collection))
        else {
            require(records.is_empty(), "unexpected guide execution evidence")?;
            continue;
        };

        let raw = page
            .document
            .raw_source
            .as_ref()
            .ok_or(SnapshotError::Invalid("missing guide source"))?;
        let source = page
            .document
            .source_location
            .as_ref()
            .ok_or(SnapshotError::Invalid("missing guide source location"))?;
        let resolved = documents
            .get(&DocumentIdentity::Page { page: id.clone() })
            .ok_or(SnapshotError::Invalid("missing resolved guide"))?;
        let configuration = ContentConfiguration {
            id: collection_id.clone(),
            owner: match &collection.owner {
                ContentOwner::Project => "project".into(),
                ContentOwner::Package { package } => package.clone(),
            },
            repository: collection.repository.clone(),
            path: ".".into(),
            generate: None,
            mount: collection.mount.clone(),
            format: collection.format,
            navigation: collection.navigation,
            incremental: Default::default(),
            execution: ExecutionConfiguration {
                mode: collection.execution.mode,
                engine: collection.execution.engine,
                kernel: collection.execution.kernel.clone(),
                julia_project: collection
                    .execution
                    .julia_project
                    .as_ref()
                    .map(|path| path.as_str().into()),
                declared_environment_inputs: Vec::new(),
            },
        };
        let prepared =
            prepare_collection_document_with_resources(raw, &configuration, &|target, span| {
                includes::resource_target(target, span, source, &resolved.source_ranges)
                    .unwrap_or_else(|| target.to_owned())
            })
            .map_err(|_| SnapshotError::Invalid("guide execution configuration"))?;
        require(
            !prepared
                .parsed
                .diagnostics
                .iter()
                .any(|d| d.severity == Severity::Error),
            "guide preparation",
        )?;
        let qmd = prepared.preparation.as_ref();
        let plan = guide_examples::plan(raw, qmd, collection, workspace, |id| {
            // Only the selected checkouts are needed to verify persisted execution.
            records
                .first()
                .is_none_or(|(_, results)| results.iter().any(|result| result.package == id))
        })
        .map_err(|_| SnapshotError::Invalid("invalid guide execution selection"))?;
        if plan.is_empty() {
            require(records.is_empty(), "unexpected guide execution evidence")?;
            if qmd.is_some() {
                require(
                    prepared.parsed.document == page.document.document,
                    "guide document without execution",
                )?;
            }
            continue;
        }
        let [(input, examples)] = records.as_slice() else {
            return Err(SnapshotError::Invalid(
                "missing or duplicate guide execution evidence",
            ));
        };
        require(
            page.document.source_location.as_ref() == Some(&input.source)
                && input.fingerprint == fingerprint_bytes(raw.as_bytes())
                && plan.len() == examples.len(),
            "guide execution input association",
        )?;
        let mut cells = qmd.into_iter().flat_map(|qmd| {
            qmd.cells
                .iter()
                .filter(|cell| cell.options.execution.eval.value)
        });
        for (block, result) in plan.iter().zip(*examples) {
            let visible = guide_examples::visible_outputs(cells.next(), result);
            require(
                block.span == result.span
                    && block.package == result.package
                    && !result.runtime_version.trim().is_empty(),
                "guide execution result association",
            )?;
            for output in &result.outputs {
                if let DocumenterOutput::Image { asset, media_type } = output {
                    let stored = snapshot
                        .assets
                        .get(&asset.fingerprint.value)
                        .ok_or(SnapshotError::Invalid("missing guide image"))?;
                    require(
                        block.language == "r"
                            && media_type == "image/png"
                            && stored.media_type == *media_type
                            && stored.fingerprint == asset.fingerprint
                            && asset.path.as_str()
                                == format!("guide-assets/sha256/{}.png", asset.fingerprint.value),
                        "guide image association",
                    )?;
                    used_assets.insert(asset.fingerprint.value.clone());
                    if !visible.is_empty() {
                        require(
                            resolved.references.iter().any(|reference| {
                            reference.kind == ReferenceKind::Image
                                && reference.spelling == asset.path.as_str()
                                && matches!(&reference.target, ReferenceTarget::Asset { asset: target, fragment: None }
                                    if target.fingerprint == asset.fingerprint
                                        && target.path.as_str() == format!("content-assets/sha256/{}", asset.fingerprint.value))
                            }),
                            "guide image resolution association",
                        )?;
                    }
                }
            }
        }
        let mut document = prepared.parsed.document;
        require(
            guide_examples::project(&mut document.blocks, qmd, examples)
                && document == page.document.document,
            "guide execution document projection",
        )?;
    }
    Ok(())
}
