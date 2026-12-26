//! Assemble explicitly declared sources before reference validation and storage.
//!
//! Loading prepares authored content and resolves API declarations. Rust targets
//! use native compiler tooling, and C++ targets invoke Doxygen. R command
//! adapters generate documentation when configured and discover native APIs.
//! Extraction also completes native semantics and examples before publication.
//! These operations require current command authority from their caller and do
//! not publish a snapshot or site. The resulting IR still
//! needs document-reference, relationship-version, and asset validation before
//! publication; assembly is not a rendering trust token.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::configuration::{ConfigurationError, WorkspaceConfiguration, parse_configuration};
use crate::configuration_validation::validate_configuration_with_source;
use crate::diagnostics::{Diagnostic, DiagnosticCode, DiagnosticPath, DiagnosticSource, Severity};
use crate::documents::{QmdPreparation, includes};
use crate::execution::{
    ExecutionCancellation, ExecutionDeadlines, ExecutionFailure, PageExecutionResult,
};
use crate::ir::{Fingerprint, SourceLocation, Workspace};
use crate::paths::{PathResolutionError, ResolvedWorkspacePaths, resolve_workspace_paths};
use crate::provenance::{
    DeclaredSourceInputs, ProvenanceError, StaticProvenance, collect_static_provenance,
    fingerprint_bytes,
};
use crate::reporting::{Phase, Reporting};

mod adapters;
mod api_examples;
mod authored;
mod bundles;
pub(crate) mod citations;
mod documenter;
mod documenter_examples;
mod doxygen_native;
mod frozen;
mod generated_pages;
mod guide_examples;
mod julia_environment;
mod julia_runtime;
mod native;
pub(crate) use native::{assemble_for_check, assemble_for_extraction};
mod execution;
mod package_docs;
mod packages;
mod python_native;
pub(crate) mod r_native;
mod rd_examples;
mod references;
mod reuse;
mod rmarkdown;
mod rust_native;

pub use crate::ir::IncludeSourceRange;
pub(crate) use includes::remap as remap_include_diagnostic;
pub(crate) use includes::watch_inputs as include_watch_inputs;

/// Conventional license inputs shared by package discovery and preview watching.
pub(crate) const PACKAGE_LICENSE_FILENAMES: &[&str] = &[
    "LICENSE",
    "LICENSE.md",
    "LICENCE",
    "LICENCE.md",
    "LICENSE-MIT",
    "LICENSE-APACHE",
    "COPYING",
    "COPYING.md",
];

