use super::*;
use std::fs;
use std::path::{Component, Path};

use crate::assembly::{WorkspaceExecution, WorkspaceSources};
use crate::execution::{ExecutionCancellation, ExecutionDeadlines};
use crate::rendering::RenderedSite;
use crate::reporting::{Event, Phase, Reporting};
use crate::site::Site;
use crate::snapshots::Snapshot;
use crate::validation::resolve_executed_workspace;

#[derive(Default)]
pub(super) struct AttemptState {
    pub writes: crate::assembly::r_native::GeneratedWrites,
    pub watch_inputs: Option<super::watching::SourceWatchInputs>,
    pub watch_sources: bool,
    pub preview: Option<super::preview_edits::PreviewSources>,
}

impl AttemptState {
    pub fn watching() -> Self {
        Self {
            watch_sources: true,
            ..Self::default()
        }
    }
}

pub(super) fn runtime() -> Result<tokio::runtime::Runtime, CommandError> {
    Ok(tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?)
}

pub(super) async fn freeze(
    config: PathBuf,
    guide: Option<PathBuf>,
    reporting: &Reporting,
) -> Result<(), CommandError> {
    let mut cancellation: ExecutionCancellation<'_> = Box::pin(super::watching::termination());
    let deadlines = ExecutionDeadlines::default();
    let mut sources =
        crate::assembly::assemble_for_check(&config, deadlines, &mut cancellation, reporting)
            .await?;
    sources.select_frozen(guide.as_deref())?;
    resolve_workspace(&sources)?;
    let staging = tempfile::tempdir()?;
    let executed = sources
        .execute(WorkspaceExecution {
            staging_parent: staging.path(),
            deadlines,
            cancellation,
        })
        .await?;
    let resolved = resolve_executed_workspace(&executed)?;
    resolved.revalidate()?;
    executed.publish_frozen(&resolved, &mut Default::default())?;
    executed.discard()?;
    Ok(())
}

pub(super) fn check_attempt(
    options: CheckOptions,
    reporting: &Reporting,
) -> Result<CheckReport, CommandError> {
    let mut sources = runtime()?.block_on(async {
        let mut cancellation: ExecutionCancellation<'_> = Box::pin(super::watching::termination());
        crate::assembly::assemble_for_check(
            &options.config,
            ExecutionDeadlines::default(),
            &mut cancellation,
            reporting,
        )
        .await
    })?;
    if sources.check_frozen() {
        let staging = tempfile::tempdir()?;
        let executed = runtime()?.block_on(sources.execute(WorkspaceExecution {
            staging_parent: staging.path(),
            deadlines: ExecutionDeadlines::default(),
            cancellation: Box::pin(super::watching::termination()),
        }))?;
        let resolved = resolve_executed_workspace(&executed)?;
        let mut diagnostics: Vec<_> = resolved.diagnostics().iter().cloned().collect();
        diagnostics.extend(Site::check_presentation(executed.sources(), &resolved)?);
        diagnostics.sort();
        executed.discard()?;
        return Ok(CheckReport { diagnostics });
    }
    reporting.run_phase(
        Phase::ReferenceResolution,
        "Validating documentation",
        || {
            let resolved = resolve_workspace(&sources)?;
            let mut diagnostics: Vec<_> = resolved.diagnostics().iter().cloned().collect();
            diagnostics.extend(Site::check_presentation(&sources, &resolved)?);
            diagnostics.sort();
            Ok(CheckReport { diagnostics })
        },
    )
}

/// Extract a snapshot with explicit execution limits and cooperative cancellation.
/// Cancellation is awaited through kernel cleanup before returning an error.
pub async fn extract_with(
    options: ExtractOptions,
    deadlines: ExecutionDeadlines,
    cancellation: ExecutionCancellation<'_>,
) -> Result<PathBuf, CommandError> {
    CommandRunner::default()
        .extract_with(options, deadlines, cancellation)
        .await
}

pub(super) async fn extract_attempt(
    options: ExtractOptions,
    site_output: Option<&Path>,
    deadlines: ExecutionDeadlines,
    cancellation: ExecutionCancellation<'_>,
    reporting: &Reporting,
) -> Result<PathBuf, CommandError> {
    extract_attempt_observed(
        options,
        site_output,
        deadlines,
        cancellation,
        reporting,
        &mut AttemptState::default(),
    )
    .await
}

