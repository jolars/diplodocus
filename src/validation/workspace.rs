use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{references, relationships};
use crate::assembly::{AssemblyError, ExecutedWorkspace, WorkspaceSources};
use crate::diagnostics::{
    Diagnostic, DiagnosticCode, DiagnosticEntity, DiagnosticPath, DiagnosticSource, Severity,
};
use crate::execution::assets::{validate_authored_image_bytes, validate_image_bytes};
use crate::ir::*;
use crate::provenance::fingerprint_bytes;

mod repository_links;
mod walk;
pub(crate) use repository_links::repository_target_url;
pub(crate) use walk::{
    anchors as document_anchors, anchors_for as document_anchors_for,
    references as document_references,
};

pub(crate) fn external_url_allowed(kind: ReferenceKind, spelling: &str, generated: bool) -> bool {
    let Ok(decoded) = percent_encoding::percent_decode_str(spelling).decode_utf8() else {
        return false;
    };
    if spelling
        .chars()
        .chain(decoded.chars())
        .any(|c| c.is_control() || c == '\\')
    {
        return false;
    }
    let Ok(url) = url::Url::parse(spelling) else {
        return false;
    };
    if !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    match kind {
        ReferenceKind::Link => matches!(url.scheme(), "https" | "http" | "mailto"),
        ReferenceKind::Image => {
            !generated && matches!(url.scheme(), "https" | "http") && url.host_str().is_some()
        }
        ReferenceKind::Embed | ReferenceKind::Semantic | ReferenceKind::CrossReference => false,
    }
}

pub(crate) fn semantic_target<'a>(
    document: &SourcedDocument,
    kind: ReferenceKind,
    spelling: &'a str,
) -> Option<&'a str> {
    if kind == ReferenceKind::Semantic {
        return Some(spelling);
    }
    if kind == ReferenceKind::Link
        && matches!(&document.source_format, DocumentFormat::Extracted { name } if matches!(name.as_str(), "julia-markdown" | "rd" | "numpy-docstring" | "python-docstring" | "rustdoc-markdown" | "doxygen-xml" | "jsdoc"))
    {
        return spelling.strip_prefix("@ref ");
    }
    None
}

fn release_repository<'a>(
    id: &str,
    release: &'a crate::ir::PackageRelease,
    repository: &'a str,
) -> &'a str {
    repository
        .strip_prefix(&format!("release:{id}:"))
        .unwrap_or(&release.repository)
}

pub(crate) fn release_deferred(
    document: &SourcedDocument,
    kind: ReferenceKind,
    spelling: &str,
) -> bool {
    kind == ReferenceKind::CrossReference
        || semantic_target(document, kind, spelling).is_some()
        || (kind == ReferenceKind::Link
            && spelling.starts_with("@ref ")
            && matches!(
                document.source_format,
                DocumentFormat::Authored {
                    format: crate::documents::AuthoredFormat::Documenter
                }
            ))
}

/// A document's semantic owner, independent of its rendered URL.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum DocumentIdentity {
    /// An authored or assembled page.
    Page {
        /// Workspace page ID.
        page: String,
    },
    /// Documentation attached to an API item.
    Item {
        /// Package-scoped item identity.
        item: ItemReference,
    },
    /// Documentation attached to an explicit concept.
    Concept {
        /// Workspace concept ID.
        concept: String,
    },
}

/// Portable destination of a resolved authored reference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum ReferenceTarget {
    /// Selected, inert Jupyter notebook data.
    Notebook {
        /// Matching cells in their original order.
        cells: Vec<crate::ir::NotebookCell>,
    },
    /// Canonical API item, including callable-family identity.
    Item {
        /// Package-scoped identity.
        item: ItemReference,
    },
    /// Another declared page or an anchor in it.
    Page {
        /// Semantic page ID.
        page: String,
        /// Decoded authored anchor.
        fragment: Option<String>,
    },
    /// An anchor within the containing document.
    Anchor {
        /// Decoded authored anchor.
        fragment: String,
    },
    /// Bytes retained in the snapshot, without a checkout dependency.
    Asset {
        /// Content-addressed portable asset.
        asset: AssetReference,
        /// Optional decoded fragment, such as a PDF page.
        fragment: Option<String>,
    },
    /// An existing undeclared target in the discovered document's repository.
    Repository {
        /// Repository containing the canonical target.
        repository: String,
        /// Canonical repository-relative file or directory.
        path: DiagnosticPath,
        /// Whether the target is a directory rather than a regular file.
        directory: bool,
        /// Whether composition must resolve an absent file to a published page.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        deferred: bool,
        /// Decoded fragment delegated to the repository host.
        fragment: Option<String>,
    },
    /// An external hyperlink or authored image, never fetched by Diplodocus.
    External {
        /// Original URL accepted by the URL parser.
        url: String,
    },
}

/// Reference syntax determines how a generator presents its target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ReferenceKind {
    /// A selected cell in an authored page or Jupyter notebook.
    Embed,
    /// Quarto-style reference to a numbered authored anchor.
    CrossReference,
    /// Code-only semantic reference.
    Semantic,
    /// Ordinary or automatic hyperlink.
    Link,
    /// Inline image.
    Image,
}

/// One reference in document traversal order, including generated Markdown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResolvedReference {
    /// Authored syntax category.
    pub kind: ReferenceKind,
    /// Literal target retained in the document tree.
    pub spelling: String,
    /// Portable destination.
    pub target: ReferenceTarget,
}

/// Resolved metadata for a document, kept separate from its unchanged syntax.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResolvedDocument {
    /// Semantic document owner.
    pub document: DocumentIdentity,
    /// Selected collection-relative filename, independent of canonical source aliases.
    pub collection_path: Option<DiagnosticPath>,
    /// Expanded Markdown ranges mapped to original files and include directives.
    /// Empty for documents without an include source map, including older snapshots.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub source_ranges: Vec<IncludeSourceRange>,
    /// Authored identifiers only; generated headings never add anchors.
    pub anchors: BTreeSet<String>,
    /// References in depth-first document order.
    pub references: Vec<ResolvedReference>,
}

/// Exact local bytes available for a later snapshot transaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentAsset {
    /// Digest of the exact stored bytes.
    pub fingerprint: Fingerprint,
    /// Validated image type, or `application/octet-stream` for a download.
    pub media_type: String,
    /// Owned bytes; generation need never open a checkout.
    pub bytes: Vec<u8>,
}

/// Reference and asset observations; this is not an HTML rendering trust token.
#[derive(Debug)]
pub struct ResolvedWorkspace {
    records: Vec<ResolvedDocument>,
    pub(crate) components: BTreeMap<String, crate::components::ComponentBundle>,
    pub(crate) presentation: crate::configuration::PresentationDefaults,
    public_directories: BTreeMap<PathBuf, (PathBuf, Vec<String>)>,
    pub(crate) public_assets: BTreeMap<String, String>,
    logo: Option<AssetReference>,
    logo_dark: Option<AssetReference>,
    header_logo: Option<AssetReference>,
    header_logo_dark: Option<AssetReference>,
    open_graph: Option<AssetReference>,
    assets: BTreeMap<String, ContentAsset>,
    diagnostics: BTreeSet<Diagnostic>,
    inputs: BTreeMap<PathBuf, AssetObservation>,
    repository_targets: BTreeMap<PathBuf, RepositoryTargetObservation>,
}

