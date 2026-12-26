//! Portable guide results. Only the manifest commits a new generation.
//! Treat checked-in records as untrusted input, just like snapshots.
use super::r_native::GeneratedWrites;
use super::*;
use crate::documents::FreezeMode;
use crate::ir::{DocumenterOutput, GuideExampleOutcome};
use crate::snapshots::StoredPage;
use crate::validation::ContentAsset;
use serde::{Deserialize, Serialize};
use std::io::{self, Write};

const SCHEMA: &str = "diplodocus-freeze-v1";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema: String,
    inputs: Fingerprint,
    digest: Fingerprint,
    results: Results,
}

#[derive(Serialize, Deserialize)]
#[serde(
    tag = "engine",
    content = "page",
    rename_all = "lowercase",
    deny_unknown_fields
)]
enum Results {
    Jupyter(Box<StoredPage>),
    Native(Vec<GuideExampleOutcome>),
}

type SavedResults = (Results, BTreeMap<String, ContentAsset>);

struct Store {
    root: PathBuf,
    relative: PathBuf,
    inputs: Fingerprint,
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

impl Store {
    fn new<'a>(
        sources: &WorkspaceSources,
        page: &PreparedPage,
        examples: impl IntoIterator<Item = &'a String>,
    ) -> io::Result<Self> {
        let collection = &sources.configuration.content[page.collection];
        let packages = examples
            .into_iter()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(|id| {
                let package = &sources.workspace.packages[id];
                let root = Path::new(package.path.as_ref().map_or("", DiagnosticPath::as_str));
                let inputs = sources
                    .selections
                    .extraction
                    .iter()
                    .filter(|(target, _)| &target.package == id)
                    .flat_map(|(_, files)| files.iter().map(|file| root.join(file)))
                    .chain(std::iter::once(root.join(package.metadata_path.as_str())))
                    .filter_map(|path| {
                        let key = DiagnosticPath::try_from(path.to_str()?.to_owned()).ok()?;
                        Some((
                            key.clone(),
                            sources
                                .evidence
                                .inputs
                                .get(&package.repository)?
                                .get(&key)?,
                        ))
                    })
                    .collect::<BTreeMap<_, _>>();
                (
                    inputs,
                    id,
                    &package.repository,
                    &package.path,
                    &package.version,
                    &package.ecosystem,
                )
            })
            .collect::<Vec<_>>();
        // A merged header normalizes the page's YAML. Preserve the original
        // guide identity even for edits that leave the effective options intact.
        let mut source = fingerprint_bytes(page.source.as_bytes());
        if !page.metadata_paths.is_empty() {
            let original = sources
                .evidence
                .inputs
                .get(&page.location.repository)
                .and_then(|files| files.get(&page.location.path))
                .ok_or_else(|| invalid("missing original guide fingerprint"))?;
            source = fingerprint_bytes(&serde_json::to_vec(&(source, original))?);
        }
        let inputs = fingerprint_bytes(&serde_json::to_vec(&(
            SCHEMA,
            crate::provenance::PANACHE_VERSION,
            "qmd-mvp-v1",
            &page.location,
            &collection.id,
            &collection.execution,
            source,
            &page.source_ranges,
            sources
                .evidence
                .declared_environment_inputs
                .get(&collection.id),
            packages,
        ))?);
        Ok(Self {
            root: sources.paths.configuration_directory.clone(),
            relative: Path::new("_freeze")
                .join(&collection.repository)
                .join(&collection.id)
                .join(page.location.path.as_str()),
            inputs,
        })
    }

    fn directory(&self, create: bool) -> io::Result<PathBuf> {
        let mut path = self.root.clone();
        for part in self.relative.components() {
            let std::path::Component::Normal(name) = part else {
                return Err(invalid("invalid frozen guide path"));
            };
            path.push(name);
            if create
                && let Err(error) = fs::create_dir(&path)
                && error.kind() != io::ErrorKind::AlreadyExists
            {
                return Err(error);
            }
            if !fs::symlink_metadata(&path)?.is_dir() {
                return Err(invalid("expected a directory without symlinks"));
            }
        }
        Ok(path)
    }

    fn load(&self, auto: bool) -> io::Result<Option<SavedResults>> {
        match self.read_results() {
            Ok(None) if !auto => Err(invalid("stale results")),
            Err(error) if auto && error.kind() == io::ErrorKind::NotFound => Ok(None),
            result => result,
        }
    }

