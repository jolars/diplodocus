//! Site routes and presentation models shared by static checks and snapshot generation.

use std::collections::{BTreeMap, BTreeSet};

use crate::configuration::{
    CanonicalUrlStyle, ExecutionMode, PackageVisibility, PresentationDefaults, SidebarConfiguration,
};
use crate::diagnostics::DiagnosticPath;
use crate::documents::{PageLayout, prepare_collection_document};
use crate::execution::{PreparedCell, ValidatedPage};
use crate::ir::*;
use crate::snapshots::Snapshot;
use crate::validation::{ContentAsset, DocumentIdentity, ReferenceTarget, ResolvedDocument};

#[path = "site_urls.rs"]
mod urls;
pub use urls::UrlMap;

#[path = "site_navigation.rs"]
mod navigation;

#[path = "site_redirects.rs"]
mod redirects;

/// Site construction, rendering, or publication failed.
#[derive(Debug, thiserror::Error)]
pub enum SiteError {
    /// Two semantic entities claim one route, or a route is unsafe.
    #[error("site route is invalid or conflicts with another page: {0}")]
    Route(String),
    /// A portable document lacks complete presentation evidence.
    #[error("site presentation evidence is incomplete")]
    Evidence,
    /// Crawler metadata cannot be generated from the supplied presentation settings.
    #[error("site crawler metadata is invalid: {0}")]
    CrawlerMetadata(String),
    /// Presentation declarations need valid destinations and safe, distinct URL paths.
    #[error("site presentation settings are invalid: {0}")]
    Presentation(String),
    /// The output directory could not be staged or replaced.
    #[error("site publication failed: {0}")]
    Io(#[from] std::io::Error),
    /// The directory contains files not owned by a previous site publication.
    #[error("output is not an empty directory or a Diplodocus site")]
    UnownedOutput,
}

/// Complete generation inputs, independent of databases and source checkouts.
pub struct Site<'a> {
    pub(crate) public_assets: &'a BTreeMap<String, String>,
    pub(crate) components: &'a BTreeMap<String, crate::components::ComponentBundle>,
    pub(crate) components_enabled: bool,
    pub(crate) site_scripts_enabled: bool,
    pub(crate) preview: bool,
    pub(crate) workspace: &'a Workspace,
    package_mounts: &'a BTreeMap<String, String>,
    page_overrides: BTreeMap<String, &'a crate::configuration::PageMetadata>,
    pub(crate) presentation: &'a PresentationDefaults,
    pub(crate) sidebar: Option<SidebarConfiguration>,
    pub(crate) logo: Option<&'a AssetReference>,
    pub(crate) logo_dark: Option<&'a AssetReference>,
    pub(crate) header_logo: Option<&'a AssetReference>,
    pub(crate) header_logo_dark: Option<&'a AssetReference>,
    pub(crate) open_graph: Option<&'a AssetReference>,
    articles: BTreeMap<String, Vec<(String, String)>>,
    pub(crate) pages: BTreeMap<String, PageModel<'a>>,
    pub(crate) embedded_pages: BTreeMap<ItemReference, PageModel<'a>>,
    pub(crate) routes: BTreeMap<DocumentIdentity, String>,
    pub(crate) cross_references: crate::validation::CrossReferences<'a>,
    pub(crate) overload_anchors: BTreeMap<ItemReference, String>,
    pub(crate) assets: &'a BTreeMap<String, ContentAsset>,
    unpublished_guide_assets: BTreeSet<&'a str>,
    pub(crate) base_url: Option<url::Url>,
    pub(crate) canonical_urls: BTreeMap<String, String>,
    pub(crate) release_aliases: BTreeMap<String, String>,
    pub(crate) redirects: BTreeMap<String, String>,
    pub(crate) fragment_aliases: BTreeMap<String, crate::rendering::anchors::PageAliases>,
    pub(crate) url_map: Option<UrlMap>,
}

struct SiteInputs<'a> {
    package_mounts: &'a BTreeMap<String, String>,
    public_assets: &'a BTreeMap<String, String>,
    workspace: &'a Workspace,
    presentation: &'a PresentationDefaults,
    logo: Option<&'a AssetReference>,
    logo_dark: Option<&'a AssetReference>,
    header_logo: Option<&'a AssetReference>,
    header_logo_dark: Option<&'a AssetReference>,
    open_graph: Option<&'a AssetReference>,
    components: &'a BTreeMap<String, crate::components::ComponentBundle>,
    documents: &'a [ResolvedDocument],
    assets: &'a BTreeMap<String, ContentAsset>,
}

#[derive(Clone)]
pub(crate) struct PageModel<'a> {
    pub title: String,
    pub guide: Option<crate::documents::guide::GuideMetadata>,
    guide_sections: BTreeMap<(usize, usize), Option<String>>,
    pub anchor_prefix: Option<String>,
    pub owner: Option<String>,
    pub document: Option<&'a SourcedDocument>,
    pub resolved: Option<&'a ResolvedDocument>,
    pub cells: Vec<PreparedCell>,
    pub mode: ExecutionMode,
    pub executed: Option<&'a ValidatedPage>,
    pub item: Option<&'a Item>,
    item_id: Option<&'a str>,
    pub concept: Option<&'a Concept>,
    pub visible: bool,
    pub navigation: bool,
    pub reference_index: bool,
    pub public_name: Option<String>,
    pub python_class: Option<crate::rendering::python::PythonClass<'a>>,
    pub api_page: Option<crate::rendering::members::ApiPage<'a>>,
    pub julia_sections: Vec<crate::rendering::julia::JuliaSection>,
}

pub(crate) struct ResolvedPageMetadata<'a> {
    pub title: String,
    pub description: Option<&'a str>,
    pub robots: Option<&'a str>,
}

impl<'a> PageModel<'a> {
    pub(crate) fn crossref(&self) -> &crate::documents::crossref_options::Crossref {
        static DEFAULT: std::sync::LazyLock<crate::documents::crossref_options::Crossref> =
            std::sync::LazyLock::new(Default::default);
        self.guide.as_ref().map_or(&DEFAULT, |g| &g.crossref)
    }

    pub(crate) fn prepared_cell(&self, span: crate::ir::SourceSpan) -> Option<&PreparedCell> {
        let index = self
            .cells
            .binary_search_by_key(&(span.start, span.end), |input| {
                (input.cell.span.start, input.cell.span.end)
            })
            .ok()?;
        self.cells.get(index)
    }

