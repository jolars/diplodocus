//! Run authorized Markdown fences in the package environments used for extraction.

use super::*;
use crate::documents::guide_examples::{self, Example};
use crate::ir::*;
use crate::validation::{ContentAsset, DocumentIdentity};
use serde::Deserialize;
use std::io::Read;
use std::process::Stdio;
use std::time::Duration;

pub(super) type GuideResults = (
    Vec<GuideExampleOutcome>,
    BTreeMap<DiagnosticPath, ContentAsset>,
);

type Plans = BTreeMap<String, (GuidePage, Vec<Example>)>;

fn failure(page: &GuidePage, span: SourceSpan, message: impl Into<String>) -> AssemblyError {
    let mut diagnostic = Diagnostic::new(
        DiagnosticCode::ExecutionCellFailed,
        Severity::Error,
        message,
    )
    .with_source(source(&page.location));
    diagnostic.span = Some(span);
    includes::remap(&mut diagnostic, &page.source_ranges);
    AssemblyError::Diagnostics(vec![diagnostic])
}

#[derive(Debug, Clone)]
pub(super) struct GuidePage {
    source: String,
    path: PathBuf,
    location: SourceLocation,
    source_ranges: Vec<IncludeSourceRange>,
    preparation: Option<crate::documents::QmdPreparation>,
}

impl From<&PreparedPage> for GuidePage {
    fn from(page: &PreparedPage) -> Self {
        Self {
            source: page.source.clone(),
            path: page.path.clone(),
            location: page.location.clone(),
            source_ranges: page.source_ranges.clone(),
            preparation: page.preparation.clone(),
        }
    }
}

pub(super) fn deferred_pages(
    workspace: &Workspace,
    documents: &[crate::validation::ResolvedDocument],
) -> Result<BTreeMap<String, GuidePage>, std::io::Error> {
    let mut deferred = BTreeMap::new();
    for record in documents {
        let DocumentIdentity::Page { page: id } = &record.document else {
            continue;
        };
        let page = &workspace.pages[id];
        let PageKind::Authored {
            collection: collection_id,
        } = &page.kind
        else {
            continue;
        };
        let collection = &workspace.content_collections[collection_id];
        if !guide_examples::enabled(collection)
            || page
                .document
                .provenance
                .iter()
                .any(|record| matches!(record.activity, ProvenanceActivity::GuideExamples { .. }))
        {
            continue;
        }
        let source = page
            .document
            .raw_source
            .as_ref()
            .expect("validated guide source");
        let location = page
            .document
            .source_location
            .as_ref()
            .expect("validated guide location");
        let prepared = guide_examples::prepare_retained(
            source,
            collection_id,
            collection,
            location,
            &record.source_ranges,
            &page.document.document.blocks,
        )
        .map_err(std::io::Error::other)?;
        let examples = guide_examples::plan(
            source,
            prepared.preparation.as_ref(),
            collection,
            workspace,
            |_| true,
        )
        .map_err(|(_, message)| std::io::Error::other(message))?;
        if guide_examples::needs_composition(workspace, &examples) {
            deferred.insert(
                id.clone(),
                GuidePage {
                    source: source.clone(),
                    path: location.path.as_str().into(),
                    location: location.clone(),
                    source_ranges: record.source_ranges.clone(),
                    preparation: prepared.preparation,
                },
            );
        }
    }
    Ok(deferred)
}

impl WorkspaceSources {
    pub(super) fn guide_plans(&self) -> Result<Plans, AssemblyError> {
        let mut plans = BTreeMap::new();
        let pages = self
            .prepared_pages
            .iter()
            .filter_map(|(id, page)| {
                let collection = &self.workspace.content_collections
                    [&self.configuration.content[page.collection].id];
                guide_examples::enabled(collection).then(|| (id, GuidePage::from(page)))
            })
            .chain(
                self.bundles
                    .deferred_guides
                    .iter()
                    .map(|(id, page)| (id, page.clone())),
            );
        for (id, page) in pages {
            let PageKind::Authored { collection } = &self.workspace.pages[id].kind else {
                continue;
            };
            let collection = &self.workspace.content_collections[collection];
            let examples = guide_examples::plan(
                &page.source,
                page.preparation.as_ref(),
                collection,
                &self.workspace,
                |id| {
                    self.paths.packages.iter().any(|package| package.id == id)
                        || self.workspace.package_releases.contains_key(id)
                },
            )
            .map_err(|(span, message)| failure(&page, span, message))?;
            if guide_examples::needs_composition(&self.workspace, &examples) {
                continue;
            }
            if !examples.is_empty() {
                let mut blocks = self.workspace.pages[id].document.document.blocks.clone();
                let shapes = examples
                    .iter()
                    .map(|example| GuideExampleOutcome {
                        span: example.span,
                        package: example.package.clone(),
                        runtime_version: String::new(),
                        outputs: Vec::new(),
                    })
                    .collect::<Vec<_>>();
                if !guide_examples::project(&mut blocks, page.preparation.as_ref(), &shapes) {
                    return Err(failure(
                        &page,
                        examples[0].span,
                        "Runnable fence is outside supported page content.",
                    ));
                }
                plans.insert(id.clone(), (page, examples));
            }
        }
        Ok(plans)
    }

