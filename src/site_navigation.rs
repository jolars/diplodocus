//! Resolve explicit navigation to the final generated routes.

use crate::configuration::{SidebarConfiguration, SidebarItem};
use crate::diagnostics::DiagnosticPath;
use crate::documents::document_title;

use super::{Site, SiteError};

impl Site<'_> {
    pub(crate) fn sidebar_for_route(&self, route: &str) -> Option<(&str, &[SidebarItem])> {
        match self.sidebar.as_ref()? {
            SidebarConfiguration::Single(items) => (self.pages[route].owner.is_none()
                && self.project_section(route).is_none())
            .then_some(("/", items.as_slice())),
            SidebarConfiguration::Multiple(sidebars) => sidebars
                .iter()
                .filter(|(prefix, _)| route.starts_with(prefix.trim_start_matches('/')))
                .max_by_key(|(prefix, _)| prefix.len())
                .map(|(prefix, items)| (prefix.as_str(), items.as_slice())),
        }
    }

    pub(crate) fn has_package_api(&self, id: &str) -> bool {
        self.pages
            .values()
            .any(|page| page.owner.as_deref() == Some(id) && page.item.is_some() && page.visible)
    }

    pub(super) fn resolve_sidebar(&self) -> Result<Option<SidebarConfiguration>, SiteError> {
        let Some(mut sidebar) = self.presentation.sidebar.clone() else {
            return Ok(None);
        };
        match &mut sidebar {
            SidebarConfiguration::Single(items) => {
                self.resolve_sidebar_items(items, "presentation.sidebar", 1)?;
            }
            SidebarConfiguration::Multiple(sidebars) => {
                for (prefix, items) in sidebars {
                    if prefix != "/"
                        && (!prefix.starts_with('/')
                            || !prefix.ends_with('/')
                            || DiagnosticPath::try_from(&prefix[1..prefix.len() - 1]).is_err())
                    {
                        return Err(SiteError::Presentation(format!(
                            "sidebar prefixes must be site-root directories such as /guide/: {prefix}"
                        )));
                    }
                    self.resolve_sidebar_items(
                        items,
                        &format!("presentation.sidebar[{prefix}]"),
                        1,
                    )?;
                }
            }
        }
        Ok(Some(sidebar))
    }

    fn resolve_sidebar_items(
        &self,
        items: &mut [SidebarItem],
        field: &str,
        depth: usize,
    ) -> Result<(), SiteError> {
        if depth > 6 && !items.is_empty() {
            return Err(SiteError::Presentation(format!(
                "sidebar items may nest at most six levels: {field}"
            )));
        }
        for (index, item) in items.iter_mut().enumerate() {
            let field = format!("{field}[{index}]");
            if let Some(id) = &item.api_package {
                if !item.items.is_empty() {
                    return Err(SiteError::Presentation(format!(
                        "sidebar items cannot combine api-package with items: {field}"
                    )));
                }
                if !self.has_package_api(id) {
                    return Err(SiteError::Presentation(format!(
                        "sidebar api-package must name a package with visible API pages: {field}.api-package: {id}"
                    )));
                }
                item.collapsed.get_or_insert(true);
                if item.text.is_none() && item.link.is_none() {
                    item.text = Some("API reference".into());
                }
            }
            if item
                .text
                .as_deref()
                .is_some_and(|text| text.trim().is_empty())
                || (item.api_package.is_none()
                    && item.items.is_empty()
                    && (item.link.is_none() || item.collapsed.is_some()))
            {
                return Err(SiteError::Presentation(format!(
                    "sidebar items need text and a link or children; collapsed requires children: {field}"
                )));
            }
            if let Some(link) = &mut item.link {
                let destination = self.sidebar_destination(link, &field)?;
                let Some((route, page)) = destination
                    .and_then(|route| self.pages.get_key_value(route))
                    .filter(|(_, page)| page.visible)
                else {
                    return Err(SiteError::Presentation(format!(
                        "sidebar link must name a visible generated page or its source file: {field}.link: {}",
                        link.as_str()
                    )));
                };
                if item.text.is_none()
                    && (page.title.trim().is_empty()
                        || (page
                            .resolved
                            .is_some_and(|document| document.collection_path.is_some())
                            && page
                                .document
                                .and_then(|document| document_title(&document.document))
                                .is_none_or(|title| title.trim().is_empty())))
                {
                    return Err(SiteError::Presentation(format!(
                        "sidebar items need text when the linked page has no title: {field}"
                    )));
                }
                *link =
                    DiagnosticPath::try_from(route.as_str()).map_err(|_| SiteError::Evidence)?;
            } else if item.text.is_none() {
                return Err(SiteError::Presentation(format!(
                    "sidebar groups without a link need text: {field}"
                )));
            }
            self.resolve_sidebar_items(&mut item.items, &format!("{field}.items"), depth + 1)?;
        }
        Ok(())
    }

    fn sidebar_destination<'a>(
        &'a self,
        link: &'a DiagnosticPath,
        field: &str,
    ) -> Result<Option<&'a str>, SiteError> {
        let path = link.as_str();
        if !matches!(path.rsplit_once('.'), Some((_, "md" | "qmd"))) {
            return Ok(Some(path));
        }

        let mut routes = self.pages.iter().filter(|(route, page)| {
            !self.release_aliases.contains_key(*route)
                && page
                    .owner
                    .as_deref()
                    .is_none_or(|id| self.current_package(id))
                && page.visible
                && page.item.is_none()
                && page.concept.is_none()
                && page
                    .document
                    .and_then(|document| document.source_location.as_ref())
                    .is_some_and(|source| source.path == *link)
        });
        let route = routes.next().map(|(route, _)| route.as_str());
        if routes.next().is_some() {
            return Err(SiteError::Presentation(format!(
                "sidebar source path matches multiple pages: {field}.link: {path}; use a generated HTML route"
            )));
        }
        Ok(route)
    }
}