    pub(crate) fn guide_heading_base(&self) -> usize {
        use crate::documents::guide::{main_sections, section_base};
        self.document.map_or(2, |document| {
            section_base(main_sections(&document.document, &self.title))
        })
    }

    pub(crate) fn guide_heading_offset(&self) -> usize {
        self.guide
            .as_ref()
            .map_or(0, |guide| guide.heading_offset(self.guide_heading_base()))
    }

    pub(crate) fn section_number(&self, span: crate::ir::SourceSpan) -> Option<&Option<String>> {
        self.guide_sections.get(&(span.start, span.end))
    }

    pub(crate) fn layout(&self) -> PageLayout {
        self.document
            .filter(|_| self.item.is_none())
            .and_then(|document| {
                PageLayout::from_metadata(document.document.frontmatter.as_ref()).ok()
            })
            .unwrap_or(PageLayout::Docs)
    }

    pub(crate) fn with_authored_document<'d>(
        &self,
        document: &'d SourcedDocument,
        resolved: &'d ResolvedDocument,
    ) -> PageModel<'d> {
        let mut page = PageModel::empty(self.title.clone(), self.owner.clone(), self.visible);
        page.navigation = self.navigation;
        page.set_authored_document(document);
        page.resolved = Some(resolved);
        page
    }

    fn set_authored_document(&mut self, document: &'a SourcedDocument) {
        use crate::documents::guide::{GuideMetadata, sections};

        self.document = Some(document);
        self.guide = GuideMetadata::from_document(document);
        self.guide_sections = sections(&document.document, &self.title, self.guide.as_ref())
            .into_iter()
            .map(|section| ((section.span.start, section.span.end), section.number))
            .collect();
    }

    fn empty(title: String, owner: Option<String>, visible: bool) -> Self {
        Self {
            title,
            guide: None,
            guide_sections: BTreeMap::new(),
            anchor_prefix: None,
            owner,
            document: None,
            resolved: None,
            cells: Vec::new(),
            mode: ExecutionMode::Never,
            executed: None,
            item: None,
            item_id: None,
            concept: None,
            visible,
            navigation: true,
            reference_index: false,
            public_name: None,
            python_class: None,
            api_page: None,
            julia_sections: Vec::new(),
        }
    }
}

impl<'a> Site<'a> {
    /// Enable trusted browser bundles for complete site generation.
    pub fn with_components(mut self, enabled: bool) -> Self {
        self.components_enabled = enabled;
        self
    }
    /// Enable trusted site-wide scripts for complete site generation.
    pub fn with_site_scripts(mut self, enabled: bool) -> Self {
        self.site_scripts_enabled = enabled;
        self
    }

    /// Assign collision-checked routes and normalize authored cell presentation.
    /// No source files, database connections, or language runtimes are used.
    pub fn new(snapshot: &'a Snapshot) -> Result<Self, SiteError> {
        Self::from_snapshot(snapshot, false)
    }

    pub(crate) fn preview(snapshot: &'a Snapshot) -> Result<Self, SiteError> {
        Self::from_snapshot(snapshot, true)
    }

    fn from_snapshot(snapshot: &'a Snapshot, preview: bool) -> Result<Self, SiteError> {
        let mut site = Self::from_inputs(
            SiteInputs {
                workspace: snapshot.workspace(),
                presentation: snapshot.presentation(),
                package_mounts: &snapshot.package_mounts,
                logo: snapshot.logo(),
                logo_dark: snapshot.logo_dark(),
                header_logo: snapshot.header_logo(),
                header_logo_dark: snapshot.header_logo_dark(),
                open_graph: snapshot.open_graph(),
                public_assets: snapshot.public_assets(),
                components: snapshot.components(),
                documents: snapshot.documents(),
                assets: snapshot.assets(),
            },
            |id| snapshot.executed_page(id),
            preview,
        )?;
        let mut hidden: BTreeSet<_> = snapshot
            .workspace()
            .pages
            .values()
            .flat_map(|page| &page.document.provenance)
            .filter_map(|record| match &record.activity {
                ProvenanceActivity::GuideExamples { examples, .. } => Some(examples),
                _ => None,
            })
            .flatten()
            .flat_map(|example| &example.outputs)
            .filter_map(|output| match output {
                DocumenterOutput::Image { asset, .. } => Some(asset.fingerprint.value.as_str()),
                _ => None,
            })
            .collect();
        if !hidden.is_empty() {
            for reference in snapshot
                .documents()
                .iter()
                .flat_map(|record| &record.references)
            {
                if let ReferenceTarget::Asset { asset, .. } = &reference.target {
                    hidden.remove(asset.fingerprint.value.as_str());
                }
            }
            for asset in [
                site.logo,
                site.logo_dark,
                site.header_logo,
                site.header_logo_dark,
                site.open_graph,
            ]
            .into_iter()
            .flatten()
            {
                hidden.remove(asset.fingerprint.value.as_str());
            }
            for digest in site.public_assets.values().chain(
                site.components
                    .values()
                    .flat_map(|bundle| bundle.files.values()),
            ) {
                hidden.remove(digest.as_str());
            }
            for page in snapshot
                .workspace()
                .pages
                .keys()
                .filter_map(|id| snapshot.executed_page(id))
            {
                for asset in page.referenced_assets() {
                    hidden.remove(asset.reference.fingerprint.value.as_str());
                }
            }
        }
        site.unpublished_guide_assets = hidden;
        Ok(site)
    }

    pub(crate) fn published_assets(&self) -> impl Iterator<Item = (&String, &ContentAsset)> {
        self.assets
            .iter()
            .filter(|(digest, _)| !self.unpublished_guide_assets.contains(digest.as_str()))
    }

    pub(crate) fn check_presentation(
        sources: &'a crate::assembly::WorkspaceSources,
        resolved: &'a crate::validation::ResolvedWorkspace,
    ) -> Result<Vec<crate::diagnostics::Diagnostic>, SiteError> {
        // Static checks have no execution receipts and cannot form a complete snapshot.
        let site = Self::from_inputs(
            SiteInputs {
                workspace: sources.workspace(),
                presentation: &resolved.presentation,
                package_mounts: &sources.bundles.mounts,
                logo: resolved.logo(),
                logo_dark: resolved.logo_dark(),
                header_logo: resolved.header_logo(),
                header_logo_dark: resolved.header_logo_dark(),
                open_graph: resolved.open_graph(),
                public_assets: &resolved.public_assets,
                components: &resolved.components,
                documents: resolved.records(),
                assets: resolved.assets(),
            },
            |_| None,
            false,
        )?;
        Ok(site.title_diagnostics())
    }

