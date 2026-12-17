//! Resolve numbered targets without depending on rendered routes or checkout paths.

use std::collections::BTreeMap;

use crate::documents::AuthoredFormat;
use crate::documents::cross_references::{Number, numbers};
use crate::documents::guide::{GuideMetadata, sections};
use crate::ir::{ContentOwner, Document, DocumentFormat, Page, Workspace};

use super::{DocumentIdentity, ReferenceTarget};

pub(crate) struct CrossReferences<'a> {
    workspace: &'a Workspace,
    pages: BTreeMap<&'a str, BTreeMap<String, Label>>,
    targets: BTreeMap<String, Vec<&'a str>>,
}

#[derive(PartialEq, Eq)]
pub(crate) enum Label {
    Ordinal(Number),
    Section(String),
    Heading(String),
}

pub(crate) fn page_labels(
    document: &Document,
    title: &str,
    guide: Option<&GuideMetadata>,
) -> BTreeMap<String, Label> {
    let mut labels: BTreeMap<_, _> = numbers(&document.blocks)
        .into_iter()
        .map(|(key, number)| (key, Label::Ordinal(number)))
        .collect();
    for section in sections(document, title, guide) {
        if let Some(key) = section.identifier
            && let Some(label) = labels.get_mut(key)
        {
            *label = section
                .number
                .map_or_else(|| Label::Heading(section.title), Label::Section);
        }
    }
    labels
}

impl Label {
    pub(crate) fn label(&self, number_only: bool) -> String {
        match self {
            Self::Ordinal(number) => number.label(number_only),
            Self::Section(number) if !number_only => format!("Section {number}"),
            Self::Section(number) | Self::Heading(number) => number.clone(),
        }
    }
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
        }
    }

    pub(crate) fn resolve(&self, source: &DocumentIdentity, key: &str) -> Option<ReferenceTarget> {
        let DocumentIdentity::Page { page } = source else {
            return None;
        };
        let source = self.workspace.pages.get(page)?;
        if !is_qmd(source) {
            return None;
        }
        if self.number(page, key).is_some() {
            return Some(ReferenceTarget::Anchor {
                fragment: key.into(),
            });
        }
        let candidates = self.targets.get(key)?;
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
                .iter()
                .filter(|&&id| self.workspace.pages[id].owner == source.owner);
            if let Some(&first) = same_release.next() {
                return same_release.next().is_none().then(|| target(first));
            }
        }
        let mut current = candidates
            .iter()
            .filter(|&&id| match &self.workspace.pages[id].owner {
                ContentOwner::Project => true,
                ContentOwner::Package { package } => self
                    .workspace
                    .package_releases
                    .get(package)
                    .is_none_or(|release| release.latest),
            });
        let &first = current.next()?;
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
        Some(number.label(number_only))
    }
}
