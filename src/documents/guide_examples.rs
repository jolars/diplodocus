//! Source selection and presentation shared by execution and snapshot validation.

use super::{AstNode, AuthoredFormat, CodeBlock, Flavor, ParserOptions, QmdPreparation, span};
use crate::configuration::{ExecutionEngine, ExecutionMode};
use crate::execution::PreparedCell;
use crate::ir::*;

pub(crate) struct Example {
    pub span: SourceSpan,
    pub language: String,
    pub package: String,
    pub code: String,
    pub warning: bool,
    pub message: bool,
    pub plot_size: [u32; 2],
    pub subcaptions: usize,
}

impl Example {
    pub(crate) fn matches_result(&self, result: &GuideExampleOutcome) -> bool {
        self.span == result.span
            && self.package == result.package
            && self.valid_figure_count(&result.outputs)
            && !result.runtime_version.trim().is_empty()
            && result.outputs.iter().all(|output| match output {
                DocumenterOutput::Text { .. } => true,
                DocumenterOutput::Image { asset, media_type } => {
                    self.language == "r"
                        && media_type == "image/png"
                        && asset.path.as_str()
                            == format!("guide-assets/sha256/{}.png", asset.fingerprint.value)
                }
            })
    }

    pub fn valid_figure_count(&self, outputs: &[DocumenterOutput]) -> bool {
        self.subcaptions == 0
            || self.subcaptions
                == outputs
                    .iter()
                    .filter(|o| matches!(o, DocumenterOutput::Image { .. }))
                    .count()
    }
}

// Preserve the existing device defaults unless the author supplies dimensions.
const DEFAULT_PLOT: [u32; 2] = [1000, 700];

pub(crate) fn enabled(collection: &ContentCollection) -> bool {
    matches!(collection.format, AuthoredFormat::Gfm | AuthoredFormat::Qmd)
        && collection.execution.mode == ExecutionMode::Execute
        && collection.execution.engine == Some(ExecutionEngine::Native)
}

pub(crate) fn plan(
    source: &str,
    qmd: Option<&QmdPreparation>,
    collection: &ContentCollection,
    workspace: &Workspace,
    available: impl Fn(&str) -> bool,
) -> Result<Vec<Example>, (SourceSpan, String)> {
    if !enabled(collection) {
        return Ok(Vec::new());
    }
    if let Some(qmd) = qmd {
        if !qmd.execution_eligible {
            return Ok(Vec::new());
        }
        return qmd
            .cells
            .iter()
            .filter(|cell| cell.options.execution.eval.value)
            .map(|cell| {
                let language = cell
                    .cell
                    .language
                    .as_deref()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let span = cell.cell.span;
                let package = select_package(
                    &language,
                    cell.options.package.as_deref(),
                    collection,
                    workspace,
                    &available,
                )
                .map_err(|message| (span, message))?;
                let settings = cell.options.presentation.as_deref();
                let plot_size = [
                    settings.and_then(|s| s.width).unwrap_or(DEFAULT_PLOT[0]),
                    settings.and_then(|s| s.height).unwrap_or(DEFAULT_PLOT[1]),
                ];
                if language == "r" && !crate::execution::assets::plot_fits(plot_size) {
                    return Err((
                        span,
                        "The requested plot exceeds the decoded image size limit.".into(),
                    ));
                }
                Ok(Example {
                    warning: cell.options.execution.warning.value,
                    message: cell.options.execution.message.value,
                    plot_size,
                    subcaptions: cell.options.fig_subcap.value.len(),
                    span,
                    language,
                    package,
                    code: cell.cell.source.clone(),
                })
            })
            .collect();
    }

    let mut options = ParserOptions::for_flavor(Flavor::Gfm);
    options.extensions.yaml_metadata_block = true;
    options.extensions.fenced_divs = true;
    options.extensions.header_attributes = true;
    let parsed = panache_parser::parse_document(source, Some(options));
    let mut examples = Vec::new();
    for code in parsed
        .document()
        .syntax()
        .descendants()
        .filter_map(CodeBlock::cast)
    {
        let Some(info) = code.info() else { continue };
        let info = info.syntax().text().to_string();
        let mut words = info.split_whitespace();
        let Some(language) = words.next() else {
            continue;
        };
        if words.next() != Some("run") {
            continue;
        }
        let location = span(code.syntax().text_range());
        let error = |message| (location, message);
        let selector = match words.next() {
            None => None,
            Some(word) => Some(
                word.strip_prefix("package=")
                    .filter(|id| !id.is_empty() && words.next().is_none())
                    .ok_or_else(|| error("Expected optionally one package=ID after run.".into()))?,
            ),
        };
        let language = language.to_ascii_lowercase();
        let package = select_package(&language, selector, collection, workspace, &available)
            .map_err(error)?;
        examples.push(Example {
            span: location,
            language,
            package,
            code: code.code_source(),
            warning: true,
            message: true,
            plot_size: DEFAULT_PLOT,
            subcaptions: 0,
        });
    }
    Ok(examples)
}

