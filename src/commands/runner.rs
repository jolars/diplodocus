use super::*;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;

use crate::incremental::{CachePolicy, scope, scope_async};
use crate::reporting::{Event, Reporter, Reporting};

/// Command operations with an explicitly scoped progress and diagnostic reporter.
///
/// The default retains the free functions' plain diagnostics and preview notices.
/// Supply a reporter to observe work without changing command options or artifacts.
#[derive(Debug, Clone, Default)]
pub struct CommandRunner {
    pub(super) reporting: Reporting,
    cache_policy: CachePolicy,
}

impl CommandRunner {
    /// Use this reporter for all operations and watch attempts on this runner.
    pub fn with_reporter(reporter: Arc<dyn Reporter>) -> Self {
        Self {
            reporting: Reporting::new(reporter),
            cache_policy: CachePolicy::default(),
        }
    }

    /// Select cache reuse independently of command and reporting options.
    pub fn with_cache_policy(mut self, policy: CachePolicy) -> Self {
        self.cache_policy = policy;
        self
    }

    /// Build and atomically publish a documentation site.
    pub fn build(&self, options: BuildOptions) -> Result<(), CommandError> {
        let command = self.reporting.command("build");
        let site = pipeline::runtime()?.block_on(scope_async(
            self.cache_policy,
            pipeline::build_attempt(
                &options,
                ExecutionDeadlines::default(),
                Box::pin(watching::termination()),
                &self.reporting,
            ),
        ))?;
        command.finish(Some(&options.output), Some(site.page_count()));
        Ok(())
    }

    /// Record a confirmed package release in the selected local index.
    pub fn record_release(
        &self,
        config: &Path,
        index: Option<PathBuf>,
        package: &str,
        tag: &str,
        revision: Option<&str>,
    ) -> Result<(), CommandError> {
        let index = crate::releases::index_path(config, index);
        pipeline::reject_overlap(&index, config)?;
        crate::releases::record(config, &index, package, tag, revision)?;
        Ok(())
    }

    /// Build and publish the site for confirmed releases.
    pub fn build_releases(
        &self,
        options: BuildOptions,
        index: Option<PathBuf>,
    ) -> Result<(), CommandError> {
        let command = self.reporting.command("build --releases");
        let (_, count) = pipeline::runtime()?.block_on(scope_async(
            self.cache_policy,
            pipeline::release_attempt(
                ExtractOptions {
                    config: options.config,
                    output: None,
                },
                Some(&options.output),
                index,
                &self.reporting,
            ),
        ))?;
        command.finish(Some(&options.output), count);
        Ok(())
    }

    /// Extract a portable snapshot of the site for confirmed releases.
    pub fn extract_releases(
        &self,
        options: ExtractOptions,
        index: Option<PathBuf>,
    ) -> Result<(), CommandError> {
        let command = self.reporting.command("extract --releases");
        let (output, _) = pipeline::runtime()?.block_on(scope_async(
            self.cache_policy,
            pipeline::release_attempt(options, None, index, &self.reporting),
        ))?;
        command.finish(Some(&output), None);
        Ok(())
    }

    /// Private subprocess entry point for an isolated release environment.
    #[doc(hidden)]
    pub fn capture_release(&self, options: ExtractOptions) -> Result<(), CommandError> {
        pipeline::runtime()?.block_on(crate::releases::capture(self.extract_with(
            options,
            ExecutionDeadlines::default(),
            Box::pin(watching::termination()),
        )))?;
        Ok(())
    }

    /// Execute a selected frozen guide, or all opted-in guides when `guide` is absent.
    pub fn freeze(&self, config: PathBuf, guide: Option<PathBuf>) -> Result<(), CommandError> {
        let command = self.reporting.command("freeze");
        pipeline::runtime()?.block_on(scope_async(
            CachePolicy::Bypass,
            pipeline::freeze(config, guide, &self.reporting),
        ))?;
        command.finish(None, None);
        Ok(())
    }

