//! Shared page navigation and package API trees.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use super::html::escape;
use crate::configuration::{ApiNavigation, SidebarItem};
use crate::ir::{ItemReference, Package};
use crate::site::Site;
use crate::validation::DocumentIdentity;

pub(super) fn theme_control(html: &mut String) {
    html.push_str("<div class=\"theme-control\"><span aria-hidden=\"true\">Dark mode</span><button type=\"button\" class=\"theme-toggle\" data-theme-toggle role=\"switch\" aria-label=\"Dark mode\" aria-checked=\"false\" title=\"Toggle dark mode\"><span class=\"theme-toggle-track\" aria-hidden=\"true\"><span class=\"theme-toggle-thumb\"><svg class=\"theme-toggle-sun\" width=\"14\" height=\"14\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\"><circle cx=\"12\" cy=\"12\" r=\"4\"></circle><path d=\"M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1.5 1.5m11 11L19 19M5 19l1.5-1.5m11-11L19 5\"></path></svg><svg class=\"theme-toggle-moon\" width=\"14\" height=\"14\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\"><path d=\"M20.9 13A9 9 0 0 1 11 3.1 9 9 0 1 0 20.9 13Z\"></path></svg></span></span></button></div>");
}

pub(super) struct RepositoryLink<'a> {
    pub(super) url: &'a str,
    label: &'a str,
    name: String,
    github: bool,
}

pub(super) fn repository_links<'a>(site: &Site<'a>) -> Vec<RepositoryLink<'a>> {
    let repositories: Vec<_> = match &site.presentation.header.repositories {
        Some(selected) => selected
            .iter()
            .filter_map(|id| site.workspace.repositories.get_key_value(id))
            .collect(),
        None => site.workspace.repositories.iter().collect(),
    };
    let mut seen = BTreeSet::new();
    repositories
        .into_iter()
        .filter_map(|(id, repository)| {
            let url = repository.canonical_url.as_deref()?;
            let parsed = url::Url::parse(url).ok()?;
            if !matches!(parsed.scheme(), "http" | "https")
                || !seen.insert(url.trim_end_matches('/'))
            {
                return None;
            }
            let label = site
                .presentation
                .footer
                .links
                .iter()
                .find(|link| link.url.trim_end_matches('/') == url.trim_end_matches('/'))
                .map_or(id.as_str(), |link| link.label.as_str());
            let github = parsed.host_str() == Some("github.com");
            let path = parsed.path().trim_matches('/');
            let name = if path.is_empty() {
                id.clone()
            } else if github {
                path.to_owned()
            } else {
                format!("{}/{path}", parsed.host_str().unwrap_or_default())
            };
            Some(RepositoryLink {
                url,
                label,
                name,
                github,
            })
        })
        .collect()
}

pub(super) fn repositories(html: &mut String, site: &Site<'_>) {
    let links = repository_links(site);
    if links.len() <= 1 {
        for link in &links {
            repository_link(html, link);
        }
        return;
    }
    html.push_str("<details class=\"repository-menu\"><summary>Repositories<svg aria-hidden=\"true\" width=\"12\" height=\"12\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\"><path d=\"m6 9 6 6 6-6\"></path></svg></summary><nav class=\"repository-menu-panel\" aria-label=\"Repositories\"><ul>");
    for link in &links {
        html.push_str("<li>");
        named_repository_link(html, link);
        html.push_str("</li>");
    }
    html.push_str("</ul></nav></details>");
}

pub(super) fn mobile_repositories(html: &mut String, site: &Site<'_>) {
    let links = repository_links(site);
    if links.len() <= 1 {
        for link in &links {
            repository_link(html, link);
        }
        return;
    }
    html.push_str("<nav class=\"mobile-repositories\" aria-label=\"Repositories\"><strong>Repositories</strong><ul>");
    for link in &links {
        html.push_str("<li>");
        named_repository_link(html, link);
        html.push_str("</li>");
    }
    html.push_str("</ul></nav>");
}