fn select_package(
    language: &str,
    selector: Option<&str>,
    collection: &ContentCollection,
    workspace: &Workspace,
    available: &impl Fn(&str) -> bool,
) -> Result<String, String> {
    if !matches!(language, "python" | "r") {
        return Err(format!(
            "Native guide execution does not support language {language:?}."
        ));
    }
    let eligible = |id: &str, package: &Package| {
        available(id)
            && package.ecosystem == language
            && package
                .extraction_targets
                .values()
                .any(|target| target.extractor == language)
    };
    let owner = match &collection.owner {
        ContentOwner::Project => None,
        ContentOwner::Package { package } => Some(package.as_str()),
    };
    if let Some(id) = selector.or(owner) {
        // A release capture contains only its owning package. Resolve explicit
        // sibling selections when the complete workspace is composed.
        if workspace.release_capture
            && selector.is_some()
            && owner.is_none_or(|owner| {
                owner != id
                    && owner
                        .rsplit_once('@')
                        .is_none_or(|(package, _)| package != id)
            })
            && !workspace.packages.contains_key(id)
        {
            return Ok(id.to_owned());
        }
        let selected = owner
            .filter(|owner| {
                workspace.logical_package(owner) == id
                    || (workspace.release_capture
                        && owner
                            .rsplit_once('@')
                            .is_some_and(|(package, _)| package == id))
            })
            .unwrap_or_else(|| workspace.package_instance(id));
        return workspace
            .packages
            .get(selected)
            .filter(|package| eligible(selected, package))
            .map(|_| selected.to_owned())
            .ok_or_else(|| {
                format!("Package {id} needs a compatible native {language} extraction target.")
            });
    }
    let mut matches = workspace.packages.iter().filter(|(id, package)| {
        eligible(id, package)
            && workspace
                .package_releases
                .get(*id)
                .is_none_or(|release| release.latest)
    });
    let Some((id, _)) = matches.next() else {
        return Err(format!(
            "No package has a native {language} extraction target."
        ));
    };
    if matches.next().is_some() {
        let option = if collection.format == AuthoredFormat::Qmd {
            "#| package: ID"
        } else {
            "package=ID"
        };
        return Err(format!(
            "Multiple {language} packages match. Select one with {option}."
        ));
    }
    Ok(id.clone())
}