    /// Check sources and report successful diagnostics as well as returning them.
    pub fn check(&self, options: CheckOptions) -> Result<CheckReport, CommandError> {
        let command = self.reporting.command("check");
        let report = scope(self.cache_policy, || {
            pipeline::check_attempt(options, &self.reporting)
        })?;
        for diagnostic in &report.diagnostics {
            self.reporting.emit(Event::Diagnostic(diagnostic));
        }
        command.finish(None, None);
        Ok(report)
    }

    /// Extract one package and atomically publish its API bundle.
    pub fn export_bundle(&self, options: BundleExportOptions) -> Result<(), CommandError> {
        let command = self.reporting.command("bundle export");
        let output = options.output.clone();
        pipeline::runtime()?.block_on(scope_async(
            self.cache_policy,
            pipeline::export_bundle(options, Box::pin(watching::termination()), &self.reporting),
        ))?;
        command.finish(Some(&output), None);
        Ok(())
    }

    /// Extract a snapshot using default execution limits and signal handling.
    pub fn extract(&self, options: ExtractOptions) -> Result<(), CommandError> {
        pipeline::runtime()?.block_on(self.extract_with(
            options,
            ExecutionDeadlines::default(),
            Box::pin(watching::termination()),
        ))?;
        Ok(())
    }

    /// Extract with explicit execution limits and cooperative cancellation.
    pub async fn extract_with(
        &self,
        options: ExtractOptions,
        deadlines: ExecutionDeadlines,
        cancellation: ExecutionCancellation<'_>,
    ) -> Result<PathBuf, CommandError> {
        let command = self.reporting.command("extract");
        let output = scope_async(
            self.cache_policy,
            pipeline::extract_attempt(options, None, deadlines, cancellation, &self.reporting),
        )
        .await?;
        command.finish(Some(&output), None);
        Ok(output)
    }

    /// Watch inputs and write one flushed JSON line per published snapshot.
    pub fn watch_extract(&self, options: ExtractOptions) -> Result<(), CommandError> {
        pipeline::runtime()?.block_on(self.watch_extract_with(
            options,
            ExecutionDeadlines::default(),
            Box::pin(watching::termination()),
            |path| {
                let event =
                    serde_json::json!({"format_version": 1, "event": "snapshot", "path": path});
                let mut output = std::io::stdout().lock();
                writeln!(output, "{event}")?;
                output.flush()
            },
        ))
    }

    /// Watch inputs with explicit limits, cancellation, and publication callback.
    pub async fn watch_extract_with(
        &self,
        options: ExtractOptions,
        deadlines: ExecutionDeadlines,
        cancellation: ExecutionCancellation<'_>,
        on_snapshot: impl FnMut(&Path) -> std::io::Result<()>,
    ) -> Result<(), CommandError> {
        scope_async(
            self.cache_policy,
            watching::watch_extract_reported(
                options,
                deadlines,
                cancellation,
                on_snapshot,
                &self.reporting,
            ),
        )
        .await
    }

    /// Generate a site from a completed snapshot with components disabled.
    pub fn generate(&self, options: GenerateOptions) -> Result<(), CommandError> {
        self.generate_with_components(options, false)
    }

    /// Generate a site with explicitly selected component trust.
    pub fn generate_with_components(
        &self,
        options: GenerateOptions,
        allow_components: bool,
    ) -> Result<(), CommandError> {
        self.generate_with_trust(
            options,
            super::GenerateTrust {
                allow_components,
                ..Default::default()
            },
        )
    }

    /// Generate a site with explicit trust for executable browser assets.
    pub fn generate_with_trust(
        &self,
        options: GenerateOptions,
        trust: super::GenerateTrust,
    ) -> Result<(), CommandError> {
        let command = self.reporting.command("generate");
        let site = pipeline::generate_attempt(
            &options.input,
            &options.output,
            true,
            trust,
            &self.reporting,
        )?;
        command.finish(Some(&options.output), Some(site.page_count()));
        Ok(())
    }