    fn read_results(&self) -> io::Result<Option<SavedResults>> {
        let dir = self.directory(false)?;
        let manifest: Manifest = serde_json::from_slice(&read(&dir.join("manifest.json"))?)?;
        if manifest.schema != SCHEMA {
            return Err(invalid("incompatible frozen results"));
        }
        if manifest.digest != fingerprint_bytes(&serde_json::to_vec(&manifest.results)?) {
            return Err(invalid("damaged results"));
        }
        if manifest.inputs != self.inputs {
            return Ok(None);
        }
        let mut assets = BTreeMap::new();
        let mut load = |fingerprint: &Fingerprint, media: &str| -> io::Result<()> {
            let key = &fingerprint.value;
            if key.len() != 64 || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(invalid("invalid asset digest"));
            }
            if !assets.contains_key(key) {
                let bytes = read(&dir.join(key))?;
                if fingerprint_bytes(&bytes) != *fingerprint {
                    return Err(invalid("damaged asset"));
                }
                assets.insert(
                    key.clone(),
                    ContentAsset {
                        fingerprint: fingerprint.clone(),
                        media_type: media.into(),
                        bytes,
                    },
                );
            }
            Ok(())
        };
        match &manifest.results {
            Results::Native(examples) => {
                for output in examples.iter().flat_map(|x| &x.outputs) {
                    if let DocumenterOutput::Image { asset, media_type } = output {
                        load(&asset.fingerprint, media_type)?;
                    }
                }
            }
            Results::Jupyter(page) => {
                for asset in page.assets() {
                    load(&asset.reference.fingerprint, &asset.media_type)?;
                }
            }
        }
        Ok(Some((manifest.results, assets)))
    }

    fn publish(
        self,
        results: Results,
        assets: &BTreeMap<String, ContentAsset>,
        writes: &mut GeneratedWrites,
    ) -> io::Result<()> {
        let dir = self.directory(true)?;
        let manifest = Manifest {
            schema: SCHEMA.into(),
            inputs: self.inputs,
            digest: fingerprint_bytes(&serde_json::to_vec(&results)?),
            results,
        };
        let mut bytes = serde_json::to_vec_pretty(&manifest)?;
        bytes.push(b'\n');
        for (key, asset) in assets {
            if fingerprint_bytes(&asset.bytes).value != *key {
                return Err(invalid("asset changed during publication"));
            }
            publish(&dir, key, &asset.bytes, writes)?;
        }
        publish(&dir, "manifest.json", &bytes, writes)
    }
}

fn read(path: &Path) -> io::Result<Vec<u8>> {
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(invalid("expected a regular frozen result file"));
    }
    fs::read(path)
}

fn publish(dir: &Path, name: &str, bytes: &[u8], writes: &mut GeneratedWrites) -> io::Result<()> {
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    temp.write_all(bytes)?;
    let path = dir.join(name);
    temp.persist(&path)?;
    writes.insert(path, Some(fingerprint_bytes(bytes)));
    Ok(())
}

#[derive(Debug)]
pub(super) enum GuideRun {
    Build(BTreeSet<String>),
    Check,
    Refresh(BTreeSet<String>),
}

impl Default for GuideRun {
    fn default() -> Self {
        Self::Build(BTreeSet::new())
    }
}

impl GuideRun {
    pub(super) fn automatic(&self, mode: FreezeMode) -> bool {
        matches!(self, Self::Build(_)) && mode == FreezeMode::Auto
    }

    pub(super) fn record_refresh(&mut self, id: &str) {
        if let Self::Build(ids) = self {
            ids.insert(id.to_owned());
        }
    }

    pub(super) fn selects(&self, id: &str, frozen: bool) -> bool {
        match self {
            Self::Build(_) => true,
            Self::Check => frozen,
            Self::Refresh(ids) => ids.contains(id),
        }
    }

    pub(super) fn refreshing(&self) -> bool {
        matches!(self, Self::Refresh(_))
    }
}

impl WorkspaceSources {
    pub(crate) fn check_frozen(&mut self) -> bool {
        self.guide_run = GuideRun::Check;
        self.prepared_pages.values().any(is_frozen)
    }

    pub(crate) fn select_frozen(&mut self, guide: Option<&Path>) -> Result<(), AssemblyError> {
        let path = guide.map(fs::canonicalize).transpose()?;
        let mut selected = BTreeSet::new();
        for (id, page) in &self.prepared_pages {
            if is_frozen(page) && path.as_ref().is_none_or(|p| p == &page.path) {
                selected.insert(id.clone());
            }
        }
        if path.is_some() && selected.len() != 1 {
            return Err(invalid(
                "Select one executable QMD guide with `execute.freeze` set to true or auto.",
            )
            .into());
        }
        self.guide_run = GuideRun::Refresh(selected);
        Ok(())
    }

    pub(super) fn frozen_error(
        &self,
        page: &PreparedPage,
        reason: impl std::fmt::Display,
    ) -> AssemblyError {
        let cwd = std::env::current_dir().unwrap_or_default();
        let relative = |p: &Path| p.strip_prefix(&cwd).unwrap_or(p).display().to_string();
        let config = relative(&self.configuration_path);
        let guide = relative(&page.path);
        let command = format!("diplodocus freeze --config {config:?} {guide:?}");
        AssemblyError::Diagnostics(vec![
            diagnostic(
                DiagnosticCode::InvalidFrozenResults,
                format!("Cannot use frozen results for {guide} ({reason}). Run `{command}`."),
            )
            .with_source(source(&page.location)),
        ])
    }
}

fn is_frozen(page: &PreparedPage) -> bool {
    page.preparation()
        .is_some_and(|p| p.freeze != FreezeMode::Off && p.execution_eligible)
}

