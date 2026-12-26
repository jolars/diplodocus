use super::*;
use crate::diagnostics::DiagnosticPath;
use crate::ir::{ContentOwner, DocumentFormat, Page, PageKind};
use crate::validation::ResolvedDocument;

impl PreviewSources {
    fn new_page_collection(
        &self,
        path: &Path,
    ) -> Option<&(PathBuf, ContentConfiguration, ResolvedRepositoryPaths)> {
        let mut matches = self.collections.iter().filter(|(root, config, _)| {
            path.strip_prefix(root)
                .is_ok_and(|relative| !config.format.is_partial(relative))
                && config.format.matches_path(path)
        });
        let entry = matches.next()?;
        (matches.next().is_none()
            && matches!(
                entry.1.format,
                crate::documents::AuthoredFormat::Gfm | crate::documents::AuthoredFormat::Qmd
            )
            && entry.1.execution.mode == ExecutionMode::Never
            && !path
                .ancestors()
                .any(|ancestor| self.blocked.contains(ancestor))
            && path.is_file())
        .then_some(entry)
    }

    pub(in crate::commands) fn can_add(&self, path: &Path) -> bool {
        self.new_page_collection(path).is_some()
    }

    pub(in crate::commands) fn prepare_addition(
        &self,
        site: &Site<'_>,
        path: &Path,
        source: String,
    ) -> Option<(NewPage, Page, ResolvedDocument)> {
        let (root, collection, repository) = self.new_page_collection(path)?;
        if collection.format == crate::documents::AuthoredFormat::Qmd
            && crate::documents::defaults::candidates(root, path)
                .any(|file| file.symlink_metadata().is_ok())
        {
            return None;
        }
        let location = repository.source_location(path, None).ok()?;
        let relative = DiagnosticPath::try_from(path.strip_prefix(root).ok()?.to_str()?).ok()?;
        if repository.path.join(location.path.as_str()) != path
            || crate::generated_storage::is_reserved(path)
            || includes::include_prefix(collection.format)
                .is_some_and(|prefix| source.contains(prefix))
        {
            return None;
        }
        let mut parsed = prepare_collection_document(&source, collection)
            .ok()?
            .parsed;
        if !parsed.diagnostics.is_empty()
            || citations::needs_resolution(collection.format, &mut parsed.document)
            || !crate::documents::cross_references::numbers(&parsed.document.blocks).is_empty()
        {
            return None;
        }
        let components = site.components.keys().map(String::as_str).collect();
        crate::components::validate_blocks(&parsed.document.blocks, &components).ok()?;
        let relative_text = relative.as_str();
        let id = crate::assembly::authored_page_id(&collection.id, relative_text);
        let identity = DocumentIdentity::Page { page: id };
        let anchors = validation::document_anchors(&parsed.document.blocks);
        let mut references = Vec::new();
        let mut unsupported = false;
        validation::document_references(
            &parsed.document.blocks,
            None,
            &mut |kind, spelling, _, generated| match addition_reference(
                site, repository, path, &anchors, kind, spelling, generated,
            ) {
                Some(target) => references.push(validation::ResolvedReference {
                    kind,
                    spelling: spelling.into(),
                    target,
                }),
                None => unsupported = true,
            },
        );
        if unsupported {
            return None;
        }
        let title = document_title(&parsed.document).unwrap_or_else(|| relative_text.to_owned());
        let document = SourcedDocument {
            document: parsed.document,
            source_format: DocumentFormat::Authored {
                format: collection.format,
            },
            source_location: Some(location.clone()),
            generated_source: None,
            raw_source: Some(source),
            provenance: vec![crate::ir::Provenance {
                activity: crate::ir::ProvenanceActivity::Declaration,
                source: Some(crate::diagnostics::DiagnosticSource::Repository {
                    repository: location.repository,
                    path: location.path,
                }),
                span: None,
                tools: crate::provenance::builtin_tools(),
            }],
        };
        let resolved = ResolvedDocument {
            document: identity.clone(),
            collection_path: Some(relative.clone()),
            source_ranges: Vec::new(),
            anchors,
            references,
        };
        let input = SourcePage {
            identity,
            relative: relative.as_str().to_owned(),
            collection: collection.clone(),
            repository: repository.clone(),
        };
        let page = NewPage(input);
        let document = page.page(document, title);
        Some((page, document, resolved))
    }

    pub(in crate::commands) fn acknowledge_addition(&mut self, path: PathBuf, page: NewPage) {
        self.blocked.insert(path.clone());
        self.pages.insert(path, page.0);
    }
}

pub(in crate::commands) struct NewPage(SourcePage);

impl NewPage {
    fn page(&self, document: SourcedDocument, title: String) -> Page {
        let owner = if self.0.collection.owner == "project" {
            ContentOwner::Project
        } else {
            ContentOwner::Package {
                package: self.0.collection.owner.clone(),
            }
        };
        Page {
            owner,
            title,
            document,
            kind: PageKind::Authored {
                collection: self.0.collection.id.clone(),
            },
        }
    }
}

fn addition_reference(
    site: &Site<'_>,
    repository: &ResolvedRepositoryPaths,
    path: &Path,
    anchors: &BTreeSet<String>,
    kind: validation::ReferenceKind,
    spelling: &str,
    generated: bool,
) -> Option<validation::ReferenceTarget> {
    use validation::{ReferenceKind, ReferenceTarget};
    if generated {
        return None;
    }
    if validation::external_url_allowed(kind, spelling, generated) {
        return Some(ReferenceTarget::External {
            url: spelling.into(),
        });
    }
    if kind != ReferenceKind::Link || spelling.contains('?') || url::Url::parse(spelling).is_ok() {
        return None;
    }
    let (file, fragment) = spelling
        .split_once('#')
        .map_or((spelling, None), |(file, fragment)| (file, Some(fragment)));
    let decode = |part: &str| {
        let decoded = percent_encoding::percent_decode_str(part)
            .decode_utf8()
            .ok()?;
        (!decoded.chars().any(|c| c.is_control() || c == '\\')).then(|| decoded.into_owned())
    };
    let fragment = match fragment {
        Some(fragment) => Some(decode(fragment)?),
        None => None,
    };
    if file.is_empty() {
        let fragment = fragment?;
        return anchors
            .contains(&fragment)
            .then_some(ReferenceTarget::Anchor { fragment });
    }
    let file = decode(file)?;
    if file.starts_with('/') || url::Url::parse(&file).is_ok() {
        return None;
    }
    let target = path.parent()?.join(file);
    let location = repository.source_location(target, None).ok()?;
    let mut matching = site.workspace.pages.iter().filter(|(_, page)| {
        page.document
            .source_location
            .as_ref()
            .is_some_and(|source| {
                source.repository == location.repository && source.path == location.path
            })
    });
    let (id, _) = matching.next()?;
    if matching.next().is_some() {
        return None;
    }
    let route = site
        .routes
        .get(&DocumentIdentity::Page { page: id.clone() })?;
    let record = site.pages.get(route)?.resolved?;
    if fragment
        .as_ref()
        .is_some_and(|fragment| !record.anchors.contains(fragment))
    {
        return None;
    }
    Some(ReferenceTarget::Page {
        page: id.clone(),
        fragment,
    })
}