    /// Discover fragment artifact paths from a completed snapshot.
    pub fn fragment_inventory(
        &self,
        input: &Path,
    ) -> Result<crate::rendering::FragmentInventory, CommandError> {
        let command = self.reporting.command("generate");
        let inventory = self.prepare_fragment_inventory(input)?;
        command.finish(None, Some(inventory.documents.len()));
        Ok(inventory)
    }

    /// Write the fragment inventory as JSON and report success after flushing it.
    pub fn write_fragment_inventory(
        &self,
        input: &Path,
        mut output: impl Write,
    ) -> Result<(), CommandError> {
        let command = self.reporting.command("generate");
        let inventory = self.prepare_fragment_inventory(input)?;
        let json = serde_json::to_string(&inventory).map_err(std::io::Error::other)?;
        writeln!(output, "{json}")?;
        output.flush()?;
        command.finish(None, Some(inventory.documents.len()));
        Ok(())
    }

    fn prepare_fragment_inventory(
        &self,
        input: &Path,
    ) -> Result<crate::rendering::FragmentInventory, CommandError> {
        let snapshot = self.reporting.run("Loading snapshot", || {
            crate::snapshots::Snapshot::load(input)
        })?;
        let site = self.reporting.run_phase(
            crate::reporting::Phase::SitePreparation,
            "Preparing site",
            || crate::site::Site::new(&snapshot),
        )?;
        let inventory = self.reporting.run("Preparing fragment inventory", || {
            crate::rendering::fragment_inventory(&site)
        })?;
        Ok(inventory)
    }

    /// Generate embeddable fragments with an optional public URL map.
    pub fn generate_fragments(
        &self,
        options: GenerateOptions,
        url_map: Option<PathBuf>,
    ) -> Result<(), CommandError> {
        let command = self.reporting.command("generate");
        let site = pipeline::generate_fragments_attempt(
            &options.input,
            &options.output,
            url_map.as_deref(),
            &self.reporting,
        )?;
        command.finish(Some(&options.output), Some(site.page_count()));
        Ok(())
    }

    /// Build and serve a preview with default limits and signal handling.
    pub fn serve(&self, options: ServeOptions) -> Result<(), CommandError> {
        pipeline::runtime()?.block_on(self.serve_with(
            options,
            ExecutionDeadlines::default(),
            Box::pin(watching::termination()),
        ))
    }

    /// Build once and serve the result until shutdown.
    pub fn serve_once(&self, options: ServeOptions) -> Result<(), CommandError> {
        self.serve_preview(options.into(), false)
    }

    /// Serve with optional disk publication and optional source watching.
    pub fn serve_preview(
        &self,
        options: ServeOptions<Option<PathBuf>>,
        watch_sources: bool,
    ) -> Result<(), CommandError> {
        pipeline::runtime()?.block_on(scope_async(
            self.cache_policy,
            preview::serve_reported(
                options,
                ExecutionDeadlines::default(),
                Box::pin(watching::termination()),
                watch_sources,
                &self.reporting,
            ),
        ))
    }

    /// Serve a preview with explicit execution limits and cooperative shutdown.
    pub async fn serve_with(
        &self,
        options: ServeOptions,
        deadlines: ExecutionDeadlines,
        cancellation: ExecutionCancellation<'_>,
    ) -> Result<(), CommandError> {
        scope_async(
            self.cache_policy,
            preview::serve_reported(
                options.into(),
                deadlines,
                cancellation,
                true,
                &self.reporting,
            ),
        )
        .await
    }

    /// Report an error returned to the caller, including cleanup diagnostics.
    ///
    /// Returned errors are not otherwise printed by finite runner operations.
    pub fn report_error(&self, error: &CommandError) {
        self.reporting.error(error);
    }
}
