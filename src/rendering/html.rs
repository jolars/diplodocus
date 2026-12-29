use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use super::images::ImageRole;
use super::{
    NOT_FOUND_PATH, RenderedFile, RenderedSite, present_cell, present_prepared_cell,
    render_preformatted_text,
};
use crate::configuration::ConceptKind;
use crate::documents::PageLayout;
use crate::execution::ValidatedRepresentationRef;
use crate::execution::output_safety::{HtmlAttribute, HtmlNode};
use crate::ir::*;
use crate::reporting::Reporting;
use crate::site::{PageModel, Site, SiteError};
use crate::validation::{DocumentIdentity, ReferenceKind};

const FRAGMENT: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

/// Render one complete site from its prepared model, with no source or database I/O.
pub fn render_site(site: &Site<'_>) -> Result<RenderedSite, SiteError> {
    render_reported(site, true, &Reporting::default())
}

/// Render document bodies, assets, and a JSON index for an existing website.
///
/// `documents.json` is a versioned [`super::FragmentIndex`] describing HTML and
/// Markdown artifacts, public names, semantic identities, and heading anchors.
/// Apply [`crate::site::UrlMap`] to the site to mount links on another website.
pub fn render_fragments(site: &Site<'_>) -> Result<RenderedSite, SiteError> {
    render_reported(site, false, &Reporting::default())
}

fn render_public_links(html: &mut String, site: &Site<'_>, route: &str) {
    if let Some(title) = &site.presentation.apple_mobile_web_app_title {
        write!(
            html,
            "<meta name=\"apple-mobile-web-app-title\" content=\"{}\">",
            escape(title)
        )
        .unwrap();
    }
    for icon in &site.presentation.icons {
        write!(
            html,
            "<link rel=\"{}\" href=\"{}\"",
            icon.rel.as_str(),
            escape(&site.url(route, icon.path.as_str()))
        )
        .unwrap();
        if let Some(media) = &icon.media_type {
            write!(html, " type=\"{}\"", escape(media)).unwrap();
        }
        if let Some(sizes) = &icon.sizes {
            write!(html, " sizes=\"{}\"", escape(sizes)).unwrap();
        }
        html.push('>');
    }
}

fn site_scripts<'a>(site: &Site<'a>) -> &'a [crate::diagnostics::DiagnosticPath] {
    if site.site_scripts_enabled {
        &site.presentation.scripts
    } else {
        &[]
    }
}

fn ask_ai_endpoint<'a>(site: &Site<'a>) -> Option<&'a str> {
    site.presentation
        .ask_ai
        .as_ref()
        .filter(|_| site.site_scripts_enabled)
        .map(|chat| chat.endpoint.as_str())
}

fn render_site_resources(html: &mut String, site: &Site<'_>, route: &str) {
    if ask_ai_endpoint(site).is_some() {
        write!(
            html,
            "<script type=\"module\" src=\"{}\"></script>",
            escape(&site.url(route, "assets/ask-ai.js"))
        )
        .unwrap();
    }
    for path in &site.presentation.stylesheets {
        write!(
            html,
            "<link rel=\"stylesheet\" data-diplodocus-site-stylesheet href=\"{}\">",
            escape(&site.url(route, path.as_str()))
        )
        .unwrap();
    }
    for path in site_scripts(site) {
        let kind = if path.as_str().ends_with(".mjs") {
            "type=\"module\""
        } else {
            "defer"
        };
        write!(
            html,
            "<script {kind} src=\"{}\"></script>",
            escape(&site.url(route, path.as_str()))
        )
        .unwrap();
    }
    if site.site_scripts_enabled
        && !site.preview
        && let Some(umami) = &site.presentation.analytics.umami
    {
        write!(
            html,
            "<script defer src=\"{}\" data-website-id=\"{}\"></script>",
            escape(&umami.script_url),
            escape(&umami.website_id)
        )
        .unwrap();
    }
}

fn brand(
    html: &mut String,
    site: &Site<'_>,
    route: &str,
    images: &super::images::Images<'_>,
) -> Result<(), SiteError> {
    write!(
        html,
        "<a class=\"brand\" href=\"{}\">",
        escape(&site.url(route, "index.html")),
    )
    .unwrap();
    let (logo, dark) = if let Some(logo) = site.header_logo {
        (Some(logo), site.header_logo_dark)
    } else {
        (site.logo, site.logo_dark)
    };
    for (image, theme) in super::images::logo_variants(logo, dark) {
        write!(
            html,
            "<img class=\"brand-logo\"{theme} src=\"{}\" alt=\"\"{}{}>",
            escape(&site.url(route, &site.asset_route(&image.fingerprint.value)?)),
            image_dimensions(site, &image.fingerprint.value)?,
            images.attributes(site, route, &image.fingerprint.value, ImageRole::Logo, true)?
        )
        .unwrap();
    }
    write!(html, "<span>{}</span></a>", escape(site.title())).unwrap();
    Ok(())
}

fn render_header(
    html: &mut String,
    site: &Site<'_>,
    route: &str,
    images: &super::images::Images<'_>,
) -> Result<(), SiteError> {
    html.push_str("<header>");
    brand(html, site, route, images)?;
    super::navigation::sections(html, site, route, "desktop-sections");
    html.push_str("<div class=\"header-actions\">");
    html.push_str(SEARCH_TRIGGER);
    if ask_ai_endpoint(site).is_some() {
        html.push_str(ASK_AI_TRIGGER);
    }
    super::navigation::theme_control(html);
    super::navigation::repositories(html, site);
    html.push_str("<details class=\"mobile-menu\"><summary aria-label=\"Navigation menu\"><svg aria-hidden=\"true\" width=\"24\" height=\"24\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\"><path d=\"M4 6h16M4 12h16M4 18h16\"></path></svg></summary><div class=\"mobile-menu-panel\">");
    super::navigation::sections(html, site, route, "mobile-sections");
    super::navigation::theme_control(html);
    super::navigation::mobile_repositories(html, site);
    html.push_str("</div></details></div>");
    html.push_str("</header>");
    Ok(())
}

fn render_header_dialogs(html: &mut String, site: &Site<'_>) {
    html.push_str(SEARCH_DIALOG);
    if let Some(endpoint) = ask_ai_endpoint(site) {
        write!(
            html,
            "<dialog class=\"ask-ai-dialog\" aria-label=\"Ask AI\" data-endpoint=\"{}\">{ASK_AI_DIALOG}</dialog>",
            escape(endpoint)
        )
        .unwrap();
    }
}

fn image_dimensions(site: &Site<'_>, digest: &str) -> Result<String, SiteError> {
    let asset = site.assets.get(digest).ok_or(SiteError::Evidence)?;
    if !matches!(asset.media_type.as_str(), "image/png" | "image/jpeg") {
        return Ok(String::new());
    }
    let (width, height) = image::ImageReader::new(std::io::Cursor::new(&asset.bytes))
        .with_guessed_format()
        .map_err(|_| SiteError::Evidence)?
        .into_dimensions()
        .map_err(|_| SiteError::Evidence)?;
    Ok(format!(" width=\"{width}\" height=\"{height}\""))
}

const COMPONENT_BOOTSTRAP: &str = r#"
if ('IntersectionObserver' in window) {
  const root = document.documentElement;
  root.dataset.diplodocusComponents = 'pending';
  document.addEventListener('DOMContentLoaded', () => {
    if (root.dataset.diplodocusComponents === 'pending') {
      delete root.dataset.diplodocusComponents;
    }
  }, { once: true });
}
"#;

fn navigation_shell_fingerprint(
    site: &Site<'_>,
    images: &super::images::Images<'_>,
    tab_icon_style: &str,
) -> Result<String, SiteError> {
    // Render from one route so page selection and relative URLs cannot split a shell.
    let mut shell = String::new();
    super::navigation::sections(&mut shell, site, "index.html", "desktop-sections");
    super::navigation::sections(&mut shell, site, "index.html", "mobile-sections");
    super::navigation::repositories(&mut shell, site);
    super::navigation::theme_control(&mut shell);
    brand(&mut shell, site, "index.html", images)?;
    render_public_links(&mut shell, site, "index.html");
    render_site_resources(&mut shell, site, "index.html");
    for path in site
        .presentation
        .stylesheets
        .iter()
        .chain(site_scripts(site))
    {
        shell.push('\0');
        shell.push_str(
            site.public_assets
                .get(path.as_str())
                .ok_or(SiteError::Evidence)?,
        );
    }
    super::footer::render(&mut shell, site);
    // A retained document must not combine runtimes or styles from different builds.
    if site.components_enabled && !site.components.is_empty() {
        shell.push_str(COMPONENT_BOOTSTRAP);
    }
    let syntax_style = super::highlighting::stylesheet();
    for source in [
        STYLE,
        &syntax_style,
        tab_icon_style,
        THEME_SCRIPT,
        NAV_SCRIPT,
        SEARCH,
        SEARCH_TRIGGER,
        SEARCH_DIALOG,
        include_str!("code.js"),
        include_str!("tabsets.js"),
        include_str!("lightbox.js"),
        include_str!("components.js"),
        include_str!("markdown_worker.js"),
    ] {
        shell.push('\0');
        shell.push_str(source);
    }
    if let Some(endpoint) = ask_ai_endpoint(site) {
        for source in [
            endpoint,
            ASK_AI_TRIGGER,
            ASK_AI_DIALOG,
            ASK_AI_STYLE,
            ASK_AI_MARKDOWN,
            ASK_AI,
        ] {
            shell.push('\0');
            shell.push_str(source);
        }
    }
    Ok(crate::provenance::fingerprint_bytes(shell.as_bytes()).value)
}

pub(crate) fn render_reported(
    site: &Site<'_>,
    standalone: bool,
    reporting: &Reporting,
) -> Result<RenderedSite, SiteError> {
    render_with_image_cache(site, standalone, reporting, None)
}

pub(crate) fn render_with_image_cache(
    site: &Site<'_>,
    standalone: bool,
    reporting: &Reporting,
    image_cache: Option<&mut super::images::ImageCache>,
) -> Result<RenderedSite, SiteError> {
    render_generation(site, standalone, reporting, image_cache, None)
}

pub(crate) fn render_preview_addition(
    site: &Site<'_>,
    retained: PreviewAdditionInputs<'_>,
    reporting: &Reporting,
    images: &mut super::images::ImageCache,
) -> Result<RenderedSite, SiteError> {
    render_generation(site, true, reporting, Some(images), Some(retained))
}

#[derive(Clone, Copy)]
pub(crate) struct PreviewAdditionInputs<'a> {
    pub assets: &'a RenderedSite,
    pub pages: &'a RenderedSite,
    pub search: &'a RenderedFile,
    pub home: &'a RenderedFile,
    pub project_page: bool,
}

fn retained_package_search(
    site: &Site<'_>,
    retained: PreviewAdditionInputs<'_>,
) -> Option<BTreeMap<String, Vec<serde_json::Value>>> {
    if !retained.project_page {
        return None;
    }
    let mut routes: BTreeMap<_, _> = site
        .pages
        .iter()
        .filter(|(_, page)| page.owner.is_some())
        .map(|(route, _)| (site.url("index.html", route), (route.clone(), Vec::new())))
        .collect();
    let entries: Vec<serde_json::Value> = serde_json::from_slice(&retained.search.bytes).ok()?;
    for entry in entries {
        if entry
            .get("package")
            .is_some_and(|package| !package.is_null())
        {
            let path = entry["path"].as_str()?.split('#').next()?;
            routes.get_mut(path)?.1.push(entry);
        }
    }
    Some(routes.into_values().collect())
}

fn preview_shell(file: &RenderedFile) -> Option<&str> {
    std::str::from_utf8(&file.bytes)
        .ok()?
        .split_once("data-diplodocus-shell=\"")?
        .1
        .get(..SHELL_PLACEHOLDER.len())
}