#[derive(Debug)]
struct RepositoryTargetObservation {
    path: PathBuf,
    boundary: PathBuf,
    directory: bool,
}

#[derive(Debug, PartialEq, Eq)]
struct AssetObservation {
    path: PathBuf,
    boundary: PathBuf,
    fingerprint: Fingerprint,
}
impl ResolvedWorkspace {
    /// Portable records in semantic document order.
    pub fn records(&self) -> &[ResolvedDocument] {
        &self.records
    }
    /// Deduplicated bytes keyed by SHA-256 digest.
    pub fn assets(&self) -> &BTreeMap<String, ContentAsset> {
        &self.assets
    }
    /// Validated main logo retained with the other portable asset bytes.
    pub fn logo(&self) -> Option<&AssetReference> {
        self.logo.as_ref()
    }
    /// Dark-mode artwork for the main logo.
    pub fn logo_dark(&self) -> Option<&AssetReference> {
        self.logo_dark.as_ref()
    }
    /// Dedicated navbar logo retained with the other portable assets.
    pub fn header_logo(&self) -> Option<&AssetReference> {
        self.header_logo.as_ref()
    }
    /// Dark-mode artwork for the dedicated navbar logo.
    pub fn header_logo_dark(&self) -> Option<&AssetReference> {
        self.header_logo_dark.as_ref()
    }
    /// Validated social preview image retained with the other portable assets.
    pub fn open_graph(&self) -> Option<&AssetReference> {
        self.open_graph.as_ref()
    }
    /// All source and resolution warnings in deterministic order.
    pub fn diagnostics(&self) -> &BTreeSet<Diagnostic> {
        &self.diagnostics
    }
    /// Local assets and repository targets checked by this resolution.
    pub fn input_paths(&self) -> impl Iterator<Item = &Path> {
        self.inputs
            .keys()
            .chain(self.repository_targets.keys())
            .chain(self.public_directories.keys())
            .map(PathBuf::as_path)
    }
    pub(crate) fn shared_file_targets(&self) -> impl Iterator<Item = &Path> {
        self.input_paths()
            .chain(self.inputs.values().map(|entry| entry.path.as_path()))
            .chain(
                self.repository_targets
                    .values()
                    .map(|entry| entry.path.as_path()),
            )
    }
    pub(crate) fn public_directory_paths(&self) -> impl Iterator<Item = &Path> {
        self.public_directories.keys().map(PathBuf::as_path)
    }

    /// Recheck asset bytes and repository target containment and type.
    pub fn revalidate(&self) -> Result<(), AssemblyError> {
        for (selected, (root, files)) in &self.public_directories {
            if public_directory_files(root, selected)? != *files {
                return Err(AssemblyError::inputs_changed(
                    "public asset directory membership verification",
                    selected.display().to_string(),
                ));
            }
        }
        for (selected, observation) in &self.inputs {
            let AssetObservation {
                path,
                boundary,
                fingerprint,
            } = observation;
            if fs::canonicalize(selected)? != *path {
                return Err(AssemblyError::inputs_changed(
                    "asset symlink target verification",
                    selected.display().to_string(),
                ));
            }
            let resolved = crate::paths::resolve_input_file(
                boundary,
                "asset",
                path.strip_prefix(boundary).map_err(|_| {
                    AssemblyError::inputs_changed(
                        "asset boundary verification",
                        selected.display().to_string(),
                    )
                })?,
                boundary,
            )?;
            if resolved != *path {
                return Err(AssemblyError::inputs_changed(
                    "asset target verification",
                    selected.display().to_string(),
                ));
            }
            let observed = fingerprint_bytes(&fs::read(path)?);
            if observed != *fingerprint {
                return Err(AssemblyError::fingerprint_changed(
                    "asset content verification",
                    selected.display(),
                    Some(fingerprint),
                    Some(&observed),
                ));
            }
        }
        for (selected, observation) in &self.repository_targets {
            let resolved = crate::paths::resolve_repository_target(
                selected.strip_prefix(&observation.boundary).map_err(|_| {
                    AssemblyError::inputs_changed(
                        "repository target boundary verification",
                        selected.display().to_string(),
                    )
                })?,
                &observation.boundary,
            )?;
            if resolved != observation.path || resolved.is_dir() != observation.directory {
                return Err(AssemblyError::inputs_changed(
                    "repository target resolution verification",
                    selected.display().to_string(),
                ));
            }
        }
        Ok(())
    }
}

fn public_directory_files(root: &Path, directory: &Path) -> Result<Vec<String>, AssemblyError> {
    let invalid = |path: &Path| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("invalid public asset directory entry: {}", path.display()),
        )
    };
    let mut files = Vec::new();
    let mut pending = vec![directory.to_owned()];
    while let Some(path) = pending.pop() {
        let relative = path.strip_prefix(root).map_err(|_| invalid(&path))?;
        if crate::paths::resolve_repository_target(relative, root)? != path || !path.is_dir() {
            return Err(invalid(&path).into());
        }
        for entry in fs::read_dir(&path)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let path = entry.path();
            if kind.is_dir() {
                pending.push(path);
            } else if kind.is_file() {
                let file = path
                    .strip_prefix(directory)
                    .ok()
                    .and_then(Path::to_str)
                    .filter(|file| crate::components::safe_path(file))
                    .ok_or_else(|| invalid(&path))?;
                files.push(file.to_owned());
            } else {
                return Err(invalid(&path).into());
            }
        }
    }
    files.sort_unstable();
    Ok(files)
}

/// Resolution errors, retaining all deterministic source diagnostics.
#[derive(Debug, thiserror::Error)]
pub enum ResolutionError {
    /// Input observations changed or became unavailable.
    #[error(transparent)]
    Inputs(#[from] AssemblyError),
    /// At least one reference or relationship is invalid.
    #[error("workspace reference validation failed")]
    Diagnostics(Vec<Diagnostic>),
}
impl ResolutionError {
    /// Portable diagnostics, when the failure came from reference validation.
    pub fn diagnostics(&self) -> &[Diagnostic] {
        match self {
            Self::Diagnostics(diagnostics) => diagnostics,
            _ => &[],
        }
    }
}

/// Resolve static documents and collect checked-in assets without creating files.
///
/// This operation never discovers a kernel, runs authored code, reads an
/// execution cache, or publishes output. It checks only outputs already present.
pub fn resolve_workspace(sources: &WorkspaceSources) -> Result<ResolvedWorkspace, ResolutionError> {
    resolve(
        sources,
        sources.native_assets.clone(),
        ResolutionPhase::Source,
    )
}

pub(crate) fn resolve_bundle(
    sources: &WorkspaceSources,
) -> Result<ResolvedWorkspace, ResolutionError> {
    resolve(
        sources,
        sources.native_assets.clone(),
        ResolutionPhase::Bundle,
    )
}

/// Resolve executed documents and copy their verified final staged asset bytes.
///
/// The caller retains the execution owner until this operation and subsequent
/// publication finish. Serialized output remains untrusted on future loading.
pub fn resolve_executed_workspace(
    executed: &ExecutedWorkspace,
) -> Result<ResolvedWorkspace, ResolutionError> {
    let mut generated = executed.sources().native_assets.clone();
    for result in executed.executed_pages().values() {
        for staged in result.staged_assets() {
            let asset = result
                .validated()
                .referenced_assets()
                .find(|asset| asset.reference == staged.reference)
                .ok_or_else(|| {
                    AssemblyError::inputs_changed(
                        "executed asset reference lookup",
                        staged.path.display().to_string(),
                    )
                })?;
            let bytes = fs::read(&staged.path).map_err(AssemblyError::from)?;
            let observed = fingerprint_bytes(&bytes);
            if observed != asset.reference.fingerprint
                || bytes.len() as u64 != asset.byte_size
                || validate_image_bytes(&asset.media_type, &bytes).is_err()
            {
                return Err(AssemblyError::fingerprint_changed(
                    "executed asset verification",
                    staged.path.display(),
                    Some(&asset.reference.fingerprint),
                    Some(&observed),
                )
                .into());
            }
            generated.insert(
                asset.reference.path.clone(),
                ContentAsset {
                    fingerprint: asset.reference.fingerprint.clone(),
                    media_type: asset.media_type.clone(),
                    bytes,
                },
            );
        }
    }
    resolve(executed.sources(), generated, ResolutionPhase::Executed)
}

struct DocumentContext<'a> {
    identity: DocumentIdentity,
    owner: Option<&'a str>,
    document: &'a SourcedDocument,
    path: Option<PathBuf>,
    entity: DiagnosticEntity,
}

