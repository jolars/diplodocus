use super::*;
use crate::diagnostics::DiagnosticEntity;
use crate::documents::{
    AuthoredFormat, document_title, prepare_collection_document_with_resources,
};
use crate::ir::{
    Block, ContentCollection, ContentOwner, Document, DocumentFormat, Page, PageKind, Provenance,
    ProvenanceActivity, SourcedDocument, SpannedString,
};
use crate::provenance::builtin_tools;

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct CachedPreparation {
    parsed: crate::documents::DocumentParse,
    preparation: Option<QmdPreparation>,
    included_resource_targets: std::collections::BTreeSet<String>,
}

pub(super) async fn assemble(
    configuration: &WorkspaceConfiguration,
    paths: &ResolvedWorkspacePaths,
    workspace: &mut Workspace,
    selections: &mut DeclaredSourceInputs,
    observed: &mut ObservedInputs,
    package_document_count: usize,
    context: DiscoveryContext<'_, '_>,
) -> Result<(BTreeMap<String, PreparedPage>, crate::reporting::Stage), AssemblyError> {
    let mut pages = BTreeMap::new();
    let mut seen = std::collections::BTreeSet::new();
    let mut selected_collections = Vec::new();
    for (index, collection) in configuration.content.iter().enumerate() {
        let resolved = &paths.content[index];
        let repository = &paths.repositories[resolved.repository_index];
        let owner = if collection.owner == "project" {
            ContentOwner::Project
        } else {
            ContentOwner::Package {
                package: collection.owner.clone(),
            }
        };
        workspace.content_collections.insert(
            collection.id.clone(),
            ContentCollection {
                owner: owner.clone(),
                repository: collection.repository.clone(),
                path: relative(&resolved.path, &repository.path)?,
                mount: collection.mount.clone(),
                format: collection.format,
                navigation: collection.navigation,
                execution: crate::ir::ExecutionConfiguration {
                    mode: collection.execution.mode,
                    engine: collection.execution.engine,
                    kernel: collection.execution.kernel.clone(),
                    julia_project: resolved
                        .julia_project
                        .as_ref()
                        .map(|path| {
                            repository
                                .source_location(path, None)
                                .map(|location| location.path)
                        })
                        .transpose()?,
                    declared_environment_inputs: collection
                        .execution
                        .declared_environment_inputs
                        .iter()
                        .map(|path| {
                            crate::paths::portable_relative_path(
                                &paths.configuration_directory,
                                "declared_environment_inputs",
                                path,
                            )
                            .map_err(AssemblyError::from)
                        })
                        .collect::<Result<Vec<_>, _>>()?
                        .into_iter()
                        .chain(
                            resolved
                                .julia_environment_inputs
                                .iter()
                                .map(|path| {
                                    repository
                                        .source_location(path, None)
                                        .map(|location| location.path)
                                })
                                .collect::<Result<Vec<_>, _>>()?,
                        )
                        .collect(),
                },
            },
        );
        let mut selected = Vec::new();
        if resolved.generator.is_some() {
            let path = &resolved.path;
            let filename = path.file_name().expect("validated generated filename");
            let location = SourceLocation {
                repository: repository.id.clone(),
                path: portable(path.strip_prefix(&repository.path).expect("contained page"))?,
                span: None,
            };
            selected.push((PathBuf::from(filename), path.clone(), location));
            selections.content.insert(collection.id.clone(), Vec::new());
            selected_collections.push((index, owner, selected));
            continue;
        }
        let files = discover(&resolved.path, collection.format, repository)?;
        for relative in &files {
            let declared = resolved.source_root.join(relative);
            let location = repository.source_location(&declared, None)?;
            let path = repository.path.join(location.path.as_str());
            // Explicit overview files have one route, even when a collection contains them.
            if paths.packages.iter().any(|package| {
                package.overview.as_ref() == Some(&path)
                    && !(collection.owner == package.id
                        && collection.mount.is_empty()
                        && relative.with_extension("html") == Path::new("index.html"))
            }) {
                continue;
            }
            let key = (location.repository.clone(), location.path.clone());
            if collection.id.starts_with("rmd-vignettes:") && seen.contains(&key) {
                continue;
            }
            seen.insert(key);
            selected.push((relative.clone(), path, location));
        }
        selections.content.insert(collection.id.clone(), files);
        selected_collections.push((index, owner, selected));
    }

    let total = selected_collections
        .iter()
        .map(|(_, _, selected)| selected.len())
        .sum::<usize>()
        + package_document_count;
    let mut progress = context
        .reporting
        .stage("Reading documentation", Some(total));
    for (index, owner, selected) in selected_collections {
        let collection = &configuration.content[index];
        let resolved = &paths.content[index];
        let repository = &paths.repositories[resolved.repository_index];
        let preparation_cache = resolved
            .generator
            .is_none()
            .then(|| crate::incremental::content_preparation_context(configuration, paths, index))
            .flatten();
        for (relative, path, location) in selected {
            progress.item(&format!(
                "{}:{}",
                location.repository,
                location.path.as_str()
            ));
            let (expanded, origin, source_fingerprint) =
                if let Some(executable) = &resolved.generator {
                    let text = super::generated_pages::read(
                        collection,
                        executable,
                        &repository.path,
                        context.config_name,
                        context.deadlines,
                        context.cancellation,
                    )
                    .await?;
                    (
                        super::includes::Expanded {
                            text,
                            ranges: Vec::new(),
                            inputs: Vec::new(),
                        },
                        DiagnosticSource::Configuration {
                            path: context.config_name.clone(),
                        },
                        None,
                    )
                } else {
                    let text = fs::read_to_string(&path)?;
                    let fingerprint = fingerprint_bytes(text.as_bytes());
                    observe(observed, &location, fingerprint.clone())?;
                    (
                        super::includes::expand(
                            &text,
                            &path,
                            &resolved.source_root,
                            repository,
                            collection.format,
                        )?,
                        source(&location),
                        Some(fingerprint),
                    )
                };
            for (input, content) in &expanded.inputs {
                observe(observed, input, fingerprint_bytes(content.as_bytes()))?;
                selections
                    .package_documentation
                    .entry(repository.id.clone())
                    .or_default()
                    .push(PathBuf::from(input.path.as_str()));
            }
            let text = expanded.text;
            let relative = portable(&relative)?;
            let cache_key = preparation_cache.as_ref().map(|(_, build, supplemental)| {
                crate::incremental::key(&(
                    "authored-preparation-v1",
                    build,
                    collection,
                    &location,
                    &relative,
                    source_fingerprint.as_ref().expect("file preparation"),
                    fingerprint_bytes(text.as_bytes()),
                    &expanded.ranges,
                    supplemental,
                ))
            });
            let cached = preparation_cache
                .as_ref()
                .zip(cache_key.as_ref())
                .filter(|((_, _, supplemental), _)| supplemental.verify())
                .and_then(|((store, _, _), key)| store.load("authored-preparation", key));
            if preparation_cache.is_some() {
                context.reporting.cache(
                    "authored-preparation",
                    &format!("{}:{}", collection.id, relative.as_str()),
                    cached.is_some(),
                    cached
                        .is_none()
                        .then_some("Source or preparation inputs changed."),
                );
            }
            let prepared: CachedPreparation = if let Some(cached) = cached {
                cached
            } else {
                let included_resource_targets =
                    std::cell::RefCell::new(std::collections::BTreeSet::new());
                let prepared = prepare_collection_document_with_resources(
                    &text,
                    collection,
                    &|target, span| {
                        if let Some(rebased) = super::includes::resource_target(
                            target,
                            span,
                            &location,
                            &expanded.ranges,
                        ) {
                            included_resource_targets
                                .borrow_mut()
                                .insert(rebased.clone());
                            rebased
                        } else {
                            target.to_owned()
                        }
                    },
                )
                .map_err(|error| {
                    AssemblyError::Diagnostics(vec![error.to_diagnostic(&collection.id)])
                })?;
                let prepared = CachedPreparation {
                    parsed: prepared.parsed,
                    preparation: prepared.preparation,
                    included_resource_targets: included_resource_targets.into_inner(),
                };
                if !prepared
                    .parsed
                    .diagnostics
                    .iter()
                    .any(|diagnostic| diagnostic.severity == Severity::Error)
                    && let Some(((store, _, supplemental), key)) =
                        preparation_cache.as_ref().zip(cache_key.as_ref())
                    && supplemental.verify()
                {
                    let _ = store.save("authored-preparation", key, &prepared);
                }
                prepared
            };
            let mut parsed = prepared.parsed.with_context(
                origin.clone(),
                DiagnosticEntity::Document {
                    collection: collection.id.clone(),
                    path: relative.clone(),
                },
            );
            if resolved.generator.is_some() {
                assign_heading_identifiers(&mut parsed.document);
                for diagnostic in &mut parsed.diagnostics {
                    // The configuration names the producer and has no Markdown byte ranges.
                    diagnostic.span = None;
                }
            }
            if collection.format == AuthoredFormat::Rmd {
                let (_, mut diagnostics) = crate::documents::prepare_rmd_document(&text);
                for diagnostic in &mut diagnostics {
                    diagnostic.source = Some(source(&location));
                    diagnostic.related_entity = Some(DiagnosticEntity::Document {
                        collection: collection.id.clone(),
                        path: relative.clone(),
                    });
                }
                parsed.diagnostics.extend(diagnostics);
                for path in
                    super::rmarkdown::citations::inputs(&parsed.document, &path, repository)?
                {
                    let location = repository.source_location(&path, None)?;
                    observe(observed, &location, fingerprint_bytes(&fs::read(&path)?))?;
                    selections
                        .package_documentation
                        .entry(repository.id.clone())
                        .or_default()
                        .push(PathBuf::from(location.path.as_str()));
                }
                super::rmarkdown::citations::resolve(&mut parsed.document, &path, repository)?;
            }
            for diagnostic in &mut parsed.diagnostics {
                super::includes::remap(diagnostic, &expanded.ranges);
            }
            workspace.diagnostics.extend(parsed.diagnostics);
            // Length prefixes keep collection/path punctuation from aliasing another page.
            let id = format!(
                "page1:{}:{}:{}:{}",
                collection.id.len(),
                collection.id,
                relative.as_str().len(),
                relative.as_str()
            );
            let title =
                document_title(&parsed.document).unwrap_or_else(|| relative.as_str().to_owned());
            let mut tools = builtin_tools();
            if collection.format == AuthoredFormat::Documenter {
                tools.insert(
                    "fatou-parser".into(),
                    crate::extractors::julia::FATOU_VERSION.into(),
                );
            }
            workspace.pages.insert(
                id.clone(),
                Page {
                    owner: owner.clone(),
                    kind: PageKind::Authored {
                        collection: collection.id.clone(),
                    },
                    title,
                    document: SourcedDocument {
                        document: parsed.document,
                        source_format: DocumentFormat::Authored {
                            format: collection.format,
                        },
                        source_location: resolved.generator.is_none().then(|| location.clone()),
                        generated_source: None,
                        raw_source: Some(text.clone()),
                        provenance: vec![Provenance {
                            activity: ProvenanceActivity::Declaration,
                            source: Some(origin),
                            span: None,
                            tools,
                        }],
                    },
                },
            );
            pages.insert(
                id,
                PreparedPage {
                    source_ranges: expanded.ranges,
                    included_resource_targets: prepared.included_resource_targets,
                    source: text,
                    path,
                    relative,
                    location,
                    collection: index,
                    preparation: prepared.preparation,
                },
            );
            progress.advance();
        }
    }
    Ok((pages, progress))
}