fn named_repository_link(html: &mut String, link: &RepositoryLink<'_>) {
    write!(html, "<a class=\"repository-link\" href=\"{}\">{}<svg aria-hidden=\"true\" width=\"14\" height=\"14\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\"><path d=\"M7 7h10v10M7 17 17 7\"></path></svg></a>", escape(link.url), escape(&link.name)).unwrap();
}

fn repository_link(html: &mut String, link: &RepositoryLink<'_>) {
    let url = link.url;
    let label = link.label;
    if link.github {
        write!(html, "<a class=\"repository-link\" href=\"{}\" aria-label=\"{}\" title=\"{}\"><svg aria-hidden=\"true\" width=\"24\" height=\"24\" viewBox=\"0 0 24 24\" fill=\"currentColor\"><path d=\"M12 .5C5.37.5 0 5.87 0 12.5c0 5.3 3.438 9.8 8.205 11.385.6.113.82-.258.82-.577 0-.285-.01-1.04-.015-2.04-3.338.724-4.043-1.61-4.043-1.61-.546-1.387-1.333-1.756-1.333-1.756-1.09-.745.083-.73.083-.73 1.205.085 1.838 1.237 1.838 1.237 1.07 1.835 2.809 1.305 3.493.998.108-.776.418-1.305.762-1.605-2.665-.3-5.467-1.333-5.467-5.93 0-1.31.468-2.38 1.235-3.22-.124-.303-.535-1.523.117-3.176 0 0 1.008-.322 3.3 1.23a11.51 11.51 0 0 1 3.005-.404c1.02.005 2.045.138 3.005.404 2.29-1.552 3.297-1.23 3.297-1.23.654 1.653.243 2.873.12 3.176.77.84 1.233 1.91 1.233 3.22 0 4.61-2.807 5.625-5.48 5.922.43.372.823 1.102.823 2.222 0 1.606-.015 2.9-.015 3.293 0 .322.216.694.825.576C20.565 22.295 24 17.797 24 12.5c0-6.63-5.373-12-12-12z\"></path></svg></a>", escape(url), escape(label), escape(label)).unwrap();
    } else {
        write!(html, "<a class=\"repository-link\" href=\"{}\">{}<svg aria-hidden=\"true\" width=\"14\" height=\"14\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\"><path d=\"M7 7h10v10M7 17 17 7\"></path></svg></a>", escape(url), escape(label)).unwrap();
    }
}

pub(super) fn sections(html: &mut String, site: &Site<'_>, route: &str, class: &str) {
    write!(
        html,
        "<nav class=\"global-nav {class}\" aria-label=\"Sections\"><ul>"
    )
    .unwrap();
    let page = site.pages.get(route);
    let owner = page.and_then(|page| page.owner.as_deref());
    let guide = if site.presentation.primary_package.is_none() || site.presentation.home.is_some() {
        Some(site.guide_route())
    } else {
        site.pages.iter().find_map(|(path, page)| {
            (path != "index.html"
                && page.visible
                && page.owner.is_none()
                && page.document.is_some()
                && page.concept.is_none()
                && site.project_section(path).is_none())
            .then_some(path.as_str())
        })
    };
    if let Some(guide) = guide {
        section_link(
            html,
            site,
            route,
            guide,
            "Guide",
            page.is_some()
                && owner.is_none()
                && site.project_section(route).is_none()
                && site.home(route).is_none(),
        );
    }
    for section in &site.presentation.sections {
        section_link(
            html,
            site,
            route,
            section.path.as_str(),
            &section.label,
            page.is_some() && site.project_section(route) == Some(section),
        );
    }
    let mut packages: Vec<_> = site
        .workspace
        .packages
        .iter()
        .filter(|(id, _)| site.current_package(id))
        .filter(|(_, package)| match site.presentation.primary_package {
            Some(_) => package.visibility == crate::configuration::PackageVisibility::Public,
            None => package.visibility != crate::configuration::PackageVisibility::Hidden,
        })
        .collect();
    packages.sort_by_key(|(id, package)| {
        let language = match package.ecosystem.as_str() {
            "python" => 0,
            "r" => 1,
            "julia" => 2,
            "rust" => 3,
            "cpp" => 4,
            _ => 5,
        };
        (language, &package.name, *id)
    });
    if let [(id, _)] = packages.as_slice()
        && site.presentation.primary_package.as_ref() == Some(id)
    {
        for (label, suffix) in [("Reference", "reference"), ("Articles", "vignettes")] {
            let path = format!("{}/{suffix}/index.html", site.package_root(id));
            if site.pages.contains_key(&path)
                && (suffix != "vignettes" || !site.articles_for(id).is_empty())
            {
                section_link(
                    html,
                    site,
                    route,
                    &path,
                    label,
                    route.starts_with(path.trim_end_matches("index.html")),
                );
            }
        }
        html.push_str("</ul></nav>");
        return;
    }
    let grouped = site.presentation.header.api == ApiNavigation::Dropdown && packages.len() > 1;
    if grouped {
        if class == "desktop-sections" {
            // Keep the popup outside the list that scrolls when project tabs overflow.
            html.push_str("</ul><details class=\"api-menu\"><summary>API<svg aria-hidden=\"true\" width=\"12\" height=\"12\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\"><path d=\"m6 9 6 6 6-6\"></path></svg></summary><ul class=\"api-menu-panel\">");
        } else {
            html.push_str("<li class=\"mobile-api\"><strong>API</strong><ul>");
        }
    }
    for (id, package) in packages {
        section_link(
            html,
            site,
            route,
            &site.package_overview(id),
            package_label(site, package),
            owner.is_some_and(|owner| {
                site.workspace.logical_package(owner) == site.workspace.logical_package(id)
            }),
        );
    }
    if grouped {
        html.push_str(if class == "desktop-sections" {
            "</ul></details></nav>"
        } else {
            "</ul></li></ul></nav>"
        });
        return;
    }
    html.push_str("</ul></nav>");
}