/// A failed source assembly or execution, without a publishable workspace.
#[derive(Debug, thiserror::Error)]
pub enum AssemblyError {
    /// A package bundle could not be retrieved, validated, or composed.
    #[error("package bundle {path}: {message}")]
    Bundle {
        /// Selected artifact path or release URL.
        path: PathBuf,
        /// Failure details.
        message: String,
    },
    /// Configuration parsing failed.
    #[error(transparent)]
    Configuration(#[from] ConfigurationError),
    /// Declared paths failed their boundary checks.
    #[error(transparent)]
    Path(#[from] PathResolutionError),
    /// Static source observations failed.
    #[error(transparent)]
    Provenance(#[from] ProvenanceError),
    /// Independent source errors in deterministic diagnostic order.
    #[error("workspace assembly failed with source diagnostics")]
    Diagnostics(Vec<Diagnostic>),
    /// File reading or temporary staging failed.
    #[error("workspace source or staging I/O failed: {0}")]
    Io(#[from] std::io::Error),
    /// A consumed input no longer agrees with the assembled evidence.
    #[error("workspace inputs changed during {check}: {details}")]
    InputsChanged {
        /// Verification check that detected the difference.
        check: &'static str,
        /// Any available input observations.
        details: String,
    },
    /// The caller canceled the workspace operation between active page sessions.
    #[error("workspace execution was canceled")]
    Cancelled,
    /// Authored execution failed after supervised kernel cleanup.
    #[error(transparent)]
    Execution(#[from] ExecutionFailure),
    /// Cleanup failed after another failure; preserve both causes.
    #[error("{cause}; workspace staging cleanup also failed: {source}")]
    Cleanup {
        /// Original failure.
        cause: Box<AssemblyError>,
        /// Staging cleanup error.
        source: std::io::Error,
    },
}

impl AssemblyError {
    pub(crate) fn inputs_changed(check: &'static str, details: impl Into<String>) -> Self {
        Self::InputsChanged {
            check,
            details: details.into(),
        }
    }

    pub(crate) fn fingerprint_changed(
        check: &'static str,
        input: impl std::fmt::Display,
        expected: Option<&Fingerprint>,
        observed: Option<&Fingerprint>,
    ) -> Self {
        Self::inputs_changed(check, fingerprint_difference(input, expected, observed))
    }
}

pub(crate) fn fingerprint_difference(
    input: impl std::fmt::Display,
    expected: Option<&Fingerprint>,
    observed: Option<&Fingerprint>,
) -> String {
    fn describe(fingerprint: Option<&Fingerprint>) -> String {
        match fingerprint {
            Some(fingerprint) => format!("{}:{}", fingerprint.algorithm, fingerprint.value),
            None => "unavailable".to_owned(),
        }
    }
    format!(
        "{input} (expected fingerprint {}, observed fingerprint {})",
        describe(expected),
        describe(observed),
    )
}

fn fingerprint_map_change<'a, K: Ord>(
    expected: &'a BTreeMap<K, Fingerprint>,
    observed: &'a BTreeMap<K, Fingerprint>,
) -> Option<(&'a K, Option<&'a Fingerprint>, Option<&'a Fingerprint>)> {
    if expected == observed {
        return None;
    }
    expected
        .iter()
        .find_map(|(path, expected)| {
            let observed = observed.get(path);
            (observed != Some(expected)).then_some((path, Some(expected), observed))
        })
        .or_else(|| {
            observed
                .iter()
                .find(|(path, _)| !expected.contains_key(*path))
                .map(|(path, observed)| (path, None, Some(observed)))
        })
}

fn verify_source_fingerprints(
    check: &'static str,
    repository: &crate::paths::ResolvedRepositoryPaths,
    expected: &[crate::ir::InputFingerprint],
    observed: &[crate::ir::InputFingerprint],
) -> Result<(), AssemblyError> {
    if expected == observed {
        return Ok(());
    }
    let fingerprints = |inputs: &[crate::ir::InputFingerprint]| {
        inputs
            .iter()
            .map(|input| (input.source.path.clone(), input.fingerprint.clone()))
            .collect::<BTreeMap<_, _>>()
    };
    let expected = fingerprints(expected);
    let observed = fingerprints(observed);
    if let Some((path, expected, observed)) = fingerprint_map_change(&expected, &observed) {
        return Err(AssemblyError::fingerprint_changed(
            check,
            repository.path.join(path.as_str()).display(),
            expected,
            observed,
        ));
    }
    Err(AssemblyError::inputs_changed(
        check,
        repository.path.display().to_string(),
    ))
}

impl From<includes::IncludeError> for AssemblyError {
    fn from(error: includes::IncludeError) -> Self {
        match error {
            includes::IncludeError::Path(error) => Self::Path(error),
            includes::IncludeError::Diagnostics(diagnostics) => Self::Diagnostics(diagnostics),
        }
    }
}

/// One original authored page and its optional QMD preparation.
#[derive(Debug)]
pub struct PreparedPage {
    pub(crate) metadata_paths: Vec<PathBuf>,
    pub(crate) source_ranges: Vec<IncludeSourceRange>,
    pub(crate) included_resource_targets: std::collections::BTreeSet<String>,
    pub(crate) source: String,
    pub(crate) path: PathBuf,
    pub(crate) relative: DiagnosticPath,
    pub(crate) location: SourceLocation,
    pub(crate) collection: usize,
    pub(crate) preparation: Option<QmdPreparation>,
    pub(crate) citation_inputs: Vec<String>,
    pub(crate) citation_paths: Vec<PathBuf>,
}
impl PreparedPage {
    /// Original file ranges and include chains for the expanded source.
    pub fn source_ranges(&self) -> &[IncludeSourceRange] {
        &self.source_ranges
    }
    /// Expanded UTF-8 source used for parsing and execution identity.
    pub fn source(&self) -> &str {
        &self.source
    }
    /// Pure authored preparation, including disabled cells and page vetoes.
    pub fn preparation(&self) -> Option<&QmdPreparation> {
        self.preparation.as_ref()
    }
}

/// Static source assembly; local paths and original inputs never serialize.
#[derive(Debug)]
pub struct WorkspaceSources {
    guide_run: frozen::GuideRun,
    reporting: Reporting,
    workspace: Workspace,
    configuration: WorkspaceConfiguration,
    configuration_path: PathBuf,
    configuration_source: Option<String>,
    paths: ResolvedWorkspacePaths,
    prepared_pages: BTreeMap<String, PreparedPage>,
    package_files: BTreeMap<String, package_docs::PackageFiles>,
    rmd_inputs: BTreeMap<String, Vec<PathBuf>>,
    doxygen_observations: Vec<doxygen_native::DoxygenObservation>,
    r_observations: Vec<r_native::RObservation>,
    cache_observations: CacheObservations,
    package_preview_dependencies: BTreeSet<PathBuf>,
    python_interpreter: Option<PathBuf>,
    python_doctests: BTreeMap<String, crate::extractors::python::native::DoctestPlans>,
    python_environments: BTreeMap<
        String,
        (
            api_examples::PythonEnvironment,
            crate::incremental::Manifest,
        ),
    >,
    selections: DeclaredSourceInputs,
    evidence: StaticProvenance,
    pub(crate) bundles: bundles::ImportedBundles,
    bundle_export: bool,
    pub(crate) native_assets: BTreeMap<DiagnosticPath, crate::validation::ContentAsset>,
}

#[derive(Debug, Default)]
struct CacheObservations(Vec<crate::incremental::Manifest>);

impl CacheObservations {
    fn push(&mut self, manifest: crate::incremental::Manifest) {
        // Retain conflicting observations so a later guard still rejects changed inputs.
        if !self.contains(&manifest) {
            self.0.push(manifest);
        }
    }

    fn contains(&self, manifest: &crate::incremental::Manifest) -> bool {
        self.0.contains(manifest)
    }

    fn iter(&self) -> impl Iterator<Item = &crate::incremental::Manifest> {
        self.0.iter()
    }
}

impl Extend<crate::incremental::Manifest> for CacheObservations {
    fn extend<T: IntoIterator<Item = crate::incremental::Manifest>>(&mut self, manifests: T) {
        for manifest in manifests {
            self.push(manifest);
        }
    }
}

impl WorkspaceSources {
    pub(crate) fn jupyter_page(&self, page: &PreparedPage) -> bool {
        self.configuration.content[page.collection].execution.engine
            == Some(crate::configuration::ExecutionEngine::Jupyter)
            && page.preparation().is_some_and(|p| p.execution_eligible)
    }

    /// Portable records assembled so far, without a claim of final validation.
    pub fn workspace(&self) -> &Workspace {
        &self.workspace
    }
    /// Original authored inputs keyed by stable page identity.
    pub fn prepared_pages(&self) -> &BTreeMap<String, PreparedPage> {
        &self.prepared_pages
    }
    /// Explicit declarations consumed by this assembly.
    pub fn configuration(&self) -> &WorkspaceConfiguration {
        &self.configuration
    }
    /// Runtime boundaries for later declared-input watching and asset collection.
    pub fn paths(&self) -> &ResolvedWorkspacePaths {
        &self.paths
    }

    pub(crate) fn preview_dependencies(&self) -> BTreeSet<PathBuf> {
        let mut inputs = self.package_preview_dependencies.clone();
        inputs.extend(
            self.prepared_pages
                .values()
                .flat_map(|page| page.citation_paths.iter().cloned()),
        );
        inputs.extend(
            self.selections
                .extraction
                .iter()
                .flat_map(|(target, inputs)| {
                    let index = self
                        .configuration
                        .packages
                        .iter()
                        .position(|package| package.id == target.package)
                        .expect("extracted package");
                    let package = &self.paths.packages[index];
                    // Rust's verification inventory covers the entire crate. For a
                    // preview, use compiler-discovered inputs and opaque local roots.
                    let rust =
                        self.configuration.packages[index]
                            .targets
                            .iter()
                            .any(|declaration| {
                                declaration.id == target.target && declaration.extractor == "rust"
                            });
                    inputs
                        .iter()
                        .filter(move |_| !rust)
                        .map(|path| package.path.join(path))
                }),
        );
        inputs.extend(
            self.package_files
                .values()
                .flat_map(|files| files.paths().cloned()),
        );
        for (declared, package) in self.configuration.packages.iter().zip(&self.paths.packages) {
            let repository = &self.paths.repositories[package.repository_index];
            inputs.extend(
                declared
                    .incremental
                    .extra_inputs
                    .iter()
                    .map(|path| repository.path.join(path)),
            );
            inputs.extend(
                declared
                    .r
                    .iter()
                    .flat_map(|settings| &settings.extra_inputs)
                    .map(|path| package.path.join(path)),
            );
        }
        inputs.extend(self.paths.content.iter().flat_map(|content| {
            content
                .declared_environment_inputs
                .iter()
                .chain(&content.julia_environment_inputs)
                .cloned()
        }));
        inputs.extend(
            self.r_observations
                .iter()
                .flat_map(|observation| observation.paths().cloned()),
        );
        inputs
    }

    /// Exact selected source files, metadata, and declared environment inputs.
    /// These local paths are used for output protection and preview watching.
    pub fn input_paths(&self) -> impl Iterator<Item = PathBuf> + '_ {
        self.evidence
            .inputs
            .iter()
            .flat_map(|(repository, files)| {
                let root = &self
                    .paths
                    .repositories
                    .iter()
                    .find(|r| &r.id == repository)
                    .expect("observed repository")
                    .path;
                files.keys().map(move |path| root.join(path.as_str()))
            })
            .chain(self.bundles.input_paths())
            .chain(
                self.r_observations
                    .iter()
                    .flat_map(|observation| observation.paths().cloned()),
            )
            .chain(
                self.cache_observations
                    .iter()
                    .flat_map(|manifest| manifest.paths().cloned()),
            )
    }

    pub(crate) fn doxygen_watch_roots(&self) -> impl Iterator<Item = &PathBuf> {
        self.doxygen_observations
            .iter()
            .flat_map(|observation| observation.roots())
    }

    pub(crate) fn doxygen_dependency_paths(&self) -> impl Iterator<Item = &PathBuf> {
        self.doxygen_observations
            .iter()
            .flat_map(|observation| observation.dependency_paths())
    }

    pub(crate) fn dependency_watch_roots(&self) -> impl Iterator<Item = &PathBuf> {
        self.cache_observations
            .iter()
            .flat_map(|manifest| manifest.roots())
            .chain(
                self.r_observations
                    .iter()
                    .flat_map(|observation| observation.dependency_roots()),
            )
    }

    pub(crate) fn dependency_library_roots(&self) -> impl Iterator<Item = &PathBuf> {
        self.cache_observations
            .iter()
            .flat_map(|manifest| manifest.native_library_roots())
            .chain(
                self.r_observations
                    .iter()
                    .flat_map(|observation| observation.dependency_library_roots()),
            )
    }

    /// Reread selected bytes and containment before accepting a later operation.
    ///
    /// This detects ordinary edits, including a later page changing an earlier
    /// page. It cannot snapshot undeclared reads or changes after this check.
    pub fn revalidate(&self) -> Result<(), AssemblyError> {
        let timing = self.reporting.phase(Phase::SourceVerification, None, None);
        let result = crate::incremental::verification_scope(|| self.revalidate_inner());
        if result.is_ok() {
            timing.finish();
        }
        result
    }

    fn revalidate_inner(&self) -> Result<(), AssemblyError> {
        for manifest in self.cache_observations.iter() {
            manifest.verify_input("workspace cache input verification")?;
        }
        for observation in &self.r_observations {
            observation.verify()?;
        }
        for observation in &self.doxygen_observations {
            observation.verify()?;
        }
        let (text, mut configuration) = if self.bundle_export {
            let text = fs::read_to_string(&self.configuration_path)?;
            let configuration =
                parse_configuration(&text).map_err(|source| ConfigurationError::Parse {
                    path: self.configuration_path.clone(),
                    source,
                })?;
            (Some(text), configuration)
        } else {
            crate::configuration::resolve_configuration(
                &self.configuration_path,
                self.configuration_source.is_none(),
            )?
        };
        if text != self.configuration_source {
            return Err(AssemblyError::inputs_changed(
                "workspace configuration content verification",
                self.configuration_path.display().to_string(),
            ));
        }
        self.bundles.revalidate()?;
        crate::releases::expand(&mut configuration);
        if self.bundle_export {
            bundles::prepare_export(&mut configuration)?;
        } else {
            rmarkdown::collections(&self.configuration_path, &mut configuration)?;
        }
        if configuration != self.configuration {
            return Err(AssemblyError::inputs_changed(
                "workspace configuration expansion verification",
                self.configuration_path.display().to_string(),
            ));
        }
        let paths = resolve_workspace_paths(&self.configuration_path, &self.configuration)?;
        if paths != self.paths {
            return Err(AssemblyError::inputs_changed(
                "workspace path resolution verification",
                self.configuration_path.display().to_string(),
            ));
        }
        for (index, collection) in self.configuration.content.iter().enumerate() {
            let content = &paths.content[index];
            if content.generator.is_some() {
                continue;
            }
            let observed = authored::discover(
                &content.path,
                collection.format,
                &paths.repositories[content.repository_index],
            )?;
            let expected = &self.selections.content[&collection.id];
            if observed != *expected {
                let member = expected
                    .iter()
                    .find(|path| !observed.contains(path))
                    .or_else(|| observed.iter().find(|path| !expected.contains(path)));
                let changed = member.map_or_else(
                    || content.path.clone(),
                    |member| {
                        if content.path.is_file() {
                            content.path.clone()
                        } else {
                            content.path.join(member)
                        }
                    },
                );
                return Err(AssemblyError::inputs_changed(
                    "authored content inventory verification",
                    changed.display().to_string(),
                ));
            }
        }
        for page in self.prepared_pages.values() {
            let content = &paths.content[page.collection];
            if content.generator.is_none() && page.preparation.is_some() {
                let current =
                    crate::documents::defaults::candidates(&content.source_root, &page.path)
                        .filter(|file| {
                            !matches!(fs::symlink_metadata(file), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
                        })
                        .collect::<Vec<_>>();
                if current != page.metadata_paths {
                    return Err(AssemblyError::inputs_changed(
                        "shared metadata inventory",
                        page.relative.as_str(),
                    ));
                }
            }
        }
        if package_docs::discover(&paths, &self.workspace)? != self.package_files {
            return Err(AssemblyError::inputs_changed(
                "package documentation inventory verification",
                self.configuration_path.display().to_string(),
            ));
        }
        if rmarkdown::inputs(&paths, &self.configuration)? != self.rmd_inputs {
            return Err(AssemblyError::inputs_changed(
                "R Markdown inventory verification",
                self.configuration_path.display().to_string(),
            ));
        }
        let current = collect_static_provenance(
            &self.configuration_path,
            &self.configuration,
            &self.selections,
        )?;
        for repository in &paths.repositories {
            let empty = BTreeMap::new();
            let expected = self.evidence.inputs.get(&repository.id).unwrap_or(&empty);
            let observed = current.inputs.get(&repository.id).unwrap_or(&empty);
            if let Some((path, expected, observed)) = fingerprint_map_change(expected, observed) {
                return Err(AssemblyError::fingerprint_changed(
                    "workspace static provenance verification",
                    repository.path.join(path.as_str()).display(),
                    expected,
                    observed,
                ));
            }
        }
        if current.inputs != self.evidence.inputs {
            return Err(AssemblyError::inputs_changed(
                "workspace static provenance verification",
                "repository input sets changed",
            ));
        }
        Ok(())
    }
}

/// Local settings for an explicitly authorized workspace execution attempt.
pub struct WorkspaceExecution<'a> {
    /// Existing directory beneath which the attempt owns temporary staging.
    pub staging_parent: &'a Path,
    /// Phase limits shared by this attempt's page sessions.
    pub deadlines: ExecutionDeadlines,
    /// Cooperative cancellation, also observed between pages.
    pub cancellation: ExecutionCancellation<'a>,
}

/// Executed workspace and its private staging lifetime.
///
/// Each page retains its validated wrappers alongside the portable IR. Dropping
/// this owner removes the attempt's staging, including assets of earlier pages.
/// Consumers must copy verified bytes into their own transaction before disposal.
#[derive(Debug)]
pub struct ExecutedWorkspace {
    sources: WorkspaceSources,
    pages: BTreeMap<String, PageExecutionResult>,
    staging: Option<tempfile::TempDir>,
}
impl ExecutedWorkspace {
    /// Portable records with complete executed-cell outputs and provenance.
    pub fn workspace(&self) -> &Workspace {
        self.sources.workspace()
    }
    /// Current page results with active validation evidence and retained files.
    pub fn executed_pages(&self) -> &BTreeMap<String, PageExecutionResult> {
        &self.pages
    }
    /// Original declarations, source preparations, and runtime boundaries.
    pub fn sources(&self) -> &WorkspaceSources {
        &self.sources
    }
    /// Explicitly discard staging and report filesystem cleanup failure.
    pub fn discard(mut self) -> Result<(), AssemblyError> {
        self.pages.clear();
        if let Some(staging) = self.staging.take() {
            staging.close()?;
        }
        Ok(())
    }
}

/// Read and assemble declared sources using the discovery rules of `check`.
/// Documentation examples do not execute.
/// Rust targets use the prepared compiler and may compile dependencies and run
/// build scripts. C++ targets invoke Doxygen and any configured input filters.
/// Python targets import the prepared checkout and invoke Sphinx autodoc.
/// Julia targets load the verified checkout and reflect on its API and docs.
/// R targets load package code and may regenerate documentation in the checkout.
///
/// The returned workspace is ready for reference validation.
/// Semantic page identity depends on collection ID and relative source path,
/// never a route.
///
/// # Errors
/// Reports malformed declarations, unsafe paths, conflicting fragments,
/// unresolved concepts, source diagnostics, I/O, or changed input observations.
pub fn assemble_workspace(path: impl AsRef<Path>) -> Result<WorkspaceSources, AssemblyError> {
    // Callers may already own a Tokio runtime; a separate thread keeps this
    // synchronous API usable from both synchronous and asynchronous hosts.
    let path = path.as_ref().to_owned();
    std::thread::Builder::new()
        .name("native-documentation-check".into())
        .spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?;
            runtime.block_on(async {
                let mut cancellation: ExecutionCancellation<'_> = Box::pin(std::future::pending());
                assemble_for_check(
                    &path,
                    ExecutionDeadlines::default(),
                    &mut cancellation,
                    &Reporting::default(),
                )
                .await
            })
        })?
        .join()
        .map_err(|_| {
            AssemblyError::Io(std::io::Error::other(
                "Native documentation check thread failed",
            ))
        })?
}

async fn rust_results(
    configuration: &WorkspaceConfiguration,
    paths: &ResolvedWorkspacePaths,
    run_examples: bool,
    deadlines: ExecutionDeadlines,
    cancellation: &mut ExecutionCancellation<'_>,
    reporting: &Reporting,
) -> Result<BTreeMap<(String, String), rust_native::RustNativeExtraction>, AssemblyError> {
    let mut progress = reporting.stage(
        "Extracting Rust APIs",
        Some(target_count(configuration, "rust")),
    );
    let cache = paths.configuration_directory.join(".diplodocus/cache");
    let mut results = BTreeMap::new();
    for (index, (declaration, package)) in configuration
        .packages
        .iter()
        .zip(&paths.packages)
        .enumerate()
    {
        let repository = &paths.repositories[package.repository_index];
        if !declaration
            .targets
            .iter()
            .any(|target| target.extractor == "rust")
        {
            continue;
        }
        let result_cache = crate::incremental::rust_package_context(configuration, paths, index);
        for (target, selected) in declaration.targets.iter().zip(&package.targets) {
            if target.extractor == "rust" {
                progress.item(&format!("{}:{}", package.id, target.id));
                let result = rust_native::extract_target_cached(
                    repository,
                    package,
                    selected,
                    &target.rust.clone().unwrap_or_default(),
                    &cache,
                    run_examples,
                    reporting,
                    deadlines,
                    cancellation,
                    result_cache.as_ref(),
                )
                .await?;
                results.insert((package.id.clone(), target.id.clone()), result);
                progress.advance();
            }
        }
    }
    progress.finish();
    Ok(results)
}

async fn doxygen_results(
    configuration: &WorkspaceConfiguration,
    paths: &ResolvedWorkspacePaths,
    deadlines: ExecutionDeadlines,
    cancellation: &mut ExecutionCancellation<'_>,
    reporting: &Reporting,
) -> Result<BTreeMap<(String, String), doxygen_native::DoxygenNativeExtraction>, AssemblyError> {
    let mut progress = reporting.stage(
        "Extracting C++ APIs",
        Some(target_count(configuration, "doxygen")),
    );
    let mut results = BTreeMap::new();
    for (index, (declaration, package)) in configuration
        .packages
        .iter()
        .zip(&paths.packages)
        .enumerate()
    {
        let repository = &paths.repositories[package.repository_index];
        let cache = crate::incremental::package_context(configuration, paths, index);
        for (target, selected) in declaration.targets.iter().zip(&package.targets) {
            if target.extractor == "doxygen" {
                progress.item(&format!("{}:{}", package.id, target.id));
                results.insert(
                    (package.id.clone(), target.id.clone()),
                    doxygen_native::extract_target(
                        repository,
                        package,
                        selected,
                        reporting,
                        deadlines,
                        cancellation,
                        cache.as_ref(),
                    )
                    .await?,
                );
                progress.advance();
            }
        }
    }
    progress.finish();
    Ok(results)
}

async fn r_results(
    path: &Path,
    configuration: &WorkspaceConfiguration,
    paths: &ResolvedWorkspacePaths,
    deadlines: ExecutionDeadlines,
    cancellation: &mut ExecutionCancellation<'_>,
    reporting: &Reporting,
    journal: &mut r_native::GeneratedWrites,
) -> Result<BTreeMap<(String, String), r_native::RNativeExtraction>, AssemblyError> {
    let configuration_path = match fs::canonicalize(path) {
        Ok(path) => path,
        Err(error)
            if error.kind() == std::io::ErrorKind::NotFound
                && path == Path::new(crate::configuration::DEFAULT_WORKSPACE) =>
        {
            paths
                .configuration_directory
                .join(crate::configuration::DEFAULT_WORKSPACE)
        }
        Err(error) => return Err(error.into()),
    };
    for (declaration, package) in configuration.packages.iter().zip(&paths.packages) {
        if let Some(settings) = &declaration.r {
            for output in &settings.generated_outputs {
                let output = r_native::resolved_output(package, output)?;
                if configuration_path.starts_with(&output)
                    || output.starts_with(&configuration_path)
                    || paths.packages.iter().zip(&configuration.packages).any(
                        |(other, declaration)| {
                            other.id != package.id
                                && (other.path.starts_with(&output)
                                    || (!package.path.starts_with(&other.path)
                                        && output.starts_with(&other.path))
                                    || other.metadata_path.starts_with(&output)
                                    || output.starts_with(&other.metadata_path)
                                    || declaration.r.as_ref().is_some_and(|settings| {
                                        settings
                                            .generated_outputs
                                            .iter()
                                            .chain(&settings.extra_inputs)
                                            .any(|path| {
                                                let path = other.path.join(path);
                                                path.starts_with(&output)
                                                    || output.starts_with(&path)
                                            })
                                    }))
                        },
                    )
                {
                    return Err(AssemblyError::Diagnostics(vec![Diagnostic::new(
                        DiagnosticCode::InvalidConfiguration,
                        Severity::Error,
                        "Generated R outputs must not overlap workspace configuration or another package.",
                    )]));
                }
            }
        }
    }
    let results = r_native::results(
        configuration,
        paths,
        deadlines,
        cancellation,
        reporting,
        journal,
    )
    .await?;
    Ok(results)
}

struct NativeExtractions {
    python: BTreeMap<(String, String), python_native::PythonNativeExtraction>,
    julia: BTreeMap<(String, String), julia_runtime::JuliaNativeExtraction>,
    rust: BTreeMap<(String, String), rust_native::RustNativeExtraction>,
    doxygen: BTreeMap<(String, String), doxygen_native::DoxygenNativeExtraction>,
    r: BTreeMap<(String, String), r_native::RNativeExtraction>,
}

struct DiscoveryContext<'a, 'cancel> {
    config_name: &'a DiagnosticPath,
    reporting: &'a Reporting,
    deadlines: ExecutionDeadlines,
    cancellation: &'a mut ExecutionCancellation<'cancel>,
}

async fn assemble_with_native(
    path: &Path,
    text: Option<String>,
    mut configuration: WorkspaceConfiguration,
    mut native: NativeExtractions,
    bundle_export: bool,
    context: DiscoveryContext<'_, '_>,
) -> Result<WorkspaceSources, AssemblyError> {
    let DiscoveryContext {
        config_name,
        reporting,
        deadlines,
        cancellation,
    } = context;
    reject_errors(validate_configuration_with_source(
        &configuration,
        config_name.clone(),
    ))?;
    if bundle_export {
        bundles::validate_export(&configuration)?;
    } else {
        rmarkdown::collections(path, &mut configuration)?;
    }
    reject_errors(validate_configuration_with_source(
        &configuration,
        config_name.clone(),
    ))?;
    let paths = resolve_workspace_paths(path, &configuration)?;
    let mut workspace = Workspace {
        name: configuration.project.name.clone(),
        release_capture: crate::releases::capturing(),
        ..Workspace::default()
    };
    let mut selections = DeclaredSourceInputs::default();
    let mut observed = BTreeMap::new();
    let mut cache_observations = CacheObservations::default();
    let mut package_preview_dependencies: BTreeSet<_> = native
        .rust
        .values()
        .flat_map(|result| result.preview_dependencies.iter().cloned())
        .collect();
    cache_observations.extend(
        native
            .rust
            .values()
            .filter_map(|result| result.observation.clone()),
    );
    cache_observations.extend(
        native
            .python
            .values()
            .flat_map(|result| result.observations.iter().cloned()),
    );
    cache_observations.extend(
        native
            .julia
            .values()
            .flat_map(|result| result.observations.iter().cloned()),
    );
    for package in &configuration.packages {
        cache_observations.push(crate::incremental::supplemental_manifest(
            &configuration,
            &paths,
            package,
        )?);
    }
    package_preview_dependencies.extend(
        cache_observations
            .iter()
            .flat_map(|manifest| manifest.preview_dependencies().cloned()),
    );
    for (index, collection) in configuration.content.iter().enumerate() {
        let repository = &paths.repositories[paths.content[index].repository_index];
        let inputs = collection
            .incremental
            .extra_inputs
            .iter()
            .map(|path| crate::incremental::checked_incremental_path(&repository.path, path))
            .collect::<Result<Vec<_>, _>>()?;
        cache_observations.push(crate::incremental::Manifest::capture(
            &inputs,
            &collection.incremental.environment_variables,
        )?);
    }
    let doxygen_observations = native
        .doxygen
        .values()
        .map(|result| result.observation.clone())
        .collect();
    let r_observations = native
        .r
        .values()
        .map(|result| result.observation.clone())
        .collect();
    let python_interpreter = native
        .python
        .values()
        .next()
        .map(|result| result.interpreter.clone());
    let python_environments = native
        .python
        .iter()
        .filter_map(|((package, _), result)| {
            let environment = result.environment.as_ref()?;
            // Example reuse needs consistent coverage for every target. One
            // target's environment cannot stand in for an opaque loader in another.
            native
                .python
                .iter()
                .filter(|((owner, _), _)| owner == package)
                .all(|(_, result)| {
                    result
                        .environment
                        .as_ref()
                        .is_some_and(|(candidate, _)| candidate == &environment.0)
                })
                .then(|| (package.clone(), environment.clone()))
        })
        .collect();
    let rmd_inputs = rmarkdown::inputs(&paths, &configuration)?;
    for (collection, resolved) in configuration.content.iter().zip(&paths.content) {
        if let Some(files) = rmd_inputs.get(&collection.id) {
            let repository = &paths.repositories[resolved.repository_index];
            selections
                .package_documentation
                .entry(repository.id.clone())
                .or_default()
                .extend(files.iter().cloned());
            for file in files {
                let path = repository.path.join(file);
                observe(
                    &mut observed,
                    &repository.source_location(&path, None)?,
                    fingerprint_bytes(&fs::read(path)?),
                )?;
            }
        }
    }
    let python_doctests = packages::assemble(
        &configuration,
        &paths,
        &mut workspace,
        &mut selections,
        &mut observed,
        &mut native,
        reporting,
    )?;
    for repository in &paths.repositories {
        if let Some(inputs) = selections.package_documentation.get(&repository.id) {
            package_preview_dependencies
                .extend(inputs.iter().map(|path| repository.path.join(path)));
        }
    }
    let package_files = package_docs::discover(&paths, &workspace)?;
    let package_document_count = package_files
        .values()
        .map(|files| files.paths().count())
        .sum();
    let (prepared_pages, mut reading) = authored::assemble(
        &configuration,
        &paths,
        &mut workspace,
        &mut selections,
        &mut observed,
        package_document_count,
        DiscoveryContext {
            config_name,
            reporting,
            deadlines,
            cancellation,
        },
    )
    .await?;

    package_docs::assemble(
        &paths,
        &mut workspace,
        &prepared_pages,
        &mut selections,
        &mut observed,
        &package_files,
        &mut reading,
    )?;
    reading.finish();

    let verification = reporting.stage("Verifying source inputs", None);
    let evidence = collect_static_provenance(path, &configuration, &selections)?;
    for ((repository, path), fingerprint) in observed {
        let current = evidence
            .inputs
            .get(&repository)
            .and_then(|inputs| inputs.get(&path));
        if current != Some(&fingerprint) {
            return Err(AssemblyError::fingerprint_changed(
                "assembled and collected source comparison",
                format_args!("{repository}:{}", path.as_str()),
                Some(&fingerprint),
                current,
            ));
        }
    }
    workspace.repositories = evidence.repositories.clone();
    let bundles = bundles::ImportedBundles::load(
        &configuration,
        &paths.configuration_directory,
        &mut workspace,
        cancellation,
    )
    .await?;
    documenter::assemble(&mut workspace, &prepared_pages, &bundles.documents);
    references::concepts_and_relationships(&configuration, &mut workspace, config_name);
    reject_errors(workspace.diagnostics.iter().cloned().collect())?;
    let result = WorkspaceSources {
        guide_run: Default::default(),
        reporting: reporting.clone(),
        workspace,
        configuration,
        // Configuration-relative declarations retain the caller's directory,
        // even when the configuration file itself is a symlink elsewhere.
        configuration_path: std::env::current_dir()?.join(path),
        configuration_source: text,
        paths,
        prepared_pages,
        package_files,
        rmd_inputs,
        doxygen_observations,
        r_observations,
        cache_observations,
        package_preview_dependencies,
        python_interpreter,
        python_doctests,
        python_environments,
        selections,
        evidence,
        bundles,
        bundle_export,
        native_assets: BTreeMap::new(),
    };
    result.guide_plans()?;
    result.revalidate()?;
    verification.finish();
    Ok(result)
}

fn target_count(configuration: &WorkspaceConfiguration, extractor: &str) -> usize {
    configuration
        .packages
        .iter()
        .flat_map(|package| &package.targets)
        .filter(|target| target.extractor == extractor)
        .count()
}

type ObservedInputs = BTreeMap<(String, DiagnosticPath), Fingerprint>;

fn observe(
    inputs: &mut ObservedInputs,
    source: &SourceLocation,
    fingerprint: Fingerprint,
) -> Result<(), AssemblyError> {
    if let Some(expected) = inputs.insert(
        (source.repository.clone(), source.path.clone()),
        fingerprint.clone(),
    ) && expected != fingerprint
    {
        return Err(AssemblyError::fingerprint_changed(
            "repeated source observation comparison",
            format_args!("{}:{}", source.repository, source.path.as_str()),
            Some(&expected),
            Some(&fingerprint),
        ));
    }
    Ok(())
}

fn reject_errors(diagnostics: Vec<Diagnostic>) -> Result<(), AssemblyError> {
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        Err(AssemblyError::Diagnostics(diagnostics))
    } else {
        Ok(())
    }
}