    pub(crate) async fn execute_guide_examples(
        &mut self,
        deadlines: ExecutionDeadlines,
        cancellation: &mut ExecutionCancellation<'_>,
    ) -> Result<(), AssemblyError> {
        for (id, (page, examples)) in self.guide_plans()? {
            self.revalidate()?;
            let page = &page;
            let frozen = page
                .preparation
                .as_ref()
                .is_some_and(|p| p.freeze != crate::documents::FreezeMode::Off);
            if !self.guide_run.selects(&id, frozen) {
                continue;
            }
            let restored = if frozen && !self.guide_run.refreshing() {
                let prepared = self.prepared_pages.get(&id).ok_or_else(|| {
                    std::io::Error::other("Frozen guide requires its source workspace")
                })?;
                frozen::restore_native(self, prepared, &examples)
                    .map_err(|error| self.frozen_error(prepared, error))?
            } else {
                None
            };
            let (results, assets) = if let Some(results) = restored {
                results
            } else {
                if frozen {
                    self.guide_run.record_refresh(&id);
                }
                self.run_native_guide(&id, page, &examples, deadlines, cancellation)
                    .await?
            };
            let document = &mut self
                .workspace
                .pages
                .get_mut(&id)
                .expect("authored page")
                .document;
            if !guide_examples::project(
                &mut document.document.blocks,
                page.preparation.as_ref(),
                &results,
            ) {
                return Err(failure(
                    page,
                    examples[0].span,
                    "Could not associate guide outputs with their source fences.",
                ));
            }
            document.provenance.push(Provenance {
                activity: ProvenanceActivity::GuideExamples {
                    input: InputFingerprint {
                        source: page.location.clone(),
                        fingerprint: fingerprint_bytes(page.source.as_bytes()),
                    },
                    examples: results,
                },
                source: Some(source(&page.location)),
                span: None,
                tools: crate::provenance::builtin_tools(),
            });
            self.native_assets.extend(assets);
        }
        Ok(())
    }
    async fn run_native_guide(
        &self,
        id: &str,
        page: &GuidePage,
        examples: &[Example],
        deadlines: ExecutionDeadlines,
        cancellation: &mut ExecutionCancellation<'_>,
    ) -> Result<GuideResults, AssemblyError> {
        let source_staging = self
            .bundles
            .deferred_guides
            .contains_key(id)
            .then(crate::releases::tempdir)
            .transpose()?;
        let source_runtime = if let Some(staging) = &source_staging {
            let ContentOwner::Package { package } = &self.workspace.pages[id].owner else {
                unreachable!("release guide has a package owner");
            };
            Some(
                crate::releases::GuideRuntime::prepare(package, staging.path())?
                    .ok_or_else(|| std::io::Error::other("missing release checkout for guide"))?,
            )
        } else {
            None
        };
        if let Some(runtime) = &source_runtime {
            runtime
                .prepare_working_directory(deadlines, cancellation)
                .await
                .map_err(|error| failure(page, examples[0].span, error.to_string()))?;
        }
        let working_directory = source_runtime
            .as_ref()
            .map(|runtime| runtime.guide_directory(&page.location))
            .unwrap_or_else(|| page.path.parent().expect("page parent").to_owned());
        let mut groups: Vec<Vec<(usize, &Example)>> = Vec::new();
        for (ordinal, example) in examples.iter().enumerate() {
            if let Some(group) = groups
                .iter_mut()
                .find(|group| group[0].1.package == example.package)
            {
                group.push((ordinal, example));
            } else {
                groups.push(vec![(ordinal, example)]);
            }
        }
        let mut results = BTreeMap::new();
        let mut assets = BTreeMap::new();
        let mut sessions = Vec::new();
        for group in groups {
            let example = group[0].1;
            let staging = crate::releases::tempdir()?;
            let release = crate::releases::GuideRuntime::prepare(&example.package, staging.path())
                .map_err(|error| failure(page, example.span, error.to_string()))?;
            let local = self.paths.packages.iter().find(|p| p.id == example.package);
            let package_root = release
                .as_ref()
                .map(|runtime| &runtime.root)
                .or_else(|| local.map(|package| &package.path))
                .expect("validated package");
            let metadata = &self.workspace.packages[&example.package].metadata;
            let blocks = group
                .iter()
                .map(|(_, block)| block.code.as_str())
                .collect::<Vec<_>>();
            let mut request = serde_json::json!({
                "root": package_root,
                "blocks": blocks,
                "warnings": group.iter().map(|(_, block)| block.warning).collect::<Vec<_>>(),
                "messages": group.iter().map(|(_, block)| block.message).collect::<Vec<_>>(),
            });
            let helper = staging.path().join(if example.language == "python" {
                "guide.py"
            } else {
                "guide.R"
            });
            let mut command = if example.language == "python" {
                let interpreter = release
                    .as_ref()
                    .map(|_| Path::new("python"))
                    .or(self.python_interpreter.as_deref())
                    .ok_or_else(|| {
                        failure(
                            page,
                            example.span,
                            "No native Python interpreter was selected during extraction.",
                        )
                    })?;
                if let Some(runtime) = &release {
                    request["targets"] = serde_json::json!(runtime.targets);
                } else {
                    let package = local.expect("local Python package");
                    let modules: std::collections::BTreeSet<_> = package
                        .targets
                        .iter()
                        .filter(|target| {
                            self.workspace.packages[&package.id].extraction_targets[&target.id]
                                .extractor
                                == "python"
                        })
                        .filter_map(|target| {
                            let entry = if target.path.is_dir() {
                                target.path.join("__init__.py")
                            } else {
                                target.path.clone()
                            };
                            crate::extractors::python::module_name(
                                &entry,
                                &target.path,
                                &package.path,
                                "3.14",
                            )
                            .map(|(module, _)| module)
                        })
                        .collect();
                    request["modules"] = serde_json::json!(modules);
                    request["import_roots"] =
                        serde_json::json!(crate::extractors::python::import_roots(package));
                }
                fs::write(&helper, include_str!("guide_examples.py"))?;
                fs::write(
                    staging.path().join("python_environment.py"),
                    include_str!("python_environment.py"),
                )?;
                let mut command = super::python_native::command(interpreter, staging.path());
                command.arg(&helper);
                command
            } else {
                let Some(PackageMetadata::R(metadata)) = metadata else {
                    return Err(failure(
                        page,
                        example.span,
                        "Native R execution requires extracted package metadata.",
                    ));
                };
                request["plot_sizes"] = serde_json::json!(
                    group
                        .iter()
                        .map(|(_, block)| block.plot_size)
                        .collect::<Vec<_>>()
                );
                request["name"] = serde_json::json!(metadata.description.name);
                request["version"] = serde_json::json!(metadata.description.version);
                fs::write(
                    &helper,
                    concat!(
                        include_str!("r_runtime.R"),
                        "\n",
                        include_str!("r_environment.R"),
                        "\n",
                        include_str!("guide_examples.R")
                    ),
                )?;
                let mut command = tokio::process::Command::new("R");
                command
                    .args(["--vanilla", "--slave", "-f"])
                    .arg(&helper)
                    .arg("--args");
                command
            };
            if let Some(runtime) = &release {
                request["working_directory"] = serde_json::json!(working_directory);
                command = runtime.command(&command)?;
            } else {
                command.current_dir(&working_directory);
            }
            fs::write(staging.path().join("request.json"), request.to_string())?;
            let errors = staging.path().join("errors");
            command
                .arg(staging.path())
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(fs::File::create(&errors)?)
                .kill_on_drop(true);
            #[cfg(target_os = "linux")]
            command.process_group(0);
            sessions.push(GuideSession {
                command,
                process: None,
                staging,
                errors,
                package_root: package_root.clone(),
                release,
                group,
            });
        }

        let mut schedule: Vec<_> = sessions
            .iter()
            .enumerate()
            .flat_map(|(session, runner)| {
                runner
                    .group
                    .iter()
                    .enumerate()
                    .map(move |(cell, (ordinal, _))| (*ordinal, session, cell))
            })
            .collect();
        if page.preparation.as_ref().is_some() {
            schedule.sort_unstable_by_key(|&(ordinal, _, _)| ordinal);
        }
        let run = async {
            for (_, session, cell) in schedule {
                sessions[session]
                    .run_cell(cell, page, deadlines, cancellation)
                    .await?;
                if cell + 1 == sessions[session].group.len() {
                    sessions[session]
                        .finish(page, deadlines, cancellation)
                        .await?;
                }
            }
            for session in &sessions {
                let example = session.group[0].1;
                let failed = |message| failure(page, example.span, message);
                let output: Results = serde_json::from_slice(
                    &read_bounded(&session.staging.path().join("results.json"))
                        .map_err(|error| failed(error.to_string()))?,
                )
                .map_err(|error| failed(format!("Invalid guide output: {error}")))?;
                if output.blocks.len() != session.group.len() || output.version.trim().is_empty() {
                    return Err(failed("Incomplete guide execution results.".into()));
                }
                for (index, ((ordinal, block), outputs)) in
                    session.group.iter().zip(output.blocks).enumerate()
                {
                    let outputs =
                        decode_outputs(outputs, index, session.staging.path(), &mut assets)
                            .map_err(|error| failure(page, block.span, error.to_string()))?;
                    if !block.valid_figure_count(&outputs) {
                        return Err(failure(
                            page,
                            block.span,
                            "The number of figure subcaptions must match the number of plots.",
                        ));
                    }
                    results.insert(
                        *ordinal,
                        GuideExampleOutcome {
                            span: block.span,
                            package: block.package.clone(),
                            runtime_version: output.version.clone(),
                            outputs,
                        },
                    );
                }
            }
            Ok::<_, AssemblyError>(())
        }
        .await;
        if let Err(error) = run {
            for session in &mut sessions {
                if let Some(process) = &mut session.process {
                    process.kill();
                }
            }
            for session in &mut sessions {
                if let Some(process) = &mut session.process
                    && let Err(cleanup) = super::rd_examples::terminate(process, deadlines).await
                {
                    return Err(AssemblyError::Cleanup {
                        cause: Box::new(error),
                        source: std::io::Error::other(cleanup),
                    });
                }
            }
            return Err(error);
        }
        for session in sessions {
            if let Some(runtime) = session.release {
                runtime.finish()?;
            }
            session.staging.close()?;
        }
        if let Some(runtime) = source_runtime {
            runtime.finish()?;
        }
        self.revalidate()?;
        let results = results.into_values().collect::<Vec<_>>();

        Ok((results, assets))
    }
}