    fn from_inputs(
        inputs: SiteInputs<'a>,
        executed_page: impl Fn(&str) -> Option<&'a ValidatedPage>,
        preview: bool,
    ) -> Result<Self, SiteError> {
        let workspace = inputs.workspace;
        let mut site = Self {
            workspace,
            public_assets: inputs.public_assets,
            components: inputs.components,
            components_enabled: false,
            site_scripts_enabled: false,
            preview,
            presentation: inputs.presentation,
            sidebar: None,
            package_mounts: inputs.package_mounts,
            page_overrides: BTreeMap::new(),
            logo: inputs.logo,
            logo_dark: inputs.logo_dark,
            header_logo: inputs.header_logo,
            header_logo_dark: inputs.header_logo_dark,
            open_graph: inputs.open_graph,
            articles: BTreeMap::new(),
            pages: BTreeMap::new(),
            embedded_pages: BTreeMap::new(),
            routes: BTreeMap::new(),
            cross_references: crate::validation::CrossReferences::new(workspace),
            overload_anchors: BTreeMap::new(),
            assets: inputs.assets,
            unpublished_guide_assets: BTreeSet::new(),
            base_url: inputs
                .presentation
                .site_base_url()
                .map_err(|message| SiteError::CrawlerMetadata(message.into()))?,
            canonical_urls: BTreeMap::new(),
            release_aliases: BTreeMap::new(),
            redirects: BTreeMap::new(),
            fragment_aliases: BTreeMap::new(),
            url_map: None,
        };
        let records: BTreeMap<_, _> = inputs.documents.iter().map(|r| (&r.document, r)).collect();
        let mut roots = BTreeSet::new();
        for id in workspace.packages.keys() {
            let root = site.package_root(id);
            if !roots.insert(root.clone()) {
                return Err(SiteError::Route(root));
            }
        }
        for (id, page) in &workspace.pages {
            let identity = DocumentIdentity::Page { page: id.clone() };
            let resolved = *records.get(&identity).ok_or(SiteError::Evidence)?;
            let owner = match &page.owner {
                ContentOwner::Project => None,
                ContentOwner::Package { package } => Some(package.clone()),
            };
            let visible = owner
                .as_ref()
                .is_none_or(|p| workspace.packages[p].visibility != PackageVisibility::Hidden);
            let mut model = PageModel::empty(page.title.clone(), owner.clone(), visible);
            model.set_authored_document(&page.document);
            model.resolved = Some(resolved);
            model.executed = executed_page(id);
            let route = if let PageKind::Authored { collection } = &page.kind {
                let collection = &workspace.content_collections[collection];
                let path = resolved
                    .collection_path
                    .as_ref()
                    .ok_or(SiteError::Evidence)?
                    .as_str();
                let (stem, _) = path.rsplit_once('.').ok_or(SiteError::Evidence)?;
                model.navigation = match collection.navigation {
                    crate::configuration::ContentNavigation::All => true,
                    crate::configuration::ContentNavigation::Index => stem == "index",
                    crate::configuration::ContentNavigation::None => false,
                };
                let base = owner
                    .as_ref()
                    .map(|p| format!("{}/", site.package_root(p)))
                    .unwrap_or_default();
                let mount = if collection.mount.is_empty() {
                    String::new()
                } else {
                    format!("{}/", collection.mount)
                };
                model.mode = collection.execution.mode;
                // The preview snapshot came from live source assembly, which already
                // parsed GFM. Only Quarto produces prepared cells.
                if !preview || collection.format != crate::documents::AuthoredFormat::Gfm {
                    let config = crate::configuration::ContentConfiguration {
                        id: match &page.kind {
                            PageKind::Authored { collection } => collection.clone(),
                            _ => unreachable!(),
                        },
                        owner: owner.clone().unwrap_or_else(|| "project".into()),
                        repository: collection.repository.clone(),
                        path: ".".into(),
                        generate: None,
                        mount: collection.mount.clone(),
                        format: collection.format,
                        navigation: collection.navigation,
                        incremental: Default::default(),
                        execution: crate::configuration::ExecutionConfiguration {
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
                    let raw = page
                        .document
                        .raw_source
                        .as_deref()
                        .ok_or(SiteError::Evidence)?;
                    let prepared = prepare_collection_document(raw, &config)
                        .map_err(|_| SiteError::Evidence)?;
                    if prepared
                        .parsed
                        .diagnostics
                        .iter()
                        .any(|d| d.severity == crate::diagnostics::Severity::Error)
                    {
                        return Err(SiteError::Evidence);
                    }
                    model.cells = prepared.preparation.map(|p| p.cells).unwrap_or_default();
                }
                format!("{base}{mount}{stem}.html")
            } else if let PageKind::PackageDocumentation { role } = &page.kind {
                let package = owner.as_ref().ok_or(SiteError::Evidence)?;
                format!("{}/{}", site.package_root(package), role.filename())
            } else {
                format!(
                    "pages/{}.html",
                    crate::provenance::fingerprint_bytes(id.as_bytes()).value
                )
            };
            site.insert(route.clone(), model)?;
            site.routes.insert(identity, route);
        }
        for (id, package) in &workspace.packages {
            let discoverable = package.discoverable_items();
            let mut api_owners = crate::rendering::rust::member_owners(package);
            api_owners.extend(crate::rendering::cpp::member_owners(package));
            let julia_field_owners = crate::rendering::julia::field_owners(package);
            let python_owners = if package.ecosystem == "python" {
                crate::rendering::python::member_owners(package)
            } else {
                BTreeMap::new()
            };
            let private_modules: Vec<_> = package
                .items
                .values()
                .filter(|item| {
                    item.kind == ItemKind::Module
                        && item
                            .qualified_name
                            .split('.')
                            .skip(1)
                            .any(|part| part.starts_with('_'))
                })
                .map(|item| item.qualified_name.as_str())
                .collect();
            let base = site.package_root(id);
            let route = format!("{base}/index.html");
            if let Some(page) = site.pages.get(&route) {
                if page.owner.as_deref() != Some(id) {
                    return Err(SiteError::Route(route));
                }
            } else {
                site.insert(
                    route,
                    PageModel::empty(
                        package.name.clone(),
                        Some(id.clone()),
                        package.visibility != PackageVisibility::Hidden,
                    ),
                )?;
            }
            let r_routes = if package.ecosystem == "r" {
                let reference = format!("{base}/reference/index.html");
                if site
                    .pages
                    .get(&reference)
                    .is_some_and(|page| page.owner.as_deref() != Some(id))
                {
                    return Err(SiteError::Route(reference));
                }
                if !discoverable.is_empty() && !site.pages.contains_key(&reference) {
                    let mut model = PageModel::empty(
                        "Reference".into(),
                        Some(id.clone()),
                        package.visibility != PackageVisibility::Hidden,
                    );
                    model.reference_index = true;
                    site.insert(reference, model)?;
                }
                crate::rendering::r_topics::routes(package, &base)
            } else {
                BTreeMap::new()
            };
            for (item_id, item) in &package.items {
                let identity = DocumentIdentity::Item {
                    item: ItemReference {
                        package: id.clone(),
                        item: item_id.clone(),
                    },
                };
                if let Some(family) = python_overload_family(item) {
                    let owner = python_owners.get(&family.item).unwrap_or(&family.item);
                    site.routes.insert(
                        identity,
                        format!(
                            "{}/reference/{}.html",
                            site.package_root(&family.package),
                            crate::provenance::fingerprint_bytes(owner.as_bytes()).value
                        ),
                    );
                    site.overload_anchors.insert(
                        ItemReference {
                            package: id.clone(),
                            item: item_id.clone(),
                        },
                        python_overload_anchor(item_id),
                    );
                    continue;
                }
                if let Some(owner) = python_owners.get(item_id) {
                    site.routes.insert(
                        identity,
                        format!(
                            "{base}/reference/{}.html",
                            crate::provenance::fingerprint_bytes(owner.as_bytes()).value
                        ),
                    );
                    site.overload_anchors.insert(
                        ItemReference {
                            package: id.clone(),
                            item: item_id.clone(),
                        },
                        crate::rendering::python::member_anchor(item),
                    );
                    continue;
                }
                let route = r_routes.get(item_id).cloned().unwrap_or_else(|| {
                    format!(
                        "{base}/reference/{}.html",
                        crate::provenance::fingerprint_bytes(item_id.as_bytes()).value
                    )
                });
                let title = if package.ecosystem == "python" {
                    python_display_name(item, &private_modules).to_owned()
                } else if package.ecosystem == "julia" && item.kind == ItemKind::Method {
                    item.signatures
                        .first()
                        .map(|signature| {
                            crate::rendering::signature_title(
                                &item.qualified_name,
                                &signature.signature,
                                "julia",
                            )
                        })
                        .unwrap_or_else(|| item.qualified_name.clone())
                } else if package.ecosystem == "r" {
                    crate::rendering::r_topics::page_title(item)
                        .unwrap_or_else(|| item.qualified_name.clone())
                } else if let Some(data) = crate::rendering::rust::data(item) {
                    data.public_path.clone()
                } else {
                    item.qualified_name.clone()
                };
                let mut model = PageModel::empty(
                    title,
                    Some(id.clone()),
                    package.visibility != PackageVisibility::Hidden
                        && discoverable.contains(item_id.as_str()),
                );
                model.document = item.documentation.as_ref();
                model.resolved = records.get(&identity).copied();
                model.item = Some(item);
                model.item_id = Some(item_id);
                model.public_name = Some(if package.ecosystem == "python" {
                    python_display_name(item, &private_modules).to_owned()
                } else if let Some(data) = crate::rendering::rust::data(item) {
                    data.public_path.clone()
                } else {
                    item.qualified_name.clone()
                });
                model.julia_sections = crate::rendering::julia::sections(id, package, item);
                if let Some(owner) = julia_field_owners.get(item_id) {
                    let reference = ItemReference {
                        package: id.clone(),
                        item: item_id.clone(),
                    };
                    let anchor = crate::rendering::julia::field_anchor(item);
                    site.routes.insert(
                        identity,
                        format!(
                            "{base}/reference/{}.html",
                            crate::provenance::fingerprint_bytes(owner.as_bytes()).value
                        ),
                    );
                    site.overload_anchors
                        .insert(reference.clone(), anchor.clone());
                    model.anchor_prefix = Some(anchor);
                    site.embedded_pages.insert(reference, model);
                    continue;
                }
                if package.ecosystem == "python" {
                    model.python_class =
                        crate::rendering::python::class(id, package, item_id, &records);
                }
                if matches!(package.ecosystem.as_str(), "rust" | "cpp") {
                    if let Some(owner) = api_owners.get(item_id) {
                        let reference = ItemReference {
                            package: id.clone(),
                            item: item_id.clone(),
                        };
                        let anchor = if package.ecosystem == "cpp" {
                            crate::rendering::cpp::member_anchor(item_id)
                        } else {
                            crate::rendering::rust::member_anchor(package, item_id)
                        };
                        site.routes.insert(
                            identity,
                            format!(
                                "{base}/reference/{}.html",
                                crate::provenance::fingerprint_bytes(owner.as_bytes()).value
                            ),
                        );
                        site.overload_anchors
                            .insert(reference.clone(), anchor.clone());
                        model.anchor_prefix = Some(format!("{anchor}-documentation"));
                        site.embedded_pages.insert(reference, model);
                        continue;
                    }
                    model.anchor_prefix = Some("documentation".into());
                    model.api_page = if package.ecosystem == "cpp" {
                        crate::rendering::cpp::page(id, package, item_id, &records)
                    } else {
                        crate::rendering::rust::page(id, package, item_id, &records)
                    };
                }
                if let Some(ItemLanguageData::Julia(data)) = &item.language_data
                    && let JuliaDeclaration::Callable {
                        role: JuliaCallableRole::Method { family, .. },
                        ..
                    } = &data.declaration
                {
                    let reference = ItemReference {
                        package: id.clone(),
                        item: item_id.clone(),
                    };
                    site.routes.insert(
                        identity,
                        format!(
                            "{}/reference/{}.html",
                            site.package_root(&family.package),
                            crate::provenance::fingerprint_bytes(family.item.as_bytes()).value
                        ),
                    );
                    site.overload_anchors.insert(
                        reference.clone(),
                        format!(
                            "method-{}",
                            crate::provenance::fingerprint_bytes(item_id.as_bytes()).value
                        ),
                    );
                    model.anchor_prefix = site.overload_anchors.get(&reference).cloned();
                    site.embedded_pages.insert(reference, model);
                    continue;
                }
                site.insert(route.clone(), model)?;
                site.routes.insert(identity, route);
            }
        }
        for (id, concept) in &workspace.concepts {
            let identity = DocumentIdentity::Concept {
                concept: id.clone(),
            };
            let route = format!(
                "concepts/{}.html",
                crate::provenance::fingerprint_bytes(id.as_bytes()).value
            );
            let mut model = PageModel::empty(id.clone(), None, true);
            model.document = concept.documentation.as_ref();
            model.resolved = records.get(&identity).copied();
            model.concept = Some(concept);
            site.insert(route.clone(), model)?;
            site.routes.insert(identity, route);
        }
        if let Some(id) = &site.presentation.primary_package {
            if !site.workspace.packages.get(id).is_some_and(|package| {
                package.ecosystem == "r" && package.visibility == PackageVisibility::Public
            }) {
                return Err(SiteError::Presentation(format!(
                    "primary-package must name a public R package: {id}"
                )));
            }
            if site.presentation.home.is_none() && !site.pages.contains_key("index.html") {
                let overview = format!("{}/index.html", site.package_root(id));
                if workspace.package_releases.contains_key(id) {
                    site.add_release_alias("index.html".into(), overview)?;
                } else {
                    let page = site.pages.remove(&overview).ok_or(SiteError::Evidence)?;
                    site.insert("index.html".into(), page)?;
                    for route in site.routes.values_mut().filter(|route| **route == overview) {
                        *route = "index.html".into();
                    }
                }
            }
        }
        if !site.pages.contains_key("index.html") {
            site.insert(
                "index.html".into(),
                PageModel::empty(site.title().to_owned(), None, true),
            )?;
        }
        let article_packages: Vec<_> = workspace
            .packages
            .iter()
            .filter(|(id, package)| {
                package.ecosystem == "r"
                    && (workspace.package_releases.contains_key(*id)
                        || site.presentation.primary_package.as_ref() == Some(*id))
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in article_packages {
            let articles = site.article_pages(&id);
            if articles.is_empty() {
                continue;
            }
            let route = format!("{}/vignettes/index.html", site.package_root(&id));
            if !site.pages.contains_key(&route) {
                site.insert(
                    route,
                    PageModel::empty("Articles".into(), Some(id.clone()), true),
                )?;
            }
            site.articles.insert(id, articles);
        }
        let aliases: Vec<_> = site
            .pages
            .iter()
            .filter_map(|(route, page)| {
                let id = page.owner.as_deref()?;
                let release = workspace
                    .package_releases
                    .get(id)
                    .filter(|release| release.latest)?;
                let base = site.package_root(id);
                let path = route.strip_prefix(&base)?.strip_prefix('/')?;
                Some((
                    format!("{}/{path}", site.package_latest_root(id, release)),
                    route.clone(),
                ))
            })
            .collect();
        for (alias, route) in aliases {
            site.add_release_alias(alias, route)?;
        }
        if let Some(home) = &site.presentation.home {
            for path in std::iter::once(&home.guide)
                .chain(
                    home.actions
                        .iter()
                        .filter_map(|action| match &action.target {
                            crate::configuration::HomeActionTarget::Path(path) => Some(path),
                            crate::configuration::HomeActionTarget::Url(_) => None,
                        }),
                )
                .chain(
                    home.features
                        .iter()
                        .filter_map(|feature| feature.path.as_ref()),
                )
            {
                if path.as_str() == "index.html"
                    || !site
                        .pages
                        .get(path.as_str())
                        .is_some_and(|page| page.visible)
                {
                    return Err(SiteError::Presentation(format!(
                        "homepage destination must name a visible documentation page: {}",
                        path.as_str()
                    )));
                }
            }
            if site.pages[home.guide.as_str()].owner.is_some() {
                return Err(SiteError::Presentation(
                    "presentation.home.guide must name a project documentation page".into(),
                ));
            }
        }
        for (route, metadata) in &site.presentation.pages {
            if !site.pages.contains_key(route) {
                return Err(SiteError::Presentation(format!(
                    "presentation.pages key must name a generated site-relative HTML path: {route:?}"
                )));
            }
            if metadata
                .title
                .as_ref()
                .is_some_and(|title| title.trim().is_empty())
            {
                return Err(SiteError::Presentation(format!(
                    "presentation.pages[{route:?}].title must not be empty"
                )));
            }
        }
        site.page_overrides.extend(
            site.presentation
                .pages
                .iter()
                .map(|(route, metadata)| (route.clone(), metadata)),
        );
        for (alias, route) in &site.release_aliases {
            if let Some(metadata) = site.presentation.pages.get(alias) {
                site.page_overrides.entry(route.clone()).or_insert(metadata);
            }
        }
        site.assign_canonical_urls()?;
        site.assign_redirects()?;
        site.fragment_aliases = crate::rendering::anchors::resolve(&site)?;
        crate::site_assets::validate_routes(&site)?;
        let mut section_prefixes: Vec<&str> = Vec::new();
        for section in &site.presentation.sections {
            let prefix = section.prefix();
            if section.label.trim().is_empty()
                || !section.path.as_str().ends_with("/index.html")
                || prefix.is_empty()
                || site.guide_route().starts_with(prefix)
                || !site.pages.get(section.path.as_str()).is_some_and(|page| {
                    page.visible && page.owner.is_none() && page.document.is_some()
                })
                || section_prefixes
                    .iter()
                    .any(|other| prefix.starts_with(other) || other.starts_with(prefix))
            {
                return Err(SiteError::Presentation(format!(
                    "navigation sections need a label and a visible project index page in a distinct directory: {}",
                    section.path.as_str()
                )));
            }
            section_prefixes.push(prefix);
        }
        site.sidebar = site.resolve_sidebar()?;
        Ok(site)
    }

    fn assign_canonical_urls(&mut self) -> Result<(), SiteError> {
        let mut assigned = BTreeSet::new();
        for route in self.pages.keys() {
            let public_route = match self.presentation.canonical_url_style {
                CanonicalUrlStyle::File => route.as_str(),
                CanonicalUrlStyle::Clean => {
                    let public_route = clean_route(route);
                    let file_alias = format!("{}.html", public_route.trim_end_matches('/'));
                    let index_alias = format!("{}/index.html", public_route.trim_end_matches('/'));
                    if [file_alias, index_alias]
                        .iter()
                        .any(|alias| alias != route && self.pages.contains_key(alias))
                        || matches!(
                            public_route.trim_end_matches('/'),
                            "sitemap.xml" | "robots.txt"
                        )
                    {
                        return Err(SiteError::Route(route.clone()));
                    }
                    public_route
                }
            };
            let Some(base) = &self.base_url else {
                continue;
            };
            let url = base
                .join(&encode_url_path(public_route))
                .map_err(|error| SiteError::CrawlerMetadata(error.to_string()))?;
            if !assigned.insert(url.clone()) {
                return Err(SiteError::Route(route.clone()));
            }
            self.canonical_urls.insert(route.clone(), url.into());
        }
        for (alias, route) in &self.release_aliases {
            if let Some(url) = self.canonical_urls.get(route).cloned() {
                self.canonical_urls.insert(alias.clone(), url);
            }
        }
        Ok(())
    }

    fn add_release_alias(&mut self, alias: String, route: String) -> Result<(), SiteError> {
        let mut page = self.pages.get(&route).ok_or(SiteError::Evidence)?.clone();
        page.navigation = false;
        self.insert(alias.clone(), page)?;
        self.release_aliases.insert(alias, route);
        Ok(())
    }

    pub(crate) fn current_package(&self, id: &str) -> bool {
        self.workspace
            .package_releases
            .get(id)
            .is_none_or(|release| release.latest)
    }

    pub(crate) fn release_choices(&self, route: &str, owner: &str) -> Vec<(&str, String, bool)> {
        let Some(current) = self.workspace.package_releases.get(owner) else {
            return Vec::new();
        };
        let canonical = self
            .release_aliases
            .get(route)
            .map_or(route, String::as_str);
        let base = self.package_root(owner);
        let relative = canonical.strip_prefix(&base);
        let item = self.pages[canonical].item_id;
        let local_s3_method = item.and_then(|id| {
            let item = &self.workspace.packages[owner].items[id];
            let Some(ItemLanguageData::R(data)) = &item.language_data else {
                return None;
            };
            match &data.declaration {
                RDeclaration::S3Method {
                    generic: RGenericReference::Workspace { item: generic },
                    class,
                    ..
                } if generic.package == owner => Some((&item.name, &generic.item, class)),
                _ => None,
            }
        });
        let mut choices: Vec<_> = self
            .workspace
            .package_releases
            .iter()
            .filter(|(_, release)| release.package == current.package)
            .map(|(id, release)| {
                let path = if let Some(item) = item {
                    let target_item = local_s3_method.and_then(|(name, generic, class)| {
                        SemanticIdentity::r_s3_method(
                            name,
                            &RGenericReference::Workspace {
                                item: ItemReference {
                                    package: id.clone(),
                                    item: generic.clone(),
                                },
                            },
                            class,
                        )
                        .ok()
                    });
                    self.routes
                        .get(&DocumentIdentity::Item {
                            item: ItemReference {
                                package: id.clone(),
                                item: target_item
                                    .as_ref()
                                    .map_or(item, SemanticIdentity::item_id)
                                    .into(),
                            },
                        })
                        .cloned()
                } else {
                    relative
                        .map(|tail| format!("{}{tail}", self.package_root(id)))
                        .filter(|candidate| self.pages.contains_key(candidate))
                }
                .unwrap_or_else(|| self.package_overview(id));
                (release.version.as_str(), path, id == owner)
            })
            .collect();
        let ecosystem = &self.workspace.packages[owner].ecosystem;
        choices.sort_by(|(a, _, _), (b, _, _)| crate::releases::compare_versions(ecosystem, b, a));
        choices
    }

    /// Map generated document and asset routes into an existing website.
    ///
    /// # Errors
    ///
    /// Returns an error for unknown artifact paths, unsafe URLs, or colliding
    /// destinations. Unmapped paths retain their default relative URLs.
    pub fn with_url_map(mut self, map: UrlMap) -> Result<Self, SiteError> {
        map.validate(&self)?;
        self.url_map = Some(map);
        Ok(self)
    }

    fn package_latest_root(&self, id: &str, release: &crate::ir::PackageRelease) -> String {
        self.package_mounts
            .get(id)
            .cloned()
            .unwrap_or_else(|| format!("packages/{}", release.slug))
    }

    pub(crate) fn exports_fragment(&self, route: &str) -> bool {
        route == "index.html" || !self.release_aliases.contains_key(route)
    }

    pub(crate) fn package_root(&self, id: &str) -> String {
        if let Some(release) = self.workspace.package_releases.get(id) {
            return format!(
                "{}/versions/{}",
                self.package_latest_root(id, release),
                release.version
            );
        }
        self.package_mounts
            .get(id)
            .cloned()
            .unwrap_or_else(|| format!("packages/{}", self.workspace.packages[id].slug))
    }

    pub(crate) fn package_overview(&self, id: &str) -> String {
        if !self.workspace.package_releases.contains_key(id)
            && self
                .pages
                .get("index.html")
                .and_then(|page| page.owner.as_deref())
                == Some(id)
        {
            "index.html".into()
        } else {
            format!("{}/index.html", self.package_root(id))
        }
    }

    pub(crate) fn generated_articles_index(&self, route: &str) -> bool {
        self.pages.get(route).is_some_and(|page| {
            page.document.is_none()
                && page.owner.as_deref().is_some_and(|id| {
                    !self.articles_for(id).is_empty()
                        && self.canonical_route(route)
                            == format!("{}/vignettes/index.html", self.package_root(id))
                })
        })
    }

    pub(crate) fn articles_for(&self, id: &str) -> &[(String, String)] {
        self.articles.get(id).map_or(&[], Vec::as_slice)
    }

    fn article_pages(&self, id: &str) -> Vec<(String, String)> {
        let mut articles = self
            .workspace
            .pages
            .iter()
            .filter_map(|(page_id, page)| {
                let PageKind::Authored { collection } = &page.kind else {
                    return None;
                };
                if self.workspace.content_collections[collection].format
                    != crate::documents::AuthoredFormat::Rmd
                {
                    return None;
                }
                let route = self.routes.get(&DocumentIdentity::Page {
                    page: page_id.clone(),
                })?;
                let model = &self.pages[route];
                (model.visible && model.owner.as_deref() == Some(id))
                    .then(|| (route.clone(), model.title.clone()))
            })
            .collect::<Vec<_>>();
        articles.sort();
        articles
    }

    pub(crate) fn canonical_route<'s>(&'s self, route: &'s str) -> &'s str {
        self.release_aliases
            .get(route)
            .map_or(route, String::as_str)
    }

    pub(crate) fn url(&self, from: &str, to: &str) -> String {
        let (path, fragment) = to.split_once('#').map_or((to, None), |(p, f)| (p, Some(f)));
        if let Some(map) = &self.url_map {
            // The primary homepage can be exported alongside its canonical overview.
            let path = if self.exports_fragment(path) && map.documents.contains_key(path) {
                path
            } else {
                self.canonical_route(path)
            };
            return match fragment {
                Some(fragment) => map.url(from, &format!("{path}#{fragment}")),
                None => map.url(from, path),
            };
        }
        let path = self.canonical_route(path);
        let public = |route| {
            if self.presentation.canonical_url_style == CanonicalUrlStyle::Clean
                && self.pages.contains_key(route)
            {
                clean_route(route)
            } else {
                route
            }
        };
        let mut url = relative_url(public(from), public(path));
        if url.is_empty() {
            url.push_str("./");
        }
        if let Some(fragment) = fragment {
            url.push('#');
            url.push_str(fragment);
        }
        url
    }
    pub(crate) fn title(&self) -> &str {
        self.presentation
            .title
            .as_deref()
            .unwrap_or(&self.workspace.name)
    }

    pub(crate) fn presentation_metadata(
        &self,
        route: &str,
    ) -> Option<&crate::configuration::PageMetadata> {
        self.page_overrides
            .get(self.canonical_route(route))
            .copied()
    }

    pub(crate) fn page_metadata<'s>(
        &'s self,
        route: &str,
        page: &'s PageModel<'_>,
    ) -> ResolvedPageMetadata<'s> {
        let metadata = self.presentation_metadata(route);
        let title = metadata
            .and_then(|metadata| metadata.title.clone())
            .unwrap_or_else(|| {
                if page.title == self.title() {
                    page.title.clone()
                } else {
                    format!("{} · {}", page.title, self.title())
                }
            });
        let description = metadata
            .and_then(|metadata| metadata.description.as_deref())
            .or_else(|| {
                page.guide
                    .as_ref()
                    .and_then(|guide| guide.description.as_deref())
            })
            .or(self.presentation.description.as_deref());
        let robots = metadata.and_then(|metadata| metadata.robots.as_deref());
        ResolvedPageMetadata {
            title,
            description,
            robots,
        }
    }

    /// Warn when multiple visible pages have the same rendered HTML title.
    /// Warnings name generated paths and do not alter page titles or visibility.
    pub fn title_diagnostics(&self) -> Vec<crate::diagnostics::Diagnostic> {
        use crate::diagnostics::{Diagnostic, DiagnosticCode, Severity};
        let mut titles: BTreeMap<String, Vec<&str>> = BTreeMap::new();
        for (route, page) in &self.pages {
            if page.visible {
                titles
                    .entry(
                        self.page_metadata(route, page)
                            .title
                            .split_whitespace()
                            .collect::<Vec<_>>()
                            .join(" "),
                    )
                    .or_default()
                    .push(route);
            }
        }
        let mut diagnostics: Vec<_> = titles
            .into_iter()
            .filter(|(_, routes)| routes.len() > 1)
            .map(|(title, routes)| {
                Diagnostic::new(
                    DiagnosticCode::DuplicatePageTitle,
                    Severity::Warning,
                    format!(
                        "pages {} share the HTML title {title:?}; choose distinct page titles",
                        routes.join(", ")
                    ),
                )
            })
            .collect();
        diagnostics.sort();
        diagnostics
    }
    pub(crate) fn home(&self, route: &str) -> Option<&crate::configuration::HomeDefaults> {
        (route == "index.html")
            .then_some(self.presentation.home.as_ref())
            .flatten()
    }
    pub(crate) fn guide_route(&self) -> &str {
        self.presentation
            .home
            .as_ref()
            .map_or("index.html", |home| home.guide.as_str())
    }
    pub(crate) fn project_section(
        &self,
        route: &str,
    ) -> Option<&crate::configuration::NavigationSection> {
        self.presentation.sections.iter().find(|section| {
            self.pages[route].owner.is_none() && route.starts_with(section.prefix())
        })
    }
    fn insert(&mut self, route: String, page: PageModel<'a>) -> Result<(), SiteError> {
        if DiagnosticPath::try_from(route.clone()).is_err()
            || self.pages.contains_key(&route)
            || route.starts_with("assets/")
        {
            return Err(SiteError::Route(route));
        }
        self.pages.insert(route, page);
        Ok(())
    }
    pub(crate) fn cross_reference_label(
        &self,
        document: Option<&ResolvedDocument>,
        key: &str,
        number_only: bool,
    ) -> Result<String, SiteError> {
        let document = document.ok_or(SiteError::Evidence)?;
        let reference = document
            .references
            .iter()
            .find(|reference| {
                reference.kind == crate::validation::ReferenceKind::CrossReference
                    && reference.spelling == key
            })
            .ok_or(SiteError::Evidence)?;
        self.cross_references
            .label(&document.document, &reference.target, number_only)
            .ok_or(SiteError::Evidence)
    }

    pub(crate) fn local_cross_reference_label(
        &self,
        document: Option<&ResolvedDocument>,
        identifier: Option<&str>,
    ) -> Option<String> {
        self.cross_references
            .local(&document?.document, identifier?)
            .map(|number| number.title.clone())
    }

    pub(crate) fn target(&self, from: &str, target: &ReferenceTarget) -> Result<String, SiteError> {
        let (route, fragment) = match target {
            ReferenceTarget::Notebook { .. } => return Err(SiteError::Evidence),
            ReferenceTarget::External { url } => return Ok(url.clone()),
            ReferenceTarget::Repository { .. } => {
                return crate::validation::repository_target_url(self.workspace, target)
                    .ok_or(SiteError::Evidence);
            }
            ReferenceTarget::Anchor { fragment } => return Ok(format!("#{}", encode(fragment))),
            ReferenceTarget::Page { page, fragment } => (
                self.routes
                    .get(&DocumentIdentity::Page { page: page.clone() })
                    .ok_or(SiteError::Evidence)?
                    .clone(),
                fragment.as_deref(),
            ),
            ReferenceTarget::Item { item } => (
                self.routes
                    .get(&DocumentIdentity::Item { item: item.clone() })
                    .ok_or(SiteError::Evidence)?
                    .clone(),
                self.overload_anchors.get(item).map(String::as_str),
            ),
            ReferenceTarget::Asset { asset, fragment } => (
                self.asset_route(&asset.fingerprint.value)?,
                fragment.as_deref(),
            ),
        };
        let mut url = self.url(from, &route);
        if let Some(fragment) = fragment {
            url.push('#');
            url.push_str(&encode(fragment));
        }
        Ok(url)
    }

    pub(crate) fn api_page(
        &self,
        item: &ItemReference,
    ) -> Result<(&str, &PageModel<'a>), SiteError> {
        let route = self
            .routes
            .get(&DocumentIdentity::Item { item: item.clone() })
            .ok_or(SiteError::Evidence)?;
        let page = self
            .embedded_pages
            .get(item)
            .or_else(|| self.pages.get(route))
            .ok_or(SiteError::Evidence)?;
        Ok((route, page))
    }
    pub(crate) fn asset_route(&self, digest: &str) -> Result<String, SiteError> {
        let asset = self.assets.get(digest).ok_or(SiteError::Evidence)?;
        let extension = match asset.media_type.as_str() {
            "image/png" => "png",
            "image/jpeg" => "jpg",
            "image/svg+xml" => "svg",
            "video/mp4" => "mp4",
            "video/webm" => "webm",
            "video/ogg" => "ogv",
            _ => "bin",
        };
        Ok(format!("assets/{digest}.{extension}"))
    }
}

pub(crate) fn clean_route(route: &str) -> &str {
    if route == "index.html" {
        ""
    } else if route.ends_with("/index.html") {
        route.strip_suffix("index.html").unwrap()
    } else {
        route.strip_suffix(".html").unwrap_or(route)
    }
}

fn python_overload_family(item: &Item) -> Option<&ItemReference> {
    if let Some(ItemLanguageData::Python(data)) = &item.language_data
        && let PythonDeclaration::Callable {
            role: PythonCallableRole::Overload { family },
            ..
        } = &data.declaration
    {
        Some(family)
    } else {
        None
    }
}

fn python_display_name<'a>(item: &'a Item, private_modules: &[&str]) -> &'a str {
    std::iter::once(item.qualified_name.as_str())
        .chain(
            item.aliases
                .iter()
                .filter(|alias| alias.kind == ItemAliasKind::PythonReexport)
                .map(|alias| alias.qualified_name.as_str()),
        )
        .min_by_key(|name| {
            // Class and constructor names may start with underscores even on
            // an explicitly exported API, so only source module paths rank lower.
            let private = private_modules.iter().any(|module| {
                *name == *module
                    || name
                        .strip_prefix(*module)
                        .is_some_and(|suffix| suffix.starts_with('.'))
            });
            (
                private,
                name.split('.').count(),
                *name != item.qualified_name.as_str(),
                *name,
            )
        })
        .expect("the canonical name is always a candidate")
}