pub(super) fn release_switcher(html: &mut String, site: &Site<'_>, route: &str, owner: &str) {
    let Some(release) = site.workspace.package_releases.get(owner) else {
        return;
    };
    write!(html, "<details class=\"package-releases\"><summary>Version {}</summary><nav aria-label=\"Package versions\"><ul>", escape(&release.version)).unwrap();
    for (version, path, active) in site.release_choices(route, owner) {
        let current = if active { " aria-current=\"page\"" } else { "" };
        write!(
            html,
            "<li><a href=\"{}\"{current}>{}</a></li>",
            escape(&site.url(route, &path)),
            escape(version)
        )
        .unwrap();
    }
    html.push_str("</ul></nav></details>");
}

fn section_link(
    html: &mut String,
    site: &Site<'_>,
    route: &str,
    destination: &str,
    label: &str,
    active: bool,
) {
    // The current section stays selected even when its landing page is not open.
    let current = if active { " aria-current=\"true\"" } else { "" };
    write!(
        html,
        "<li><a href=\"{}\"{current}>{}</a></li>",
        escape(&site.url(route, destination)),
        escape(label)
    )
    .unwrap();
}

fn package_label<'a>(site: &Site<'_>, package: &'a Package) -> &'a str {
    let unique_ecosystem = site
        .workspace
        .packages
        .iter()
        .filter(|(id, other)| {
            site.current_package(id)
                && other.visibility != crate::configuration::PackageVisibility::Hidden
                && other.ecosystem == package.ecosystem
        })
        .count()
        == 1;
    if unique_ecosystem {
        match package.ecosystem.as_str() {
            "python" => "Python",
            "r" => "R",
            "julia" => "Julia",
            "javascript" => "JavaScript",
            "rust" => "Rust",
            "cpp" => "C++",
            _ => &package.name,
        }
    } else {
        &package.name
    }
}

/// Follow the same traversal that emits the sidebar, including collapsed groups.
/// Only the current path and its immediate neighbors are needed for this page.
#[derive(Default)]
pub(super) struct GuideNavigation {
    parents: Vec<(String, Option<String>)>,
    breadcrumbs: String,
    previous: Option<(String, String)>,
    next: Option<(String, String)>,
    current: bool,
    paginate: bool,
    show_path: bool,
}