pub(super) async fn extract_attempt_observed(
    options: ExtractOptions,
    site_output: Option<&Path>,
    deadlines: ExecutionDeadlines,
    cancellation: ExecutionCancellation<'_>,
    reporting: &Reporting,
    attempt: &mut AttemptState,
) -> Result<PathBuf, CommandError> {
    prepare_snapshot(
        options,
        site_output,
        deadlines,
        cancellation,
        reporting,
        attempt,
        true,
    )
    .await
    .map(|(path, _)| path)
}

pub(super) async fn prepare_snapshot(
    options: ExtractOptions,
    site_output: Option<&Path>,
    deadlines: ExecutionDeadlines,
    cancellation: ExecutionCancellation<'_>,
    reporting: &Reporting,
    attempt: &mut AttemptState,
    publish_snapshot: bool,
) -> Result<(PathBuf, Snapshot), CommandError> {
    let mut outputs = Vec::new();
    if let Some(site) = site_output {
        outputs.push(absolute(site)?);
    }
    if let Some(output) = &options.output {
        outputs.push(absolute(output)?);
    }
    let parent = options
        .config
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let configuration_directory = fs::canonicalize(parent)?;
    for destination in &outputs {
        protect_caches(&configuration_directory, destination)?;
    }
    let (output, snapshot) = crate::incremental::scope_outputs(
        outputs,
        prepare_snapshot_inner(
            options,
            site_output,
            deadlines,
            cancellation,
            reporting,
            attempt,
            publish_snapshot,
        ),
    )
    .await?;
    let snapshot = if publish_snapshot {
        reporting.run_phase(Phase::Publication, "Publishing snapshot", || {
            snapshot.publish_verified(&output)
        })?
    } else {
        snapshot
    };
    for diagnostic in &snapshot.workspace().diagnostics {
        reporting.emit(Event::Diagnostic(diagnostic));
    }
    Ok((output, snapshot))
}

async fn prepare_snapshot_inner(
    options: ExtractOptions,
    site_output: Option<&Path>,
    deadlines: ExecutionDeadlines,
    mut cancellation: ExecutionCancellation<'_>,
    reporting: &Reporting,
    attempt: &mut AttemptState,
    publish_snapshot: bool,
) -> Result<(PathBuf, Snapshot), CommandError> {
    crate::releases::verify_capture_start(&options.config)?;
    let mut sources = crate::assembly::assemble_for_extraction(
        &options.config,
        deadlines,
        &mut cancellation,
        reporting,
        &mut attempt.writes,
        false,
    )
    .await?;
    let protect_snapshot = publish_snapshot || options.output.is_some();
    let output = options.output.unwrap_or_else(|| {
        sources
            .paths()
            .configuration_directory
            .join(".diplodocus/documentation.sqlite")
    });
    if attempt.watch_sources {
        attempt.watch_inputs = Some(super::watching::SourceWatchInputs::capture(
            &sources,
            &absolute(site_output.unwrap_or(&output))?,
            reporting,
            attempt.watch_inputs.take(),
        ));
    }
    let resolved = reporting.run("Validating documentation", || {
        let timing = reporting.phase(Phase::ReferenceResolution, None, None);
        let resolved = resolve_workspace(&sources)?;
        timing.finish();
        if protect_snapshot {
            protect_sources(&sources, &resolved, &options.config, &output)?;
        }
        if let Some(site) = site_output {
            protect_sources(&sources, &resolved, &options.config, site)?;
            reject_overlap(site, &output)?;
        }
        Ok::<_, CommandError>(resolved)
    })?;
    if !publish_snapshot
        && sources.workspace().packages.is_empty()
        && sources.configuration().content.iter().all(|collection| {
            collection.format != crate::documents::AuthoredFormat::Rmd
                && collection.execution.mode == crate::configuration::ExecutionMode::Never
        })
    {
        // Without package or page execution, the initial resolution already
        // describes the preview. Snapshot construction still rechecks inputs.
        tokio::select! {
            biased;
            _ = &mut cancellation => return Err(AssemblyError::Cancelled.into()),
            _ = std::future::ready(()) => {}
        }
        let snapshot = reporting.run("Preparing snapshot", || {
            Snapshot::from_sources(&sources, &resolved)
        })?;
        if attempt.watch_sources {
            attempt.preview = super::preview_edits::PreviewSources::new(&sources, &resolved);
        }
        return Ok((output, snapshot));
    }
    drop(resolved);
    complete_api(&mut sources, deadlines, &mut cancellation).await?;
    sources
        .execute_guide_examples(deadlines, &mut cancellation)
        .await?;
    sources
        .execute_rmarkdown(deadlines, &mut cancellation)
        .await?;
    sources
        .execute_documenter_examples(deadlines, &mut cancellation)
        .await?;
    let snapshot = {
        // Execution staging can live inside a source tree when TMPDIR is set.
        let staging = tempfile::Builder::new()
            .prefix(crate::generated_storage::EXECUTION_TEMP_PREFIX)
            .tempdir()?;
        let executed = sources
            .execute_jupyter(WorkspaceExecution {
                staging_parent: staging.path(),
                deadlines,
                cancellation,
            })
            .await?;
        if attempt.watch_sources {
            attempt.watch_inputs = Some(super::watching::SourceWatchInputs::capture(
                executed.sources(),
                &absolute(site_output.unwrap_or(&output))?,
                reporting,
                attempt.watch_inputs.take(),
            ));
        }
        let resolved = reporting.run("Validating executed documentation", || {
            let timing = reporting.phase(Phase::ReferenceResolution, None, None);
            let resolved = resolve_executed_workspace(&executed)?;
            timing.finish();
            if protect_snapshot {
                protect_sources(executed.sources(), &resolved, &options.config, &output)?;
            }
            if let Some(site) = site_output {
                protect_sources(executed.sources(), &resolved, &options.config, site)?;
            }
            Ok::<_, CommandError>(resolved)
        })?;
        let snapshot = reporting.run("Preparing snapshot", || {
            let snapshot = Snapshot::from_executed(&executed, &resolved)?;
            crate::releases::finish_capture(executed.sources(), &attempt.writes)
                .map_err(crate::snapshots::SnapshotError::Io)?;
            Ok::<_, crate::snapshots::SnapshotError>(snapshot)
        })?;
        executed.publish_frozen(&resolved, &mut attempt.writes)?;
        if attempt.watch_sources && !publish_snapshot {
            attempt.preview =
                super::preview_edits::PreviewSources::new(executed.sources(), &resolved);
        }
        executed.discard()?;
        snapshot
    };
    Ok((output, snapshot))
}