pub(crate) fn python_overload_anchor(item_id: &str) -> String {
    format!(
        "overload-{}",
        crate::provenance::fingerprint_bytes(item_id.as_bytes()).value
    )
}

fn encode_url_path(path: &str) -> String {
    path.split('/').map(encode).collect::<Vec<_>>().join("/")
}

pub(crate) fn encode(value: &str) -> String {
    const SEGMENT: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'_')
        .remove(b'.')
        .remove(b'~');
    percent_encoding::utf8_percent_encode(value, SEGMENT).to_string()
}
pub(crate) fn relative_url(from: &str, to: &str) -> String {
    let a: Vec<_> = from.split('/').collect();
    let b: Vec<_> = to.split('/').collect();
    let common = a[..a.len() - 1]
        .iter()
        .zip(&b)
        .take_while(|(a, b)| a == b)
        .count();
    let mut result = "../".repeat(a.len() - 1 - common);
    result.push_str(
        &b[common..]
            .iter()
            .map(|s| encode(s))
            .collect::<Vec<_>>()
            .join("/"),
    );
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overload_references_target_signatures_on_the_family_page() {
        let root = tempfile::tempdir().unwrap();
        let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/python-overloads");
        for path in [
            "diplodocus.yaml",
            "python/pyproject.toml",
            "python/demo/__init__.py",
            "python/demo/_api.py",
            "python/demo/native.pyi",
        ] {
            let destination = root.path().join(path);
            std::fs::create_dir_all(destination.parent().unwrap()).unwrap();
            std::fs::copy(fixture.join(path), destination).unwrap();
        }
        std::fs::write(
            root.path().join("python/demo/native.py"),
            "def native_value(value):\n    return value\n",
        )
        .unwrap();
        let sources =
            crate::assembly::assemble_workspace(root.path().join("diplodocus.yaml")).unwrap();
        let resolved = crate::validation::resolve_workspace(&sources).unwrap();
        let mut snapshot = Snapshot::from_sources(&sources, &resolved).unwrap();
        snapshot
            .package_mounts
            .insert("python".into(), "api/python".into());
        let referring_page = "packages/consumer/index.html";
        let site = Site::new(&snapshot).unwrap();
        let rendered = crate::rendering::render_site(&site).unwrap();
        for (id, item) in &site.workspace.packages["python"].items {
            let Some(family) = python_overload_family(item) else {
                continue;
            };
            let reference = ItemReference {
                package: "python".into(),
                item: id.clone(),
            };
            let route = &site.routes[&DocumentIdentity::Item {
                item: family.clone(),
            }];
            let target = site
                .target(referring_page, &ReferenceTarget::Item { item: reference })
                .unwrap();
            let (destination, fragment) = target.split_once('#').unwrap();
            assert!(route.starts_with("api/python/reference/"));
            assert_eq!(destination, relative_url(referring_page, route));
            let html = std::str::from_utf8(&rendered.files()[route].bytes).unwrap();
            let fragment = percent_encoding::percent_decode_str(fragment)
                .decode_utf8()
                .unwrap();
            assert!(html.contains(&format!("id=\"{fragment}\"")));
            let family_target = site
                .target(
                    "index.html",
                    &ReferenceTarget::Item {
                        item: family.clone(),
                    },
                )
                .unwrap();
            let expected = if let Some(anchor) = site.overload_anchors.get(family) {
                format!("{}#{}", relative_url("index.html", route), encode(anchor))
            } else {
                relative_url("index.html", route)
            };
            assert_eq!(family_target, expected);
        }
        assert_eq!(site.overload_anchors.len(), 8);
    }
}