impl GuideNavigation {
    fn new(site: &Site<'_>, route: &str) -> Self {
        let page = &site.pages[route];
        let guide = page.guide.as_ref();
        let authored = page
            .resolved
            .is_some_and(|doc| doc.collection_path.is_some())
            && site.home(route).is_none();
        Self {
            show_path: authored
                && guide
                    .and_then(|g| g.bread_crumbs)
                    .or(site.presentation.bread_crumbs)
                    .unwrap_or(true),
            paginate: authored
                && guide
                    .and_then(|g| g.page_navigation)
                    .or(site.presentation.page_navigation)
                    .unwrap_or(false),
            ..Self::default()
        }
    }

    fn visit(&mut self, site: &Site<'_>, route: &str, destination: &str, label: &str) {
        if destination == route {
            if !self.current && self.show_path && !self.parents.is_empty() {
                let html = &mut self.breadcrumbs;
                html.push_str(r#"<nav class="breadcrumbs" aria-label="Breadcrumb"><ol>"#);
                for (title, link) in &self.parents {
                    html.push_str("<li>");
                    if let Some(link) = link.as_deref().filter(|link| *link != route) {
                        write!(
                            html,
                            r#"<a href="{}">{}</a>"#,
                            escape(&site.url(route, link)),
                            escape(title)
                        )
                        .unwrap();
                    } else {
                        html.push_str(&escape(title));
                    }
                    html.push_str("</li>");
                }
                write!(
                    html,
                    r#"<li aria-current="page">{}</li></ol></nav>"#,
                    escape(label)
                )
                .unwrap();
            }
            self.current = true;
        } else if self.paginate
            && self.next.is_none()
            && site.pages.get(destination).is_some_and(|page| {
                page.resolved
                    .is_some_and(|doc| doc.collection_path.is_some())
            })
            && site.home(destination).is_none()
            && site.sidebar_for_route(destination).map(|(key, _)| key)
                == site.sidebar_for_route(route).map(|(key, _)| key)
        {
            let neighbor = if self.current {
                &mut self.next
            } else {
                &mut self.previous
            };
            *neighbor = Some((destination.to_owned(), label.to_owned()));
        }
    }

    pub(super) fn breadcrumbs(&self) -> &str {
        &self.breadcrumbs
    }

    pub(super) fn adjacent(&self, html: &mut String, site: &Site<'_>, route: &str) {
        if !self.current || (self.previous.is_none() && self.next.is_none()) {
            return;
        }
        html.push_str(r#"<nav class="guide-pages" aria-label="Page navigation">"#);
        for (link, rel, direction, arrow) in [
            (&self.previous, "prev", "Previous", "←"),
            (&self.next, "next", "Next", "→"),
        ] {
            if let Some((destination, title)) = link {
                write!(html, r#"<a rel="{rel}" href="{}"><span><span aria-hidden="true">{arrow}</span>{direction}</span>{}</a>"#, escape(&site.url(route, destination)), escape(title)).unwrap();
            }
        }
        html.push_str("</nav>");
    }
}

pub(super) fn contextual(html: &mut String, site: &Site<'_>, route: &str) -> GuideNavigation {
    let mut guide = GuideNavigation::new(site, route);
    if let Some((_, items)) = site.sidebar_for_route(route) {
        sidebar_items(html, site, route, items, "", &mut guide);
        if let Some(owner) = site.pages[route].owner.as_deref()
            && !sidebar_includes_api(items, owner)
        {
            package_api_pages(html, site, route, owner);
        }
        return guide;
    }
    if let Some(owner) = site.pages[route].owner.as_deref() {
        package_pages(html, site, route, owner, &mut guide);
    } else if let Some(section) = site.project_section(route) {
        document_groups(
            html,
            site,
            route,
            None,
            &section.label,
            section.prefix(),
            &mut guide,
        );
    } else {
        document_groups(html, site, route, None, "Guide", "", &mut guide);
        let concepts = site
            .pages
            .iter()
            .filter(|(_, page)| {
                page.visible
                    && page
                        .concept
                        .is_some_and(|concept| concept.documentation.is_some())
            })
            .map(|(destination, page)| (destination.clone(), page.title.clone()))
            .collect::<Vec<_>>();
        group(html, site, route, "Shared concepts", &concepts);
    }
    guide
}

fn sidebar_items(
    html: &mut String,
    site: &Site<'_>,
    route: &str,
    items: &[SidebarItem],
    parent: &str,
    guide: &mut GuideNavigation,
) {
    let top = parent.is_empty();
    for (index, item) in items.iter().enumerate() {
        let label = item.text.as_deref().unwrap_or_else(|| {
            let link = item.link.as_ref().expect("validated sidebar link");
            &site.pages[link.as_str()].title
        });
        if let Some(link) = &item.link {
            guide.visit(site, route, link.as_str(), label);
        }
        let title = label;
        let label = escape(label);
        let key = format!("{parent}{index}");
        if top {
            write!(
                html,
                "<section class=\"nav-group sidebar-group\" role=\"group\" aria-label=\"{label}\">"
            )
            .unwrap();
        } else {
            html.push_str("<li>");
        }
        if item.items.is_empty() && item.api_package.is_none() {
            if top {
                html.push_str("<ul><li>");
            }
            sidebar_label(html, site, route, item, &label);
            if top {
                html.push_str("</li></ul>");
            }
        } else {
            if let Some(collapsed) = item.collapsed {
                let open = !collapsed || sidebar_contains(site, item, route);
                write!(
                    html,
                    "<details class=\"sidebar-disclosure\" data-sidebar-key=\"{key}\"{}><summary>",
                    if open { " open" } else { "" }
                )
                .unwrap();
            }
            let heading = if top { "h2" } else { "span" };
            write!(html, "<{heading} class=\"sidebar-heading\">").unwrap();
            sidebar_label(html, site, route, item, &label);
            write!(html, "</{heading}>").unwrap();
            if item.collapsed.is_some() {
                html.push_str("</summary>");
            }
            write!(
                html,
                "<ul class=\"{}\">",
                if top {
                    "sidebar-links"
                } else {
                    "sidebar-items"
                }
            )
            .unwrap();
            if let Some(id) = &item.api_package {
                link(
                    html,
                    site,
                    route,
                    &site.package_overview(id),
                    &site.workspace.packages[id].name,
                );
                package_api_items(html, site, route, id);
            } else {
                guide.parents.push((
                    title.to_owned(),
                    item.link.as_ref().map(|l| l.as_str().to_owned()),
                ));
                sidebar_items(html, site, route, &item.items, &format!("{key}."), guide);
                guide.parents.pop();
            }
            html.push_str("</ul>");
            if item.collapsed.is_some() {
                html.push_str("</details>");
            }
        }
        html.push_str(if top { "</section>" } else { "</li>" });
    }
}

fn sidebar_includes_api(items: &[SidebarItem], id: &str) -> bool {
    items.iter().any(|item| {
        item.api_package.as_deref() == Some(id) || sidebar_includes_api(&item.items, id)
    })
}

fn sidebar_contains(site: &Site<'_>, item: &SidebarItem, route: &str) -> bool {
    item.link
        .as_ref()
        .is_some_and(|link| link.as_str() == route)
        || item.api_package.as_deref().is_some_and(|id| {
            let page = &site.pages[route];
            page.owner.as_deref() == Some(id)
                && (page.item.is_some()
                    || route == site.package_overview(id)
                    || r_reference_overview(site, id).is_some_and(|overview| overview == route))
        })
        || item
            .items
            .iter()
            .any(|child| sidebar_contains(site, child, route))
}

fn sidebar_label(html: &mut String, site: &Site<'_>, route: &str, item: &SidebarItem, label: &str) {
    if let Some(link) = &item.link {
        let active = if link.as_str() == route {
            " aria-current=\"page\""
        } else {
            ""
        };
        write!(
            html,
            "<a href=\"{}\"{active}>{label}</a>",
            escape(&site.url(route, link.as_str()))
        )
        .unwrap();
    } else {
        html.push_str(label);
    }
}

fn document_groups(
    html: &mut String,
    site: &Site<'_>,
    route: &str,
    owner: Option<&str>,
    label: &str,
    base: &str,
    guide: &mut GuideNavigation,
) {
    let overview = if let Some(id) = owner {
        site.package_overview(id)
    } else {
        site.project_section(route).map_or_else(
            || site.guide_route().to_owned(),
            |section| section.path.as_str().to_owned(),
        )
    };
    let mut root = Vec::new();
    if site.pages.get(&overview).is_none_or(|page| page.navigation) {
        let title = owner.map_or_else(
            || "Overview".to_owned(),
            |id| site.workspace.packages[id].name.clone(),
        );
        root.push((overview.clone(), title));
    }
    let mut indexes = BTreeMap::new();
    let mut groups: BTreeMap<&str, Vec<(String, String)>> = BTreeMap::new();
    for (destination, page) in &site.pages {
        if destination == &overview
            || site.home(destination).is_some()
            || !page.visible
            || !page.navigation
            || page.owner.as_deref() != owner
            || page.item.is_some()
            || page.document.is_none()
            || page.concept.is_some()
            || (owner.is_none() && site.project_section(destination) != site.project_section(route))
        {
            continue;
        }
        let Some(path) = destination.strip_prefix(base) else {
            continue;
        };
        let path = if owner.is_none() && base.is_empty() && site.presentation.home.is_some() {
            site.guide_route()
                .rsplit_once('/')
                .and_then(|(directory, _)| path.strip_prefix(&format!("{directory}/")))
                .unwrap_or(path)
        } else {
            path
        };
        if let Some((directory, rest)) = path.split_once('/') {
            if rest == "index.html" {
                indexes.insert(directory, destination.as_str());
            }
            groups
                .entry(directory)
                .or_default()
                .push((destination.clone(), page.title.clone()));
        } else {
            root.push((destination.clone(), page.title.clone()));
        }
    }
    for (path, _) in &root {
        if let Some(page) = site.pages.get(path) {
            guide.visit(site, route, path, &page.title);
        }
    }
    group(html, site, route, label, &root);
    for (directory, mut pages) in groups {
        let overview = indexes.get(directory).copied();
        let label = overview
            .filter(|path| !site.generated_articles_index(path))
            .map(|path| &site.pages[path])
            .map(|page| page.title.clone())
            .unwrap_or_else(|| {
                let name = directory.replace(['-', '_'], " ");
                let mut chars = name.chars();
                chars
                    .next()
                    .map(|first| first.to_uppercase().collect::<String>() + chars.as_str())
                    .unwrap_or_default()
            });
        // A stable sort keeps the remaining pages in route order.
        pages.sort_by_key(|(path, _)| Some(path.as_str()) != overview);
        guide
            .parents
            .push((label.clone(), overview.map(str::to_owned)));
        for (path, title) in &mut pages {
            if Some(path.as_str()) == overview {
                *title = "Overview".into();
            }
            guide.visit(
                site,
                route,
                path,
                if path == route {
                    title
                } else {
                    &site.pages[path].title
                },
            );
        }
        guide.parents.pop();
        group(html, site, route, &label, &pages);
    }
}

pub(super) fn group(
    html: &mut String,
    site: &Site<'_>,
    route: &str,
    label: &str,
    links: &[(String, String)],
) {
    if links.is_empty() {
        return;
    }
    write!(
        html,
        "<section class=\"nav-group\" role=\"group\" aria-label=\"{}\"><h2>{}</h2><ul>",
        escape(label),
        escape(label)
    )
    .unwrap();
    for (destination, title) in links {
        link(html, site, route, destination, title);
    }
    html.push_str("</ul></section>");
}

fn package_pages(
    html: &mut String,
    site: &Site<'_>,
    route: &str,
    id: &str,
    guide: &mut GuideNavigation,
) {
    let package = &site.workspace.packages[id];
    if package.visibility == crate::configuration::PackageVisibility::Hidden {
        return;
    }
    document_groups(
        html,
        site,
        route,
        Some(id),
        "Overview",
        &format!("{}/", site.package_root(id)),
        guide,
    );
    package_api_pages(html, site, route, id);
}

fn package_api_pages(html: &mut String, site: &Site<'_>, route: &str, id: &str) {
    if !site.has_package_api(id) {
        return;
    }
    html.push_str("<section class=\"nav-group\" role=\"group\" aria-label=\"API reference\"><h2>API reference</h2><ul>");
    package_api_items(html, site, route, id);
    html.push_str("</ul></section>");
}

fn r_reference_overview(site: &Site<'_>, id: &str) -> Option<String> {
    (site.workspace.packages[id].ecosystem == "r")
        .then(|| format!("{}/reference/index.html", site.package_root(id)))
}

fn package_api_items(html: &mut String, site: &Site<'_>, route: &str, id: &str) {
    if let Some(overview) = r_reference_overview(site, id) {
        link(html, site, route, &overview, "Reference overview");
    }
    let package = &site.workspace.packages[id];
    let children: BTreeSet<_> = package
        .items
        .values()
        .flat_map(|item| &item.children)
        .collect();
    let mut visited = BTreeSet::new();
    for item_id in package.items.keys().filter(|item| !children.contains(item)) {
        html.push_str(&item_tree(site, route, id, package, item_id, &mut visited).0);
    }
    // Shared aliases and disconnected items still need one reachable entry.
    for item_id in package.items.keys() {
        html.push_str(&item_tree(site, route, id, package, item_id, &mut visited).0);
    }
}

fn item_tree(
    site: &Site<'_>,
    route: &str,
    package_id: &str,
    package: &Package,
    item_id: &str,
    visited: &mut BTreeSet<String>,
) -> (String, bool) {
    if !visited.insert(item_id.to_owned()) {
        return (String::new(), false);
    }
    let item = &package.items[item_id];
    let reference = ItemReference {
        package: package_id.into(),
        item: item_id.into(),
    };
    if site.overload_anchors.contains_key(&reference) {
        return (String::new(), false);
    }
    let destination = &site.routes[&DocumentIdentity::Item { item: reference }];
    if !site.pages[destination].visible {
        return (String::new(), false);
    }
    let title = if package.ecosystem == "julia" && item.kind == crate::ir::ItemKind::Method {
        item.signatures
            .first()
            .map(|signature| {
                super::signatures::signature(&item.name, &signature.signature, "julia")
            })
            .unwrap_or_else(|| item.name.clone())
    } else if package.ecosystem == "python" {
        site.pages[destination]
            .title
            .rsplit('.')
            .next()
            .unwrap()
            .to_owned()
    } else {
        item.name.clone()
    };
    let mut active = destination == route;
    let mut children = String::new();
    let expand = match package.ecosystem.as_str() {
        "rust" => item.kind == crate::ir::ItemKind::Module,
        "cpp" => item.kind == crate::ir::ItemKind::Namespace,
        "python" => item.kind != crate::ir::ItemKind::Class,
        _ => true,
    };
    if expand {
        for child in &item.children {
            let (html, child_active) = item_tree(site, route, package_id, package, child, visited);
            children.push_str(&html);
            active |= child_active;
        }
    }
    let mut html = String::new();
    if children.is_empty() {
        link_label(
            &mut html,
            site,
            route,
            destination,
            &format!("<code>{}</code>", escape(&title)),
        );
    } else {
        let open = if active { " open" } else { "" };
        write!(
            html,
            "<li><details class=\"item-disclosure\"{open}><summary><code>{}</code></summary><ul>",
            escape(&title)
        )
        .unwrap();
        link(&mut html, site, route, destination, "Overview");
        html.push_str(&children);
        html.push_str("</ul></details></li>");
    }
    (html, active)
}

fn link(html: &mut String, site: &Site<'_>, route: &str, destination: &str, title: &str) {
    link_label(html, site, route, destination, &escape(title));
}

fn link_label(html: &mut String, site: &Site<'_>, route: &str, destination: &str, label: &str) {
    let active = if destination == route {
        " aria-current=\"page\""
    } else {
        ""
    };
    write!(
        html,
        "<li><a href=\"{}\"{active}>{}</a></li>",
        escape(&site.url(route, destination)),
        label
    )
    .unwrap();
}