fn render_generation(
    site: &Site<'_>,
    standalone: bool,
    reporting: &Reporting,
    image_cache: Option<&mut super::images::ImageCache>,
    retained: Option<PreviewAdditionInputs<'_>>,
) -> Result<RenderedSite, SiteError> {
    let page_count = if standalone {
        site.pages.len()
    } else {
        site.pages
            .keys()
            .filter(|route| site.exports_fragment(route))
            .count()
    };
    let mut progress = reporting.stage("Rendering pages", Some(page_count));
    let mut files = BTreeMap::new();
    let images = super::images::Images::new(image_cache.as_deref());
    let mut tab_icons = BTreeSet::new();
    let mut shell_positions = Vec::new();
    let mut preview_icons = BTreeMap::new();
    if standalone {
        files.insert(
            "__diplodocus/worker.js".into(),
            file(
                include_bytes!("markdown_worker.js").to_vec(),
                "text/javascript; charset=utf-8",
            ),
        );
    }
    let mut search = Vec::new();
    let mut package_search = retained.and_then(|retained| retained_package_search(site, retained));
    let mut documents = Vec::new();
    let mut uses_math = false;
    let math_context = katex::KatexContext::default();
    let highlighter = super::highlighting::Highlighter::new();
    let context = PageRenderer {
        site,
        standalone,
        images: &images,
        math_context: &math_context,
        highlighter: &highlighter,
    };
    for (route, page) in &site.pages {
        if !standalone && !site.exports_fragment(route) {
            continue;
        }
        if let Some(entries) = package_search
            .as_mut()
            .and_then(|search| search.remove(route))
        {
            if let Some(icons) = retained.and_then(|old| old.pages.preview_icons.get(route)) {
                tab_icons.extend(icons.iter().cloned());
                preview_icons.insert(route.clone(), icons.clone());
            }
            search.extend(entries);
            progress.advance();
            continue;
        }
        progress.item(route);
        let mut page_icons = BTreeSet::new();
        let rendered = context.render(route, page, &mut page_icons, &mut search)?;
        tab_icons.extend(page_icons.iter().cloned());
        if site.preview && !page_icons.is_empty() {
            preview_icons.insert(route.clone(), page_icons);
        }
        uses_math |= rendered.uses_math;
        shell_positions.extend(rendered.shell_position.map(|position| (route, position)));
        documents.extend(rendered.fragment);
        files.insert(rendered.markdown_path, rendered.markdown);
        files.insert(route.clone(), rendered.html);
        progress.advance();
    }
    progress.finish();
    let assets = reporting.stage("Preparing site assets", None);
    let tab_icon_style = super::tab_icons::stylesheet(&tab_icons);
    if standalone {
        // The shared shell includes the icons collected from every rendered page.
        let fingerprint = navigation_shell_fingerprint(site, &images, &tab_icon_style)?;
        if package_search.is_some()
            && let Some(mut old) = retained
            && preview_shell(old.home) != Some(fingerprint.as_str())
        {
            // A global navigation or stylesheet change affects the package
            // shells too. Reuse their assets while rendering those pages.
            old.project_page = false;
            return render_generation(site, standalone, reporting, image_cache, Some(old));
        }
        for (route, offset) in shell_positions {
            let html = &mut files.get_mut(route).expect("rendered page").bytes;
            html[offset..offset + SHELL_PLACEHOLDER.len()].copy_from_slice(fingerprint.as_bytes());
        }
    }
    if uses_math {
        for (path, bytes, media_type) in super::katex_assets::ASSETS {
            assets.item(path);
            files.insert((*path).into(), file(bytes.to_vec(), media_type));
        }
    }
    for (digest, asset) in site.published_assets() {
        assets.item(digest);
        let route = site.asset_route(digest)?;
        if retained.is_some_and(|old| old.assets.files.contains_key(&route)) {
            continue;
        }
        files.insert(route, file(asset.bytes.clone(), &asset.media_type));
    }
    assets.item("stylesheets and browser scripts");
    let mut style = if standalone {
        format!("{STYLE}\n{}", super::highlighting::stylesheet())
    } else {
        super::highlighting::fragment_stylesheet()
    };
    style.push_str(&tab_icon_style);
    if site.logo_dark.is_some() || site.header_logo_dark.is_some() {
        style.push_str(include_str!("assets/styles/logo.css"));
    }
    if standalone && ask_ai_endpoint(site).is_some() {
        style.push_str(ASK_AI_STYLE);
        files.insert(
            "assets/ask-ai.js".into(),
            file(ASK_AI.as_bytes().to_vec(), "text/javascript; charset=utf-8"),
        );
        files.insert(
            "assets/ask-ai-markdown.js".into(),
            file(
                ASK_AI_MARKDOWN.as_bytes().to_vec(),
                "text/javascript; charset=utf-8",
            ),
        );
    }
    files.insert(
        if standalone {
            "assets/site.css"
        } else {
            super::fragments::CONTENT_CSS
        }
        .into(),
        file(style.into_bytes(), "text/css; charset=utf-8"),
    );
    if standalone && site.components_enabled && !site.components.is_empty() {
        files.insert(
            "assets/components.js".into(),
            file(
                include_str!("components.js").as_bytes().to_vec(),
                "text/javascript; charset=utf-8",
            ),
        );
        for (id, bundle) in site.components {
            assets.item(id);
            let prefix = bundle.prefix(id);
            for (path, digest) in &bundle.files {
                let path = format!("{prefix}{path}");
                if retained.is_some_and(|old| old.assets.files.contains_key(&path)) {
                    continue;
                }
                let media_type = crate::components::media_type(&path);
                files.insert(path, file(site.assets[digest].bytes.clone(), media_type));
            }
        }
    }
    if standalone {
        files.insert(
            "assets/search.js".into(),
            file(SEARCH.as_bytes().to_vec(), "text/javascript; charset=utf-8"),
        );
        files.insert(
            "assets/nav.js".into(),
            file(
                NAV_SCRIPT.as_bytes().to_vec(),
                "text/javascript; charset=utf-8",
            ),
        );
        files.insert(
            "assets/code.js".into(),
            file(
                include_str!("code.js").as_bytes().to_vec(),
                "text/javascript; charset=utf-8",
            ),
        );
    }
    files.insert(
        super::fragments::TABSETS.into(),
        file(
            include_str!("tabsets.js").as_bytes().to_vec(),
            "text/javascript; charset=utf-8",
        ),
    );
    files.insert(
        super::fragments::LIGHTBOX.into(),
        file(
            include_str!("lightbox.js").as_bytes().to_vec(),
            "text/javascript; charset=utf-8",
        ),
    );
    files.insert(
        super::fragments::SEARCH_INDEX.into(),
        file(
            serde_json::to_vec(&search).map_err(|_| SiteError::Evidence)?,
            "application/json",
        ),
    );
    if standalone {
        if let Some(id) = site.presentation.primary_package.as_deref()
            && site.package_overview(id) == "index.html"
        {
            let alias = format!("{}/index.html", site.package_root(id));
            let url = site.url(&alias, "index.html");
            let canonical = escape(
                site.canonical_urls
                    .get("index.html")
                    .map_or(url.as_str(), String::as_str),
            );
            let url = escape(&url);
            let html = format!(
                "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><title>Package overview</title><link rel=\"canonical\" href=\"{canonical}\"><meta http-equiv=\"refresh\" content=\"0;url={url}\"><a href=\"{url}\">Package overview</a></html>"
            );
            if files.contains_key(&alias) {
                return Err(SiteError::Route(alias));
            }
            files.insert(alias, file(html.into_bytes(), "text/html; charset=utf-8"));
        }
        super::sitemap::render(site, &mut files)?;
        if !site.redirects.is_empty() {
            files.insert(
                "_redirects".into(),
                file(
                    site.redirect_rules().into_bytes(),
                    "text/plain; charset=utf-8",
                ),
            );
        }
    } else {
        files.insert(
            "documents.json".into(),
            file(
                serde_json::to_vec(&super::FragmentIndex {
                    format_version: 2,
                    documents,
                })
                .map_err(|_| SiteError::Evidence)?,
                "application/json",
            ),
        );
    }
    for (path, digest) in site.public_assets {
        assets.item(path);
        if files.contains_key(path) {
            return Err(SiteError::Presentation(format!(
                "public asset {path:?} conflicts with generated output"
            )));
        }
        if retained.is_some_and(|old| old.assets.files.contains_key(path)) {
            continue;
        }
        let asset = site.assets.get(digest).ok_or(SiteError::Evidence)?;
        files.insert(
            path.clone(),
            file(asset.bytes.clone(), crate::site_assets::media_type(path)),
        );
    }
    let mut local_not_found = None;
    if standalone
        && !files.contains_key(NOT_FOUND_PATH)
        && !site.public_assets.contains_key(NOT_FOUND_PATH)
    {
        if let Some((path, _)) = files.range("404.html/".to_owned()..).next()
            && path.starts_with("404.html/")
        {
            return Err(SiteError::Route(path.clone()));
        }
        let base = site.base_url.as_ref().map_or("/", |base| {
            if base.path().starts_with("//") {
                base.as_str()
            } else {
                base.path()
            }
        });
        files.insert(
            NOT_FOUND_PATH.into(),
            render_not_found(site, &images, base)?,
        );
        if site.preview && base != "/" {
            // Preview serves from the local root even when publishing to a prefixed host.
            local_not_found = Some(render_not_found(site, &images, "/")?);
        }
    }
    let images = images.into_cache();
    if let Some(cache) = image_cache {
        files.extend(
            images
                .files()
                .filter(|(path, _)| {
                    retained.is_none_or(|old| !old.assets.files.contains_key(*path))
                })
                .map(|(path, file)| (path.to_owned(), file.clone())),
        );
        *cache = images;
    } else {
        files.extend(images.into_files());
    }
    if let Some(map) = &site.url_map {
        map.validate_assets(&files)?;
    }
    assets.finish();
    Ok(RenderedSite {
        page_count,
        preview_icons,
        files,
        local_not_found,
        redirects: if standalone {
            site.redirects.clone()
        } else {
            BTreeMap::new()
        },
    })
}

fn render_not_found(
    site: &Site<'_>,
    images: &super::images::Images<'_>,
    base: &str,
) -> Result<RenderedFile, SiteError> {
    let title = escape(site.title());
    let home = site
        .url_map
        .as_ref()
        .and_then(|map| map.documents.get("index.html"))
        .map_or(base, String::as_str);
    let home = escape(home);
    let base = escape(base);
    let page_style = include_str!("assets/styles/not-found.css");
    let stylesheet = escape(&site.url(NOT_FOUND_PATH, "assets/site.css"));
    let search = escape(&site.url(NOT_FOUND_PATH, "assets/search.js"));
    let nav = escape(&site.url(NOT_FOUND_PATH, "assets/nav.js"));
    // The host can serve this file at any URL depth.
    let mut html = format!(
        r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <meta name="robots" content="noindex">
  <base href="{base}">
  <title>Page not found | {title}</title>
  <script>{THEME_SCRIPT}</script>
  <link rel="stylesheet" href="{stylesheet}">
  <script defer src="{search}"></script>
  <script defer src="{nav}"></script>
  <style>{page_style}</style>
"#
    );
    render_public_links(&mut html, site, NOT_FOUND_PATH);
    render_site_resources(&mut html, site, NOT_FOUND_PATH);
    html.push_str("</head><body data-layout=\"full\" class=\"not-found\">");
    render_header(&mut html, site, NOT_FOUND_PATH, images)?;
    write!(
        html,
        r#"
  <main>
    <p class="error-code">404</p>
    <h1>Page not found</h1>
    <p>The page may have moved or been removed.</p>
    <a class="home-link" href="{home}">Back to home</a>
  </main>
"#
    )
    .unwrap();
    render_header_dialogs(&mut html, site);
    html.push_str("</body></html>\n");
    Ok(file(html.into_bytes(), "text/html; charset=utf-8"))
}

// Reserve space for the final SHA-256 fingerprint without shifting page bytes later.
const SHELL_PLACEHOLDER: &str = "0000000000000000000000000000000000000000000000000000000000000000";

struct PageRenderer<'a, 'b> {
    site: &'a Site<'b>,
    standalone: bool,
    images: &'a super::images::Images<'a>,
    math_context: &'a katex::KatexContext,
    highlighter: &'a super::highlighting::Highlighter,
}

struct RenderedPage {
    html: RenderedFile,
    markdown_path: String,
    markdown: RenderedFile,
    shell_position: Option<usize>,
    fragment: Option<super::fragments::FragmentDocument>,
    uses_math: bool,
}