impl ExecutedWorkspace {
    pub(crate) fn publish_frozen(
        &self,
        resolved: &crate::validation::ResolvedWorkspace,
        writes: &mut GeneratedWrites,
    ) -> Result<(), AssemblyError> {
        let sources = self.sources();
        let ids = match &sources.guide_run {
            GuideRun::Build(ids) | GuideRun::Refresh(ids) if !ids.is_empty() => ids,
            _ => return Ok(()),
        };

        sources.revalidate()?;
        for id in ids {
            let page = &sources.prepared_pages[id];
            let mut assets = BTreeMap::new();
            let mut include = |key: &str| -> io::Result<()> {
                let asset = resolved
                    .assets()
                    .get(key)
                    .ok_or_else(|| invalid("missing generated image"))?;
                assets.insert(key.to_owned(), asset.clone());
                Ok(())
            };
            let (store, results) = if let Some(result) = self.pages.get(id) {
                let stored = StoredPage::capture(result.validated(), page.citation_inputs.clone())
                    .map_err(io::Error::other)?;
                for asset in stored.assets() {
                    include(&asset.reference.fingerprint.value)?;
                }
                (
                    Store::new(sources, page, &[])?,
                    Results::Jupyter(Box::new(stored)),
                )
            } else {
                let examples = sources.workspace.pages[id]
                    .document
                    .provenance
                    .iter()
                    .find_map(|p| {
                        if let crate::ir::ProvenanceActivity::GuideExamples { examples, .. } =
                            &p.activity
                        {
                            Some(examples)
                        } else {
                            None
                        }
                    })
                    .ok_or_else(|| invalid("missing guide results"))?;
                for output in examples.iter().flat_map(|x| &x.outputs) {
                    if let DocumenterOutput::Image { asset, .. } = output {
                        include(&asset.fingerprint.value)?;
                    }
                }
                (
                    Store::new(sources, page, examples.iter().map(|x| &x.package))?,
                    Results::Native(examples.clone()),
                )
            };
            store.publish(results, &assets, writes)?;
        }
        Ok(())
    }
}

pub(super) fn restore_native(
    sources: &WorkspaceSources,
    page: &PreparedPage,
    plan: &[crate::documents::guide_examples::Example],
) -> io::Result<Option<super::guide_examples::GuideResults>> {
    let store = Store::new(sources, page, plan.iter().map(|x| &x.package))?;
    let Some((results, assets)) = store.load(
        sources
            .guide_run
            .automatic(page.preparation().unwrap().freeze),
    )?
    else {
        return Ok(None);
    };
    let Results::Native(results) = results else {
        return Err(invalid("wrong engine"));
    };
    if plan.len() != results.len() {
        return Err(invalid("wrong result count"));
    }
    let mut images = BTreeMap::new();
    for (block, result) in plan.iter().zip(&results) {
        if !block.matches_result(result) {
            return Err(invalid("invalid native result association"));
        }
        for output in &result.outputs {
            if let DocumenterOutput::Image { asset, media_type } = output {
                let image = &assets[&asset.fingerprint.value];
                if asset.fingerprint != image.fingerprint {
                    return Err(invalid("invalid native image association"));
                }
                crate::execution::assets::validate_image_bytes(media_type, &image.bytes)
                    .map_err(io::Error::other)?;
                images.insert(asset.path.clone(), image.clone());
            }
        }
    }
    Ok(Some((results, images)))
}

pub(super) fn restore_jupyter(
    sources: &WorkspaceSources,
    page: &PreparedPage,
    request: &crate::execution::PageExecutionRequest,
    context: &crate::execution::ExecutionContext<'_>,
) -> io::Result<Option<PageExecutionResult>> {
    use crate::execution::{
        PreparedExecution, assets::PageAssetStore, output_safety::AuthoredOutputContext,
    };
    let preparation = page.preparation().unwrap();
    let Some((results, assets)) =
        Store::new(sources, page, &[])?.load(sources.guide_run.automatic(preparation.freeze))?
    else {
        return Ok(None);
    };
    let Results::Jupyter(stored) = results else {
        return Err(invalid("wrong engine"));
    };
    let output_context = AuthoredOutputContext::new(
        page.location.clone(),
        request.page.collection.clone(),
        preparation.authored_anchors.clone(),
    );
    let prepared = PreparedExecution::checked(
        request.clone(),
        page.source.as_bytes().to_vec(),
        output_context,
    )
    .map_err(io::Error::other)?;
    let checked = stored
        .restore(&prepared, &assets)
        .map_err(io::Error::other)?;
    let mut store = PageAssetStore::new(
        prepared.request().page.clone(),
        context.repository_root.clone(),
        context.asset_staging_directory.clone(),
    )
    .map_err(io::Error::other)?;
    for asset in stored.assets() {
        store
            .stage_cached(asset, &assets[&asset.reference.fingerprint.value].bytes)
            .map_err(io::Error::other)?;
    }
    PageExecutionResult::retain(checked, store)
        .map(Some)
        .map_err(io::Error::other)
}