pub(super) async fn build_attempt(
    options: &BuildOptions,
    deadlines: ExecutionDeadlines,
    cancellation: ExecutionCancellation<'_>,
    reporting: &Reporting,
) -> Result<RenderedSite, CommandError> {
    let (input, snapshot) = prepare_snapshot(
        ExtractOptions {
            config: options.config.clone(),
            output: None,
        },
        Some(&options.output),
        deadlines,
        cancellation,
        reporting,
        &mut AttemptState::default(),
        true,
    )
    .await?;
    reject_overlap(&options.output, &input)?;
    render_snapshot(
        &snapshot,
        &options.output,
        super::GenerateTrust {
            allow_components: true,
            allow_site_scripts: true,
        },
        reporting,
    )
}

pub(super) async fn release_attempt(
    mut options: ExtractOptions,
    site_output: Option<&Path>,
    index: Option<PathBuf>,
    reporting: &Reporting,
) -> Result<(PathBuf, Option<usize>), CommandError> {
    let index = crate::releases::index_path(&options.config, index);
    if site_output.is_none() && options.output.is_none() {
        options.output = Some(
            options
                .config
                .with_file_name(".diplodocus")
                .join("released-documentation.sqlite"),
        );
    }
    let destination = site_output
        .or(options.output.as_deref())
        .expect("release output");
    reject_overlap(destination, &index)?;
    reject_overlap(destination, &crate::releases::index_lock_path(&index))?;
    let plan = reporting.run("Reading confirmed releases", || {
        crate::releases::Plan::read(&options.config, index)
    })?;
    let destination = absolute(destination)?;
    if plan.protects_checkout_input(&destination, site_output.is_some())? {
        return Err(CommandError::InputOverlap);
    }
    for (input, entire_tree) in plan.protected_inputs(&destination) {
        if input.starts_with(&destination) || (entire_tree && destination.starts_with(&input)) {
            return Err(CommandError::InputOverlap);
        }
        match absolute(&input) {
            Ok(input)
                if input.starts_with(&destination)
                    || (entire_tree && destination.starts_with(&input)) =>
            {
                return Err(CommandError::InputOverlap);
            }
            Ok(_) => {}
            // The tagged tree supplies these files. A dangling development link
            // has no additional physical target to protect.
            Err(CommandError::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    let staging = crate::releases::tempdir()?;
    let mut cancellation: ExecutionCancellation<'_> = Box::pin(super::watching::termination());
    let imports = plan
        .prepare(staging.path(), &mut cancellation, reporting)
        .await?;
    for input in imports
        .values()
        .flat_map(|import| import.protected_inputs())
    {
        if input.starts_with(&destination) {
            return Err(CommandError::InputOverlap);
        }
    }
    let (path, snapshot) = crate::releases::with_imports(
        imports,
        prepare_snapshot(
            options,
            site_output,
            ExecutionDeadlines::default(),
            cancellation,
            reporting,
            &mut AttemptState::default(),
            false,
        ),
    )
    .await?;
    plan.verify()?;
    if let Some(output) = site_output {
        let rendered = render_site(
            &snapshot,
            super::GenerateTrust {
                allow_components: true,
                allow_site_scripts: true,
            },
            reporting,
        )?;
        let publication = reporting.phase(Phase::Publication, None, None);
        rendered.publish_checked(output, reporting, &Default::default(), || {
            plan.lock_publication()
        })?;
        publication.finish();
        Ok((output.into(), Some(rendered.page_count())))
    } else {
        reporting.run_phase(Phase::Publication, "Publishing release snapshot", || {
            snapshot
                .publish_checked(&path, || plan.lock_publication())
                .map(drop)
        })?;
        Ok((path, None))
    }
}

pub(super) fn generate_attempt(
    input: &Path,
    output: &Path,
    report_diagnostics: bool,
    trust: super::GenerateTrust,
    reporting: &Reporting,
) -> Result<RenderedSite, CommandError> {
    reject_overlap(output, input)?;
    let snapshot = reporting.run("Loading snapshot", || Snapshot::load(input))?;
    if report_diagnostics {
        for diagnostic in &snapshot.workspace().diagnostics {
            reporting.emit(Event::Diagnostic(diagnostic));
        }
    }
    render_snapshot(&snapshot, output, trust, reporting)
}

fn render_snapshot(
    snapshot: &Snapshot,
    output: &Path,
    trust: super::GenerateTrust,
    reporting: &Reporting,
) -> Result<RenderedSite, CommandError> {
    let rendered = render_site(snapshot, trust, reporting)?;
    let publication = reporting.phase(Phase::Publication, None, None);
    rendered.publish_reported(output, reporting)?;
    publication.finish();
    Ok(rendered)
}

fn render_site(
    snapshot: &Snapshot,
    trust: super::GenerateTrust,
    reporting: &Reporting,
) -> Result<RenderedSite, CommandError> {
    let site = reporting
        .run_phase(Phase::SitePreparation, "Preparing site", || {
            Site::new(snapshot)
        })?
        .with_components(trust.allow_components)
        .with_site_scripts(trust.allow_site_scripts);
    let rendering = reporting.phase(Phase::Rendering, None, None);
    let rendered = crate::rendering::render_reported(&site, true, reporting)?;
    rendering.finish();
    Ok(rendered)
}

pub(super) fn generate_fragments_attempt(
    input: &Path,
    output: &Path,
    map: Option<&Path>,
    reporting: &Reporting,
) -> Result<RenderedSite, CommandError> {
    reject_overlap(output, input)?;
    let snapshot = reporting.run("Loading snapshot", || Snapshot::load(input))?;
    let mut site = reporting.run_phase(Phase::SitePreparation, "Preparing site", || {
        Site::new(&snapshot)
    })?;
    if let Some(path) = map {
        reject_overlap(output, path)?;
        let urls = serde_json::from_slice(&fs::read(path)?)
            .map_err(|error| crate::site::SiteError::Route(format!("invalid URL map: {error}")))?;
        site = site.with_url_map(urls)?;
    }
    let rendering = reporting.phase(Phase::Rendering, None, None);
    let rendered = crate::rendering::render_reported(&site, false, reporting)?;
    rendering.finish();
    let publication = reporting.phase(Phase::Publication, None, None);
    rendered.publish_reported(output, reporting)?;
    publication.finish();
    Ok(rendered)
}

/// Resolve existing ancestors, including symlink aliases, without creating a path.
pub(super) fn absolute(path: &Path) -> Result<PathBuf, CommandError> {
    // The common case needs one lookup for the whole path. Walk its prefixes
    // only when resolving an incomplete path or preserving the fallback's error.
    #[cfg(unix)]
    if let Ok(resolved) = fs::canonicalize(path) {
        return Ok(resolved);
    }
    let absolute = if path.is_absolute() {
        path.to_owned()
    } else {
        std::env::current_dir()?.join(path)
    };
    let mut current = PathBuf::new();
    for part in absolute.components() {
        match part {
            Component::RootDir | Component::Prefix(_) => current.push(part.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                current.pop();
            }
            Component::Normal(name) => {
                current.push(name);
                match fs::symlink_metadata(&current) {
                    Ok(_) => current = fs::canonicalize(&current)?,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(e.into()),
                }
            }
        }
    }
    Ok(current)
}
pub(super) fn reject_overlap(output: &Path, input: &Path) -> Result<(), CommandError> {
    reject_overlap_with_resolved_output(&absolute(output)?, input)
}

fn reject_overlap_with_resolved_output(output: &Path, input: &Path) -> Result<(), CommandError> {
    if absolute(input)?.starts_with(output) {
        return Err(CommandError::InputOverlap);
    }
    Ok(())
}
fn protect_sources(
    sources: &crate::assembly::WorkspaceSources,
    resolved: &crate::validation::ResolvedWorkspace,
    config: &Path,
    output: &Path,
) -> Result<(), CommandError> {
    let destination = absolute(output)?;
    reject_overlap_with_resolved_output(&destination, config)?;
    protect_caches(&sources.paths().configuration_directory, &destination)?;
    for directory in resolved.public_directory_paths() {
        if destination.starts_with(directory) {
            return Err(CommandError::InputOverlap);
        }
    }

    for input in sources
        .input_paths()
        .chain(resolved.input_paths().map(Path::to_owned))
    {
        reject_overlap_with_resolved_output(&destination, &input)?;
    }
    for (declaration, package) in sources
        .configuration()
        .packages
        .iter()
        .zip(&sources.paths().packages)
    {
        if declaration.ecosystem == "r"
            && crate::assembly::r_native::native_source_path(&package.path, &destination)
        {
            return Err(crate::assembly::AssemblyError::Diagnostics(vec![
                crate::diagnostics::Diagnostic::new(
                    crate::diagnostics::DiagnosticCode::RMetadata,
                    crate::diagnostics::Severity::Error,
                    "Output must be outside native R input trees. Keep snapshots in a location such as `.diplodocus/documentation.sqlite`.",
                ),
            ]).into());
        }
    }
    // Reject replacement of a discovery root even if it is currently empty.
    for root in sources.paths().content.iter().map(|c| &c.path).chain(
        sources
            .paths()
            .packages
            .iter()
            .flat_map(|p| p.targets.iter().map(|t| &t.path)),
    ) {
        reject_overlap_with_resolved_output(&destination, root)?;
    }
    Ok(())
}

fn protect_caches(configuration_directory: &Path, destination: &Path) -> Result<(), CommandError> {
    let frozen = configuration_directory.join("_freeze");
    if destination.starts_with(&frozen) || frozen.starts_with(destination) {
        return Err(CommandError::InputOverlap);
    }
    // Compare reserved locations without inspecting disabled cache storage.
    for kind in [
        "execution",
        "rust",
        "incremental",
        "package-bundles",
        "releases",
    ] {
        let cache = configuration_directory.join(".diplodocus/cache").join(kind);
        if destination.starts_with(&cache) || cache.starts_with(destination) {
            return Err(CommandError::InputOverlap);
        }
    }
    Ok(())
}

async fn complete_api(
    sources: &mut WorkspaceSources,
    deadlines: ExecutionDeadlines,
    cancellation: &mut ExecutionCancellation<'_>,
) -> Result<(), CommandError> {
    sources
        .complete_package_metadata(deadlines, cancellation)
        .await?;
    sources
        .execute_api_examples(deadlines, cancellation)
        .await?;
    sources.execute_rd_examples(deadlines, cancellation).await?;
    Ok(())
}

pub(super) async fn export_bundle(
    options: BundleExportOptions,
    mut cancellation: ExecutionCancellation<'_>,
    reporting: &Reporting,
) -> Result<(), CommandError> {
    let destination = absolute(&options.output)?;
    reject_overlap(&options.output, &options.config)?;
    let parent = options
        .config
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    protect_caches(&fs::canonicalize(parent)?, &destination)?;
    let deadlines = ExecutionDeadlines::default();
    crate::incremental::scope_outputs(vec![destination], async {
        let mut sources = crate::assembly::assemble_for_extraction(
            &options.config,
            deadlines,
            &mut cancellation,
            reporting,
            &mut Default::default(),
            true,
        )
        .await?;
        let resolved = crate::validation::resolve_bundle(&sources)?;
        protect_sources(&sources, &resolved, &options.config, &options.output)?;
        complete_api(&mut sources, deadlines, &mut cancellation).await?;
        let resolved = crate::validation::resolve_bundle(&sources)?;
        protect_sources(&sources, &resolved, &options.config, &options.output)?;
        let bundle = Snapshot::from_bundle(&sources, &resolved)?;
        reporting.run_phase(Phase::Publication, "Publishing package bundle", || {
            bundle.publish(&options.output)
        })?;
        for diagnostic in &bundle.workspace().diagnostics {
            reporting.emit(Event::Diagnostic(diagnostic));
        }
        Ok(())
    })
    .await
}
