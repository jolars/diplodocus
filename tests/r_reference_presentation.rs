mod support;

use diplodocus::assembly::assemble_workspace;
use diplodocus::rendering::{RenderedSite, render_site};
use diplodocus::site::Site;
use diplodocus::snapshots::Snapshot;
use diplodocus::validation::resolve_workspace;

fn render_with_repository(settings: &str) -> RenderedSite {
    let root = support::shared_r_workspace();
    root.write(
        "core/diplodocus.yaml",
        root.read("core/diplodocus.yaml")
            .replace("path: \"../r\"", &format!("path: \"../r\"\n    {settings}")),
    );
    let sources = assemble_workspace(root.path().join("core/diplodocus.yaml")).unwrap();
    let snapshot = Snapshot::from_sources(&sources, &resolve_workspace(&sources).unwrap()).unwrap();
    let artifact = tempfile::tempdir().unwrap();
    let path = artifact.path().join("snapshot.sqlite");
    snapshot.publish(&path).unwrap();
    drop(sources);
    drop(snapshot);
    drop(root);
    let loaded = Snapshot::load(&path).unwrap();
    render_site(&Site::new(&loaded).unwrap()).unwrap()
}

fn html<'a>(rendered: &'a RenderedSite, path: &str) -> &'a str {
    std::str::from_utf8(&rendered.files()[path].bytes).unwrap()
}

#[test]
fn reference_titles_routes_introductions_and_summaries_survive_without_sources() {
    let rendered = render_with_repository(
        "url: \"https://github.com/example/shared\"\n    revision: \"release/v1\"",
    );
    for name in ["fit", "fit.default", "fit.model"] {
        let page = html(&rendered, &format!("packages/r/reference/{name}.html"));
        assert!(page.contains("<title>Fit a Model · Shared R help</title>"));
        assert_eq!(page.matches("<h1>").count(), 1);
        assert!(page.contains("<h1>Fit a Model</h1>"));
        assert!(page.contains(&format!("<p class=\"api-name\"><code>{name}</code></p>")));
        assert!(
            page.find("Fit a model with class-specific arguments.")
                .unwrap()
                < page.find(">Usage</h2>").unwrap()
        );
        assert_eq!(
            page.matches("<pre data-signature class=\"syntax-code\" tabindex=\"0\">")
                .count(),
            3
        );
        assert!(page.contains("<span class=\"syntax-"));
        assert!(page.contains("src=\"../../../assets/code.js\""));
        assert!(page.contains("https://github.com/example/shared/blob/release%2Fv1/man/fit.Rd"));
        assert!(page.contains("https://github.com/example/shared/blob/release%2Fv1/R/shared.R"));
    }
    let index = html(&rendered, "packages/r/reference/index.html");
    assert!(index.contains("<h1>Reference</h1>"));
    assert!(index.contains("href=\"fit.html\"><code>fit</code></a>"));
    assert!(index.contains("Fit a Model"));
    assert!(index.contains("Fit a model with class-specific arguments."));
    let summaries = index
        .split("<ul class=\"reference-topics\">")
        .nth(1)
        .unwrap();
    assert!(!summaries.contains("fit.default"));
    assert!(!summaries.contains("fit.model"));
    assert_eq!(summaries.matches("Compose Euler Diagrams").count(), 1);
    assert!(
        rendered
            .files()
            .contains_key("packages/r/reference/eulergram-compose.html")
    );
}

#[test]
fn source_links_honor_templates_and_require_an_appropriate_origin_and_revision() {
    let rendered = render_with_repository(
        "revision: \"v1\"\n    source-link-template: \"https://forge.example/project/{kind}/{revision}/{path}#L{line}\"",
    );
    let page = html(&rendered, "packages/r/reference/fit.html");
    assert!(page.contains("https://forge.example/project/blob/v1/R/shared.R"));
    assert!(page.contains("https://forge.example/project/blob/v1/man/fit.Rd"));
    assert!(!page.contains("#L1"));
    for settings in [
        "",
        "url: \"https://github.com/example/shared\"",
        "url: \"https://forge.example/shared\"\n    revision: \"v1\"",
        "revision: \"v1\"\n    source-link-template: \"javascript:{revision}/{path}\"",
    ] {
        let rendered = render_with_repository(settings);
        assert!(
            !html(&rendered, "packages/r/reference/fit.html").contains("class=\"source-links\"")
        );
    }
}