pub(crate) fn prepare_retained(
    raw: &str,
    collection_id: &str,
    collection: &ContentCollection,
    source: &SourceLocation,
    ranges: &[IncludeSourceRange],
    blocks: &[Block],
) -> Result<super::PreparedDocument, crate::configuration::ExecutionConfigurationError> {
    use crate::configuration::{ContentConfiguration, ExecutionConfiguration};

    let configuration = ContentConfiguration {
        id: collection_id.to_owned(),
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
    let resource_target = super::includes::resource_targets(collection.format, raw, source, ranges);
    super::prepare_document_with_resources(
        raw,
        &configuration,
        &|target, span| resource_target(target, span).unwrap_or_else(|| target.to_owned()),
        super::cross_references::retained_mode(blocks),
    )
}

pub(crate) fn needs_composition(workspace: &Workspace, examples: &[Example]) -> bool {
    workspace.release_capture
        && examples
            .iter()
            .any(|example| !workspace.packages.contains_key(&example.package))
}

pub(crate) fn project(
    blocks: &mut [Block],
    qmd: Option<&QmdPreparation>,
    results: &[GuideExampleOutcome],
) -> bool {
    if let Some(qmd) = qmd {
        return project_qmd(blocks, qmd, results);
    }
    let mut matched = 0;
    super::documenter::rewrite(blocks, &mut |block| {
        let Block::CodeBlock { span, .. } = block else {
            return;
        };
        let Some(result) = results.get(matched).filter(|result| result.span == *span) else {
            return;
        };
        matched += 1;
        if result.outputs.is_empty() {
            return;
        }
        let span = *span;
        let output = result
            .outputs
            .iter()
            .map(|output| super::documenter::rendered_output(output, span))
            .collect();
        *block = Block::Container {
            kind: DocumentContainerKind::GeneratedChunk,
            identifier: None,
            blocks: vec![
                block.clone(),
                Block::Container {
                    kind: DocumentContainerKind::GeneratedOutput,
                    identifier: None,
                    blocks: output,
                    span,
                },
            ],
            span,
        };
    });
    matched == results.len()
}

fn project_qmd(
    blocks: &mut [Block],
    qmd: &QmdPreparation,
    results: &[GuideExampleOutcome],
) -> bool {
    let mut cells = qmd.cells.iter();
    let mut results = results.iter();
    let mut valid = true;
    super::documenter::rewrite(blocks, &mut |block| {
        let Block::CodeCell(cell) = block else {
            return;
        };
        let Some(prepared) = cells
            .next()
            .filter(|prepared| prepared.cell.span == cell.span)
        else {
            valid = false;
            return;
        };
        let outputs = if prepared.options.execution.eval.value {
            let Some(result) = results.next().filter(|result| result.span == cell.span) else {
                valid = false;
                return;
            };
            visible_outputs(Some(prepared), result)
        } else {
            &[]
        };
        let span = cell.span;
        let mut blocks = Vec::new();
        let listing = cell.scalar_option("lst-label");
        let caption = cell.scalar_option("lst-cap");
        let separate = listing.is_some() || caption.is_some();
        if prepared.options.execution.shows_source() {
            if let Some(value) = caption {
                blocks.push(Block::Paragraph {
                    inlines: vec![Inline::Text {
                        value: value.clone(),
                        span,
                    }],
                    span,
                });
            }
            blocks.push(Block::CodeBlock {
                presentation: None,
                language: cell.language.clone(),
                source: cell.source.clone(),
                source_segments: cell.source_segments.clone(),
                span,
            });
        }
        // Keep authored listing targets outside the opaque generated chunk.
        // Generated output cannot introduce its own document anchors.
        let source = separate.then(|| Block::Container {
            kind: DocumentContainerKind::CrossReference,
            identifier: listing.cloned(),
            blocks: std::mem::take(&mut blocks),
            span,
        });
        if !outputs.is_empty() {
            let mut figure = 0;
            blocks.push(Block::Container {
                kind: DocumentContainerKind::GeneratedOutput,
                identifier: None,
                blocks: outputs
                    .iter()
                    .map(|output| {
                        let mut block = super::documenter::rendered_output(output, span);
                        if let Block::Paragraph { inlines, .. } = &mut block
                            && let [
                                Inline::Image {
                                    alt, attributes, ..
                                },
                            ] = inlines.as_mut_slice()
                        {
                            attributes.identifier =
                                super::cross_references::panel_id(&prepared.options, figure)
                                    .map(|value| SpannedString { value, span });
                            figure += 1;
                            if let Some(value) = &prepared.options.fig_alt.value {
                                alt.push(Inline::Text {
                                    value: value.clone(),
                                    span,
                                });
                            }
                        }
                        block
                    })
                    .collect(),
                span,
            });
        }
        let chunk = Block::Container {
            kind: DocumentContainerKind::GeneratedChunk,
            identifier: prepared.options.label.value.clone(),
            blocks,
            span,
        };
        *block = match source {
            Some(source) => Block::Container {
                kind: DocumentContainerKind::CrossReference,
                identifier: None,
                blocks: vec![source, chunk],
                span,
            },
            None => chunk,
        };
    });
    valid && cells.next().is_none() && results.next().is_none()
}

pub(crate) fn visible_outputs<'a>(
    cell: Option<&PreparedCell>,
    result: &'a GuideExampleOutcome,
) -> &'a [DocumenterOutput] {
    if cell.is_none_or(|cell| cell.options.execution.shows_output()) {
        &result.outputs
    } else {
        &[]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(ecosystem: &str) -> Package {
        serde_json::from_value(serde_json::json!({
            "slug": ecosystem, "name": ecosystem, "ecosystem": ecosystem,
            "version": null, "repository": "repo", "path": null,
            "metadata_path": "metadata", "kind": "package", "visibility": "public",
            "extraction_targets": {"api": {"extractor": ecosystem, "path": null, "role": "public-api"}},
            "items": {}
        })).unwrap()
    }

    #[test]
    fn runnable_fences_resolve_only_in_enabled_collections() {
        let mut collection = ContentCollection {
            owner: ContentOwner::Project,
            repository: "repo".into(),
            path: None,
            mount: String::new(),
            format: super::super::AuthoredFormat::Gfm,
            navigation: Default::default(),
            execution: Default::default(),
        };
        let mut workspace = Workspace::default();
        let implicit = "```python run\nprint(1)\n```\n";
        assert!(
            plan(implicit, None, &collection, &workspace, |_| true)
                .unwrap()
                .is_empty()
        );
        collection.execution.mode = ExecutionMode::Execute;
        collection.execution.engine = Some(ExecutionEngine::Native);
        assert!(plan(implicit, None, &collection, &workspace, |_| true).is_err());
        workspace.packages.insert("first".into(), package("python"));
        let source = format!("```r\nstop()\n```\n\n{implicit}");
        let planned = plan(&source, None, &collection, &workspace, |_| true).unwrap();
        assert_eq!(planned.len(), 1);
        assert_eq!(planned[0].package, "first");
        assert_eq!(planned[0].code, "print(1)\n");

        workspace
            .packages
            .insert("second".into(), package("python"));
        assert!(plan(implicit, None, &collection, &workspace, |_| true).is_err());
        collection.owner = ContentOwner::Package {
            package: "first".into(),
        };
        assert_eq!(
            plan(implicit, None, &collection, &workspace, |_| true).unwrap()[0].package,
            "first"
        );
        let explicit = "```python run package=second\npass\n```\n";
        assert_eq!(
            plan(explicit, None, &collection, &workspace, |_| true).unwrap()[0].package,
            "second"
        );
        assert!(
            plan(
                &explicit.replace("python", "r"),
                None,
                &collection,
                &workspace,
                |_| true
            )
            .is_err()
        );
        assert!(
            plan(
                &explicit.replace("second", "missing"),
                None,
                &collection,
                &workspace,
                |_| true
            )
            .is_err()
        );
        assert!(
            plan(
                &explicit.replace("second", "second package=first"),
                None,
                &collection,
                &workspace,
                |_| true
            )
            .is_err()
        );
    }

    #[test]
    fn qmd_cells_resolve_packages_only_when_eligible() {
        let config = serde_saphyr::from_str(
            "id: guide\nowner: project\nrepository: repo\npath: docs\nmount: guide\nformat: qmd\nexecution: {mode: execute, engine: native}\n",
        )
        .unwrap();
        let collection = ContentCollection {
            owner: ContentOwner::Project,
            repository: "repo".into(),
            path: None,
            mount: "guide".into(),
            format: AuthoredFormat::Qmd,
            navigation: Default::default(),
            execution: ExecutionConfiguration {
                mode: ExecutionMode::Execute,
                engine: Some(ExecutionEngine::Native),
                ..Default::default()
            },
        };
        let mut workspace = Workspace::default();
        workspace.packages.insert("first".into(), package("python"));
        workspace
            .packages
            .insert("second".into(), package("python"));
        let plan_source = |source| {
            let prepared = super::super::prepare_collection_document(source, &config)
                .unwrap()
                .preparation
                .unwrap();
            plan(source, Some(&prepared), &collection, &workspace, |_| true)
        };
        assert!(matches!(
            plan_source("```{python}\npass\n```\n"),
            Err((_, message)) if message.contains("Multiple python")
        ));
        assert_eq!(
            plan_source("```{python}\n#| package: second\npass\n```\n").unwrap()[0].package,
            "second"
        );
        for source in [
            "---\nexecute: false\n---\n\n```{python}\n#| package: missing\npass\n```\n",
            "```{julia}\n#| eval: false\nerror()\n```\n",
        ] {
            assert!(plan_source(source).unwrap().is_empty());
        }
    }
}