impl PageRenderer<'_, '_> {
    fn render(
        &self,
        route: &str,
        page: &PageModel<'_>,
        tab_icons: &mut BTreeSet<String>,
        search: &mut Vec<serde_json::Value>,
    ) -> Result<RenderedPage, SiteError> {
        let PageRenderer {
            site,
            standalone,
            images,
            math_context,
            highlighter,
        } = *self;
        let metadata = site.page_metadata(route, page);
        let home = site.home(route);
        let layout = page.layout();
        let mut guide_navigation = None;
        let markdown_path = super::fragments::markdown_path(route)?;
        let page_math = super::fragments::page_uses_math(site, page);
        let mut renderer = Renderer {
            images,
            tab_icons,
            standalone,
            site,
            page,
            resolved: page.resolved,
            route,
            document_route: route,
            math_context,
            highlighter,
            headings: Vec::new(),
            identifiers: page
                .resolved
                .map(|document| document.anchors.clone())
                .unwrap_or_default(),
            document_navigation: true,
            heading_offset: usize::from(page.item.is_some_and(|item| {
                super::rust::data(item).is_some() || super::cpp::data(item).is_some()
            })),
        };
        renderer
            .identifiers
            .extend(["main", "search", "search-results"].map(str::to_owned));
        if let Some(class) = &page.python_class {
            renderer.identifiers.extend(
                class
                    .members
                    .iter()
                    .filter(|member| !member.inherited)
                    .map(|member| member.anchor.clone()),
            );
            if !class.constructors.is_empty() {
                renderer.identifiers.insert("constructor".into());
            }
        }
        if let Some(rust) = &page.api_page {
            renderer
                .identifiers
                .extend(rust.sections.iter().map(|section| section.anchor.clone()));
            renderer
                .identifiers
                .extend(rust.members().map(|member| member.anchor.clone()));
        }
        let package_overview =
            super::package_metadata::is_overview(site, route, page.owner.as_deref());
        let mut html = String::new();
        let mut shell_position = None;
        if standalone {
            html = format!(
                "<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><script>{THEME_SCRIPT}</script>",
            );
            if let Some(description) = metadata.description {
                write!(
                    html,
                    "<meta name=\"description\" content=\"{}\">",
                    escape(description)
                )
                .unwrap();
            }
            if let Some(robots) = metadata.robots {
                write!(
                    html,
                    "<meta name=\"robots\" content=\"{}\">",
                    escape(robots)
                )
                .unwrap();
            }
            if let Some(url) = site.canonical_urls.get(route) {
                write!(html, "<link rel=\"canonical\" href=\"{}\">", escape(url)).unwrap();
            }
            super::social::render(&mut html, site, route, &metadata)?;
            render_public_links(&mut html, site, route);
            write!(html, "<title>{}</title><link rel=\"stylesheet\" href=\"{}\"><script defer src=\"{}\"></script><script defer src=\"{}\"></script><script defer src=\"{}\"></script><script defer src=\"{}\"></script>", escape(&metadata.title), escape(&site.url(route, "assets/site.css")), escape(&site.url(route, "assets/search.js")), escape(&site.url(route, "assets/nav.js")), escape(&site.url(route, "assets/code.js")), escape(&site.url(route, super::fragments::TABSETS))).unwrap();
            write!(
                html,
                "<script defer src=\"{}\"></script>",
                escape(&site.url(route, super::fragments::LIGHTBOX))
            )
            .unwrap();
            if page_math {
                write!(
                    html,
                    "<link rel=\"stylesheet\" href=\"{}\">",
                    escape(&site.url(route, "assets/katex/katex.min.css"))
                )
                .unwrap();
            }
            write!(
                html,
                "<link rel=\"alternate\" type=\"text/markdown\" href=\"{}\">",
                escape(&site.url(route, &markdown_path))
            )
            .unwrap();
            if site.components_enabled && !site.components.is_empty() {
                write!(html, "<script>{COMPONENT_BOOTSTRAP}</script>").unwrap();
                write!(
                    html,
                    "<script defer src=\"{}\"></script>",
                    escape(&site.url(route, "assets/components.js"))
                )
                .unwrap();
            }
            render_site_resources(&mut html, site, route);
            html.push_str("</head><body data-diplodocus-navigation=\"1\" data-diplodocus-shell=\"");
            shell_position = Some(html.len());
            html.push_str(SHELL_PLACEHOLDER);
            write!(
                html,
                "\" data-layout=\"{}\"><a class=\"skip-link\" href=\"#main\">Skip to content</a>",
                if home.is_some() {
                    "home"
                } else {
                    layout.as_str()
                }
            )
            .unwrap();
            render_header(&mut html, site, route, images)?;
            html.push_str("<div class=\"layout\"><nav aria-label=\"Documentation\">");
            html.push_str(
                "<details class=\"nav-disclosure\" open><summary><svg aria-hidden=\"true\" width=\"20\" height=\"20\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"2\" stroke-linecap=\"round\"><path d=\"M4 6h16M4 12h10M4 18h16\"></path></svg>Menu</summary>",
            );
            write!(
                html,
                "<div class=\"contextual-nav\" data-section=\"{}\">",
                escape(
                    site.sidebar_for_route(route)
                        .map(|(prefix, _)| prefix)
                        .unwrap_or_else(|| site.project_section(route).map_or_else(
                            || page.owner.as_deref().unwrap_or(""),
                            |section| section.path.as_str(),
                        ))
                )
            )
            .unwrap();
            guide_navigation = Some(super::navigation::contextual(&mut html, site, route));
            html.push_str("</div></details></nav><div class=\"page-content\">");
            if home.is_some() {
                html.push_str("<main id=\"main\" class=\"home-page\">");
            } else if package_overview {
                html.push_str("<main id=\"main\" class=\"package-overview\">");
            } else {
                html.push_str("<main id=\"main\">");
                if let Some(guide) = &guide_navigation {
                    html.push_str(guide.breadcrumbs());
                }
            }
        } else if package_overview {
            html.push_str("<div class=\"package-overview\">");
        }
        if standalone && let Some(owner) = page.owner.as_deref() {
            super::navigation::release_switcher(&mut html, site, route, owner);
        }
        let content_start = html.len();
        let julia_method = page.item.filter(|item| {
            item.kind == ItemKind::Method
                && matches!(&item.language_data, Some(ItemLanguageData::Julia(_)))
        });
        // Keep the authored heading's formatting and anchor when it supplies the title.
        let authored_title = page.item.is_none()
            && page.concept.is_none()
            && page.document.is_some_and(|document| {
                matches!(
                    document.document.blocks.first(),
                    Some(Block::Heading { level: 1, inlines, .. })
                        if home.is_some() || plain(inlines) == page.title
                )
            });
        if let Some(home) = home {
            super::home::render(&mut html, site, route, home, images, standalone)?;
            if page.document.is_some() {
                html.push_str("<div class=\"home-content\">");
            }
        } else if !authored_title {
            let title = if let Some(inlines) = page.item.and_then(super::r_topics::title) {
                renderer.inlines(inlines)?
            } else if page.item.is_some() {
                format!(
                    "<code>{}</code>",
                    escape(
                        julia_method
                            .map_or(page.title.as_str(), |item| item.qualified_name.as_str())
                    )
                )
            } else {
                escape(&page.title)
            };
            write!(html, "<h1>{}{title}</h1>", site.title_aliases(route, false)).unwrap();
        } else {
            let document = page.document.expect("authored title");
            html.push_str(&renderer.blocks(&document.document.blocks[..1])?);
        }
        if let Some(guide) = page.guide.as_ref().filter(|guide| guide.has_details()) {
            html.push_str("<div class=\"guide-details\">");
            if let Some(subtitle) = &guide.subtitle {
                write!(html, "<p class=\"guide-subtitle\">{}</p>", escape(subtitle)).unwrap();
            }
            let byline = guide.byline();
            if !byline.is_empty() {
                write!(html, "<p class=\"guide-byline\">{}</p>", escape(&byline)).unwrap();
            }
            if let Some(description) = &guide.description {
                write!(
                    html,
                    "<p class=\"guide-description\">{}</p>",
                    escape(description)
                )
                .unwrap();
            }
            html.push_str("</div>");
        }
        if standalone && page.guide.as_ref().is_some_and(|guide| guide.code_tools) {
            html.push_str(r#"<div class="code-tools" role="group" aria-label="Code visibility" hidden><button type="button" data-show-code>Show all code</button><button type="button" data-hide-code>Hide all code</button></div>"#);
        }
        if let Some(owner) = &page.owner
            && !package_overview
        {
            let package = &site.workspace.packages[owner];
            write!(
                html,
                "<p class=\"package\">{}{}{}</p>",
                escape(&package.name),
                site.workspace
                    .package_version(owner)
                    .map(|v| format!(" · {}", escape(v)))
                    .unwrap_or_default(),
                if julia_method.is_some() {
                    " · Method"
                } else {
                    ""
                }
            )
            .unwrap();
        }
        if let Some(item) = page.item
            && matches!(&item.language_data, Some(ItemLanguageData::R(_)))
        {
            write!(
                html,
                "<p class=\"api-name\"><code>{}</code></p>",
                escape(&item.qualified_name)
            )
            .unwrap();
            html.push_str(&super::r_topics::source_links(site, item));
        }
        if !standalone
            && let Some(item) = page.item
            && !matches!(&item.language_data, Some(ItemLanguageData::R(_)))
        {
            html.push_str(&super::r_topics::source_links(site, item));
        }
        if standalone
            && let Some(item) = page.item
            && matches!(&item.language_data, Some(ItemLanguageData::Rust(_)))
        {
            html.push_str(&super::r_topics::source_links(site, item));
        }
        if let Some(document) = page.document
            && matches!(
                document.source_format,
                DocumentFormat::Authored {
                    format: crate::documents::AuthoredFormat::Rmd
                }
            )
            && let Some(MetadataValue::Mapping { entries, .. }) = &document.document.frontmatter
        {
            let metadata: Vec<_> = ["author", "date"]
                .into_iter()
                .filter_map(|key| entries.iter().find(|e| e.key.value == key))
                .filter_map(|e| match &e.value {
                    MetadataValue::Scalar { value, .. } => Some(escape(value)),
                    _ => None,
                })
                .collect();
            if !metadata.is_empty() {
                write!(
                    html,
                    "<p class=\"article-metadata\">{}</p>",
                    metadata.join(" · ")
                )
                .unwrap();
            }
        }
        if package_overview
            && let Some(owner) = &page.owner
            && let Some(PackageMetadata::R(metadata)) = &site.workspace.packages[owner].metadata
        {
            write!(
                html,
                "<p class=\"package-introduction\">{}</p>",
                escape(&metadata.description.title)
            )
            .unwrap();
        }
        if package_overview {
            html.push_str(&super::package_metadata::panel(
                site,
                route,
                page.owner.as_deref().expect("package overview owner"),
            ));
            html.push_str("<div class=\"package-overview-body\">");
        }
        let mut rd_body_start = None;
        if let Some(item) = page.item
            && matches!(&item.language_data, Some(ItemLanguageData::R(_)))
            && let Some(document) = page.document
        {
            let title_end = usize::from(super::r_topics::title(item).is_some());
            let introduction_end = document.document.blocks[title_end..]
                .iter()
                .position(|block| matches!(block, Block::Heading { .. }))
                .map_or(document.document.blocks.len(), |index| index + title_end);
            html.push_str(
                &renderer.blocks(&document.document.blocks[title_end..introduction_end])?,
            );
            rd_body_start = Some(introduction_end);
        }
        if let Some(item) = page.item {
            if super::signatures::type_only_export(item) {
                html.push_str("<p>Type-only export.</p>");
            }
            let ecosystem = page
                .owner
                .as_ref()
                .map(|p| site.workspace.packages[p].ecosystem.as_str())
                .unwrap_or("");
            let name = if ecosystem == "python" {
                page.title.rsplit('.').next().unwrap_or(&item.name)
            } else {
                &item.name
            };
            let rd_usage = matches!(&item.language_data, Some(ItemLanguageData::R(_)))
                && item.documentation.as_ref().is_some_and(|document| document.document.blocks.iter().any(|block|
                    matches!(block, Block::Heading { level: 2, inlines, .. } if plain(inlines) == "Usage")));
            if !rd_usage {
                let overloads = match &item.language_data {
                    Some(ItemLanguageData::Python(data)) => match &data.declaration {
                        PythonDeclaration::Callable {
                            role: PythonCallableRole::Family { overloads },
                            ..
                        } => overloads.as_slice(),
                        _ => &[],
                    },
                    _ => &[],
                };
                for (index, signature) in item.signatures.iter().enumerate() {
                    let anchor = overloads
                        .get(index)
                        .map(|member| crate::site::python_overload_anchor(&member.item));
                    if let Some(anchor) = &anchor {
                        renderer.identifiers.insert(anchor.clone());
                        write!(
                            html,
                            "<div id=\"{}\">{}",
                            escape(anchor),
                            site.heading_aliases(route, Some(anchor), "", false)
                        )
                        .unwrap();
                    }
                    html.push_str(&highlighter.render_signature(
                        &super::signatures::signature_for_site(
                            site,
                            name,
                            &signature.signature,
                            ecosystem,
                        ),
                        Some(super::signatures::signature_language(
                            &signature.signature,
                            ecosystem,
                        )),
                    ));
                    if anchor.is_some() {
                        html.push_str("</div>");
                    }
                }
            }
            if let Some(class) = &page.python_class {
                if !class.bases.is_empty() {
                    write!(
                        html,
                        "<p>Bases: {}</p>",
                        class
                            .bases
                            .iter()
                            .map(|base| format!(
                                "<code>{}</code>",
                                escape(&super::signatures::expression_for_site(
                                    site, base, "python"
                                ))
                            ))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                    .unwrap();
                }
                if !class.constructors.is_empty() {
                    html.push_str("<div id=\"constructor\">");
                    html.push_str(&site.heading_aliases(route, Some("constructor"), "", false));
                }
                for signature in &class.constructors {
                    html.push_str(&highlighter.render_signature(
                        &super::signatures::signature_for_site(site, name, signature, "python"),
                        Some("python"),
                    ));
                }
                if !class.constructors.is_empty() {
                    html.push_str("</div>");
                }
                if let Some(owner) = &class.constructor_owner
                    && site.workspace.packages[&owner.package].items[&owner.item].qualified_name
                        != item.qualified_name
                {
                    let target = site.target(
                        route,
                        &crate::validation::ReferenceTarget::Item {
                            item: owner.clone(),
                        },
                    )?;
                    write!(
                        html,
                        "<p>Constructor inherited from <a href=\"{}\"><code>{}</code></a>.</p>",
                        escape(&target),
                        escape(&site.workspace.packages[&owner.package].items[&owner.item].name)
                    )
                    .unwrap();
                }
            }
        }
        if let Some(document) = page.document {
            let blocks = if let Some(start) = rd_body_start {
                &document.document.blocks[start..]
            } else if authored_title || page.item.and_then(super::r_topics::title).is_some() {
                &document.document.blocks[1..]
            } else {
                &document.document.blocks
            };
            let heading_offset = renderer.heading_offset;
            renderer.heading_offset += page.guide_heading_offset();
            html.push_str(&renderer.blocks(blocks)?);
            renderer.heading_offset = heading_offset;
        }
        for section in &page.julia_sections {
            write!(
                html,
                "<h2 id=\"{}\">{}{}</h2>",
                section.anchor,
                site.heading_aliases(route, Some(section.anchor), section.title, false),
                section.title
            )
            .unwrap();
            renderer
                .headings
                .push((2, section.anchor.into(), section.title.into()));
            for member in &section.members {
                let item = &site.workspace.packages[&member.package].items[&member.item];
                let member_page = &site.embedded_pages[member];
                let anchor = &site.overload_anchors[member];
                let title = super::julia::member_title(item);
                renderer.headings.push((3, anchor.clone(), title.clone()));
                write!(
                    html,
                    "<section id=\"{}\">{}<h3><code>{}</code></h3>",
                    escape(anchor),
                    site.heading_aliases(route, Some(anchor), &title, false),
                    escape(&title)
                )
                .unwrap();
                html.push_str(&super::r_topics::source_links(site, item));
                if let Some(document) = &item.documentation {
                    // Members keep their own resolution context on the owning page.
                    let mut member_renderer = Renderer {
                        images,
                        tab_icons: renderer.tab_icons,
                        standalone,
                        site,
                        page: member_page,
                        resolved: member_page.resolved,
                        route,
                        document_route: route,
                        math_context,
                        highlighter,
                        headings: Vec::new(),
                        identifiers: BTreeSet::new(),
                        document_navigation: true,
                        heading_offset: 2,
                    };
                    html.push_str(&member_renderer.blocks(&document.document.blocks)?);
                    renderer.headings.extend(member_renderer.headings);
                }
                html.push_str("</section>");
            }
        }
        html.push_str(&renderer.python_members()?);
        html.push_str(&renderer.api_members()?);
        let articles_index = site.generated_articles_index(route);
        if articles_index {
            html.push_str("<ul>");
            for (destination, title) in
                site.articles_for(page.owner.as_deref().expect("article index has an owner"))
            {
                write!(
                    html,
                    "<li><a href=\"{}\">{}</a></li>",
                    escape(&site.url(route, destination)),
                    escape(title)
                )
                .unwrap();
            }
            html.push_str("</ul>");
        }
        if page.reference_index {
            html.push_str(&super::r_topics::index(
                site,
                route,
                page.owner.as_deref().expect("reference index owner"),
            ));
        }
        if let (Some(item), Some(owner)) = (page.item, page.owner.as_deref()) {
            html.push_str(&super::r_topics::navigation(
                site,
                route,
                owner,
                item,
                |title| {
                    renderer.blocks(&[Block::Heading {
                        level: 2,
                        attributes: Attributes::default(),
                        inlines: vec![Inline::Text {
                            value: title.into(),
                            span: SourceSpan { start: 0, end: 0 },
                        }],
                        span: SourceSpan { start: 0, end: 0 },
                    }])
                },
            )?);
        }
        if let Some(concept) = page.concept {
            html.push_str(&concept_links(site, route, concept)?);
        }
        if let Some(identity) = site.routes.iter().find_map(|(id, path)| {
            let overload = matches!(id, DocumentIdentity::Item { item }
                    if site.overload_anchors.contains_key(item));
            (path == route && !overload).then_some(id)
        }) && let DocumentIdentity::Item { item } = identity
        {
            for concept in site
                .workspace
                .concepts
                .values()
                .filter(|c| c.members.contains(item))
            {
                html.push_str(&concept_links(site, route, concept)?);
            }
        }
        if page.document.is_none()
            && page.item.is_none()
            && page.concept.is_none()
            && !page.reference_index
            && !articles_index
            && home.is_none()
        {
            html.push_str("<ul>");
            for (path, candidate) in &site.pages {
                if candidate.visible
                    && path != site.canonical_route(route)
                    && !site.release_aliases.contains_key(path)
                    && if page.owner.is_none() && route == "index.html" {
                        candidate
                            .owner
                            .as_deref()
                            .is_none_or(|id| site.current_package(id))
                    } else {
                        page.owner.is_none() || candidate.owner == page.owner
                    }
                {
                    write!(
                        html,
                        "<li><a href=\"{}\">{}</a></li>",
                        escape(&site.url(route, path)),
                        if candidate.item.is_some() {
                            format!("<code>{}</code>", escape(&candidate.title))
                        } else {
                            escape(&candidate.title)
                        }
                    )
                    .unwrap();
                }
            }
            html.push_str("</ul>");
        }
        if package_overview {
            html.push_str("</div>");
            if !standalone {
                html.push_str("</div>");
            }
        }
        if home.is_some() && page.document.is_some() {
            html.push_str("</div>");
        }
        let content_end = html.len();
        if let Some(guide) = &page.guide {
            let base = page.guide_heading_base() + page.guide_heading_offset();
            renderer.headings.retain(|(level, _, _)| {
                guide.toc
                    && guide
                        .toc_depth
                        .is_none_or(|depth| level.saturating_sub(base) < depth)
            });
        }
        let markdown = file(
            super::markdown::page(site, route, page)?.into_bytes(),
            "text/markdown; charset=utf-8",
        );
        let mut fragment = None;
        if standalone {
            if let Some(guide) = guide_navigation {
                guide.adjacent(&mut html, site, route);
            }
            html.push_str("</main>");
            if home.is_none() && layout == PageLayout::Docs {
                html.push_str(&renderer.page_navigation());
            }
            html.push_str("</div></div>");
            render_header_dialogs(&mut html, site);
            super::footer::render(&mut html, site);
            html.push_str("</body></html>\n");
        } else {
            fragment = Some(
                super::FragmentInventoryDocument::new(site, route, page, markdown_path.clone())
                    .rendered(renderer.headings),
            );
        }
        if page.visible
            && !site.release_aliases.contains_key(route)
            && (!standalone
                || page
                    .owner
                    .as_deref()
                    .is_none_or(|id| site.current_package(id)))
        {
            let package = page.owner.as_ref().map(|id| &site.workspace.packages[id]);
            let mut search_text = page
                .document
                .and_then(|document| {
                    document
                        .generated_source
                        .as_deref()
                        .or(document.raw_source.as_deref())
                })
                .unwrap_or("")
                .to_owned();
            if let Some(home) = home {
                write!(search_text, "\n{}\n{}", home.tagline, home.description).unwrap();
                for feature in &home.features {
                    write!(search_text, "\n{}\n{}", feature.title, feature.description).unwrap();
                }
            }
            for section in &page.julia_sections {
                for member in &section.members {
                    let item = &site.workspace.packages[&member.package].items[&member.item];
                    search_text.push('\n');
                    search_text.push_str(&item.qualified_name);
                    if let Some(raw) = item
                        .documentation
                        .as_ref()
                        .and_then(|d| d.raw_source.as_deref())
                    {
                        search_text.push('\n');
                        search_text.push_str(raw);
                    }
                }
            }
            if let Some(class) = &page.python_class {
                for member in &class.members {
                    search_text.push('\n');
                    search_text.push_str(&member.item.qualified_name);
                    for alias in &member.item.aliases {
                        search_text.push('\n');
                        search_text.push_str(&alias.qualified_name);
                    }
                    if let Some(raw) = member
                        .item
                        .documentation
                        .as_ref()
                        .and_then(|document| document.raw_source.as_deref())
                    {
                        search_text.push('\n');
                        search_text.push_str(raw);
                    }
                }
            }
            if let Some(rust) = &page.api_page {
                for member in rust.members() {
                    if super::cpp::data(member.item).is_some_and(|data| data.family.is_some()) {
                        if let Some(raw) = member
                            .item
                            .documentation
                            .as_ref()
                            .and_then(|document| document.raw_source.as_deref())
                        {
                            search_text.push_str(raw);
                        }
                        continue;
                    }
                    let public = super::rust::data(member.item)
                        .map_or(member.item.qualified_name.as_str(), |data| {
                            data.public_path.as_str()
                        });
                    let mut text = member
                        .item
                        .documentation
                        .as_ref()
                        .and_then(|document| {
                            document
                                .generated_source
                                .as_deref()
                                .or(document.raw_source.as_deref())
                        })
                        .unwrap_or("")
                        .to_owned();
                    for alias in &member.item.aliases {
                        text.push('\n');
                        text.push_str(&alias.qualified_name);
                    }
                    if let Some(data) = super::cpp::data(member.item) {
                        for overload in &data.overloads {
                            if let Some(raw) = site.workspace.packages[&overload.package].items
                                [&overload.item]
                                .documentation
                                .as_ref()
                                .and_then(|document| document.raw_source.as_deref())
                            {
                                text.push_str(raw);
                            }
                        }
                    }
                    search_text.push('\n');
                    search_text.push_str(public);
                    search_text.push('\n');
                    search_text.push_str(&text);
                    let destination = site.target(
                        "index.html",
                        &crate::validation::ReferenceTarget::Item {
                            item: member.reference.clone(),
                        },
                    )?;
                    search.push(serde_json::json!({"title": public, "path": destination, "package": package.map(|package| &package.name), "ecosystem": package.map(|p| &p.ecosystem), "api": true, "text": text}));
                }
            }
            if package_overview {
                search_text.push_str(&format!(
                    "\n{}",
                    super::package_metadata::search_text(
                        site,
                        page.owner.as_deref().expect("package overview owner")
                    )
                ));
            }
            if let Some(item) = page.item
                && package.is_some_and(|package| {
                    matches!(
                        package.ecosystem.as_str(),
                        "python" | "rust" | "julia" | "cpp"
                    )
                })
            {
                search_text.push('\n');
                search_text.push_str(&item.qualified_name);
                for alias in &item.aliases {
                    search_text.push('\n');
                    search_text.push_str(&alias.qualified_name);
                }
            }
            let search_title = page
                .item
                .filter(|item| matches!(&item.language_data, Some(ItemLanguageData::R(_))))
                .map_or(page.title.as_str(), |item| item.qualified_name.as_str());
            let path = site.url("index.html", route);
            let (intro, sections) =
                super::search_index::content(&html[content_start..content_end], &path);
            let context = package.map(|package| package.name.as_str()).or_else(|| {
                site.project_section(route)
                    .map(|section| section.label.as_str())
            });
            search.push(serde_json::json!({"title": search_title, "path": path, "package": package.map(|p| &p.name), "ecosystem": package.map(|p| &p.ecosystem), "api": page.item.is_some(), "text": search_text, "context": context, "intro": intro, "sections": sections}));
        }
        super::anchors::validate_html(site, route, &html)?;
        Ok(RenderedPage {
            html: file(html.into_bytes(), "text/html; charset=utf-8"),
            markdown_path,
            markdown,
            shell_position,
            fragment,
            uses_math: page_math,
        })
    }
}

pub(crate) struct PreviewPage {
    pub html: RenderedFile,
    pub markdown: (String, RenderedFile),
    pub search: Option<serde_json::Value>,
}

pub(crate) fn render_preview_page(
    site: &Site<'_>,
    route: &str,
    page: &PageModel<'_>,
    baseline: &RenderedSite,
    current: &RenderedFile,
    cache: &super::ImageCache,
) -> Result<Option<PreviewPage>, SiteError> {
    let previous = &site.pages[route];
    if !super::anchors::same_inventory(site, route, previous, page)?
        || super::fragments::page_uses_math(site, previous)
            != super::fragments::page_uses_math(site, page)
    {
        return Ok(None);
    }
    let context = PageRenderer {
        site,
        standalone: true,
        images: &super::images::Images::new(Some(cache)),
        math_context: &katex::KatexContext::default(),
        highlighter: &super::highlighting::Highlighter::new(),
    };
    let mut search = Vec::new();
    let mut icons = BTreeSet::new();
    let mut rendered = context.render(route, page, &mut icons, &mut search)?;
    if !icons
        .iter()
        .eq(baseline.preview_icons.get(route).into_iter().flatten())
    {
        return Ok(None);
    }
    let shell = preview_shell(current).ok_or(SiteError::Evidence)?;
    let offset = rendered.shell_position.expect("standalone page");
    rendered.html.bytes[offset..offset + shell.len()].copy_from_slice(shell.as_bytes());
    Ok(Some(PreviewPage {
        html: rendered.html,
        markdown: (rendered.markdown_path, rendered.markdown),
        search: search.pop(),
    }))
}

pub(super) fn julia_documentation_signatures(item: &Item) -> &[crate::ir::SourcedSignature] {
    // Families aggregate their methods' signatures, which are presented with
    // each selected method instead of repeating them above the documentation.
    if item.kind == crate::ir::ItemKind::Function && !super::julia::methods(item).is_empty() {
        &[]
    } else {
        &item.signatures
    }
}
fn file(bytes: Vec<u8>, media_type: &str) -> RenderedFile {
    RenderedFile {
        bytes,
        media_type: media_type.into(),
    }
}
pub(super) fn escape(value: &str) -> String {
    value
        .chars()
        .map(|c| match c {
            '&' => "&amp;".into(),
            '<' => "&lt;".into(),
            '>' => "&gt;".into(),
            '"' => "&quot;".into(),
            '\'' => "&#39;".into(),
            _ => c.to_string(),
        })
        .collect()
}
fn id(attributes: &Attributes) -> String {
    attributes
        .identifier
        .as_ref()
        .map(|s| format!(" id=\"{}\"", escape(&s.value)))
        .unwrap_or_default()
}
fn concept_links(site: &Site<'_>, route: &str, concept: &Concept) -> Result<String, SiteError> {
    let label = if concept.kind == ConceptKind::Equivalent {
        "Same API in"
    } else {
        "Related API"
    };
    let mut html = format!(
        "<section><h2>{}{label}</h2><ul>",
        site.heading_aliases(route, None, label, false)
    );
    for item in &concept.members {
        let target = site
            .routes
            .get(&DocumentIdentity::Item { item: item.clone() })
            .ok_or(SiteError::Evidence)?;
        if target == route {
            continue;
        }
        let package = &site.workspace.packages[&item.package];
        write!(
            html,
            "<li><a href=\"{}\">{}: <code>{}</code></a></li>",
            escape(&site.url(route, target)),
            escape(&package.name),
            escape(if package.ecosystem == "python" {
                &site.pages[target].title
            } else {
                &package.items[&item.item].qualified_name
            })
        )
        .unwrap();
    }
    html.push_str("</ul></section>");
    Ok(html)
}
struct Renderer<'a, 'b> {
    images: &'a super::images::Images<'a>,
    tab_icons: &'a mut BTreeSet<String>,
    standalone: bool,
    highlighter: &'a super::highlighting::Highlighter,
    math_context: &'a katex::KatexContext,
    site: &'a Site<'b>,
    page: &'a PageModel<'b>,
    resolved: Option<&'b crate::validation::ResolvedDocument>,
    route: &'a str,
    document_route: &'a str,
    headings: Vec<(usize, String, String)>,
    identifiers: BTreeSet<String>,
    document_navigation: bool,
    heading_offset: usize,
}
impl Renderer<'_, '_> {
    fn api_documentation(
        &mut self,
        reference: &ItemReference,
        selection: &[ItemReference],
        identifier: &str,
        level: usize,
    ) -> Result<String, SiteError> {
        let item = &self.site.workspace.packages[&reference.package].items[&reference.item];
        let target = self.site.target(
            self.route,
            &crate::validation::ReferenceTarget::Item {
                item: reference.clone(),
            },
        )?;
        let mut html = format!(
            "<section id=\"{}\">{}<h{level}><a href=\"{}\"><code>{}</code></a></h{level}>",
            escape(identifier),
            self.site
                .heading_aliases(self.route, Some(identifier), &item.qualified_name, false),
            escape(&target),
            escape(&item.qualified_name)
        );
        self.headings
            .push((level, identifier.into(), item.qualified_name.clone()));
        for reference in selection {
            let (document_route, page) = self.site.api_page(reference)?;
            let item = page.item.ok_or(SiteError::Evidence)?;
            for signature in julia_documentation_signatures(item) {
                html.push_str(&self.highlighter.render_signature(
                    &super::signatures::signature_for_site(
                        self.site,
                        &item.name,
                        &signature.signature,
                        "julia",
                    ),
                    Some("julia"),
                ));
            }
            html.push_str(&super::r_topics::source_links(self.site, item));
            if let Some(document) = page.document {
                let mut renderer = Renderer {
                    images: self.images,
                    tab_icons: self.tab_icons,
                    standalone: self.standalone,
                    highlighter: self.highlighter,
                    math_context: self.math_context,
                    site: self.site,
                    page,
                    resolved: page.resolved,
                    route: self.route,
                    document_route,
                    headings: Vec::new(),
                    identifiers: BTreeSet::new(),
                    document_navigation: false,
                    heading_offset: level,
                };
                html.push_str(&renderer.blocks(&document.document.blocks)?);
            }
        }
        html.push_str("</section>");
        Ok(html)
    }

    fn api_members(&mut self) -> Result<String, SiteError> {
        let Some(rust) = &self.page.api_page else {
            return Ok(String::new());
        };
        let mut html = String::new();
        for section in &rust.sections {
            self.headings
                .push((2, section.anchor.clone(), section.title.clone()));
            let title = if let Some(target) = section
                .implementation
                .and_then(|implementation| implementation.trait_target.as_ref())
            {
                format!(
                    "<a href=\"{}\">{}</a>",
                    escape(&self.site.target(
                        self.route,
                        &crate::validation::ReferenceTarget::Item {
                            item: target.clone()
                        }
                    )?),
                    escape(&section.title)
                )
            } else {
                escape(&section.title)
            };
            write!(
                html,
                "<section class=\"rust-members\"><h2 id=\"{}\">{}{}</h2>",
                escape(&section.anchor),
                self.site
                    .heading_aliases(self.route, Some(&section.anchor), &section.title, false),
                title
            )
            .unwrap();
            if let Some(implementation) = section.implementation {
                html.push_str(&super::r_topics::source_locations(
                    self.site,
                    implementation.source_location.iter(),
                ));
                html.push_str(&self.highlighter.render_signature(
                    &super::signatures::expression_for_site(
                        self.site,
                        &implementation.signature,
                        "rust",
                    ),
                    Some("rust"),
                ));
            }
            if let Some(documentation) = &section.documentation {
                html.push_str(&self.api_document(documentation, 2)?);
            }
            for member in &section.members {
                html.push_str(&self.api_member(member, 3)?);
            }
            html.push_str("</section>");
        }
        Ok(html)
    }

    fn api_member(
        &mut self,
        member: &super::members::ApiMember<'_>,
        level: usize,
    ) -> Result<String, SiteError> {
        self.headings
            .push((level, member.anchor.clone(), member.item.name.clone()));
        let mut html = format!(
            "<section id=\"{}\">{}<h{level}><code>{}</code></h{level}>",
            escape(&member.anchor),
            self.site
                .heading_aliases(self.route, Some(&member.anchor), &member.item.name, false),
            escape(&member.item.name)
        );
        html.push_str(&super::r_topics::source_links(self.site, member.item));
        for signature in &member.item.signatures {
            html.push_str(&self.highlighter.render_signature(
                &super::signatures::signature_for_site(
                    self.site,
                    &member.item.name,
                    &signature.signature,
                    &self.site.workspace.packages[&member.reference.package].ecosystem,
                ),
                Some(&self.site.workspace.packages[&member.reference.package].ecosystem),
            ));
        }
        html.push_str(&self.api_document(member, level)?);
        for child in &member.children {
            html.push_str(&self.api_member(child, level + 1)?);
        }
        html.push_str("</section>");
        Ok(html)
    }

    fn api_document(
        &mut self,
        member: &super::members::ApiMember<'_>,
        level: usize,
    ) -> Result<String, SiteError> {
        let mut html = String::new();
        if let Some(document) = &member.item.documentation {
            let page = &self.site.embedded_pages[&member.reference];
            let mut renderer = Renderer {
                site: self.site,
                images: self.images,
                tab_icons: self.tab_icons,
                standalone: self.standalone,
                page,
                resolved: member.resolved,
                route: self.route,
                document_route: self.route,
                math_context: self.math_context,
                highlighter: self.highlighter,
                headings: Vec::new(),
                identifiers: BTreeSet::new(),
                document_navigation: true,
                heading_offset: level,
            };
            html.push_str(&renderer.blocks(&document.document.blocks)?);
            self.headings.extend(renderer.headings);
        }
        Ok(html)
    }

    fn python_members(&mut self) -> Result<String, SiteError> {
        let Some(class) = &self.page.python_class else {
            return Ok(String::new());
        };
        let mut html = String::new();
        for member in class.members.iter().filter(|member| !member.inherited) {
            self.identifiers.insert(member.anchor.clone());
            self.headings
                .push((2, member.anchor.clone(), member.item.name.clone()));
            write!(
                html,
                "<section><h2 id=\"{}\">{}<code>{}</code></h2>",
                escape(&member.anchor),
                self.site.heading_aliases(
                    self.route,
                    Some(&member.anchor),
                    &member.item.name,
                    false
                ),
                escape(&member.item.name)
            )
            .unwrap();
            html.push_str(&super::r_topics::source_links(self.site, member.item));
            let overloads = match &member.item.language_data {
                Some(ItemLanguageData::Python(data)) => match &data.declaration {
                    PythonDeclaration::Callable {
                        role: PythonCallableRole::Family { overloads },
                        ..
                    } => overloads.as_slice(),
                    _ => &[],
                },
                _ => &[],
            };
            for (index, signature) in super::python::member_signatures(member.item)
                .iter()
                .enumerate()
            {
                let anchor = overloads
                    .get(index)
                    .map(|overload| crate::site::python_overload_anchor(&overload.item));
                if let Some(anchor) = &anchor {
                    write!(
                        html,
                        "<div id=\"{}\">{}",
                        escape(anchor),
                        self.site
                            .heading_aliases(self.route, Some(anchor), "", false)
                    )
                    .unwrap();
                }
                html.push_str(&self.highlighter.render_signature(
                    &super::signatures::signature_for_site(
                        self.site,
                        &member.item.name,
                        signature,
                        "python",
                    ),
                    Some("python"),
                ));
                if anchor.is_some() {
                    html.push_str("</div>");
                }
            }
            if let Some(document) = &member.item.documentation {
                // A method's short references resolve in its defining context.
                let mut renderer = Renderer {
                    site: self.site,
                    images: self.images,
                    tab_icons: self.tab_icons,
                    standalone: self.standalone,
                    page: self.page,
                    resolved: member.resolved,
                    route: self.route,
                    document_route: self.route,
                    math_context: self.math_context,
                    highlighter: self.highlighter,
                    headings: Vec::new(),
                    identifiers: BTreeSet::new(),
                    document_navigation: false,
                    heading_offset: 1,
                };
                html.push_str(&renderer.blocks(&document.document.blocks)?);
            }
            html.push_str("</section>");
        }
        let inherited: Vec<_> = class
            .members
            .iter()
            .filter(|member| member.inherited)
            .collect();
        if !inherited.is_empty() {
            html.push_str("<h2>Inherited members</h2><ul>");
            for member in inherited {
                let target = self.site.target(
                    self.route,
                    &crate::validation::ReferenceTarget::Item {
                        item: member.reference.clone(),
                    },
                )?;
                write!(
                    html,
                    "<li><a href=\"{}\"><code>{}</code></a></li>",
                    escape(&target),
                    escape(&member.item.name)
                )
                .unwrap();
            }
            html.push_str("</ul>");
        }
        Ok(html)
    }
    fn heading_id(&mut self, attributes: &Attributes, label: &str) -> String {
        super::anchors::heading_id(
            &mut self.identifiers,
            self.page.anchor_prefix.as_deref(),
            attributes,
            label,
        )
    }

    fn page_navigation(&self) -> String {
        if self.headings.is_empty() {
            return "<aside class=\"page-toc page-toc-empty\"><nav aria-label=\"Page\"><a class=\"back-to-top\" href=\"\">Back to top</a></nav></aside>".into();
        }
        let mut html = String::from(
            "<aside class=\"page-toc\"><nav aria-label=\"On this page\"><details class=\"toc-disclosure\" open><summary>On this page</summary><ul><li class=\"toc-back-to-top\"><a class=\"back-to-top\" href=\"\">Back to top</a></li>",
        );
        for (level, identifier, title) in &self.headings {
            write!(
                html,
                "<li class=\"toc-level-{level}\"><a href=\"#{}\">{}</a></li>",
                escape(&percent_encoding::utf8_percent_encode(identifier, FRAGMENT).to_string()),
                escape(title)
            )
            .unwrap();
        }
        html.push_str("</ul></details></nav></aside>");
        html
    }

    fn reference(&self, kind: ReferenceKind, spelling: &str) -> Result<String, SiteError> {
        let reference = self
            .resolved
            .and_then(|d| {
                d.references
                    .iter()
                    .find(|r| r.kind == kind && r.spelling == spelling)
            })
            .ok_or(SiteError::Evidence)?;
        if self.document_route != self.route
            && let crate::validation::ReferenceTarget::Anchor { fragment } = &reference.target
        {
            // Embedded headings link to their method page to avoid ambiguous local anchors.
            let fragment = self
                .page
                .anchor_prefix
                .as_ref()
                .map_or_else(|| fragment.clone(), |prefix| format!("{prefix}-{fragment}"));
            return Ok(format!(
                "{}#{}",
                self.site.url(self.route, self.document_route),
                crate::site::encode(&fragment)
            ));
        }
        if let crate::validation::ReferenceTarget::Anchor { fragment } = &reference.target
            && let Some(anchor) = &self.page.anchor_prefix
        {
            return Ok(format!(
                "#{}",
                crate::site::encode(&format!("{anchor}-{fragment}"))
            ));
        }
        self.site.target(self.route, &reference.target)
    }
    fn image_attributes(&self, spelling: &str) -> Result<String, SiteError> {
        let reference = self
            .resolved
            .and_then(|document| {
                document.references.iter().find(|reference| {
                    reference.kind == ReferenceKind::Image && reference.spelling == spelling
                })
            })
            .ok_or(SiteError::Evidence)?;
        match &reference.target {
            crate::validation::ReferenceTarget::Asset { asset, .. } => Ok(format!(
                "{}{}",
                image_dimensions(self.site, &asset.fingerprint.value)?,
                self.images.attributes(
                    self.site,
                    self.route,
                    &asset.fingerprint.value,
                    ImageRole::Content,
                    self.standalone
                )?
            )),
            _ => Ok(String::new()),
        }
    }
    fn image(&self, image: &Inline, sized: bool, lightbox: bool) -> Result<String, SiteError> {
        let Inline::Image {
            alt,
            target,
            attributes,
            title,
            ..
        } = image
        else {
            return Err(SiteError::Evidence);
        };
        let url = escape(&self.reference(ReferenceKind::Image, target)?);
        let description = plain(alt);
        let mut html = String::new();
        if lightbox {
            let label = if description.is_empty() {
                "Enlarge image".into()
            } else {
                format!("Enlarge image: {description}")
            };
            write!(html, "<a class=\"figure-lightbox-link\" data-figure-lightbox href=\"{url}\" aria-label=\"{}\">", escape(&label)).unwrap();
        }
        write!(
            html,
            "<img src=\"{url}\" alt=\"{}\"{}{}",
            escape(&description),
            self.image_attributes(target)?,
            id(attributes)
        )
        .unwrap();
        if let Some(title) = title {
            write!(html, " title=\"{}\"", escape(title)).unwrap();
        }
        if sized {
            let dimensions: String = ["width", "height"]
                .into_iter()
                .filter_map(|property| {
                    let value = crate::documents::figures::attribute(attributes, property)?;
                    let value = crate::documents::figures::dimension(value)?;
                    Some(format!("{property}:{value};"))
                })
                .collect();
            if !dimensions.is_empty() {
                write!(html, " style=\"{}\"", escape(&dimensions)).unwrap();
            }
        }
        html.push('>');
        if lightbox {
            html.push_str("</a>");
        }
        Ok(html)
    }

    fn figure_lightbox(&self, attributes: &Attributes) -> bool {
        let setting = self.page.document.and_then(|document| {
            crate::assembly::citations::metadata(&document.document, "lightbox")
        });
        let value = match setting {
            Some(MetadataValue::Scalar { raw, .. }) if raw == "false" => return false,
            Some(MetadataValue::Scalar { value, .. }) => Some(value.as_str()),
            _ => None,
        };
        let has_class = |name| attributes.classes.iter().any(|class| class.value == name);
        !has_class("nolightbox")
            && (has_class("lightbox") || matches!(value, Some("true" | "auto")))
    }

    fn numbered_caption(&self, id: Option<&str>, caption: &[Inline]) -> Result<String, SiteError> {
        let mut text = self
            .site
            .local_cross_reference_label(self.resolved, id)
            .map(|s| escape(&s))
            .unwrap_or_default();
        let content = self.inlines(caption)?;
        if !text.is_empty() && !content.trim().is_empty() {
            text.push_str(&escape(self.page.crossref().delimiter()));
            text.push(' ');
        }
        text.push_str(content.trim_end());
        Ok(text)
    }

    fn authored_figure(
        &mut self,
        identifier: Option<&str>,
        alignment: FigureAlignment,
        columns: Option<std::num::NonZeroU8>,
        caption: bool,
        location: Option<CaptionLocation>,
        blocks: &[Block],
    ) -> Result<String, SiteError> {
        let alignment = match alignment {
            FigureAlignment::Left => "left",
            FigureAlignment::Center => "center",
            FigureAlignment::Right => "right",
        };
        let mut html =
            format!("<figure class=\"article-figure authored-figure figure-{alignment}\"");
        if let Some(id) = identifier {
            write!(html, " id=\"{}\"", escape(id)).unwrap();
        }
        html.push('>');
        let start = html.len();
        let (body, caption) = if caption {
            match blocks.split_last() {
                Some((Block::Paragraph { inlines, .. }, body)) => (body, Some(inlines.as_slice())),
                _ => return Err(SiteError::Evidence),
            }
        } else {
            (blocks, None)
        };
        if let Some(columns) = columns {
            write!(
                html,
                "<div class=\"figure-panel\" style=\"--figure-columns:{columns}\">"
            )
            .unwrap();
        }
        for block in body {
            if let Block::Paragraph { inlines, .. } = block {
                match inlines.as_slice() {
                    [image @ Inline::Image { attributes, .. }] => {
                        html.push_str(&self.image(
                            image,
                            true,
                            self.figure_lightbox(attributes),
                        )?);
                        continue;
                    }
                    [
                        Inline::Link {
                            inlines,
                            target,
                            title,
                            attributes,
                            ..
                        },
                    ] if matches!(inlines.as_slice(), [Inline::Image { .. }]) => {
                        write!(
                            html,
                            "<a href=\"{}\"{}",
                            escape(&self.reference(ReferenceKind::Link, target)?),
                            id(attributes)
                        )
                        .unwrap();
                        if let Some(title) = title {
                            write!(html, " title=\"{}\"", escape(title)).unwrap();
                        }
                        write!(html, ">{}</a>", self.image(&inlines[0], true, false)?).unwrap();
                        continue;
                    }
                    _ => {}
                }
            }
            html.push_str(&self.blocks(std::slice::from_ref(block))?);
        }
        if columns.is_some() {
            html.push_str("</div>");
        }
        let text = self.numbered_caption(identifier, caption.unwrap_or_default())?;
        if !text.is_empty() {
            super::outputs::figcaption(
                &mut html,
                start,
                &text,
                location.or_else(|| self.page.guide.as_ref()?.figure_location),
            );
        }
        html.push_str("</figure>");
        Ok(html)
    }

    fn inlines(&self, inlines: &[Inline]) -> Result<String, SiteError> {
        let mut html = String::new();
        for inline in inlines {
            match inline {
                Inline::Styled { style, inlines, .. } => {
                    let tag = match style {
                        InlineStyle::Conditional(visibility) => {
                            if visibility.html {
                                html.push_str(&self.inlines(inlines)?);
                            }
                            continue;
                        }
                        InlineStyle::Aside => "span class=\"aside\" role=\"note\"",
                        InlineStyle::Keyboard => "kbd",
                        InlineStyle::Superscript => "sup",
                        InlineStyle::Subscript => "sub",
                        InlineStyle::SmallCaps => "span class=\"small-caps\"",
                    };
                    write!(
                        html,
                        "<{tag}>{}</{}>",
                        self.inlines(inlines)?,
                        tag.split(' ').next().unwrap()
                    )
                    .unwrap();
                }
                Inline::Citation { raw, inlines, .. } => {
                    if inlines.is_empty() {
                        html.push_str(&escape(raw));
                    } else {
                        html.push_str(&self.inlines(inlines)?);
                    }
                }
                Inline::Math {
                    latex, fallback, ..
                } => html.push_str(&super::math::render(
                    self.math_context,
                    latex,
                    fallback.as_deref(),
                    false,
                )),
                Inline::Text { value, .. } => html.push_str(&escape(value)),
                Inline::Space { .. } | Inline::SoftBreak { .. } => html.push(' '),
                Inline::HardBreak { .. } => html.push_str("<br>"),
                Inline::NonbreakingSpace { .. } => html.push_str("&nbsp;"),
                Inline::Emphasis { inlines, .. } => {
                    write!(html, "<em>{}</em>", self.inlines(inlines)?).unwrap()
                }
                Inline::Strong { inlines, .. } => {
                    write!(html, "<strong>{}</strong>", self.inlines(inlines)?).unwrap()
                }
                Inline::Strikeout { inlines, .. } => {
                    write!(html, "<del>{}</del>", self.inlines(inlines)?).unwrap()
                }
                Inline::Computed {
                    language,
                    expression,
                    span,
                } => {
                    if let Some(value) = super::computed(self.page, *span)? {
                        html.push_str(&escape(&value));
                    } else {
                        write!(
                            html,
                            "<code>{{{}}} {}</code>",
                            escape(language),
                            escape(expression)
                        )
                        .unwrap();
                    }
                }
                Inline::Code { value, .. } => {
                    write!(html, "<code>{}</code>", escape(value)).unwrap()
                }
                Inline::Link {
                    inlines,
                    target,
                    attributes,
                    title,
                    ..
                } => write!(
                    html,
                    "<a href=\"{}\"{}{}{}>{}</a>",
                    escape(&self.reference(ReferenceKind::Link, target)?),
                    id(attributes),
                    crate::documents::footnotes::reference_role(attributes)
                        .map_or_else(String::new, |role| format!(" role=\"{role}\"")),
                    title
                        .as_ref()
                        .map(|t| format!(" title=\"{}\"", escape(t)))
                        .unwrap_or_default(),
                    self.inlines(inlines)?
                )
                .unwrap(),
                image @ Inline::Image { .. } => html.push_str(&self.image(image, false, false)?),
                Inline::CrossReference {
                    key, number_only, ..
                } => {
                    let text = escape(&self.site.cross_reference_label(
                        self.resolved,
                        key,
                        *number_only,
                    )?);
                    if self.page.crossref().hyperlink == Some(false) {
                        html.push_str(&text);
                    } else {
                        let href = self.reference(ReferenceKind::CrossReference, key)?;
                        write!(
                            html,
                            r#"<a class="cross-reference" href="{}">{text}</a>"#,
                            escape(&href)
                        )
                        .unwrap();
                    }
                }
                Inline::SemanticReference { target, .. } => write!(
                    html,
                    "<a href=\"{}\"><code>{}</code></a>",
                    escape(&self.reference(ReferenceKind::Semantic, target)?),
                    escape(target)
                )
                .unwrap(),
                Inline::AutoLink { target, .. } => write!(
                    html,
                    "<a href=\"{}\">{}</a>",
                    escape(&self.reference(ReferenceKind::Link, target)?),
                    escape(target)
                )
                .unwrap(),
                Inline::Unsupported {
                    source_kind, raw, ..
                } => {
                    let label = unsupported_rd_label(source_kind);
                    write!(
                        html,
                        "<span class=\"unsupported\">{}</span>",
                        escape(label.as_deref().unwrap_or(raw))
                    )
                    .unwrap()
                }
            }
        }
        Ok(html)
    }
    fn tabset(&mut self, attributes: &Attributes, blocks: &[Block]) -> Result<String, SiteError> {
        let level = blocks
            .iter()
            .filter_map(|block| match block {
                Block::Heading { level, .. } => Some(*level),
                _ => None,
            })
            .min();
        let mut html = format!("<div class=\"panel-tabset\"{}", id(attributes));
        if let Some(group) = attributes
            .key_values
            .iter()
            .find(|pair| pair.key.value == "group")
        {
            write!(
                html,
                " data-tabset-group=\"{}\"",
                escape(&group.value.value)
            )
            .unwrap();
        }
        html.push('>');
        let mut start = 0;
        let mut panel_open = false;
        for (index, block) in blocks.iter().enumerate() {
            let Block::Heading {
                level: heading_level,
                attributes,
                inlines,
                ..
            } = block
            else {
                continue;
            };
            if Some(*heading_level) != level {
                continue;
            }
            html.push_str(&self.blocks(&blocks[start..index])?);
            if panel_open {
                html.push_str("</section>");
            }
            let label = plain(inlines);
            let identifier = self.heading_id(attributes, &label);
            let active = attributes
                .classes
                .iter()
                .any(|class| class.value == "active");
            let heading_level = (*heading_level + self.heading_offset).clamp(1, 6);
            write!(html, "<section class=\"tabset-panel\"><h{heading_level} class=\"tabset-heading\" id=\"{}\" data-tab-active=\"{active}\"", escape(&identifier)).unwrap();
            if let Some(icon) = attributes
                .key_values
                .iter()
                .find(|pair| pair.key.value == "icon")
            {
                self.tab_icons.insert(icon.value.value.clone());
                write!(html, " data-tab-icon=\"{}\"", escape(&icon.value.value)).unwrap();
            }
            write!(
                html,
                ">{}{}{}</h{heading_level}>",
                self.site
                    .heading_aliases(self.route, Some(&identifier), &label, false),
                self.cross_reference_prefix(
                    attributes.identifier.as_ref().map(|id| id.value.as_str())
                ),
                self.inlines(inlines)?
            )
            .unwrap();
            panel_open = true;
            start = index + 1;
        }
        html.push_str(&self.blocks(&blocks[start..])?);
        if panel_open {
            html.push_str("</section>");
        }
        html.push_str("</div>");
        Ok(html)
    }

    fn callout(
        &mut self,
        html: &mut String,
        kind: crate::ir::CalloutKind,
        attributes: &Attributes,
        blocks: &[Block],
    ) -> Result<(), SiteError> {
        use super::callout::{Title, option, split};
        use crate::ir::CalloutKind;
        let label = self.site.local_cross_reference_label(
            self.resolved,
            attributes.identifier.as_ref().map(|id| id.value.as_str()),
        );
        if !super::callout::is_quarto(attributes) {
            let title = label.unwrap_or_else(|| format!("{kind:?}"));
            write!(
                html,
                "<aside class=\"callout\"{}><p><strong>{}</strong></p>{}</aside>",
                id(attributes),
                escape(&title),
                self.blocks(blocks)?
            )
            .unwrap();
            return Ok(());
        }
        let (title, body) = split(attributes, blocks);
        let mut anchor = String::new();
        let title = match title {
            Some(Title::Text(text)) => escape(text),
            Some(Title::Heading(attrs, inlines)) => {
                let identifier = self.heading_id(attrs, &plain(inlines));
                anchor = format!(" id=\"{}\"", escape(&identifier));
                self.inlines(inlines)?
            }
            None => String::new(),
        };
        let title = match label {
            Some(label) if !title.is_empty() => format!(
                "{}{} {title}",
                escape(&label),
                escape(self.page.crossref().delimiter())
            ),
            Some(label) => escape(&label),
            None if title.is_empty() => format!("{kind:?}"),
            None => title,
        };
        let setting = |key, global| {
            option(attributes, key).or_else(|| {
                let document = self.page.document?;
                match crate::assembly::citations::metadata(&document.document, global)? {
                    MetadataValue::Scalar { value, .. } => Some(value.as_str()),
                    _ => None,
                }
            })
        };
        let appearance = match setting("appearance", "callout-appearance") {
            Some("simple") => "simple",
            Some("minimal") => "minimal",
            _ => "default",
        };
        let icon = if appearance == "minimal" || setting("icon", "callout-icon") == Some("false") {
            ""
        } else {
            match kind {
                CalloutKind::Note => "ⓘ",
                CalloutKind::Tip => "✧",
                CalloutKind::Warning => "⚠",
                CalloutKind::Important => "❗",
                CalloutKind::Caution => "⛔",
            }
        };
        let (tag, header, open) = match option(attributes, "collapse") {
            Some("true") => ("details", "summary", ""),
            Some("false") => ("details", "summary", " open"),
            _ => ("aside", "div", ""),
        };
        write!(html, "<{tag} class=\"callout callout-{appearance}\"{}{open}><{header} class=\"callout-title\"{anchor}>", id(attributes)).unwrap();
        if !icon.is_empty() {
            write!(html, "<span aria-hidden=\"true\">{icon}</span> ").unwrap();
        }
        write!(html, "{title}</{header}>{}</{tag}>", self.blocks(body)?).unwrap();
        Ok(())
    }

    fn blocks(&mut self, blocks: &[Block]) -> Result<String, SiteError> {
        let mut html = String::new();
        let mut rd_usage = false;
        let mut authored_heading = 1;
        let mut iter = blocks.iter().peekable();
        while let Some(block) = iter.next() {
            let annotations =
                super::annotations::pair(self.page.document, block, iter.peek().copied());
            if super::annotations::visibility(block).is_some_and(|v| !v.html) {
                if annotations.is_some() {
                    iter.next();
                }
                continue;
            }
            if let Some(notes) = &annotations
                && notes.mode != "none"
            {
                write!(
                    html,
                    "<div class=\"annotated-code\" data-annotations=\"{}\">",
                    notes.mode
                )
                .unwrap();
            }
            if let Block::Heading {
                level: 2, inlines, ..
            } = block
            {
                rd_usage = plain(inlines) == "Usage"
                    && self.page.document.is_some_and(|document| {
                        matches!(&document.source_format, crate::ir::DocumentFormat::Extracted { name } if name == "rd")
                    });
            }
            match block {
                Block::Embed { target, kind, .. } => html.push_str(&self.embed(target, kind)?),
                Block::ApiDocumentation {
                    item,
                    selection,
                    identifier,
                    ..
                } => {
                    html.push_str(&self.api_documentation(
                        item,
                        selection,
                        identifier,
                        (authored_heading + self.heading_offset + 1).min(6),
                    )?);
                }
                Block::Component {
                    attributes, blocks, ..
                } => {
                    if self.standalone && self.site.components_enabled {
                        let name =
                            crate::components::name(attributes).ok_or(SiteError::Evidence)?;
                        let bundle = self.site.components.get(name).ok_or(SiteError::Evidence)?;
                        let prefix = bundle.prefix(name);
                        let module = self
                            .site
                            .url(self.route, &format!("{prefix}{}", bundle.module));
                        let styles: Vec<_> = bundle
                            .stylesheets
                            .iter()
                            .map(|s| self.site.url(self.route, &format!("{prefix}{s}")))
                            .collect();
                        write!(html, "<div class=\"diplodocus-component\"{} data-component-module=\"{}\" data-component-styles=\"{}\"", id(attributes), escape(&module), escape(&serde_json::to_string(&styles).map_err(|_| SiteError::Evidence)?)).unwrap();
                        if let Some(props) =
                            crate::components::props(attributes).map_err(|_| SiteError::Evidence)?
                        {
                            write!(html, " data-component-props=\"{}\"", escape(props)).unwrap();
                        }
                        let (loading, min_height) = crate::components::loading_options(attributes)
                            .map_err(|_| SiteError::Evidence)?;
                        if let Some(height) = min_height {
                            write!(
                                html,
                                " style=\"--diplodocus-component-default-min-height:{height}\""
                            )
                            .unwrap();
                        }
                        html.push('>');
                        if let Some(message) = loading {
                            write!(
                                html,
                                "<div data-component-loading role=\"status\" hidden>{}</div>",
                                escape(message)
                            )
                            .unwrap();
                        }
                        write!(
                            html,
                            "<div data-component-fallback>{}</div></div>",
                            self.blocks(blocks)?
                        )
                        .unwrap();
                    } else {
                        write!(
                            html,
                            "<div{}>{}</div>",
                            id(attributes),
                            self.blocks(blocks)?
                        )
                        .unwrap();
                    }
                }
                Block::Tabset {
                    attributes, blocks, ..
                } => {
                    html.push_str(&self.tabset(attributes, blocks)?);
                }
                Block::Container {
                    kind: DocumentContainerKind::Theorem { proof, named },
                    identifier,
                    blocks,
                    ..
                } => {
                    let (name, body) = super::theorem_parts(*named, blocks)?;
                    let label = if *proof {
                        "Proof".to_owned()
                    } else {
                        self.site
                            .local_cross_reference_label(self.resolved, identifier.as_deref())
                            .ok_or(SiteError::Evidence)?
                    };
                    let class = if *proof { "theorem proof" } else { "theorem" };
                    write!(html, r#"<div class="{class}""#).unwrap();
                    if let Some(id) = identifier {
                        write!(html, r#" id="{}""#, escape(id)).unwrap();
                    }
                    write!(
                        html,
                        r#"><p class="theorem-title"><strong>{}</strong>"#,
                        escape(&label)
                    )
                    .unwrap();
                    if !name.is_empty() {
                        write!(html, " ({})", self.inlines(name)?).unwrap();
                    }
                    html.push_str("</p>");
                    html.push_str(&self.blocks(body)?);
                    html.push_str("</div>");
                }
                Block::Container {
                    kind: DocumentContainerKind::CaptionedTable { location },
                    identifier,
                    blocks,
                    ..
                } => {
                    let id = identifier.as_deref().ok_or(SiteError::Evidence)?;
                    let (body, caption) = crate::documents::tables::split_panel(blocks);
                    write!(
                        html,
                        r#"<figure class="captioned-table" id="{}">"#,
                        escape(id)
                    )
                    .unwrap();
                    let start = html.len();
                    html.push_str(&self.blocks(body)?);
                    let text = self.numbered_caption(Some(id), caption)?;
                    let location = location
                        .or_else(|| self.page.guide.as_ref()?.table_location)
                        .unwrap_or(CaptionLocation::Top);
                    super::outputs::figcaption(&mut html, start, &text, Some(location));
                    html.push_str("</figure>");
                }
                Block::Container {
                    kind: DocumentContainerKind::TablePanel { columns, location },
                    identifier,
                    blocks,
                    ..
                } => {
                    let id = identifier.as_deref().ok_or(SiteError::Evidence)?;
                    let (tables, caption) = crate::documents::tables::split_panel(blocks);
                    write!(html, r#"<figure class="table-panel" id="{}">"#, escape(id)).unwrap();
                    let start = html.len();
                    write!(
                        html,
                        r#"<div class="layout-grid" style="--layout-columns:{columns}">"#
                    )
                    .unwrap();
                    for (index, block) in tables.iter().enumerate() {
                        let Some((
                            child,
                            Block::Table {
                                caption,
                                rows,
                                alignments,
                                layout,
                                ..
                            },
                        )) = crate::documents::tables::subtable(block)
                        else {
                            return Err(SiteError::Evidence);
                        };
                        html.push_str("<div class=\"layout-cell\"");
                        if let Some(child) = child {
                            write!(html, " id=\"{}\"", escape(child)).unwrap();
                        }
                        html.push('>');
                        let marker = format!("({})", self.page.crossref().panel(index));
                        self.table(
                            &mut html,
                            caption,
                            rows,
                            alignments,
                            layout.as_ref(),
                            Some((&marker, "")),
                        )?;
                        html.push_str("</div>");
                    }
                    html.push_str("</div>");
                    let text = self.numbered_caption(Some(id), caption)?;
                    super::outputs::figcaption(
                        &mut html,
                        start,
                        &text,
                        location.or_else(|| self.page.guide.as_ref()?.table_location),
                    );
                    html.push_str("</figure>");
                }
                Block::Container {
                    kind:
                        DocumentContainerKind::AuthoredFigure {
                            columns,
                            alignment,
                            caption,
                            location,
                        },
                    identifier,
                    blocks,
                    ..
                } => html.push_str(&self.authored_figure(
                    identifier.as_deref(),
                    *alignment,
                    *columns,
                    *caption,
                    *location,
                    blocks,
                )?),
                Block::Container {
                    kind,
                    identifier,
                    blocks,
                    span,
                } => {
                    if *kind == DocumentContainerKind::QmdFootnotes && blocks.is_empty() {
                        continue;
                    }
                    let (tag, class) = match kind {
                        DocumentContainerKind::LayoutGrid { .. } => ("div", "layout-grid"),
                        DocumentContainerKind::LayoutCell => ("div", "layout-cell"),
                        DocumentContainerKind::MarginNote => ("aside", "column-margin"),
                        DocumentContainerKind::PageColumn => ("div", "column-page"),
                        DocumentContainerKind::ScreenColumn => ("div", "column-screen"),
                        DocumentContainerKind::Conditional { html: false, .. } => continue,
                        DocumentContainerKind::Conditional { html: true, .. } => {
                            ("div", "content-visible")
                        }
                        DocumentContainerKind::CrossReference => ("div", "cross-reference-target"),
                        DocumentContainerKind::Disclosure { .. } => ("details", "disclosure"),
                        DocumentContainerKind::DefinitionList => ("dl", "definition-list"),
                        DocumentContainerKind::DefinitionTerm => ("dt", "definition-term"),
                        DocumentContainerKind::Definition => ("dd", "definition-body"),
                        DocumentContainerKind::Figure => ("figure", "article-figure"),
                        DocumentContainerKind::AuthoredFigure { .. }
                        | DocumentContainerKind::Theorem { .. }
                        | DocumentContainerKind::CaptionedTable { .. }
                        | DocumentContainerKind::TablePanel { .. } => {
                            unreachable!("authored panel rendered above")
                        }
                        DocumentContainerKind::Footnotes | DocumentContainerKind::QmdFootnotes => {
                            ("section", "footnotes")
                        }
                        DocumentContainerKind::Footnote => ("div", "footnote"),
                        DocumentContainerKind::QmdFootnote { .. } => {
                            ("div", "footnote qmd-footnote")
                        }
                        DocumentContainerKind::Bibliography => ("div", "bibliography"),
                        DocumentContainerKind::BibliographyEntry => ("div", "bibliography-entry"),
                        DocumentContainerKind::GeneratedChunk => ("div", "code-cell"),
                        DocumentContainerKind::GeneratedOutput => ("div", "code-output"),
                    };
                    write!(
                        html,
                        "<{tag} class=\"{class}\"{}{}>",
                        identifier
                            .as_ref()
                            .map(|id| format!(" id=\"{}\"", escape(id)))
                            .unwrap_or_default(),
                        match kind {
                            DocumentContainerKind::LayoutGrid { columns } =>
                                format!(" style=\"--layout-columns:{columns}\""),
                            DocumentContainerKind::Disclosure { open: true } => " open".into(),
                            _ => String::new(),
                        }
                    )
                    .unwrap();
                    let number = self
                        .site
                        .local_cross_reference_label(self.resolved, identifier.as_deref());
                    if *kind == DocumentContainerKind::CrossReference
                        && let [
                            Block::Table {
                                caption,
                                rows,
                                alignments,
                                layout,
                                ..
                            },
                        ] = blocks.as_slice()
                    {
                        self.table(
                            &mut html,
                            caption,
                            rows,
                            alignments,
                            layout.as_ref(),
                            number
                                .as_deref()
                                .map(|label| (label, self.page.crossref().delimiter())),
                        )?;
                        write!(html, "</{tag}>").unwrap();
                        continue;
                    }
                    if !matches!(
                        kind,
                        DocumentContainerKind::Figure | DocumentContainerKind::GeneratedOutput
                    ) && !(*kind == DocumentContainerKind::CrossReference && blocks.is_empty())
                        && let Some(number) = &number
                    {
                        write!(
                            html,
                            "<p class=\"cross-reference-label\">{}</p>",
                            escape(number)
                        )
                        .unwrap();
                    }
                    if matches!(
                        kind,
                        DocumentContainerKind::Footnotes | DocumentContainerKind::QmdFootnotes
                    ) {
                        html.push_str("<h2>Notes</h2>");
                    }
                    if let DocumentContainerKind::QmdFootnote { number } = kind {
                        write!(html, "<span class=\"footnote-number\">{number}.</span>").unwrap();
                    }
                    if *kind == DocumentContainerKind::Footnote
                        && let Some(number) =
                            identifier.as_ref().and_then(|id| id.rsplit('-').next())
                    {
                        write!(
                            html,
                            "<span class=\"footnote-number\">{}.</span>",
                            escape(number)
                        )
                        .unwrap();
                    }
                    let navigation = self.document_navigation;
                    if matches!(
                        kind,
                        DocumentContainerKind::GeneratedChunk
                            | DocumentContainerKind::GeneratedOutput
                    ) {
                        self.document_navigation = false;
                    }
                    if let DocumentContainerKind::Disclosure { .. } = kind {
                        let Some((Block::Paragraph { inlines, .. }, body)) = blocks.split_first()
                        else {
                            return Err(SiteError::Evidence);
                        };
                        write!(
                            html,
                            "<summary>{}</summary>{}",
                            self.inlines(inlines)?,
                            self.blocks(body)?
                        )
                        .unwrap();
                    } else if *kind == DocumentContainerKind::GeneratedOutput {
                        let options = self.page.prepared_cell(*span).map(|p| &p.options);
                        let mut slots = Vec::new();
                        let mut figures = 0;
                        for block in blocks {
                            let slot = if let Block::CodeBlock { source, .. } = block {
                                render_preformatted_text(source)
                            } else if let Some(options) = options
                                && let Block::Paragraph { inlines, .. } = block
                                && let [image @ Inline::Image { .. }] = inlines.as_slice()
                            {
                                let slot = super::outputs::figure(
                                    self.page.crossref(),
                                    &self.image(image, false, false)?,
                                    options,
                                    figures,
                                    None,
                                );
                                figures += 1;
                                slot
                            } else {
                                self.blocks(std::slice::from_ref(block))?
                            };
                            slots.push(slot);
                        }
                        html.push_str(&super::outputs::group(slots, options, figures));
                    } else if *kind == DocumentContainerKind::Figure {
                        if let Some(number) = number {
                            let (body, caption) = match blocks.split_last() {
                                Some((Block::Paragraph { inlines, .. }, body))
                                    if !body.is_empty() =>
                                {
                                    (body, Some(inlines))
                                }
                                _ => (blocks.as_slice(), None),
                            };
                            html.push_str(&self.blocks(body)?);
                            write!(html, "<figcaption>{}", escape(&number)).unwrap();
                            if let Some(caption) = caption {
                                write!(html, ": {}", self.inlines(caption)?).unwrap();
                            }
                            html.push_str("</figcaption>");
                        } else {
                            if let Some(first) = blocks.first() {
                                html.push_str(&self.blocks(std::slice::from_ref(first))?);
                            }
                            if blocks.len() > 1 {
                                write!(
                                    html,
                                    "<figcaption>{}</figcaption>",
                                    self.blocks(&blocks[1..])?
                                )
                                .unwrap();
                            }
                        }
                    } else {
                        html.push_str(&self.blocks(blocks)?);
                    }
                    self.document_navigation = navigation;
                    write!(html, "</{tag}>").unwrap();
                }
                Block::DisplayMath {
                    latex, fallback, ..
                } => html.push_str(&super::math::render(
                    self.math_context,
                    latex,
                    fallback.as_deref(),
                    true,
                )),
                Block::Paragraph { inlines, .. } => {
                    write!(html, "<p>{}</p>", self.inlines(inlines)?).unwrap()
                }
                Block::Heading {
                    level,
                    attributes,
                    inlines,
                    span,
                } => {
                    authored_heading = *level;
                    let level = (*level + self.heading_offset).clamp(1, 6);
                    let label = plain(inlines);
                    let section_number = self
                        .document_navigation
                        .then(|| self.page.section_number(*span))
                        .flatten();
                    let anchor = if self.document_navigation && level > 1 {
                        let identifier = self.heading_id(attributes, &label);
                        if self.page.guide.is_none()
                            || !crate::documents::guide::has_class(attributes, "unlisted")
                        {
                            let title = section_number.and_then(Option::as_deref).map_or_else(
                                || label.clone(),
                                |number| format!("{number} {label}"),
                            );
                            self.headings.push((level, identifier.clone(), title));
                        }
                        Some(identifier)
                    } else if self.document_navigation {
                        attributes.identifier.as_ref().map(|id| id.value.clone())
                    } else {
                        None
                    };
                    let identifier = anchor
                        .as_ref()
                        .map(|id| format!(" id=\"{}\"", escape(id)))
                        .unwrap_or_default();
                    let aliases = if self.document_navigation {
                        self.site
                            .heading_aliases(self.route, anchor.as_deref(), &label, false)
                    } else {
                        String::new()
                    };
                    let prefix = match section_number {
                        Some(Some(number)) => {
                            format!("<span class=\"section-number\">{number}</span> ")
                        }
                        Some(None) => String::new(),
                        None => self.cross_reference_prefix(anchor.as_deref()),
                    };
                    write!(
                        html,
                        "<h{level}{identifier}>{aliases}{}{}</h{level}>",
                        prefix,
                        self.inlines(inlines)?
                    )
                    .unwrap();
                }
                Block::BlockQuote { blocks, .. } => {
                    write!(html, "<blockquote>{}</blockquote>", self.blocks(blocks)?).unwrap()
                }
                Block::List { ordered, items, .. } => {
                    let tag = if *ordered { "ol" } else { "ul" };
                    write!(html, "<{tag}>").unwrap();
                    for item in items {
                        html.push_str("<li>");
                        if let Some(checked) = item.checked {
                            write!(
                                html,
                                "<input type=\"checkbox\" disabled{} aria-label=\"Task\">",
                                if checked { " checked" } else { "" }
                            )
                            .unwrap();
                        }
                        html.push_str(&self.blocks(&item.blocks)?);
                        html.push_str("</li>");
                    }
                    write!(html, "</{tag}>").unwrap();
                }
                Block::ThematicBreak { .. } => html.push_str("<hr>"),
                Block::CodeBlock {
                    presentation,
                    source,
                    language,
                    span,
                    ..
                } => {
                    let julia_doctest = language
                        .as_deref()
                        .is_some_and(|l| l.starts_with("jldoctest"));
                    let hidden: Vec<_> = self
                        .page
                        .document
                        .into_iter()
                        .flat_map(|d| &d.provenance)
                        .filter_map(|p| match &p.activity {
                            ProvenanceActivity::ApiExamples {
                                language, examples, ..
                            } if language == "julia" => Some(examples),
                            _ => None,
                        })
                        .flatten()
                        .filter(|e| {
                            span.start <= e.span.start
                                && e.span.end <= span.end
                                && e.options.get("output").is_some_and(|v| v == "false")
                        })
                        .map(|e| e.source.as_str())
                        .collect();
                    let hidden_source = hidden.join("\n");
                    let source = if hidden.is_empty() {
                        source
                    } else {
                        &hidden_source
                    };
                    let language = if julia_doctest {
                        Some("julia")
                    } else {
                        language.as_deref()
                    };
                    html.push_str(&if rd_usage {
                        self.highlighter.render_signature(source, language)
                    } else {
                        self.present_code(
                            source,
                            language,
                            presentation.as_deref().cloned().unwrap_or_default(),
                            annotations.as_ref(),
                        )
                    });
                }
                Block::CodeCell(cell) => {
                    html.push_str(&self.code_cell(cell, annotations.as_ref(), None)?)
                }
                Block::Table {
                    caption,
                    rows,
                    alignments,
                    layout,
                    ..
                } => {
                    self.table(&mut html, caption, rows, alignments, layout.as_ref(), None)?;
                }
                Block::Callout {
                    kind,
                    attributes,
                    blocks,
                    ..
                } => self.callout(&mut html, *kind, attributes, blocks)?,
                Block::Unsupported {
                    source_kind, raw, ..
                } => {
                    html.push_str("<div class=\"unsupported\">");
                    if let Some(label) = unsupported_rd_label(source_kind) {
                        write!(html, "<p>{}</p>", escape(&label)).unwrap();
                    } else {
                        html.push_str("<p>Unsupported content</p>");
                        html.push_str(&render_preformatted_text(raw));
                    }
                    html.push_str("</div>");
                }
            }
            if let Some(notes) = annotations {
                let list = iter.next().expect("paired annotation list");
                if notes.mode != "none" {
                    html.push_str(&self.blocks(std::slice::from_ref(list))?);
                    html.push_str("</div>");
                }
            }
        }
        Ok(html)
    }
    fn table(
        &mut self,
        html: &mut String,
        caption: &[Inline],
        rows: &[TableRow],
        alignments: &[TableAlignment],
        layout: Option<&TableLayout>,
        label: Option<(&str, &str)>,
    ) -> Result<(), SiteError> {
        let widths = layout.and_then(|layout| {
            if layout.column_widths.is_empty() {
                return None;
            }
            layout
                .column_widths
                .iter()
                .map(|width| {
                    width
                        .parse::<f64>()
                        .ok()
                        .filter(|value| value.is_finite() && *value > 0.0)
                })
                .collect::<Option<Vec<_>>>()
        });
        let location = layout
            .and_then(|l| l.location)
            .or_else(|| self.page.guide.as_ref()?.table_location);
        let mut text = String::new();
        if let Some((label, separator)) = label {
            text.push_str(&escape(label));
            if !caption.is_empty() {
                text.push_str(&escape(separator));
                text.push(' ');
            }
        }
        text.push_str(&self.inlines(caption)?);
        let margin = !text.is_empty() && location == Some(CaptionLocation::Margin);
        if margin {
            html.push_str("<figure class=\"captioned-table\">");
        }
        let start = html.len();
        if widths.is_some() {
            html.push_str("<div class=\"document-table-scroll\" tabindex=\"0\"><table class=\"document-table document-table-sized\">");
        } else {
            html.push_str("<table class=\"document-table\" tabindex=\"0\">");
        }
        if !margin && !text.is_empty() {
            let style = if location == Some(CaptionLocation::Bottom) {
                r#" style="caption-side:bottom""#
            } else {
                ""
            };
            write!(html, "<caption{style}>{text}</caption>").unwrap();
        }
        if let Some(widths) = &widths {
            let maximum = widths.iter().copied().fold(0.0, f64::max);
            let total: f64 = widths.iter().map(|value| value / maximum).sum();
            html.push_str("<colgroup>");
            for value in widths {
                let percent = (value / maximum) / total * 100.0;
                write!(html, "<col style=\"width:{percent:.6}%\">").unwrap();
            }
            html.push_str("</colgroup>");
        }
        for row in rows {
            html.push_str("<tr>");
            let tag = if row.header { "th" } else { "td" };
            for (column, cell) in row.cells.iter().enumerate() {
                let column = cell.layout.as_ref().map_or(column, |layout| layout.column);
                let alignment = match alignments.get(column) {
                    Some(TableAlignment::Left) => " class=\"align-left\"",
                    Some(TableAlignment::Center) => " class=\"align-center\"",
                    Some(TableAlignment::Right) => " class=\"align-right\"",
                    _ => "",
                };
                write!(html, "<{tag}{alignment}").unwrap();
                if let Some(layout) = &cell.layout {
                    if layout.row_span.get() > 1 {
                        write!(html, " rowspan=\"{}\"", layout.row_span).unwrap();
                    }
                    if layout.column_span.get() > 1 {
                        write!(html, " colspan=\"{}\"", layout.column_span).unwrap();
                    }
                }
                write!(html, ">{}</{tag}>", self.blocks(&cell.blocks)?).unwrap();
            }
            html.push_str("</tr>");
        }
        html.push_str("</table>");
        if widths.is_some() {
            html.push_str("</div>");
        }
        if margin {
            super::outputs::figcaption(html, start, &text, location);
            html.push_str("</figure>");
        }
        Ok(())
    }

    fn cross_reference_prefix(&self, id: Option<&str>) -> String {
        self.site
            .local_cross_reference_label(self.resolved, id)
            .map_or_else(String::new, |label| format!("{}: ", escape(&label)))
    }

    fn code_default(&self, key: &str) -> Option<&str> {
        let document = self.page.document?;
        match crate::assembly::citations::metadata(&document.document, key)? {
            MetadataValue::Scalar { value, .. } => Some(value),
            _ => None,
        }
    }

    fn cell_source(
        &self,
        cell: &CodeCell,
        source: &str,
        annotations: Option<&super::annotations::Annotations>,
    ) -> String {
        let code = self.present_code(
            source,
            cell.language.as_deref(),
            cell.presentation(),
            annotations,
        );
        let setting = |key| {
            cell.scalar_option(key)
                .map(String::as_str)
                .or_else(|| self.code_default(key))
        };
        let open = match setting("code-fold") {
            Some("true") => "",
            Some("show") => " open",
            _ => return code,
        };
        let summary = escape(setting("code-summary").unwrap_or("Code"));
        format!("<details class=\"code-fold\"{open}><summary>{summary}</summary>{code}</details>")
    }

    fn present_code(
        &self,
        source: &str,
        language: Option<&str>,
        mut settings: crate::ir::CodePresentation,
        annotations: Option<&super::annotations::Annotations>,
    ) -> String {
        // An embedded cell keeps its own options but belongs to the host page's controls.
        let guide = self
            .site
            .pages
            .get(self.route)
            .and_then(|page| page.guide.as_ref());
        let overflow = settings
            .overflow
            .or_else(|| guide.and_then(|guide| guide.code_overflow));
        let source_block = |code: String| {
            let class = match overflow {
                Some(crate::ir::CodeOverflow::Wrap) => "code-source code-overflow-wrap",
                Some(crate::ir::CodeOverflow::Scroll) => "code-source code-overflow-scroll",
                None if self.standalone && guide.is_some_and(|guide| guide.code_tools) => {
                    "code-source"
                }
                None => return code,
            };
            format!(r#"<div class="{class}">{code}</div>"#)
        };
        if let Some(diagram) = &settings.diagram
            && let Some(image) = diagram_image(source, language, &diagram.alt)
        {
            if diagram.echo {
                return source_block(self.highlighter.render(source, language)) + &image;
            }
            return image;
        }
        if settings.line_numbers.is_none()
            && settings.start.is_none()
            && let Some(value) = self.code_default("code-line-numbers")
        {
            settings.line_numbers = value.parse().ok();
        }
        let (source, markers) = match annotations {
            Some(notes) => (notes.source.as_str(), notes.markers.as_slice()),
            None => (source, &[][..]),
        };
        source_block(
            self.highlighter
                .presented(source, language, &settings, markers),
        )
    }

    fn embed(&mut self, target: &str, kind: &EmbedKind) -> Result<String, SiteError> {
        use super::embeds::{self, Selection};
        use crate::documents::embeds::{Video, video};
        if let EmbedKind::Video {
            title,
            label,
            width,
            height,
            aspect: (w, h),
            start,
        } = kind
        {
            let url = self.reference(ReferenceKind::Link, target)?;
            let width = width
                .or_else(|| height.and_then(|height| height.checked_mul(*w)?.checked_div(*h)))
                .map(|width| format!("{width}px"))
                .unwrap_or_else(|| "100%".into());
            let attrs = format!(
                r#"class="embedded-video" style="width:{width};aspect-ratio:{w}/{h}" title="{}" aria-label="{}""#,
                escape(title),
                escape(label)
            );
            return Ok(match video(target).ok_or(SiteError::Evidence)? {
                Video::File => {
                    let time = start.map(|s| format!("#t={s}")).unwrap_or_default();
                    format!(
                        r#"<video {attrs} controls preload="metadata" playsinline src="{}{time}"><a href="{}">{}</a></video>"#,
                        escape(&url),
                        escape(&url),
                        escape(title)
                    )
                }
                Video::Player(mut player) => {
                    if let Some(start) = start
                        && player.starts_with("https://www.youtube-nocookie.com/")
                    {
                        write!(player, "?start={start}").unwrap();
                    }
                    format!(
                        r#"<iframe {attrs} src="{}" loading="lazy" referrerpolicy="strict-origin-when-cross-origin" allowfullscreen></iframe>"#,
                        escape(&player)
                    )
                }
            });
        }
        match embeds::select(self.site, self.resolved, target)? {
            Selection::Notebook(cells) => {
                let mut html = String::new();
                for cell in cells {
                    let (source, output) = embeds::visibility(kind, &cell.outputs);
                    html.push_str("<div class=\"code-cell\">");
                    if source {
                        html.push_str(&self.present_code(
                            &cell.source,
                            Some(&cell.language),
                            Default::default(),
                            None,
                        ));
                    }
                    if output {
                        for value in &cell.outputs {
                            match value {
                                NotebookOutput::Text { text } => {
                                    html.push_str(&render_console_output(text))
                                }
                                NotebookOutput::Image { media_type, data } => {
                                    write!(
                                        html,
                                        r#"<img class="notebook-image" alt="Notebook output" src="data:{};base64,{}">"#,
                                        escape(media_type),
                                        escape(data)
                                    ).unwrap()
                                }
                            }
                        }
                    }
                    html.push_str("</div>");
                }
                Ok(html)
            }
            Selection::Page {
                route,
                page,
                ordinal,
            } => {
                let mut renderer = Renderer {
                    page,
                    resolved: page.resolved,
                    document_route: route,
                    headings: Vec::new(),
                    identifiers: BTreeSet::new(),
                    document_navigation: false,
                    tab_icons: self.tab_icons,
                    ..*self
                };
                renderer.code_cell(&page.cells[ordinal].cell, None, Some(kind))
            }
        }
    }

    fn code_cell(
        &mut self,
        cell: &CodeCell,
        annotations: Option<&super::annotations::Annotations>,
        embed: Option<&EmbedKind>,
    ) -> Result<String, SiteError> {
        let mut html = String::new();
        let executed = self.page.executed;
        let (mut view, options) = if let Some(page) = executed {
            let record = page
                .record()
                .cell_at(cell.span)
                .ok_or(SiteError::Evidence)?;
            (
                present_cell(&page.record().page, record).map_err(|_| SiteError::Evidence)?,
                Some(&record.options),
            )
        } else if let Some(prepared) = self.page.prepared_cell(cell.span) {
            (
                present_prepared_cell(self.page.mode, prepared),
                Some(&prepared.options),
            )
        } else {
            return Ok(self.cell_source(cell, &cell.source, annotations));
        };
        if let Some(kind) = embed {
            super::embeds::restrict(&mut view, kind);
        }
        let label = options
            .and_then(|o| o.label.value.as_ref())
            .or_else(|| cell.identifier.as_ref().map(|s| &s.value))
            .filter(|_| embed.is_none());
        let mut source = view.source.map(|source| {
            self.cell_source(
                cell,
                &source.iter().map(|s| s.text.as_str()).collect::<String>(),
                annotations,
            )
        });
        if let Some(listing) = super::outputs::listing(
            self.page.crossref(),
            self.site,
            self.resolved,
            cell,
            embed.is_some(),
        ) {
            html.push_str("<div class=\"cross-reference-target\"");
            if let Some(id) = listing.id {
                write!(html, " id=\"{}\"", escape(id)).unwrap();
            }
            html.push('>');
            if let Some(code) = source.take() {
                write!(
                    html,
                    "<p class=\"cross-reference-label\">{}</p>{code}",
                    escape(&listing.title)
                )
                .unwrap();
            }
            html.push_str("</div>");
        }
        write!(
            html,
            "<div class=\"code-cell\"{}>",
            label
                .map(|s| format!(" id=\"{}\"", escape(s)))
                .unwrap_or_default()
        )
        .unwrap();
        let number = self
            .site
            .local_cross_reference_label(self.resolved, label.map(String::as_str));
        if cell.subtables.is_empty()
            && let Some(number) = number.as_deref()
        {
            write!(
                html,
                "<p class=\"cross-reference-label\">{}</p>",
                escape(number)
            )
            .unwrap();
        }
        if let Some(code) = source {
            html.push_str(&code);
        }
        let mut figure = 0;
        let mut tables = super::outputs::TableCaptions::new(
            self.page.crossref(),
            options,
            cell,
            embed.is_some(),
        );
        let mut slots = Vec::new();
        for output in view.outputs {
            let mut slot = String::new();
            let page = executed.ok_or(SiteError::Evidence)?;
            if let Some(representation) = page.representation(output.owning_cell, output.slot, 0) {
                match representation {
                    ValidatedRepresentationRef::Text(text) => {
                        slot.push_str(&render_console_output(text))
                    }
                    ValidatedRepresentationRef::Markdown(value) => {
                        // Executed output must not become part of the document's navigation.
                        self.document_navigation = false;
                        let output = self.blocks(&tables.markdown(value.blocks()));
                        self.document_navigation = true;
                        slot.push_str(&output?);
                    }
                    ValidatedRepresentationRef::Html(value) => {
                        slot.push_str(&self.html_nodes(&tables.html(value.nodes()))?)
                    }
                    ValidatedRepresentationRef::Asset(asset) => {
                        let options = options.ok_or(SiteError::Evidence)?;
                        let image = format!(
                            "<img src=\"{}\" alt=\"{}\"{}{}>",
                            escape(&self.site.url(
                                self.route,
                                &self.site.asset_route(&asset.reference.fingerprint.value)?
                            )),
                            escape(options.fig_alt.value.as_deref().unwrap_or("")),
                            image_dimensions(self.site, &asset.reference.fingerprint.value)?,
                            self.images.attributes(
                                self.site,
                                self.route,
                                &asset.reference.fingerprint.value,
                                ImageRole::Content,
                                self.standalone
                            )?
                        );
                        let panel = cell.subfigures.get(figure).filter(|_| embed.is_none());
                        slot = super::outputs::figure(
                            self.page.crossref(),
                            &image,
                            options,
                            figure,
                            panel.map(String::as_str),
                        );
                        figure += 1;
                    }
                }
            } else if let CellOutputKind::Error {
                name,
                message,
                traceback,
            } = &output.output.kind
            {
                slot.push_str(&render_console_output(&format!(
                    "{name}: {message}\n{}",
                    traceback.join("\n")
                )));
            } else {
                slot.push_str("<p class=\"unsupported\">Unsupported cell output</p>");
            }
            slots.push(slot);
        }
        if tables.grouped() {
            html.push_str("<figure class=\"table-panel\">");
        }
        let start = html.len();
        html.push_str(&super::outputs::group(slots, options, figure));
        if let Some(caption) = tables.group_caption(number) {
            super::outputs::figcaption(
                &mut html,
                start,
                &escape(&caption),
                options.and_then(|o| o.presentation.as_ref()?.table_location),
            );
        }
        if tables.grouped() {
            html.push_str("</figure>");
        }
        html.push_str("</div>");
        Ok(html)
    }
    fn html_nodes(&self, nodes: &[HtmlNode]) -> Result<String, SiteError> {
        let mut html = String::new();
        for node in nodes {
            match node {
                HtmlNode::Text(text) => html.push_str(&escape(text)),
                HtmlNode::Element {
                    name,
                    attributes,
                    children,
                } => {
                    write!(html, "<{name}").unwrap();
                    if name == "table" {
                        html.push_str(" class=\"document-table\" tabindex=\"0\"");
                    }
                    for (key, value) in attributes {
                        let value = match value {
                            HtmlAttribute::Text(value) => value.clone(),
                            HtmlAttribute::Asset(asset) => self.site.url(
                                self.route,
                                &self.site.asset_route(&asset.reference.fingerprint.value)?,
                            ),
                        };
                        write!(html, " {key}=\"{}\"", escape(&value)).unwrap();
                    }
                    if name == "img"
                        && !attributes.contains_key("width")
                        && !attributes.contains_key("height")
                        && let Some(HtmlAttribute::Asset(asset)) = attributes.get("src")
                    {
                        html.push_str(&image_dimensions(
                            self.site,
                            &asset.reference.fingerprint.value,
                        )?);
                    }
                    if name == "img"
                        && let Some(HtmlAttribute::Asset(asset)) = attributes.get("src")
                    {
                        html.push_str(&self.images.attributes(
                            self.site,
                            self.route,
                            &asset.reference.fingerprint.value,
                            ImageRole::Content,
                            self.standalone,
                        )?);
                    }
                    html.push('>');
                    html.push_str(&self.html_nodes(children)?);
                    if !matches!(name.as_str(), "br" | "hr" | "img") {
                        write!(html, "</{name}>").unwrap();
                    }
                }
            }
        }
        Ok(html)
    }
}

fn diagram_image(source: &str, language: Option<&str>, alt: &str) -> Option<String> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let svg = match language? {
        "mermaid" => charts_rs::mermaid_to_svg(source),
        "dot" | "graphviz" => charts_rs::dot_to_svg(source),
        _ => return None,
    }
    .ok()?;
    roxmltree::Document::parse(&svg).ok()?;
    // Keep SVG markup isolated from the page DOM, including links, styles and IDs.
    Some(format!(
        r#"<img class="diagram" alt="{}" src="data:image/svg+xml;base64,{}">"#,
        escape(alt),
        STANDARD.encode(svg)
    ))
}

fn render_console_output(text: &str) -> String {
    format!(
        "<div class=\"code-output\">{}</div>",
        render_preformatted_text(text)
    )
}

fn unsupported_rd_label(source_kind: &str) -> Option<String> {
    // Older snapshots may store the entire Rd file in each unsupported node.
    source_kind
        .strip_prefix("rd-")
        .map(|kind| format!("[Unsupported Rd: {kind}]"))
}

pub(super) fn plain(nodes: &[Inline]) -> String {
    nodes
        .iter()
        .map(|node| match node {
            Inline::Math {
                latex, fallback, ..
            } => fallback.as_ref().unwrap_or(latex).clone(),
            Inline::Styled {
                style: InlineStyle::Conditional(ContentVisibility { html: false, .. }),
                ..
            } => String::new(),
            Inline::Computed { expression, .. } => expression.clone(),
            Inline::Text { value, .. } | Inline::Code { value, .. } => value.clone(),
            Inline::SemanticReference { target, .. } => target.clone(),
            Inline::CrossReference { key, .. } => format!("@{key}"),
            Inline::Emphasis { inlines, .. }
            | Inline::Strong { inlines, .. }
            | Inline::Styled { inlines, .. }
            | Inline::Citation { inlines, .. }
            | Inline::Strikeout { inlines, .. }
            | Inline::Link { inlines, .. } => plain(inlines),
            Inline::Image { alt, .. } => plain(alt),
            Inline::Unsupported {
                source_kind, raw, ..
            } => unsupported_rd_label(source_kind).unwrap_or_else(|| raw.clone()),
            _ => " ".into(),
        })
        .collect()
}
const STYLE: &str = concat!(
    include_str!("assets/styles/base.css"),
    include_str!("assets/styles/layout.css"),
    include_str!("assets/styles/navigation.css"),
    include_str!("assets/styles/search.css"),
    include_str!("assets/styles/content.css"),
    include_str!("assets/styles/home.css"),
);
const NAV_SCRIPT: &str = include_str!("navigation.js");
const THEME_SCRIPT: &str = include_str!("theme.js");
const SEARCH_TRIGGER: &str = r#"<button type="button" class="site-search" aria-label="Search documentation" title="Search documentation" aria-haspopup="dialog">
  <svg aria-hidden="true" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round">
    <circle cx="10.5" cy="10.5" r="6.5"></circle>
    <path d="m16 16 4 4"></path>
  </svg>
</button>"#;
const SEARCH_DIALOG: &str = r#"<dialog class="search-dialog" aria-label="Search documentation">
  <form role="search">
    <label class="visually-hidden" for="search">Search documentation</label>
    <input id="search" type="search" placeholder="Search documentation" autocomplete="off" aria-controls="search-results" autofocus>
    <button type="button" class="search-close" aria-label="Close search">×</button>
  </form>
  <div class="search-feedback">
    <p role="status"></p>
    <button type="button" class="search-retry" hidden>Retry</button>
  </div>
  <ul id="search-results"></ul>
</dialog>"#;
const SEARCH: &str = include_str!("search.js");
const ASK_AI: &str = include_str!("ask_ai.js");
const ASK_AI_MARKDOWN: &str = include_str!("assets/markdown-it/markdown-it.mjs");
const ASK_AI_STYLE: &str = include_str!("assets/styles/ask-ai.css");
const ASK_AI_TRIGGER: &str = concat!(
    r#"<button type="button" class="site-ask-ai" aria-label="Ask AI" title="Ask AI" aria-haspopup="dialog" hidden>
 "#,
    include_str!("assets/ask-ai-icon.svg"),
    r#"  <span>Ask AI</span>
</button>"#
);
const ASK_AI_DIALOG: &str = concat!(
    r#"
  <div class="ask-ai-heading">
    <h2>"#,
    include_str!("assets/ask-ai-icon.svg"),
    r#"<span>Ask AI</span></h2>
    <button type="button" class="ask-ai-reset" hidden>New chat</button>
    <button type="button" class="ask-ai-close" aria-label="Close Ask AI">×</button>
  </div>
  <div class="ask-ai-conversation" role="region" aria-label="Conversation" tabindex="0" hidden></div>
  <div class="ask-ai-compose">
    <p class="ask-ai-status" role="status"></p>
    <form class="ask-ai-input">
      <label class="visually-hidden" for="diplodocus-ask-ai-question">Question about the docs</label>
      <textarea id="diplodocus-ask-ai-question" placeholder="Ask a question about the docs" rows="2" maxlength="2000" required autofocus></textarea>
      <div class="ask-ai-actions">
        <button type="submit" class="ask-ai-send" aria-label="Send question" title="Send question">
          <svg aria-hidden="true" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 19V5m-7 7 7-7 7 7"/></svg>
        </button>
        <button type="button" class="ask-ai-stop" aria-label="Stop" title="Stop" hidden>
          <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24" fill="currentColor"><rect x="5" y="5" width="14" height="14" rx="2"/></svg>
        </button>
      </div>
    </form>
    <p class="ask-ai-note">AI answers can be wrong. Check the linked sources.</p>
  </div>
"#
);