pub(super) fn discover(
    root: &Path,
    format: AuthoredFormat,
    repository: &crate::paths::ResolvedRepositoryPaths,
) -> Result<Vec<PathBuf>, AssemblyError> {
    fn visit(
        root: &Path,
        directory: &Path,
        format: AuthoredFormat,
        repository: &crate::paths::ResolvedRepositoryPaths,
        files: &mut Vec<PathBuf>,
    ) -> Result<(), AssemblyError> {
        if crate::generated_storage::is_reserved(directory) {
            return Ok(());
        }
        let mut entries = fs::read_dir(directory)?.collect::<Result<Vec<_>, _>>()?;
        entries.sort_by_key(fs::DirEntry::file_name);
        for entry in entries {
            if entry.file_name() == ".git" || crate::generated_storage::is_reserved(&entry.path()) {
                continue;
            }
            let path = entry.path();
            let kind = entry.file_type()?;
            if kind.is_symlink() {
                // Directory links can introduce cycles and undeclared traversal.
                if fs::metadata(&path)?.is_dir() {
                    return Err(AssemblyError::Diagnostics(vec![diagnostic(
                        DiagnosticCode::SourcePathOutsideBoundary,
                        "Authored discovery does not follow directory symlinks.",
                    )]));
                }
            }
            if kind.is_dir() {
                visit(root, &path, format, repository, files)?;
            } else if format.matches_path(&path) {
                if !fs::metadata(&path)?.is_file() {
                    return Err(AssemblyError::Diagnostics(vec![diagnostic(
                        DiagnosticCode::SourcePathWrongType,
                        "An authored page must be a regular file.",
                    )]));
                }
                let location = repository.source_location(&path, None)?;
                let canonical = repository.path.join(location.path.as_str());
                if crate::generated_storage::is_generated_file(&canonical) {
                    continue;
                }
                files.push(
                    path.strip_prefix(root)
                        .expect("walk beneath root")
                        .to_owned(),
                );
            }
        }
        Ok(())
    }
    if root.is_file() {
        repository.source_location(root, None)?;
        if crate::generated_storage::is_generated_file(root)
            || crate::generated_storage::is_reserved(root)
        {
            return Ok(vec![]);
        }
        return Ok(vec![PathBuf::from(
            root.file_name().expect("authored file name"),
        )]);
    }
    let mut files = vec![];
    visit(root, root, format, repository, &mut files)?;
    files.sort();
    Ok(files)
}

