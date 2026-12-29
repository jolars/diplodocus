//! Resolve numbered targets without depending on rendered routes or checkout paths.

use std::collections::BTreeMap;

use crate::documents::AuthoredFormat;
use crate::documents::cross_references::{Kind, numbers};
use crate::documents::crossref_options::Crossref;
use crate::documents::guide::{GuideMetadata, sections};
use crate::ir::{ContentOwner, Document, DocumentFormat, Page, Workspace};

use super::{DocumentIdentity, ReferenceTarget};

pub(crate) struct CrossReferences<'a> {
    workspace: &'a Workspace,
    pages: BTreeMap<&'a str, BTreeMap<String, Label>>,
    targets: BTreeMap<String, Vec<&'a str>>,
    // Before execution a caption list bounds the panel count. Automatic
    // lettering has no known upper bound until the final displays arrive.
    pending: BTreeMap<String, Vec<(&'a str, Option<usize>)>>,
}

#[derive(PartialEq, Eq)]
pub(crate) struct Label {
    number: String,
    pub(crate) title: String,
    reference: String,
}

impl Label {
    fn new(style: &Crossref, kind: Kind, number: String) -> Self {
        Self {
            title: style.label(kind, &number, true),
            reference: style.label(kind, &number, false),
            number,
        }
    }
}

pub(crate) fn page_labels(
    document: &Document,
    title: &str,
    guide: Option<&GuideMetadata>,
) -> BTreeMap<String, Label> {
    // Resolve formatting on the target page so incoming links use its numbering.
    let defaults = Crossref::default();
    let style = guide.map_or(&defaults, |g| &g.crossref);
    let mut labels: BTreeMap<_, _> = numbers(&document.blocks)
        .into_iter()
        .map(|(key, number)| {
            let (kind, number) = number.formatted(style);
            (key, Label::new(style, kind, number))
        })
        .collect();
    for section in sections(document, title, guide) {
        if let Some(key) = section.identifier
            && let Some(label) = labels.get_mut(key)
        {
            *label = match section.number {
                Some(number) => Label::new(style, Kind::Section, number),
                None => Label {
                    number: section.title.clone(),
                    title: section.title.clone(),
                    reference: section.title,
                },
            };
        }
    }
    labels
}

fn is_qmd(page: &Page) -> bool {
    matches!(
        page.document.source_format,
        DocumentFormat::Authored {
            format: AuthoredFormat::Qmd
        }
    )
}

impl<'a> CrossReferences<'a> {
    pub(crate) fn new(workspace: &'a Workspace) -> Self {
        let mut pages = BTreeMap::new();
        let mut targets = BTreeMap::<_, Vec<_>>::new();
        for (page, record) in &workspace.pages {
            if is_qmd(record) {
                let guide = GuideMetadata::from_document(&record.document);
                let numbers = page_labels(&record.document.document, &record.title, guide.as_ref());
                for key in numbers.keys() {
                    targets.entry(key.clone()).or_default().push(page.as_str());
                }
                if !numbers.is_empty() {
                    pages.insert(page.as_str(), numbers);
                }
            }
        }
        Self {
            workspace,
            pages,
            targets,
            pending: BTreeMap::new(),
        }
    }

    pub(super) fn allow_pending_panels(&mut self, sources: &'a crate::assembly::WorkspaceSources) {
        for (page, prepared) in sources.prepared_pages() {
            let Some(plan) = prepared
                .preparation()
                .filter(|plan| plan.execution_eligible)
            else {
                continue;
            };
            for cell in &plan.cells {
                let options = &cell.options;
                if options.execution.eval.value
                    && let Some(parent) = crate::documents::cross_references::panel_parent(options)
                {
                    let count = crate::documents::cross_references::panel_count(options);
                    self.pending
                        .entry(parent.to_owned())
                        .or_default()
                        .push((page, (count != 0).then_some(count)));
                }
            }
        }
    }

    pub(super) fn pending_panels(&self, key: &str) -> impl Iterator<Item = &'a str> + Clone {
        let pending = key.rsplit_once('-').and_then(|(parent, suffix)| {
            if suffix.starts_with(['0', '+']) {
                return None;
            }
            Some((self.pending.get(parent)?, suffix.parse::<usize>().ok()?))
        });
        pending.into_iter().flat_map(|(pages, index)| {
            pages.iter().filter_map(move |&(page, count)| {
                count.is_none_or(|limit| index <= limit).then_some(page)
            })
        })
    }

    pub(crate) fn resolve(&self, source: &DocumentIdentity, key: &str) -> Option<ReferenceTarget> {
        let DocumentIdentity::Page { page } = source else {
            return None;
        };
        let source = self.workspace.pages.get(page)?;
        if !is_qmd(source) {
            return None;
        }
        let pending = self.pending_panels(key);
        if self.number(page, key).is_some() || pending.clone().any(|id| id == page) {
            return Some(ReferenceTarget::Anchor {
                fragment: key.into(),
            });
        }
        let candidates = self
            .targets
            .get(key)
            .into_iter()
            .flatten()
            .copied()
            .chain(pending);
        let target = |page: &str| ReferenceTarget::Page {
            page: page.into(),
            fragment: Some(key.into()),
        };
        // A release can use labels from its own guides even when a newer
        // release of the package publishes the same labels.
        if let ContentOwner::Package { package } = &source.owner
            && self.workspace.package_releases.contains_key(package)
        {
            let mut same_release = candidates
                .clone()
                .filter(|&id| self.workspace.pages[id].owner == source.owner);
            if let Some(first) = same_release.next() {
                return same_release.next().is_none().then(|| target(first));
            }
        }
        let mut current = candidates.filter(|&id| match &self.workspace.pages[id].owner {
            ContentOwner::Project => true,
            ContentOwner::Package { package } => self
                .workspace
                .package_releases
                .get(package)
                .is_none_or(|release| release.latest),
        });
        let first = current.next()?;
        current.next().is_none().then(|| target(first))
    }

    fn number(&self, page: &str, key: &str) -> Option<&Label> {
        self.pages.get(page)?.get(key)
    }

    pub(crate) fn local(&self, source: &DocumentIdentity, key: &str) -> Option<&Label> {
        let DocumentIdentity::Page { page } = source else {
            return None;
        };
        self.number(page, key)
    }

    pub(crate) fn label(
        &self,
        source: &DocumentIdentity,
        target: &ReferenceTarget,
        number_only: bool,
    ) -> Option<String> {
        let number = match target {
            ReferenceTarget::Anchor { fragment } => self.local(source, fragment),
            ReferenceTarget::Page {
                page,
                fragment: Some(fragment),
            } => self.number(page, fragment),
            _ => None,
        }?;
        Some(if number_only {
            number.number.clone()
        } else {
            number.reference.clone()
        })
    }
}