fn diagnostic(code: DiagnosticCode, message: impl Into<String>) -> Diagnostic {
    Diagnostic::new(code, Severity::Error, message)
}

fn portable(path: &Path) -> Result<DiagnosticPath, AssemblyError> {
    DiagnosticPath::try_from(path.to_str().ok_or_else(|| {
        AssemblyError::inputs_changed("source path encoding", path.display().to_string())
    })?)
    .map_err(|_| {
        AssemblyError::inputs_changed(
            "portable source path validation",
            path.display().to_string(),
        )
    })
}

fn relative(path: &Path, base: &Path) -> Result<Option<DiagnosticPath>, AssemblyError> {
    let relative = path.strip_prefix(base).map_err(|_| {
        AssemblyError::inputs_changed(
            "source path boundary verification",
            path.display().to_string(),
        )
    })?;
    if relative.as_os_str().is_empty() {
        Ok(None)
    } else {
        portable(relative).map(Some)
    }
}

pub(crate) fn authored_page_id(collection: &str, relative: &str) -> String {
    // Length prefixes keep collection/path punctuation from aliasing another page.
    format!(
        "page1:{}:{collection}:{}:{relative}",
        collection.len(),
        relative.len()
    )
}

fn source(source: &SourceLocation) -> DiagnosticSource {
    DiagnosticSource::Repository {
        repository: source.repository.clone(),
        path: source.path.clone(),
    }
}