#[derive(PartialEq, Eq)]
enum ResolutionPhase {
    Source,
    Bundle,
    Executed,
}

fn resolve(
    sources: &WorkspaceSources,
    generated: BTreeMap<DiagnosticPath, ContentAsset>,
    phase: ResolutionPhase,
) -> Result<ResolvedWorkspace, ResolutionError> {
    sources.revalidate()?;
    let workspace = sources.workspace();
    let mut documents = Vec::new();
    let mut pages: BTreeMap<PathBuf, Vec<String>> = BTreeMap::new();
    let mut generated_pages = BTreeSet::new();
    let path_for = |source: &SourceLocation| {
        sources
            .paths()
            .repositories
            .iter()
            .find(|r| r.id == source.repository)
            .map(|r| r.path.join(source.path.as_str()))
    };
    for (id, page) in &workspace.pages {
        let prepared = sources.prepared_pages().get(id);
        let path = if let Some(prepared) = prepared
            && sources.paths().content[prepared.collection]
                .generator
                .is_some()
        {
            generated_pages.insert(prepared.path.clone());
            Some(prepared.path.clone())
        } else {
            page.document.source_location.as_ref().and_then(path_for)
        };
        if let Some(path) = &path {
            pages.entry(path.clone()).or_default().push(id.clone());
        }
        for provenance in &page.document.provenance {
            if !matches!(provenance.activity, ProvenanceActivity::Declaration) {
                continue;
            }
            if let Some(DiagnosticSource::Repository {
                repository,
                path: source_path,
            }) = &provenance.source
            {
                let source = SourceLocation {
                    repository: repository.clone(),
                    path: source_path.clone(),
                    span: None,
                };
                if let Some(alias) = path_for(&source) {
                    let aliases = pages.entry(alias).or_default();
                    if !aliases.contains(id) {
                        aliases.push(id.clone());
                    }
                }
            }
        }
        let entity =
            if let (PageKind::Authored { collection }, Some(prepared)) = (&page.kind, prepared) {
                DiagnosticEntity::Document {
                    collection: collection.clone(),
                    path: prepared.relative.clone(),
                }
            } else if let ContentOwner::Package { package } = &page.owner {
                DiagnosticEntity::Package {
                    id: package.clone(),
                }
            } else {
                DiagnosticEntity::Project
            };
        documents.push(DocumentContext {
            identity: DocumentIdentity::Page { page: id.clone() },
            owner: match &page.owner {
                ContentOwner::Project => None,
                ContentOwner::Package { package } => Some(package),
            },
            document: &page.document,
            path,
            entity,
        });
    }
    for (package, record) in &workspace.packages {
        for (item, record) in &record.items {
            if let Some(document) = &record.documentation {
                documents.push(DocumentContext {
                    identity: DocumentIdentity::Item {
                        item: ItemReference {
                            package: package.clone(),
                            item: item.clone(),
                        },
                    },
                    owner: Some(package),
                    document,
                    path: document.source_location.as_ref().and_then(path_for),
                    entity: DiagnosticEntity::Item {
                        package: package.clone(),
                        id: item.clone(),
                    },
                });
            }
        }
    }
    for (concept, record) in &workspace.concepts {
        if let Some(document) = &record.documentation {
            documents.push(DocumentContext {
                identity: DocumentIdentity::Concept {
                    concept: concept.clone(),
                },
                owner: None,
                document,
                path: document.source_location.as_ref().and_then(path_for),
                entity: DiagnosticEntity::Concept {
                    id: concept.clone(),
                },
            });
        }
    }
    documents.sort_by(|a, b| a.identity.cmp(&b.identity));
    let anchors: BTreeMap<_, _> = documents
        .iter()
        .map(|d| {
            (
                d.identity.clone(),
                walk::anchors_for(workspace, &d.identity, &d.document.document.blocks),
            )
        })
        .collect();
    let mut release_paths: BTreeMap<PathBuf, BTreeSet<String>> = BTreeMap::new();
    let mut release_pages: BTreeMap<(String, DiagnosticPath), BTreeSet<String>> = BTreeMap::new();
    if !workspace.package_releases.is_empty() {
        for (id, page) in &workspace.pages {
            let release = match &page.owner {
                ContentOwner::Project => None,
                ContentOwner::Package { package } => workspace
                    .package_releases
                    .get(package)
                    .map(|release| (package, release)),
            };
            let mut index = |repository: &str, path: &DiagnosticPath| {
                let logical = release.map_or(repository, |(owner, release)| {
                    release_repository(owner, release, repository)
                });
                release_pages
                    .entry((logical.to_owned(), path.clone()))
                    .or_default()
                    .insert(id.clone());
                if let Some((owner, _)) = release
                    && let Some(original) = crate::releases::with_import(owner, |import| {
                        import.original_path(repository, path)
                    })
                    .flatten()
                {
                    release_paths
                        .entry(original.clone())
                        .or_default()
                        .insert(id.clone());
                    for live in &sources.paths().repositories {
                        if let Ok(relative) = original.strip_prefix(&live.path)
                            && let Ok(relative) = crate::paths::portable_relative_path(
                                &live.path,
                                "release page",
                                relative,
                            )
                        {
                            release_pages
                                .entry((live.id.clone(), relative))
                                .or_default()
                                .insert(id.clone());
                        }
                    }
                }
            };
            let generated = if page.document.source_location.is_none()
                && let PageKind::Authored { collection } = &page.kind
                && let Some(record) = sources
                    .bundles
                    .documents
                    .get(&DocumentIdentity::Page { page: id.clone() })
                && let Some(relative) = &record.collection_path
            {
                let collection = &workspace.content_collections[collection];
                collection
                    .path
                    .as_ref()
                    .filter(|path| path.as_str().rsplit('/').next() == Some(relative.as_str()))
                    .map(|path| (&collection.repository, path))
            } else {
                None
            };
            if let Some((repository, path)) = page
                .document
                .source_location
                .as_ref()
                .map(|source| (&source.repository, &source.path))
                .or(generated)
            {
                index(repository, path);
            }
            for provenance in &page.document.provenance {
                if matches!(provenance.activity, ProvenanceActivity::Declaration)
                    && let Some(DiagnosticSource::Repository { repository, path }) =
                        &provenance.source
                {
                    index(repository, path);
                }
            }
        }
    }
    let mut cross_references = super::CrossReferences::new(workspace);
    if phase == ResolutionPhase::Source {
        cross_references.allow_pending_panels(sources);
    }
    let mut resolution = Resolver {
        cross_references,
        sources,
        pages,
        release_pages,
        release_paths,
        release_roots: crate::releases::checkout_roots(),
        generated_pages,
        anchors,
        generated,
        result: ResolvedWorkspace {
            records: vec![],
            components: BTreeMap::new(),
            presentation: sources.configuration().presentation.clone(),
            public_directories: BTreeMap::new(),
            public_assets: BTreeMap::new(),
            logo: None,
            logo_dark: None,
            header_logo: None,
            header_logo_dark: None,
            open_graph: None,
            assets: BTreeMap::new(),
            diagnostics: workspace.diagnostics.clone(),
            inputs: BTreeMap::new(),
            repository_targets: BTreeMap::new(),
        },
    };
    resolution
        .result
        .diagnostics
        .extend(relationships::validate(workspace));
    let presentation = &sources.configuration().presentation;
    let mut logos = [None, None, None, None];
    let mut open_graph = None;
    for (field, declaration, destination, raster_only) in presentation
        .logo_images()
        .into_iter()
        .zip(&mut logos)
        .map(|((field, declaration), destination)| (field, declaration, destination, false))
        .chain([(
            "presentation.open-graph",
            presentation
                .open_graph
                .as_ref()
                .map(|image| (&image.repository, &image.path)),
            &mut open_graph,
            true,
        )])
    {
        let Some((repository, image_path)) = declaration else {
            continue;
        };
        let field = format!("{field}.path");
        let root = &sources
            .paths()
            .repositories
            .iter()
            .find(|r| r.id == *repository)
            .expect("validated presentation image repository")
            .path;
        let path =
            crate::paths::resolve_input_file(root, &field, Path::new(image_path.as_str()), root)
                .map_err(AssemblyError::from)?;
        let asset = resolution
            .collect_asset(
                root.join(image_path.as_str()),
                path,
                root,
                ReferenceKind::Image,
            )
            .and_then(|asset| {
                let media_type = &resolution.result.assets[&asset.fingerprint.value].media_type;
                if raster_only && !matches!(media_type.as_str(), "image/png" | "image/jpeg") {
                    Err(DiagnosticCode::UnresolvedDocumentReference)
                } else {
                    Ok(asset)
                }
            });
        match asset {
            Ok(asset) => *destination = Some(asset),
            Err(code) => {
                resolution.result.diagnostics.insert(
                    Diagnostic::new(
                        code,
                        Severity::Error,
                        if raster_only {
                            format!("{field} must name a valid PNG or JPEG image.")
                        } else {
                            format!("{field} must name a valid SVG, PNG, or JPEG image.")
                        },
                    )
                    .with_entity(DiagnosticEntity::ConfigurationField { path: field }),
                );
            }
        }
    }
    [
        resolution.result.logo,
        resolution.result.logo_dark,
        resolution.result.header_logo,
        resolution.result.header_logo_dark,
    ] = logos;
    resolution.result.open_graph = open_graph;
    let expanded = &mut resolution.result.presentation;
    for directory in std::mem::take(&mut expanded.asset_directories) {
        let root = &sources
            .paths()
            .repositories
            .iter()
            .find(|repository| repository.id == directory.repository)
            .expect("validated public asset directory repository")
            .path;
        let selected = root.join(directory.path.as_str());
        let files = public_directory_files(root, &selected)?;
        for file in &files {
            let path = format!("{}/{file}", directory.path.as_str());
            let publish = if directory.publish.is_empty() {
                file.clone()
            } else {
                format!("{}/{file}", directory.publish)
            };
            expanded.assets.push(crate::configuration::SiteAsset {
                repository: directory.repository.clone(),
                path: path.try_into().map_err(|_| {
                    AssemblyError::inputs_changed(
                        "public asset source path validation",
                        selected.display().to_string(),
                    )
                })?,
                publish: publish.try_into().map_err(|_| {
                    AssemblyError::inputs_changed(
                        "public asset destination validation",
                        selected.display().to_string(),
                    )
                })?,
            });
        }
        if let Some((_, previous)) = resolution.result.public_directories.get(&selected) {
            if *previous != files {
                return Err(AssemblyError::inputs_changed(
                    "repeated public directory inventory",
                    selected.display().to_string(),
                )
                .into());
            }
        } else {
            resolution
                .result
                .public_directories
                .insert(selected, (root.clone(), files));
        }
    }
    if let Err(message) = crate::site_assets::validate_declarations(expanded) {
        return Err(ResolutionError::Diagnostics(vec![
            Diagnostic::new(
                DiagnosticCode::InvalidConfiguration,
                Severity::Error,
                message,
            )
            .with_entity(DiagnosticEntity::ConfigurationField {
                path: "presentation".into(),
            }),
        ]));
    }
    for declaration in &expanded.assets {
        let root = &sources
            .paths()
            .repositories
            .iter()
            .find(|r| r.id == declaration.repository)
            .expect("validated public asset repository")
            .path;
        let selected = root.join(declaration.path.as_str());
        let path = crate::paths::resolve_input_file(
            root,
            "presentation.assets.path",
            Path::new(declaration.path.as_str()),
            root,
        )
        .map_err(AssemblyError::from)?;
        let bytes = fs::read(&path).map_err(AssemblyError::from)?;
        let fingerprint = fingerprint_bytes(&bytes);
        resolution.result.public_assets.insert(
            declaration.publish.as_str().into(),
            fingerprint.value.clone(),
        );
        resolution
            .result
            .assets
            .entry(fingerprint.value.clone())
            .or_insert(ContentAsset {
                fingerprint: fingerprint.clone(),
                media_type: "application/octet-stream".into(),
                bytes,
            });
        let observation = AssetObservation {
            path,
            boundary: root.clone(),
            fingerprint,
        };
        if let Some(previous) = resolution.result.inputs.get_mut(&selected) {
            if previous.path != observation.path {
                return Err(AssemblyError::inputs_changed(
                    "repeated public asset target resolution",
                    selected.display().to_string(),
                )
                .into());
            }
            if previous.fingerprint != observation.fingerprint {
                return Err(AssemblyError::fingerprint_changed(
                    "repeated public asset content observation",
                    selected.display(),
                    Some(&previous.fingerprint),
                    Some(&observation.fingerprint),
                )
                .into());
            }
            // Shared branding and public files must retain the narrower read boundary.
            if observation.boundary.starts_with(&previous.boundary) {
                *previous = observation;
            }
        } else {
            resolution.result.inputs.insert(selected, observation);
        }
    }
    for asset in &sources.bundles.assets {
        insert_asset(&mut resolution.result.assets, asset.clone()).map_err(|_| {
            AssemblyError::inputs_changed(
                "bundle asset identity verification",
                asset.fingerprint.value.clone(),
            )
        })?;
    }
    let component_names = sources
        .configuration()
        .components
        .iter()
        .map(|component| component.id.as_str())
        .collect();
    for context in documents {
        if let DocumentIdentity::Page { page } = &context.identity
            && let Some(prepared) = sources.prepared_pages().get(page)
            && let Some(plan) = prepared.preparation()
            && let Some((id, span)) = crate::documents::cross_references::panel_conflict(
                &context.document.document.blocks,
                plan,
                phase == ResolutionPhase::Executed,
            )
        {
            use crate::documents::cross_references::Kind;
            let (code, panel) = if Kind::of(&id) == Some(Kind::Table) {
                (DiagnosticCode::InvalidCellOption, "subtable")
            } else {
                (DiagnosticCode::InvalidFigureOptions, "subfigure")
            };
            let mut diagnostic = Diagnostic::new(
                code,
                Severity::Error,
                format!("Generated {panel} `{id}` conflicts with an authored anchor on this page."),
            )
            .with_entity(context.entity.clone())
            .with_source(DiagnosticSource::Repository {
                repository: prepared.location.repository.clone(),
                path: prepared.location.path.clone(),
            });
            diagnostic.span = Some(span);
            crate::assembly::remap_include_diagnostic(&mut diagnostic, &prepared.source_ranges);
            resolution.result.diagnostics.insert(diagnostic);
        }
        if !workspace.release_capture
            && let Err(error) = crate::components::validate_blocks(
                &context.document.document.blocks,
                &component_names,
            )
        {
            let mut diagnostic = (*error).with_entity(context.entity.clone());
            diagnostic.source = context
                .document
                .source_location
                .as_ref()
                .map(|source| DiagnosticSource::Repository {
                    repository: source.repository.clone(),
                    path: source.path.clone(),
                })
                .or_else(|| resolution.generated_origin(&context));
            if let DocumentIdentity::Page { page } = &context.identity
                && let Some(prepared) = sources.prepared_pages().get(page)
            {
                crate::assembly::remap_include_diagnostic(&mut diagnostic, &prepared.source_ranges);
            }
            resolution.result.diagnostics.insert(diagnostic);
        }
        let imported_document = sources.bundles.documents.get(&context.identity);
        let mut imported = imported_document.map(|record| record.references.iter());
        let release_import = context
            .owner
            .is_some_and(|owner| workspace.package_releases.contains_key(owner));
        let mut references = Vec::new();
        walk::references(
            &context.document.document.blocks,
            None,
            &mut |kind, spelling, span, generated| {
                let deferred = if kind == ReferenceKind::CrossReference
                    || release_import
                    || workspace.release_capture
                {
                    release_deferred(context.document, kind, spelling)
                } else {
                    semantic_target(context.document, kind, spelling).is_some()
                };
                let guide_output = release_import
                    && kind == ReferenceKind::Image
                    && spelling.starts_with("guide-assets/sha256/")
                    && imported.as_ref().is_some_and(|records| {
                        !records.as_slice().first().is_some_and(|record| {
                            record.kind == kind && record.spelling == spelling
                        })
                    });
                let result = if !deferred
                    && !guide_output
                    && let Some(imported) = &mut imported
                {
                    let reference = imported.next().expect("validated bundle references");
                    if release_import
                        && let ReferenceTarget::Repository {
                            repository,
                            path,
                            directory: false,
                            fragment,
                            deferred,
                            ..
                        } = &reference.target
                    {
                        let owner = context.owner.expect("imported release owner");
                        resolution
                            .composed_release_link(owner, repository, path, fragment.as_deref())
                            .or_else(|| (!*deferred).then(|| reference.target.clone()))
                            .ok_or(DiagnosticCode::UnresolvedDocumentReference)
                    } else {
                        Ok(reference.target.clone())
                    }
                } else if deferred
                    && (phase == ResolutionPhase::Bundle || workspace.release_capture)
                {
                    return;
                } else {
                    resolution.reference(&context, kind, spelling, generated)
                };
                match result {
                    Ok(target) => references.push(ResolvedReference {
                        kind,
                        spelling: spelling.into(),
                        target,
                    }),
                    Err(code) => {
                        let mut diagnostic = Diagnostic::new(
                        code,
                        Severity::Error,
                        if code == DiagnosticCode::InvalidContentImage {
                            format!(
                                "Image asset `{spelling}` failed validation. PNG and JPEG must decode completely; SVG must satisfy the inert image policy, which excludes DTDs, styles, definitions, references, and clipping paths. Convert static Matplotlib SVGs to PNG before linking them; see the SVG conversion recipe in the authoring guide."
                            )
                        } else if kind == ReferenceKind::CrossReference {
                            format!("Cannot resolve Quarto cross-reference `@{spelling}`. Give the target a matching typed ID and use a unique label across guides.")
                        } else {
                            format!(
                                "Cannot resolve {kind:?} target `{spelling}` unambiguously and safely."
                            )
                        },
                    )
                    .with_entity(context.entity.clone());
                        diagnostic.span = context
                            .document
                            .provenance
                            .iter()
                            .find_map(|record| match record.activity {
                                ProvenanceActivity::DecodedDocumentation { decoded_span }
                                    if decoded_span == span =>
                                {
                                    record.span
                                }
                                _ => None,
                            })
                            .or(Some(span));
                        diagnostic.source = context
                            .document
                            .source_location
                            .as_ref()
                            .map(|s| DiagnosticSource::Repository {
                                repository: s.repository.clone(),
                                path: s.path.clone(),
                            })
                            .or_else(|| resolution.generated_origin(&context));
                        if matches!(
                            diagnostic.source,
                            Some(DiagnosticSource::Configuration { .. })
                        ) {
                            diagnostic.span = None;
                        }
                        if !generated
                            && let DocumentIdentity::Page { page } = &context.identity
                            && let Some(prepared) = sources.prepared_pages().get(page)
                        {
                            crate::assembly::remap_include_diagnostic(
                                &mut diagnostic,
                                &prepared.source_ranges,
                            );
                        }
                        resolution.result.diagnostics.insert(diagnostic);
                    }
                }
            },
        );
        resolution.result.records.push(ResolvedDocument {
            source_ranges: match &context.identity {
                DocumentIdentity::Page { page } => sources
                    .prepared_pages()
                    .get(page)
                    .map(|p| p.source_ranges.clone())
                    .or_else(|| imported_document.map(|record| record.source_ranges.clone()))
                    .unwrap_or_default(),
                _ => Vec::new(),
            },
            collection_path: match &context.identity {
                DocumentIdentity::Page { page } => sources
                    .prepared_pages()
                    .get(page)
                    .map(|p| p.relative.clone())
                    .or_else(|| {
                        imported_document.and_then(|record| record.collection_path.clone())
                    }),
                _ => None,
            },
            anchors: resolution
                .anchors
                .get(&context.identity)
                .cloned()
                .unwrap_or_default(),
            document: context.identity,
            references,
        });
    }
    // Rich alternatives can own assets without an inline Markdown reference.
    for asset in resolution.generated.values() {
        insert_asset(&mut resolution.result.assets, asset.clone()).map_err(|_| {
            AssemblyError::inputs_changed(
                "generated asset identity verification",
                asset.fingerprint.value.clone(),
            )
        })?;
    }
    if resolution
        .result
        .diagnostics
        .iter()
        .any(|d| d.severity == Severity::Error)
    {
        return Err(ResolutionError::Diagnostics(
            resolution.result.diagnostics.into_iter().collect(),
        ));
    }
    let (components, assets, inputs) = crate::components::collect(sources)
        .map_err(|diagnostic| ResolutionError::Diagnostics(vec![*diagnostic]))?;
    resolution.result.components = components;
    for (digest, asset) in assets {
        resolution.result.assets.entry(digest).or_insert(asset);
    }
    for (path, boundary) in inputs {
        let fingerprint = fingerprint_bytes(&fs::read(&path).map_err(AssemblyError::from)?);
        resolution.result.inputs.insert(
            path.clone(),
            AssetObservation {
                path,
                boundary,
                fingerprint,
            },
        );
    }
    sources.revalidate()?;
    resolution.result.revalidate()?;
    Ok(resolution.result)
}

