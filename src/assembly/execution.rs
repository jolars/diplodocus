use super::*;
use crate::execution::identity::RepositoryFile;
use crate::execution::{
    ExecutionContext, ExecutionEngine, ExecutionPage, JupyterEngine, PageExecutionRequest,
};
use crate::ir::Block;
use crate::provenance::PANACHE_VERSION;

impl WorkspaceSources {
    /// Execute eligible pages only when the current command authorizes execution.
    ///
    /// Static errors have already stopped assembly. This operation starts a fresh
    /// supervised engine session per eligible page, retains validation evidence,
    /// and rechecks all selected workspace inputs after the final page. Failure
    /// or dropping the future discards the entire attempt's staged assets.
    ///
    /// # Errors
    /// Returns execution, changed-input, or staging failures without a partial
    /// workspace. Cleanup failure retains the original cause.
    pub async fn execute(
        mut self,
        mut options: WorkspaceExecution<'_>,
    ) -> Result<ExecutedWorkspace, AssemblyError> {
        check_cancellation(&mut options.cancellation).await?;
        self.execute_guide_examples(options.deadlines, &mut options.cancellation)
            .await?;
        self.execute_jupyter(options).await
    }

    pub(crate) async fn execute_jupyter(
        mut self,
        mut options: WorkspaceExecution<'_>,
    ) -> Result<ExecutedWorkspace, AssemblyError> {
        check_cancellation(&mut options.cancellation).await?;
        let mut staging: Option<tempfile::TempDir> = None;
        let mut pages = BTreeMap::new();
        let timing = self.reporting.phase(Phase::Examples, None, None);
        let result = async {
            let repositories: BTreeMap<_, _> = self
                .paths
                .repositories
                .iter()
                .map(|r| (r.id.clone(), r.path.clone()))
                .collect();
            let mut order: Vec<_> = self
                .prepared_pages
                .iter()
                .filter(|(_, page)| self.jupyter_page(page))
                .collect();
            order.sort_by_key(|(_, page)| (page.collection, &page.relative));
            // Empty runs still verify inputs at completion. Only a run that
            // can start a kernel needs a separate check before execution.
            if !order.is_empty() {
                self.revalidate()?;
            }
            let mut progress = self
                .reporting
                .stage("Executing QMD pages", Some(order.len()));
            for (id, page) in order {
                check_cancellation(&mut options.cancellation).await?;
                let Some(preparation) = page.preparation.as_ref().filter(|p| p.execution_eligible)
                else {
                    continue;
                };
                progress.item(&format!(
                    "{}:{}",
                    page.location.repository,
                    page.relative.as_str()
                ));
                let collection = &self.configuration.content[page.collection];
                let repository_root = &repositories[&collection.repository];
                let declared = collection
                    .execution
                    .declared_environment_inputs
                    .iter()
                    .map(|path| {
                        RepositoryFile::new(&collection.repository, path).map_err(|_| {
                            AssemblyError::inputs_changed(
                                "execution input path validation",
                                path.display().to_string(),
                            )
                        })
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let mut engine = JupyterEngine::new(repositories.clone(), declared)
                    .with_source_root(self.paths.content[page.collection].source_root.clone());
                let cache_context = crate::incremental::content_context(
                    &self.configuration,
                    &self.paths,
                    page.collection,
                );
                if !crate::incremental::bypassed()
                    && collection.incremental.cache != crate::configuration::IncrementalCache::Off
                    && (!crate::incremental::enabled() || cache_context.is_some())
                {
                    let mut root = self
                        .paths
                        .configuration_directory
                        .join(".diplodocus/cache/execution");
                    if let Some((_, build, inputs)) = cache_context {
                        if collection.owner != "project"
                            || collection.incremental != Default::default()
                        {
                            root = root.join(crate::incremental::key(&(build, &inputs)).value);
                        }
                        self.cache_observations.push(inputs);
                    }
                    engine = engine.with_cache_root(root);
                }
                let request = PageExecutionRequest {
                    page: ExecutionPage {
                        source: page.location.clone(),
                        collection: collection.id.clone(),
                        working_directory: relative(
                            page.path.parent().expect("authored file parent"),
                            repository_root,
                        )?,
                        source_fingerprint: fingerprint_bytes(page.source.as_bytes()),
                        format: collection.format,
                        mode: collection.execution.mode,
                        page_veto: preparation.page_veto,
                        parser_version: PANACHE_VERSION.into(),
                        qmd_policy: "qmd-mvp-v1".into(),
                    },
                    kernel: collection
                        .execution
                        .kernel
                        .clone()
                        .expect("validated execution configuration"),
                    defaults: preparation.defaults.clone(),
                    cells: preparation.cells.clone(),
                    declared_environment_inputs: self.evidence.declared_environment_inputs
                        [&collection.id]
                        .clone(),
                };
                if staging.is_none() {
                    staging = Some(
                        tempfile::Builder::new()
                            .prefix("diplodocus-workspace-")
                            .tempdir_in(options.staging_parent)?,
                    );
                }
                let context = ExecutionContext {
                    repository_root: repository_root.clone(),
                    page_path: page.path.clone(),
                    asset_staging_directory: staging.as_ref().unwrap().path().join("assets"),
                    deadlines: options.deadlines,
                    cancellation: Box::pin(&mut options.cancellation),
                };
                let result =
                    engine
                        .execute_page(context, &request)
                        .await
                        .map_err(|mut failure| {
                            for diagnostic in failure
                                .diagnostics
                                .iter_mut()
                                .chain(&mut failure.cleanup_diagnostics)
                            {
                                remap_diagnostic(diagnostic, page);
                            }
                            failure
                        })?;
                let record = result.validated().record();
                let document = &mut self
                    .workspace
                    .pages
                    .get_mut(id)
                    .expect("assembled page")
                    .document;
                let mut ordinal = 0;
                project(&mut document.document.blocks, &record.cells, &mut ordinal);
                debug_assert_eq!(ordinal, record.cells.len());
                if let Some(provenance) = &record.provenance {
                    document.provenance.push(provenance.execution.clone());
                }
                self.workspace
                    .diagnostics
                    .extend(record.diagnostics.iter().cloned().map(|mut diagnostic| {
                        remap_diagnostic(&mut diagnostic, page);
                        diagnostic
                    }));
                pages.insert(id.clone(), result);
                progress.advance();
            }
            self.revalidate()?;
            check_cancellation(&mut options.cancellation).await?;
            progress.finish();
            Ok::<(), AssemblyError>(())
        }
        .await;
        match result {
            Ok(()) => {
                timing.finish();
                Ok(ExecutedWorkspace {
                    sources: self,
                    pages,
                    staging,
                })
            }
            Err(mut error) => {
                if let AssemblyError::Execution(failure) = &mut error {
                    failure
                        .diagnostics
                        .splice(0..0, self.workspace.diagnostics.iter().cloned());
                }
                drop(pages);
                if let Some(staging) = staging
                    && let Err(source) = staging.close()
                {
                    return Err(AssemblyError::Cleanup {
                        cause: Box::new(error),
                        source,
                    });
                }
                Err(error)
            }
        }
    }
}

fn remap_diagnostic(diagnostic: &mut Diagnostic, page: &PreparedPage) {
    if diagnostic.source == Some(source(&page.location)) {
        super::includes::remap(diagnostic, &page.source_ranges);
    }
}

async fn check_cancellation(
    cancellation: &mut ExecutionCancellation<'_>,
) -> Result<(), AssemblyError> {
    tokio::select! {
        biased;
        _ = cancellation => Err(AssemblyError::Cancelled),
        _ = std::future::ready(()) => Ok(()),
    }
}

fn project(
    blocks: &mut [Block],
    cells: &[crate::execution::CellExecutionResult],
    ordinal: &mut usize,
) {
    for block in blocks {
        match block {
            Block::CodeCell(cell) => {
                cell.outputs = cells[*ordinal]
                    .outputs
                    .iter()
                    .map(|output| output.output.clone())
                    .collect();
                *ordinal += 1;
            }
            Block::BlockQuote { blocks, .. }
            | Block::Container { blocks, .. }
            | Block::Component { blocks, .. }
            | Block::Tabset { blocks, .. }
            | Block::Callout { blocks, .. } => project(blocks, cells, ordinal),
            Block::List { items, .. } => {
                for item in items {
                    project(&mut item.blocks, cells, ordinal);
                }
            }
            Block::Table { rows, .. } => {
                for row in rows {
                    for cell in &mut row.cells {
                        project(&mut cell.blocks, cells, ordinal);
                    }
                }
            }
            _ => {}
        }
    }
}