// Each helper waits for a permit before a cell and acknowledges its completion
// after writing outputs. The filesystem handshake leaves the cell's stdin alone.
struct GuideSession<'a> {
    command: tokio::process::Command,
    process: Option<super::rd_examples::Process>,
    release: Option<crate::releases::GuideRuntime>,
    staging: tempfile::TempDir,
    errors: PathBuf,
    package_root: PathBuf,
    group: Vec<(usize, &'a Example)>,
}

impl GuideSession<'_> {
    async fn run_cell(
        &mut self,
        index: usize,
        page: &GuidePage,
        deadlines: ExecutionDeadlines,
        cancellation: &mut ExecutionCancellation<'_>,
    ) -> Result<(), AssemblyError> {
        let example = self.group[index].1;
        if self.process.is_none() {
            let child = self
                .command
                .spawn()
                .map_err(|error| failure(page, example.span, error.to_string()))?;
            self.process = Some(super::rd_examples::Process {
                #[cfg(target_os = "linux")]
                group: child
                    .id()
                    .and_then(|pid| rustix::process::Pid::from_raw(pid as i32)),
                child,
            });
            self.wait_for(
                Some("ready"),
                deadlines.startup,
                page,
                example,
                cancellation,
            )
            .await?;
        }
        fs::write(self.staging.path().join(format!("run-{index}")), [])?;
        self.wait_for(
            Some(&format!("done-{index}")),
            deadlines.cell,
            page,
            example,
            cancellation,
        )
        .await
    }

    async fn finish(
        &mut self,
        page: &GuidePage,
        deadlines: ExecutionDeadlines,
        cancellation: &mut ExecutionCancellation<'_>,
    ) -> Result<(), AssemblyError> {
        self.wait_for(
            None,
            deadlines.shutdown,
            page,
            self.group.last().unwrap().1,
            cancellation,
        )
        .await?;
        self.process.take();
        Ok(())
    }

    async fn wait_for(
        &mut self,
        marker: Option<&str>,
        milliseconds: u64,
        page: &GuidePage,
        example: &Example,
        cancellation: &mut ExecutionCancellation<'_>,
    ) -> Result<(), AssemblyError> {
        let marker = marker.map(|name| self.staging.path().join(name));
        let process = self.process.as_mut().expect("started guide session");
        let wait_marker = async {
            let Some(path) = &marker else {
                return std::future::pending().await;
            };
            while !path.try_exists()? {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            Ok::<_, std::io::Error>(())
        };
        let status = tokio::select! {
            biased;
            () = cancellation.as_mut() => return Err(AssemblyError::Cancelled),
            status = process.child.wait() => status?,
            result = wait_marker => return result.map_err(Into::into),
            () = tokio::time::sleep(Duration::from_millis(milliseconds.max(1))) => {
                return Err(failure(page, example.span, "Native guide execution timed out."));
            }
        };
        if status.success()
            && marker
                .as_ref()
                .map(|path| path.try_exists())
                .transpose()?
                .unwrap_or(true)
        {
            return Ok(());
        }
        let message = read_bounded(&self.errors)
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .unwrap_or_default()
            .replace(self.staging.path().to_string_lossy().as_ref(), "<runner>")
            .replace(self.package_root.to_string_lossy().as_ref(), "<package>");
        Err(failure(
            page,
            example.span,
            format!(
                "{} guide execution failed ({status}). {}",
                example.language,
                message.trim()
            ),
        ))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Results {
    version: String,
    blocks: Vec<Vec<Output>>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]
enum Output {
    Text { text: String },
    TextFile { file: String },
    Image { file: String },
}

fn read_bounded(path: &Path) -> std::io::Result<Vec<u8>> {
    let limit = super::documenter_examples::MAX_OUTPUT;
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(limit + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(std::io::Error::other(
            "Guide output exceeds the output limit.",
        ));
    }
    Ok(bytes)
}

fn decode_outputs(
    outputs: Vec<Output>,
    index: usize,
    staging: &Path,
    assets: &mut BTreeMap<DiagnosticPath, ContentAsset>,
) -> std::io::Result<Vec<DocumenterOutput>> {
    let mut decoded = Vec::new();
    for (position, output) in outputs.into_iter().enumerate() {
        match output {
            Output::Text { text } => decoded.push(DocumenterOutput::Text { text }),
            Output::TextFile { file } if file == format!("text-{index}") => {
                let path = crate::paths::resolve_input_file(
                    staging,
                    "guide output",
                    Path::new(&file),
                    staging,
                )
                .map_err(std::io::Error::other)?;
                let text =
                    String::from_utf8(read_bounded(&path)?).map_err(std::io::Error::other)?;
                if !text.is_empty() {
                    decoded.push(DocumenterOutput::Text { text });
                }
            }
            Output::Image { file } if file == format!("figure-{index}-{position}.png") => {
                let path = crate::paths::resolve_input_file(
                    staging,
                    "guide figure",
                    Path::new(&file),
                    staging,
                )
                .map_err(std::io::Error::other)?;
                let bytes = read_bounded(&path)?;
                let media_type = "image/png";
                crate::execution::assets::validate_image_bytes(media_type, &bytes)
                    .map_err(std::io::Error::other)?;
                let fingerprint = fingerprint_bytes(&bytes);
                let path = DiagnosticPath::try_from(format!(
                    "guide-assets/sha256/{}.png",
                    fingerprint.value
                ))
                .map_err(std::io::Error::other)?;
                assets.insert(
                    path.clone(),
                    ContentAsset {
                        fingerprint: fingerprint.clone(),
                        media_type: media_type.into(),
                        bytes,
                    },
                );
                decoded.push(DocumenterOutput::Image {
                    media_type: media_type.into(),
                    asset: AssetReference { path, fingerprint },
                });
            }
            _ => return Err(std::io::Error::other("Unexpected guide output path.")),
        }
    }
    Ok(decoded)
}