struct Resolver<'a> {
    cross_references: super::CrossReferences<'a>,
    sources: &'a WorkspaceSources,
    pages: BTreeMap<PathBuf, Vec<String>>,
    release_pages: BTreeMap<(String, DiagnosticPath), BTreeSet<String>>,
    release_paths: BTreeMap<PathBuf, BTreeSet<String>>,
    release_roots: BTreeSet<PathBuf>,
    generated_pages: BTreeSet<PathBuf>,
    anchors: BTreeMap<DocumentIdentity, BTreeSet<String>>,
    generated: BTreeMap<DiagnosticPath, ContentAsset>,
    result: ResolvedWorkspace,
}

impl Resolver<'_> {
    fn has_anchor(&self, document: &DocumentIdentity, fragment: &str) -> bool {
        self.anchors
            .get(document)
            .is_some_and(|ids| ids.contains(fragment))
            || matches!(document, DocumentIdentity::Page { page }
                if self.cross_references.pending_panels(fragment).any(|id| id == page))
    }

    fn repository_id<'a>(&'a self, context: &'a DocumentContext<'_>) -> Option<&'a str> {
        context
            .document
            .source_location
            .as_ref()
            .map(|source| source.repository.as_str())
            .or_else(|| {
                let DocumentIdentity::Page { page } = &context.identity else {
                    return None;
                };
                Some(&self.sources.prepared_pages().get(page)?.location.repository)
            })
    }

    fn release_page(
        &self,
        repository: &str,
        path: &DiagnosticPath,
        fragment: Option<&str>,
        include_archives: bool,
    ) -> Option<ReferenceTarget> {
        let pages = self.release_pages.get(&(repository.into(), path.clone()))?;
        self.release_page_target(pages, fragment, include_archives)
    }

    fn release_page_target(
        &self,
        pages: &BTreeSet<String>,
        fragment: Option<&str>,
        include_archives: bool,
    ) -> Option<ReferenceTarget> {
        let workspace = self.sources.workspace();
        let release_owner = |page: &String| match &workspace.pages[page].owner {
            ContentOwner::Package { package } => workspace
                .package_releases
                .get(package)
                .map(|release| (package.as_str(), release)),
            ContentOwner::Project => None,
        };
        let has_anchor = |page: &String| {
            fragment
                .filter(|part| !part.is_empty())
                .is_none_or(|anchor| {
                    self.anchors
                        .get(&DocumentIdentity::Page { page: page.clone() })
                        .is_some_and(|anchors| anchors.contains(anchor))
                })
        };
        let mut current = pages
            .iter()
            .filter(|page| release_owner(page).is_none_or(|(_, release)| release.latest));
        let current_page = current.next();
        if current.next().is_some() {
            return None;
        }
        let page = if let Some(page) = current_page.filter(|page| has_anchor(page)) {
            page
        } else if include_archives {
            // A sibling package may remove a page or anchor in a newer release.
            // Prefer its newest archive that still publishes the authored target.
            let mut candidates = pages.iter().filter_map(|page| {
                let (owner, release) = release_owner(page)?;
                (!release.latest && has_anchor(page)).then_some((page, owner, release))
            });
            let mut best = candidates.next()?;
            let mut ambiguous = false;
            for candidate in candidates {
                if candidate.2.package != best.2.package {
                    return None;
                }
                let ecosystem = &workspace.packages[best.1].ecosystem;
                match crate::releases::compare_versions(
                    ecosystem,
                    &candidate.2.version,
                    &best.2.version,
                ) {
                    std::cmp::Ordering::Greater => {
                        best = candidate;
                        ambiguous = false;
                    }
                    std::cmp::Ordering::Equal => ambiguous = true,
                    std::cmp::Ordering::Less => {}
                }
            }
            if ambiguous {
                return None;
            }
            best.0
        } else {
            return None;
        };
        Some(ReferenceTarget::Page {
            page: page.clone(),
            fragment: fragment.map(str::to_owned),
        })
    }

    fn composed_release_link(
        &self,
        owner: &str,
        repository: &str,
        path: &DiagnosticPath,
        fragment: Option<&str>,
    ) -> Option<ReferenceTarget> {
        crate::releases::with_import(owner, |release| release.original_path(repository, path))
            .flatten()
            .and_then(|path| self.release_page_by_path(&path, fragment, true))
            .or_else(|| {
                if repository.starts_with("release-root:") {
                    return None;
                }
                let release = &self.sources.workspace().package_releases[owner];
                self.release_page(
                    release_repository(owner, release, repository),
                    path,
                    fragment,
                    true,
                )
            })
    }

    fn release_page_by_path(
        &self,
        path: &Path,
        fragment: Option<&str>,
        include_archives: bool,
    ) -> Option<ReferenceTarget> {
        if let Some(pages) = self.release_paths.get(path) {
            return self.release_page_target(pages, fragment, include_archives);
        }
        if self.release_pages.is_empty() {
            return None;
        }
        let mut targets = self
            .sources
            .paths()
            .repositories
            .iter()
            .filter_map(|repository| {
                let relative =
                    DiagnosticPath::try_from(path.strip_prefix(&repository.path).ok()?.to_str()?)
                        .ok()?;
                self.release_page(&repository.id, &relative, fragment, include_archives)
            });
        let target = targets.next()?;
        targets.all(|other| other == target).then_some(target)
    }

    fn generated_origin(&self, context: &DocumentContext<'_>) -> Option<DiagnosticSource> {
        context
            .path
            .as_ref()
            .filter(|path| self.generated_pages.contains(*path))?;
        context.document.provenance.first()?.source.clone()
    }

    fn generated_link(
        &self,
        candidate: &Path,
        repository: Option<&crate::paths::ResolvedRepositoryPaths>,
    ) -> Option<PathBuf> {
        if self.generated_pages.is_empty()
            || !fs::symlink_metadata(candidate)
                .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
        {
            return None;
        }
        let parent = candidate.parent()?;
        let parent = if let Some(repository) = repository {
            crate::paths::resolve_repository_target(
                parent.strip_prefix(&repository.path).ok()?,
                &repository.path,
            )
            .ok()?
        } else {
            fs::canonicalize(parent).ok()?
        };
        let path = parent.join(candidate.file_name()?);
        self.generated_pages.contains(&path).then_some(path)
    }

    fn reference(
        &mut self,
        context: &DocumentContext<'_>,
        kind: ReferenceKind,
        spelling: &str,
        generated: bool,
    ) -> Result<ReferenceTarget, DiagnosticCode> {
        let invalid = DiagnosticCode::UnresolvedDocumentReference;
        if kind == ReferenceKind::CrossReference {
            return self
                .cross_references
                .resolve(&context.identity, spelling)
                .ok_or(invalid);
        }
        if kind == ReferenceKind::Link
            && let Some(target) = super::documenter_reference(
                self.sources.workspace(),
                context.document,
                context.owner,
                spelling,
            )
        {
            return target;
        }
        if let Some(spelling) = semantic_target(context.document, kind, spelling) {
            if matches!(&context.document.source_format, DocumentFormat::Extracted { name } if name == "rd")
                && kind == ReferenceKind::Link
            {
                return references::resolve_rd_help(
                    self.sources.workspace(),
                    context.owner,
                    spelling,
                );
            }
            return references::resolve_item(self.sources.workspace(), context.owner, spelling)
                .map(|item| ReferenceTarget::Item { item });
        }
        if spelling.is_empty() || spelling.chars().any(|c| c.is_control() || c == '\\') {
            return Err(invalid);
        }
        let decoded = percent_encoding::percent_decode_str(spelling)
            .decode_utf8()
            .map_err(|_| invalid)?;
        if decoded.chars().any(|c| c.is_control() || c == '\\') {
            return Err(invalid);
        }
        if url::Url::parse(spelling).is_ok() {
            if external_url_allowed(kind, spelling, generated) {
                return Ok(ReferenceTarget::External {
                    url: spelling.into(),
                });
            }
            return Err(invalid);
        }
        if decoded.starts_with('/') || spelling.contains('?') || url::Url::parse(&decoded).is_ok() {
            return Err(invalid);
        }
        let (file, fragment) = spelling
            .split_once('#')
            .map_or((spelling, None), |(f, anchor)| (f, Some(anchor)));
        let file = percent_encoding::percent_decode_str(file)
            .decode_utf8()
            .map_err(|_| invalid)?;
        let fragment = fragment
            .map(|f| {
                percent_encoding::percent_decode_str(f)
                    .decode_utf8()
                    .map(|s| s.into_owned())
            })
            .transpose()
            .map_err(|_| invalid)?;
        if file.is_empty() {
            let fragment = fragment.filter(|f| !f.is_empty()).ok_or(invalid)?;
            if kind == ReferenceKind::Image || !self.has_anchor(&context.identity, &fragment) {
                return Err(invalid);
            }
            return Ok(ReferenceTarget::Anchor { fragment });
        }
        // Execution has already replaced image targets with staged asset paths.
        // Links still use the owning page's source context for pages and downloads.
        let rd_figure =
            (spelling.starts_with("rd-example-assets/")
                && context.document.provenance.iter().any(|record| {
                    matches!(record.activity, ProvenanceActivity::RdExamples { .. })
                }))
                || (spelling.starts_with("rmd-assets/sha256/")
                    && context.document.provenance.iter().any(|record| {
                        matches!(record.activity, ProvenanceActivity::RMarkdown { .. })
                    }))
                || (spelling.starts_with("documenter-assets/sha256/")
                    && context.document.provenance.iter().any(|record| {
                        matches!(
                            record.activity,
                            ProvenanceActivity::DocumenterExamples { .. }
                        )
                    }))
                || (spelling.starts_with("guide-assets/sha256/")
                    && context
                        .document
                        .provenance
                        .iter()
                        .any(|record| match &record.activity {
                            ProvenanceActivity::GuideExamples { examples, .. } => examples
                                .iter()
                                .flat_map(|example| &example.outputs)
                                .any(|output| {
                                    matches!(output,
                                    crate::ir::DocumenterOutput::Image { asset, .. }
                                        if asset.path.as_str() == spelling)
                                }),
                            _ => false,
                        }));
        if (generated || rd_figure) && kind == ReferenceKind::Image {
            let path = DiagnosticPath::try_from(file.as_ref()).map_err(|_| invalid)?;
            let asset = self.generated.get(&path).ok_or(invalid)?;
            if fragment.is_some() {
                return Err(invalid);
            }
            return Ok(ReferenceTarget::Asset {
                asset: AssetReference {
                    path: if rd_figure {
                        DiagnosticPath::try_from(format!(
                            "content-assets/sha256/{}",
                            asset.fingerprint.value
                        ))
                        .map_err(|_| invalid)?
                    } else {
                        path
                    },
                    fingerprint: asset.fingerprint.clone(),
                },
                fragment: None,
            });
        }
        let source = context.path.as_ref().ok_or(invalid)?;
        let candidate = source.parent().ok_or(invalid)?.join(file.as_ref());
        let included_repository = match &context.identity {
            DocumentIdentity::Page { page } => self
                .sources
                .prepared_pages()
                .get(page)
                .filter(|prepared| prepared.included_resource_targets.contains(spelling))
                .and_then(|prepared| {
                    self.sources
                        .paths()
                        .repositories
                        .iter()
                        .find(|repository| repository.id == prepared.location.repository)
                }),
            _ => None,
        };
        let canonical = if let Some(repository) = included_repository {
            // Validate the authored traversal before canonicalization can hide a
            // symlink that leaves and reenters the repository.
            let path = crate::paths::resolve_repository_target(
                candidate
                    .strip_prefix(&repository.path)
                    .map_err(|_| invalid)?,
                &repository.path,
            )
            .ok();
            path.filter(|path| !crate::generated_storage::is_reserved(path))
        } else {
            fs::canonicalize(&candidate).ok()
        }
        .or_else(|| {
            (kind == ReferenceKind::Link)
                .then(|| self.generated_link(&candidate, included_repository))
                .flatten()
        });
        let Some(canonical) = canonical else {
            if kind == ReferenceKind::Link {
                let repositories = &self.sources.paths().repositories;
                if self.sources.workspace().release_capture {
                    let source = self.repository_id(context);
                    let scoped = repositories
                        .iter()
                        .filter(|repo| Some(repo.id.as_str()) == source);
                    let siblings = repositories
                        .iter()
                        .filter(|repo| Some(repo.id.as_str()) != source);
                    if let Some((repository, path)) = scoped.chain(siblings).find_map(|repo| {
                        let path = missing_release_path(
                            &repo.path,
                            candidate.strip_prefix(&repo.path).ok()?,
                        )?;
                        Some((repo, path))
                    }) {
                        return Ok(ReferenceTarget::Repository {
                            repository: repository.id.clone(),
                            path,
                            directory: false,
                            deferred: true,
                            fragment,
                        });
                    }
                }
                if !self.release_pages.is_empty() {
                    for root in &self.release_roots {
                        if source.starts_with(root)
                            && let Ok(relative) = candidate.strip_prefix(root)
                            && let Some(path) = missing_release_path(root, relative)
                            && let Some(target) = self.release_page_by_path(
                                &root.join(path.as_str()),
                                fragment.as_deref(),
                                false,
                            )
                        {
                            return Ok(target);
                        }
                    }
                    for repository in repositories {
                        if let Ok(path) = candidate.strip_prefix(&repository.path)
                            && let Some(path) = missing_release_path(&repository.path, path)
                            && let Some(target) =
                                self.release_page(&repository.id, &path, fragment.as_deref(), false)
                        {
                            return Ok(target);
                        }
                    }
                }
            }
            return Err(invalid);
        };
        if kind != ReferenceKind::Image
            && let Some(ids) = self.pages.get(&canonical)
        {
            let [page] = ids.as_slice() else {
                return Err(invalid);
            };
            if let Some(fragment) = &fragment
                && !fragment.is_empty()
                && !self.has_anchor(&DocumentIdentity::Page { page: page.clone() }, fragment)
            {
                return Err(invalid);
            }
            if kind == ReferenceKind::Embed {
                let selector = fragment.as_deref().ok_or(invalid)?;
                let prepared = self
                    .sources
                    .prepared_pages()
                    .get(page)
                    .and_then(|p| p.preparation())
                    .ok_or(invalid)?;
                if !prepared
                    .cells
                    .iter()
                    .any(|cell| cell.options.label.value.as_deref() == Some(selector))
                {
                    return Err(invalid);
                }
            }
            return Ok(ReferenceTarget::Page {
                page: page.clone(),
                fragment,
            });
        }
        if kind == ReferenceKind::Link
            && let Some(target) = self.release_page_by_path(&canonical, fragment.as_deref(), false)
        {
            return Ok(target);
        }
        let boundary = self
            .sources
            .paths()
            .content
            .iter()
            .map(|c| &c.source_root)
            .chain(self.sources.paths().packages.iter().map(|p| &p.path))
            .chain(included_repository.map(|repository| &repository.path))
            .filter(|root| canonical.starts_with(root))
            .max_by_key(|root| root.components().count());
        // Unselected documents remain source links rather than downloadable pages.
        if canonical.is_dir()
            || matches!(
                canonical.extension().and_then(|s| s.to_str()),
                Some("md" | "qmd" | "rmd" | "Rmd")
            )
            || boundary.is_none()
        {
            return self.repository_link(context, kind, candidate, fragment);
        }
        let boundary = boundary.ok_or(invalid)?;
        let path = crate::paths::resolve_input_file(
            boundary,
            "asset",
            canonical.strip_prefix(boundary).map_err(|_| invalid)?,
            boundary,
        )
        .map_err(|_| invalid)?;
        if kind == ReferenceKind::Embed {
            if path.extension().and_then(|ext| ext.to_str()) != Some("ipynb") {
                return Err(invalid);
            }
            let bytes = fs::read(&path).map_err(|_| invalid)?;
            let cells =
                crate::documents::embeds::notebook(&bytes, fragment.as_deref().ok_or(invalid)?)
                    .ok_or(invalid)?;
            self.observe_asset(candidate, path, boundary, fingerprint_bytes(&bytes))?;
            return Ok(ReferenceTarget::Notebook { cells });
        }
        let asset = self.collect_asset(candidate, path, boundary, kind)?;
        Ok(ReferenceTarget::Asset { asset, fragment })
    }

    fn collect_asset(
        &mut self,
        candidate: PathBuf,
        path: PathBuf,
        boundary: &Path,
        kind: ReferenceKind,
    ) -> Result<AssetReference, DiagnosticCode> {
        let invalid = DiagnosticCode::UnresolvedDocumentReference;
        let bytes = fs::read(&path).map_err(|_| invalid)?;
        let media_type = match path
            .extension()
            .and_then(|s| s.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("png") => "image/png",
            Some("jpeg" | "jpg") => "image/jpeg",
            Some("svg") => "image/svg+xml",
            Some("mp4" | "m4v") => "video/mp4",
            Some("webm") => "video/webm",
            Some("ogv") => "video/ogg",
            _ => "application/octet-stream",
        };
        if (kind == ReferenceKind::Image || media_type.starts_with("image/"))
            && validate_authored_image_bytes(media_type, &bytes).is_err()
        {
            return Err(DiagnosticCode::InvalidContentImage);
        }
        let fingerprint = fingerprint_bytes(&bytes);
        let asset = AssetReference {
            path: DiagnosticPath::try_from(format!("content-assets/sha256/{}", fingerprint.value))
                .map_err(|_| invalid)?,
            fingerprint: fingerprint.clone(),
        };
        insert_asset(
            &mut self.result.assets,
            ContentAsset {
                fingerprint: fingerprint.clone(),
                media_type: media_type.into(),
                bytes,
            },
        )?;
        self.observe_asset(candidate, path, boundary, fingerprint)?;
        Ok(asset)
    }

    fn observe_asset(
        &mut self,
        candidate: PathBuf,
        path: PathBuf,
        boundary: &Path,
        fingerprint: Fingerprint,
    ) -> Result<(), DiagnosticCode> {
        let invalid = DiagnosticCode::UnresolvedDocumentReference;
        let observation = AssetObservation {
            path,
            boundary: boundary.to_owned(),
            fingerprint,
        };
        if let Some(old) = self.result.inputs.get_mut(&candidate) {
            if old.path != observation.path || old.fingerprint != observation.fingerprint {
                return Err(invalid);
            }
            // Branding and document images can share bytes under different declared roots.
            // Retain the narrower boundary for the publication recheck.
            if observation.boundary.starts_with(&old.boundary) {
                *old = observation;
            }
        } else {
            self.result.inputs.insert(candidate, observation);
        }
        Ok(())
    }
}