pub(super) use crate::documents::inline_text;
pub(super) fn assign_heading_identifiers(document: &mut Document) {
    let mut identifiers = crate::validation::document_anchors(&document.blocks);
    identifiers.extend(["main", "search", "search-results"].map(str::to_owned));
    heading_identifiers(&mut document.blocks, &mut identifiers);
}

fn heading_identifiers(blocks: &mut [Block], identifiers: &mut std::collections::BTreeSet<String>) {
    for block in blocks {
        match block {
            Block::Heading {
                inlines,
                attributes,
                span,
                ..
            } if attributes.identifier.is_none() => {
                let label = inline_text(inlines);
                let slug = label
                    .to_lowercase()
                    .split(|character: char| !character.is_alphanumeric())
                    .filter(|part| !part.is_empty())
                    .collect::<Vec<_>>()
                    .join("-");
                let base = if slug.is_empty() { "section" } else { &slug };
                let mut identifier = base.to_owned();
                let mut suffix = 2;
                while !identifiers.insert(identifier.clone()) {
                    identifier = format!("{base}-{suffix}");
                    suffix += 1;
                }
                attributes.identifier = Some(SpannedString {
                    value: identifier,
                    span: *span,
                });
            }
            Block::BlockQuote { blocks, .. }
            | Block::Container { blocks, .. }
            | Block::Component { blocks, .. }
            | Block::Tabset { blocks, .. }
            | Block::Callout { blocks, .. } => heading_identifiers(blocks, identifiers),
            Block::List { items, .. } => {
                for item in items {
                    heading_identifiers(&mut item.blocks, identifiers);
                }
            }
            Block::Table { rows, .. } => {
                for row in rows {
                    for cell in &mut row.cells {
                        heading_identifiers(&mut cell.blocks, identifiers);
                    }
                }
            }
            _ => {}
        }
    }
}