#[test]
fn formatted_titles_and_route_collisions_remain_distinct() {
    let root = support::shared_r_workspace();
    root.write(
        "r/man/fit.Rd",
        root.read("r/man/fit.Rd")
            .replace("\\title{Fit a Model}", "\\title{Fit a \\emph{Model}}"),
    );
    root.write(
        "r/R/extra.R",
        "`a/b` <- function() NULL\n`a|b` <- function() NULL\nindex <- function() NULL\n",
    );
    root.write(
        "r/NAMESPACE",
        root.read("r/NAMESPACE") + "\nexport(\"a/b\", \"a|b\", index)\n",
    );
    // Distinct topic files can have names that normalize to the same route stem.
    root.write(
        "r/man/second.Rd",
        "\\name{a|b}\\alias{a|b}\\title{Extra}\\usage{`a|b`()}\\description{Additional function.}",
    );
    root.write(
        "r/man/a-b.Rd",
        "\\name{a/b}\\alias{a/b}\\title{Extra}\\usage{`a/b`()}\\description{Additional function.}",
    );
    root.write("r/man/index.Rd", "\\name{index}\\alias{index}\\title{Extra}\\usage{index()}\\description{Additional function.}");
    let sources = assemble_workspace(root.path().join("core/diplodocus.yaml")).unwrap();
    let snapshot = Snapshot::from_sources(&sources, &resolve_workspace(&sources).unwrap()).unwrap();
    let rendered = render_site(&Site::new(&snapshot).unwrap()).unwrap();
    assert!(
        html(&rendered, "packages/r/reference/fit.html").contains("<h1>Fit a <em>Model</em></h1>")
    );
    let routes: Vec<_> = rendered
        .files()
        .keys()
        .filter(|path| path.starts_with("packages/r/reference/a-b-") && path.ends_with(".html"))
        .collect();
    assert_eq!(routes.len(), 2);
    assert!(html(&rendered, "packages/r/reference/index.html").contains("<h1>Reference</h1>"));
    assert!(
        rendered
            .files()
            .keys()
            .any(|path| path.starts_with("packages/r/reference/index-"))
    );
}

#[test]
fn introduction_precedes_the_maintained_signature_when_rd_omits_usage() {
    let root = support::shared_r_workspace();
    root.write("r/man/fit.Rd", root.read("r/man/fit.Rd").replace("\\usage{\nfit(x, ...)\n\\method{fit}{default}(x, y, ...)\n\\method{fit}{model}(x, weights = NULL, ...)\n}\n", ""));
    let sources = assemble_workspace(root.path().join("core/diplodocus.yaml")).unwrap();
    let snapshot = Snapshot::from_sources(&sources, &resolve_workspace(&sources).unwrap()).unwrap();
    let rendered = render_site(&Site::new(&snapshot).unwrap()).unwrap();
    let page = html(&rendered, "packages/r/reference/fit.html");
    assert!(
        page.find("Fit a model with class-specific arguments.")
            .unwrap()
            < page.find("<pre").unwrap()
    );
}

#[test]
fn authored_reference_overviews_keep_their_content() {
    let root = support::shared_r_workspace();
    root.write("core/diplodocus.yaml", root.read("core/diplodocus.yaml") + "content:\n  - id: \"reference\"\n    owner: \"rfoo\"\n    repository: \"r\"\n    path: \"docs\"\n    mount: \"reference\"\n    format: \"gfm\"\n    execution:\n      mode: \"never\"\n");
    root.write(
        "r/docs/index.md",
        "# Custom reference\n\nStart with [`rfoo::fit`].\n",
    );
    let sources = assemble_workspace(root.path().join("core/diplodocus.yaml")).unwrap();
    let snapshot = Snapshot::from_sources(&sources, &resolve_workspace(&sources).unwrap()).unwrap();
    let rendered = render_site(&Site::new(&snapshot).unwrap()).unwrap();
    let page = html(&rendered, "packages/r/reference/index.html");
    assert!(page.contains("<h1>Custom reference</h1>"));
    assert!(page.contains("href=\"fit.html\"><code>rfoo::fit</code></a>"));
    assert!(!page.contains("class=\"reference-topics\""));
}

#[test]
fn inferred_r_site_keeps_reference_routes_and_uses_package_navigation() {
    let root = support::shared_r_workspace();
    let package = root.path().join("r");
    let binary = env!("CARGO_BIN_EXE_diplodocus");
    let command = |args: &[&str]| {
        std::process::Command::new(binary)
            .current_dir(&package)
            .args(args)
            .output()
            .unwrap()
    };
    let missing = command(&["check", "--config", "diplodocus.yaml"]);
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stderr).contains("could not read configuration"));

    root.write("r/docs/index.md", "# Welcome\n\nA custom R homepage.\n");
    root.write(
        "r/vignettes/example.Rmd",
        "---\ntitle: Example vignette\n---\n\nA worked example.\n",
    );
    let written = command(&["build", "--output", "site"]);
    assert!(
        written.status.success(),
        "{}",
        String::from_utf8_lossy(&written.stderr)
    );
    let package_name = root
        .read("r/DESCRIPTION")
        .lines()
        .find_map(|line| line.strip_prefix("Package: "))
        .unwrap()
        .to_owned();
    let base = format!("r/site/packages/{package_name}");
    let home = root.read("r/site/index.html");
    assert!(home.contains("A custom R homepage."));
    assert!(home.contains(">Reference</a>"));
    assert!(home.contains(">Articles</a>"));
    assert!(home.contains("aria-label=\"Vignettes\""));
    assert!(home.contains("aria-label=\"Overview\""));
    assert!(home.contains("aria-label=\"API reference\""));
    assert!(
        root.read(format!("{base}/index.html"))
            .contains("http-equiv=\"refresh\"")
    );
    assert!(
        root.read(format!("{base}/vignettes/index.html"))
            .contains("Example vignette")
    );
    assert!(
        root.read(format!("{base}/reference/index.html"))
            .contains("reference-topics")
    );
}