// Keep absent paths within their declared repository. Refuse symlinks along
// an unresolved traversal so normalization cannot hide an escape and reentry.
fn missing_release_path(root: &Path, declared: &Path) -> Option<DiagnosticPath> {
    let relative =
        crate::paths::portable_relative_path(root, "release hyperlink", declared).ok()?;
    let mut current = root.to_path_buf();
    for component in declared.components() {
        match component {
            std::path::Component::Normal(name) => {
                current.push(name);
                match fs::symlink_metadata(&current) {
                    Ok(metadata) if !metadata.file_type().is_symlink() => {}
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    _ => return None,
                }
            }
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir if current != root => {
                current.pop();
            }
            _ => return None,
        }
    }
    fs::symlink_metadata(&current)
        .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
        .then_some(relative)
}

fn insert_asset(
    assets: &mut BTreeMap<String, ContentAsset>,
    asset: ContentAsset,
) -> Result<(), DiagnosticCode> {
    if let Some(previous) = assets.get_mut(&asset.fingerprint.value) {
        if previous.bytes != asset.bytes {
            return Err(DiagnosticCode::UnresolvedDocumentReference);
        }
        if previous.media_type == "application/octet-stream" {
            previous.media_type = asset.media_type;
        } else if asset.media_type != "application/octet-stream"
            && previous.media_type != asset.media_type
        {
            return Err(DiagnosticCode::UnresolvedDocumentReference);
        }
    } else {
        assets.insert(asset.fingerprint.value.clone(), asset);
    }
    Ok(())
}
