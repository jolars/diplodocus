use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn git(root: &Path, args: &[&str]) {
    let output = Command::new("git")
        .current_dir(root)
        .args([
            "-c",
            "user.name=Release Test",
            "-c",
            "user.email=release@example.test",
            "-c",
            "tag.gpgSign=false",
            "-c",
            "commit.gpgSign=false",
        ])
        .args(args)
        .output()
        .unwrap();
    successful(output);
}

fn cli(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_diplodocus"))
        .current_dir(root)
        .arg("--no-progress")
        .args(args)
        .output()
        .unwrap()
}

fn successful(output: Output) {
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn tag(root: &Path, name: &str) {
    git(root, &["add", "alpha", "beta", "guide.md"]);
    git(root, &["commit", "-m", name]);
    git(root, &["tag", "-a", name, "-m", name]);
}

fn record(root: &Path, package: &str, tag: &str) {
    successful(cli(
        root,
        &["release", "record", "--package", package, "--tag", tag],
    ));
}

fn npm_version(root: &Path, package: &str, version: &str) {
    fs::write(
        root.join(package).join("package.json"),
        format!(r#"{{"name":"{package}","version":"{version}","type":"module"}}"#),
    )
    .unwrap();
}

#[test]
#[cfg(unix)]
fn independent_releases_reuse_captures_and_generate_a_detached_site() {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    git(root, &["init", "-q"]);
    for package in ["alpha", "beta"] {
        fs::create_dir(root.join(package)).unwrap();
        npm_version(root, package, "1.0.0");
        fs::write(
            root.join(package).join("index.js"),
            "export function read() {}",
        )
        .unwrap();
    }
    fs::write(
        root.join("guide.md"),
        "# Shared guide\n\n[Alpha](alpha/README.md)\n\n[Release notes](alpha/release-notes.md)\n\n[Beta](beta/README.md)\n",
    )
    .unwrap();
    fs::write(
        root.join("alpha/README.md"),
        "# Alpha\n\nAlpha one\n\n[Shared guide](../guide.md)\n\n[New guide](../new.md)\n\nSee [`api.write`][].\n",
    )
    .unwrap();
    fs::write(root.join("beta/README.md"), "# Beta before publication\n").unwrap();
    tag(root, "alpha-v1.0.0");
    fs::write(
        root.join("beta/index.js"),
        "export function read() {}\nexport function write() {}",
    )
    .unwrap();
    fs::write(
        root.join("beta/README.md"),
        "# Beta\n\nReleased Beta\n\nSee [`alpha@1.0.0::api.read`][].\n",
    )
    .unwrap();
    fs::write(
        root.join("beta/package.json"),
        r#"{"name":"beta","type":"module"}"#,
    )
    .unwrap();
    tag(root, "beta-v2.0.0");
    fs::write(
        root.join("alpha/README.md"),
        "# Alpha\n\nAlpha two\n\n## Updated\n",
    )
    .unwrap();
    npm_version(root, "alpha", "1.1.0");
    fs::write(
        root.join("alpha/index.js"),
        "export function read() {}\nexport function write() {}",
    )
    .unwrap();
    tag(root, "alpha-v1.1.0");
    fs::write(root.join("alpha/README.md"), "# Unconfirmed Alpha\n").unwrap();
    npm_version(root, "alpha", "1.2.0");
    tag(root, "alpha-v1.2.0");
    fs::write(root.join("new.md"), "# New guide\n").unwrap();
    fs::remove_dir_all(root.join("beta")).unwrap();
    fs::write(
        root.join("diplodocus.yaml"),
        r#"
project: {name: Test, repository-url: 'https://github.com/example/releases'}
presentation:
  site-url: https://docs.example.test/
  sidebar: [{link: alpha/README.md}]
  fragment-aliases:
    api/alpha/index.html:
      previous-alpha: {heading: Alpha}
  pages:
    api/alpha/index.html: {robots: noindex}
  home:
    tagline: Releases
    description: Package versions
    guide: guide.html
    actions: [{label: Alpha, path: api/alpha/index.html}]
content:
  - {path: guide.md, mount: ""}
  - {path: new.md, mount: ""}
package-bundles:
  - package: alpha
    mount: api/alpha
    local-override: true
    github-release:
      repository: example/releases
      tag: v1
      asset: docs.sqlite
      revision: '0000000000000000000000000000000000000000'
      sha256: '0000000000000000000000000000000000000000000000000000000000000000'
packages:
  - id: alpha
    name: Alpha
    slug: alpha
    ecosystem: javascript
    path: alpha
    metadata-path: package.json
    targets: [{id: api, extractor: javascript, path: index.js, role: public-api}]
    content:
      - path: release-notes.md
        mount: ""
        generate: {command: [sh, -c, "echo '# Release notes'"]}
    releases: {tag: 'alpha-v{version}', runner: ['./prepare']}
  - id: beta
    name: Beta
    slug: beta
    ecosystem: javascript
    path: beta
    metadata-path: package.json
    targets: [{id: api, extractor: javascript, path: index.js, role: public-api}]
    releases: {tag: 'beta-v{version}', runner: ['./prepare']}
"#,
    )
    .unwrap();
    fs::write(root.join("prepare"), r#"#!/bin/sh
set -eu
printf '%s@%s\n' "$DIPLODOCUS_RELEASE_PACKAGE" "$DIPLODOCUS_RELEASE_VERSION" >> "$DIPLODOCUS_PROJECT_ROOT/preparations"
exec "$@"
"#).unwrap();
    fs::set_permissions(root.join("prepare"), fs::Permissions::from_mode(0o755)).unwrap();
    record(root, "alpha", "alpha-v1.0.0");
    record(root, "beta", "beta-v2.0.0");
    record(root, "beta", "beta-v2.0.0");

    successful(cli(root, &["build", "--releases"]));
    let page = |path| fs::read_to_string(root.join("site").join(path)).unwrap();
    assert!(page("api/alpha/index.html").contains("Alpha one"));
    let first = page("api/alpha/versions/1.0.0/index.html");
    assert!(first.contains("guide.html"));
    assert!(first.contains("new.html"));
    assert!(first.contains(r#"name="robots" content="noindex""#));
    assert!(!page("sitemap.xml").contains("/alpha/versions/1.0.0/index.html"));
    assert!(page("guide.html").contains("api/alpha/versions/1.0.0/index.html"));
    assert!(page("guide.html").contains("api/alpha/versions/1.0.0/release-notes.html"));
    assert!(page("guide.html").contains("packages/beta/versions/2.0.0/index.html"));
    assert!(page("packages/beta/index.html").contains("Released Beta"));
    assert!(page("packages/beta/index.html").contains("alpha/versions/1.0.0/reference/"));
    assert_eq!(
        fs::read_to_string(root.join("preparations")).unwrap(),
        "alpha@1.0.0\nbeta@2.0.0\n"
    );

    record(root, "alpha", "alpha-v1.1.0");
    successful(cli(root, &["build", "--releases"]));
    assert!(page("api/alpha/index.html").contains("Alpha two"));
    assert!(
        page("api/alpha/index.html")
            .contains("https://docs.example.test/api/alpha/versions/1.1.0/index.html")
    );
    assert!(page("api/alpha/versions/1.0.0/index.html").contains("Alpha one"));
    assert!(page("api/alpha/versions/1.0.0/index.html").contains("../1.1.0/index.html"));
    assert!(!root.join("site/api/alpha/versions/1.2.0").exists());
    assert!(!page("assets/search.json").contains("versions/1.0.0"));
    assert_eq!(
        fs::read_to_string(root.join("preparations")).unwrap(),
        "alpha@1.0.0\nbeta@2.0.0\nalpha@1.1.0\n"
    );

    let before = page("api/alpha/index.html");
    git(root, &["tag", "-f", "alpha-v1.1.0", "HEAD"]);
    let failure = cli(root, &["build", "--releases"]);
    assert!(!failure.status.success());
    assert!(String::from_utf8_lossy(&failure.stderr).contains("expected"));
    assert_eq!(page("api/alpha/index.html"), before);
    git(root, &["tag", "-f", "alpha-v1.1.0", "HEAD^"]);
    successful(cli(
        root,
        &["extract", "--releases", "--output", "release.sqlite"],
    ));
    let snapshot = diplodocus::snapshots::Snapshot::load(root.join("release.sqlite")).unwrap();
    let workspace = snapshot.workspace();
    assert_eq!(workspace.packages["beta@2.0.0"].version, None);
    assert_eq!(workspace.package_releases["beta@2.0.0"].version, "2.0.0");
    let resolve = diplodocus::validation::resolve_item;
    assert_eq!(
        resolve(workspace, None, "alpha::api.read").unwrap().package,
        "alpha@1.1.0"
    );
    assert_eq!(
        resolve(workspace, Some("alpha@1.0.0"), "alpha::api.read")
            .unwrap()
            .package,
        "alpha@1.0.0"
    );
    assert_eq!(
        resolve(workspace, Some("beta@2.0.0"), "alpha@1.0.0::api.read")
            .unwrap()
            .package,
        "alpha@1.0.0"
    );
    assert!(resolve(workspace, None, "alpha@1.0.0::api.write").is_err());
    fs::write(root.join("urls.json"), r#"{"format_version":1,"documents":{"api/alpha/versions/1.1.0/index.html":"/alpha-current/"}}"#).unwrap();
    successful(cli(
        root,
        &[
            "generate",
            "--input",
            "release.sqlite",
            "--format",
            "fragments",
            "--url-map",
            "urls.json",
            "--output",
            "fragments",
        ],
    ));
    let fragments = fs::read_to_string(root.join("fragments/assets/documents.json"))
        .or_else(|_| fs::read_to_string(root.join("fragments/documents.json")))
        .unwrap();
    assert!(fragments.contains(r#""release_version""#));
    assert!(
        fs::read_to_string(root.join("fragments/index.html"))
            .unwrap()
            .contains("/alpha-current/")
    );
    assert!(
        fs::read_to_string(root.join("fragments/api/alpha/versions/1.1.0/index.html"))
            .unwrap()
            .contains(r#"id="previous-alpha""#)
    );
    let detached = tempfile::tempdir().unwrap();
    fs::copy(
        root.join("release.sqlite"),
        detached.path().join("release.sqlite"),
    )
    .unwrap();
    successful(cli(
        detached.path(),
        &["generate", "--input", "release.sqlite"],
    ));
    assert_eq!(
        fs::read_to_string(detached.path().join("site/api/alpha/index.html")).unwrap(),
        before
    );
}

#[test]
#[ignore = "native Python and Sphinx guide acceptance"]
fn project_and_package_guides_use_the_tagged_python_runtime() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    git(root, &["init", "-q"]);
    fs::create_dir(root.join("docs")).unwrap();
    fs::write(
        root.join("docs/template.py"),
        "def answer():\n    return 'tagged runtime'\n",
    )
    .unwrap();
    fs::write(
        root.join("docs/pyproject.toml"),
        "[project]\nname = 'demo'\nversion = '1.0.0'\n",
    )
    .unwrap();
    let guide = "# Tagged example\n\n```python run package=demo\nfrom demo import answer\nprint(answer())\n```\n";
    fs::write(root.join("docs/package.md"), guide).unwrap();
    git(root, &["add", "docs"]);
    git(root, &["commit", "-m", "released Python package"]);
    git(root, &["tag", "demo-v1.0.0"]);
    fs::write(
        root.join("docs/template.py"),
        "def answer():\n    return 'development runtime'\n",
    )
    .unwrap();
    fs::write(root.join("docs/project.md"), guide).unwrap();
    fs::write(
        root.join("docs/diplodocus.yaml"),
        r#"
project: {name: Python release guides}
packages:
  - id: demo
    name: Python demo
    slug: demo
    ecosystem: python
    path: .
    metadata-path: pyproject.toml
    targets:
      - {id: api, extractor: python, path: demo, role: public-api}
    releases:
      tag: 'demo-v{version}'
      runner: [sh, -c, 'mkdir demo && cp template.py demo/__init__.py && exec "$@"', prepare]
    content:
      - path: package.md
        mount: ''
        execution: {mode: execute, engine: native}
content:
  - path: project.md
    mount: ''
    execution: {mode: execute, engine: native}
"#,
    )
    .unwrap();
    let docs = root.join("docs");
    record(&docs, "demo", "demo-v1.0.0");
    successful(cli(&docs, &["build", "--releases"]));
    for page in [
        "site/project.html",
        "site/packages/demo/versions/1.0.0/package.html",
    ] {
        let output = fs::read_to_string(docs.join(page)).unwrap();
        assert!(output.contains("tagged runtime"));
        assert!(!output.contains("development runtime"));
    }
}

#[test]
#[ignore = "native R guide and extraction acceptance"]
fn root_r_release_generates_an_article_index_at_every_release_and_alias() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    git(root, &["init", "-q"]);
    fs::create_dir(root.join("R")).unwrap();
    fs::create_dir(root.join("vignettes")).unwrap();
    fs::write(
        root.join("NAMESPACE"),
        "# Generated by roxygen2: do not edit by hand\nexport(answer)\n",
    )
    .unwrap();
    fs::write(
        root.join("R/api.R"),
        "#' An answer\n#' @return An integer.\n#' @export\nanswer <- function() 27L\n\n#' Fit a model\n#' @param x A value.\n#' @export\nfit <- function(x) UseMethod(\"fit\")\n\n#' @rdname fit\n#' @export\nfit.default <- function(x) x\n",
    )
    .unwrap();
    fs::write(
        root.join("vignettes/intro.Rmd"),
        "---\ntitle: Introduction\n---\n\nThis is the article.\n",
    )
    .unwrap();
    for version in ["1.0.0", "2.0.0"] {
        fs::write(root.join("DESCRIPTION"), format!("Package: releasedemo\nVersion: {version}\nTitle: Release Demo\nDescription: A release fixture.\nLicense: MIT\nEncoding: UTF-8\nAuthor: Example Author\nMaintainer: Example Author <author@example.com>\nSuggests: knitr, rmarkdown\nVignetteBuilder: knitr\n")).unwrap();
        git(root, &["add", "DESCRIPTION", "NAMESPACE", "R", "vignettes"]);
        git(root, &["commit", "-m", version]);
        git(root, &["tag", &format!("demo-v{version}")]);
    }
    fs::write(root.join("R/api.R"), "answer <- function() 99L\n").unwrap();
    fs::write(
        root.join("guide.md"),
        "# Shared guide\n\n```r run package=demo\ncat('Released answer', answer(), '\\n')\n```\n",
    )
    .unwrap();
    fs::write(
        root.join("diplodocus.yaml"),
        r#"
project: {name: R release guides}
presentation:
  primary-package: demo
packages:
  - id: demo
    name: R demo
    slug: demo
    ecosystem: r
    path: .
    metadata-path: DESCRIPTION
    r: {documentation: roxygen2}
    targets: [{id: api, extractor: r, path: ., role: public-api}]
    releases: {tag: 'demo-v{version}'}
content:
  - path: guide.md
    mount: ''
    execution: {mode: execute, engine: native}
"#,
    )
    .unwrap();
    record(root, "demo", "demo-v1.0.0");
    record(root, "demo", "demo-v2.0.0");
    let overlap = cli(root, &["build", "--releases", "--output", "vignettes"]);
    assert!(!overlap.status.success());
    assert!(root.join("vignettes/intro.Rmd").is_file());
    successful(cli(root, &["extract", "--releases"]));
    successful(cli(root, &["build", "--releases"]));
    fs::write(
        root.join("urls.json"),
        r#"{"format_version":1,"documents":{"index.html":"/reference/","packages/demo/versions/2.0.0/index.html":"/reference/archive/"}}"#,
    ).unwrap();
    successful(cli(
        root,
        &[
            "generate",
            "--input",
            ".diplodocus/released-documentation.sqlite",
            "--format",
            "fragments",
            "--url-map",
            "urls.json",
            "--output",
            "fragments",
        ],
    ));
    let fragments: serde_json::Value =
        serde_json::from_slice(&fs::read(root.join("fragments/documents.json")).unwrap()).unwrap();
    let documents = fragments["documents"].as_array().unwrap();
    let url = |path| {
        documents.iter().find(|doc| doc["path"] == path).unwrap()["url"]
            .as_str()
            .unwrap()
    };
    assert_eq!(url("index.html"), "/reference/");
    assert_eq!(
        url("packages/demo/versions/2.0.0/index.html"),
        "/reference/archive/"
    );
    let guide = fs::read_to_string(root.join("site/guide.html")).unwrap();
    assert!(guide.contains("Released answer 27"));
    let method = fs::read_to_string(
        root.join("site/packages/demo/versions/2.0.0/reference/fit.default.html"),
    )
    .unwrap();
    assert!(method.contains("../../1.0.0/reference/fit.default.html"));
    for base in [
        "packages/demo/versions/1.0.0",
        "packages/demo/versions/2.0.0",
        "packages/demo",
    ] {
        let articles = root.join(format!("site/{base}/vignettes"));
        let html = fs::read_to_string(articles.join("index.html")).unwrap();
        let (main, _) = html.split_once("</main>").unwrap();
        let (_, main) = main.split_once("<main").unwrap();
        assert_eq!(main.matches(">Introduction<").count(), 1);
        let markdown = fs::read_to_string(articles.join("index.md")).unwrap();
        assert_eq!(markdown.matches("[Introduction]").count(), 1);
    }
}

#[test]
#[cfg(unix)]
fn failed_release_input_checks_leave_no_capture_to_reuse() {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::tempdir().unwrap();
    let root = &temp.path().join("checkout");
    fs::create_dir(root).unwrap();
    git(root, &["init", "-q"]);
    fs::write(root.join("README.md"), "# Exact release\n").unwrap();
    fs::write(root.join("metadata"), "").unwrap();
    git(root, &["add", "README.md", "metadata"]);
    git(root, &["commit", "-m", "release source"]);
    git(root, &["tag", "demo-v1.0.0"]);
    fs::write(
        root.join("diplodocus.yaml"),
        r#"
project: {name: Release checks}
packages:
  - id: demo
    name: Demo
    slug: demo
    ecosystem: cpp
    path: .
    metadata-path: metadata
    targets: []
    releases: {tag: 'demo-v{version}', runner: ['./prepare'], runner-inputs: [input]}
"#,
    )
    .unwrap();
    fs::write(
        root.join("prepare"),
        r#"#!/bin/sh
set -eu
case "$(cat "$DIPLODOCUS_PROJECT_ROOT/mode")" in
  tracked) printf '# Modified release\n' > README.md ;;
  runner) printf changed > "$DIPLODOCUS_PROJECT_ROOT/input" ;;
esac
exec "$@"
"#,
    )
    .unwrap();
    fs::set_permissions(root.join("prepare"), fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(root.join("input"), "original").unwrap();
    record(root, "demo", "demo-v1.0.0");
    let cache = root.join(".diplodocus/cache/releases");
    for (mode, expected) in [
        ("tracked", "modified tracked source files"),
        ("runner", "release runner input changed during extraction"),
    ] {
        fs::write(root.join("mode"), mode).unwrap();
        let result = cli(root, &["build", "--releases"]);
        assert!(!result.status.success());
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(stderr.contains(expected), "{stderr}");
        assert!(!cache.exists() || fs::read_dir(&cache).unwrap().next().is_none());
        fs::write(root.join("input"), "original").unwrap();
    }
    fs::write(root.join("mode"), "clean").unwrap();
    successful(cli(root, &["build", "--releases"]));
    assert_eq!(fs::read_dir(cache).unwrap().count(), 1);

    let moved = temp.path().join("moved");
    fs::rename(root, &moved).unwrap();
    fs::write(moved.join("mode"), "tracked").unwrap();
    successful(cli(&moved, &["build", "--releases"]));
}

#[test]
fn sparse_release_uses_tagged_package_and_separate_collection_root() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    git(root, &["init", "-q"]);
    fs::create_dir(root.join("app")).unwrap();
    fs::create_dir(root.join("docs")).unwrap();
    npm_version(root, "app", "1.0.0");
    fs::write(root.join("app/index.js"), "export function read() {}").unwrap();
    fs::write(root.join("app/README.md"), "# Tagged overview\n").unwrap();
    fs::write(
        root.join("docs/guide.md"),
        "# Tagged guide\n\n[Shared guide](../shared.md)\n",
    )
    .unwrap();
    fs::write(
        root.join("shared.md"),
        "# Shared guide\n\n[Tagged guide](docs/guide.md)\n",
    )
    .unwrap();
    fs::write(
        root.join("diplodocus.yaml"),
        r#"
project: {name: Sparse releases}
repositories:
  - {id: root, path: .}
  - {id: docs, path: docs}
  - {id: app, path: app}
packages:
  - id: app
    name: App
    slug: app
    repository: app
    ecosystem: javascript
    path: .
    metadata-path: package.json
    targets: [{id: api, extractor: javascript, path: index.js, role: public-api}]
    releases: {tag: 'app-v{version}'}
content:
  - {id: guide, owner: app, repository: docs, path: guide.md, mount: ''}
  - {id: shared, repository: root, path: shared.md, mount: ''}
"#,
    )
    .unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-m", "release source"]);
    git(root, &["tag", "app-v1.0.0"]);
    record(root, "app", "app-v1.0.0");
    let source = root.join("app/README.md");
    let output = cli(
        root,
        &["extract", "--releases", "--output", "app/README.md"],
    );
    assert!(!output.status.success());
    assert_eq!(fs::read_to_string(&source).unwrap(), "# Tagged overview\n");
    git(root, &["sparse-checkout", "set", "docs"]);
    assert!(!source.exists());
    successful(cli(root, &["build", "--releases"]));
    let page = root.join("site/packages/app/versions/1.0.0/guide.html");
    assert!(fs::read_to_string(&page).unwrap().contains("Tagged guide"));
    assert!(!source.exists());
    assert!(
        fs::read_to_string(root.join("site/shared.html"))
            .unwrap()
            .contains("packages/app/versions/1.0.0/guide.html")
    );
    git(root, &["sparse-checkout", "set", "app"]);
    assert!(!root.join("docs").exists());
    successful(cli(root, &["build", "--releases", "--no-cache"]));
    assert!(fs::read_to_string(page).unwrap().contains("shared.html"));
}

#[test]
#[ignore = "native Python and Sphinx guide acceptance"]
fn checkout_root_python_and_sibling_examples_use_the_released_module() {
    let dir = tempfile::tempdir().unwrap();
    let root = &dir.path().join("reviewdemo");
    fs::create_dir(root).unwrap();
    git(root, &["init", "-q"]);
    fs::create_dir(root.join("bindings")).unwrap();
    npm_version(root, "bindings", "1.0.0");
    fs::write(root.join("bindings/index.js"), "export function read() {}").unwrap();
    fs::write(
        root.join("bindings/guide.md"),
        "# Binding guide\n\nSee [`demo::reviewdemo.answer`][].\n\n```python run package=demo\nfrom pathlib import Path\nfrom reviewdemo import answer\nprint(answer(), Path('generated.txt').read_text())\n```\n",
    )
    .unwrap();
    fs::write(
        root.join("pyproject.toml"),
        "[project]\nname = 'reviewdemo'\nversion = '1.0.0'\n",
    )
    .unwrap();
    fs::write(
        root.join("__init__.py"),
        "def answer():\n    return 'released sibling'\n",
    )
    .unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-m", "release packages"]);
    git(root, &["tag", "demo-v1.0.0"]);
    git(root, &["tag", "bindings-v1.0.0"]);
    fs::write(
        root.join("__init__.py"),
        "def answer():\n    return 'development sibling'\n",
    )
    .unwrap();
    fs::write(
        root.join("diplodocus.yaml"),
        r#"
project: {name: Sibling guides}
packages:
  - id: demo
    name: Python demo
    slug: demo
    ecosystem: python
    path: .
    metadata-path: pyproject.toml
    targets:
      - {id: api, extractor: python, path: ., role: public-api}
    releases: {tag: 'demo-v{version}'}
  - id: bindings
    name: Bindings
    slug: bindings
    ecosystem: javascript
    path: bindings
    metadata-path: package.json
    targets:
      - {id: api, extractor: javascript, path: index.js, role: public-api}
    releases:
      tag: 'bindings-v{version}'
      runner: [sh, -c, 'printf "owner preparation" > bindings/generated.txt; exec "$@"', prepare]
    content:
      - path: guide.md
        mount: ''
        execution: {mode: execute, engine: native}
"#,
    )
    .unwrap();
    record(root, "demo", "demo-v1.0.0");
    record(root, "bindings", "bindings-v1.0.0");
    successful(cli(root, &["extract", "--releases"]));
    successful(cli(root, &["build", "--releases"]));
    let guide =
        fs::read_to_string(root.join("site/packages/bindings/versions/1.0.0/guide.html")).unwrap();
    assert!(guide.contains("released sibling owner preparation"));
    assert!(!guide.contains("development sibling"));
}

#[test]
#[ignore = "native Julia extraction acceptance"]
fn shared_autodocs_selects_the_latest_confirmed_release() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    git(root, &["init", "-q"]);
    fs::create_dir(root.join("src")).unwrap();
    fs::create_dir(root.join("bindings")).unwrap();
    npm_version(root, "bindings", "1.0.0");
    fs::write(root.join("bindings/index.js"), "export function read() {}").unwrap();
    fs::write(
        root.join("bindings/reference.md"),
        "# Sibling API\n\n```@docs\nReview.answer\n```\n",
    )
    .unwrap();
    fs::write(
        root.join("bindings/index.md"),
        "# Sibling index\n\n```@index\n```\n",
    )
    .unwrap();
    for (version, summary) in [("1.0.0", "Older answer."), ("2.0.0", "Latest answer.")] {
        fs::write(
            root.join("Project.toml"),
            format!("name = \"Review\"\nuuid = \"12345678-1234-1234-1234-123456789abc\"\nversion = \"{version}\"\n"),
        )
        .unwrap();
        fs::write(
            root.join("src/Review.jl"),
            format!("module Review\nexport answer\n\"\"\"{summary}\"\"\"\nanswer() = 42\nend\n"),
        )
        .unwrap();
        git(root, &["add", "src", "Project.toml", "bindings"]);
        git(root, &["commit", "-m", version]);
        git(root, &["tag", &format!("review-v{version}")]);
    }
    git(root, &["tag", "bindings-v1.0.0"]);
    fs::write(
        root.join("guide.md"),
        "# API guide\n\n```@autodocs\nModules = [Review]\n```\n",
    )
    .unwrap();
    fs::write(
        root.join("diplodocus.yaml"),
        r#"
project: {name: Julia release guide}
packages:
  - id: demo
    name: Review
    slug: review
    ecosystem: julia
    path: .
    metadata-path: Project.toml
    targets:
      - {id: api, extractor: julia, path: src/Review.jl, role: public-api}
    releases: {tag: 'review-v{version}'}
  - id: bindings
    name: Bindings
    slug: bindings
    ecosystem: javascript
    path: bindings
    metadata-path: package.json
    targets:
      - {id: api, extractor: javascript, path: index.js, role: public-api}
    releases: {tag: 'bindings-v{version}'}
content:
  - {id: sibling, owner: bindings, path: bindings, mount: manual, format: documenter}
  - {id: guide, path: guide.md, mount: '', format: documenter}
"#,
    )
    .unwrap();
    record(root, "bindings", "bindings-v1.0.0");
    record(root, "demo", "review-v1.0.0");
    record(root, "demo", "review-v2.0.0");
    successful(cli(root, &["build", "--releases"]));
    let guide = fs::read_to_string(root.join("site/guide.html")).unwrap();
    assert!(guide.contains("Latest answer."));
    assert!(!guide.contains("Older answer."));
    let base = root.join("site/packages/bindings/versions/1.0.0/manual");
    assert!(
        fs::read_to_string(base.join("reference.html"))
            .unwrap()
            .contains("Latest answer.")
    );
    assert!(
        fs::read_to_string(base.join("index.html"))
            .unwrap()
            .contains("reference.html#api-")
    );
}

#[test]
fn release_with_project_id_uses_active_project_guides_and_rebuilds_tracked_site() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    git(root, &["init", "-q"]);
    fs::create_dir(root.join("app")).unwrap();
    npm_version(root, "app", "1.0.0");
    fs::write(root.join("app/index.js"), "export function read() {}").unwrap();
    fs::write(root.join("app/README.md"), "# App\n\nTagged app.\n").unwrap();
    git(root, &["add", "app"]);
    git(root, &["commit", "-m", "tagged sources"]);
    git(root, &["tag", "app-v1.0.0"]);
    fs::write(root.join("shared.md"), "# New project guide\n").unwrap();
    fs::write(
        root.join("diplodocus.yaml"),
        r#"
project: {name: Project release}
packages:
  - id: project
    name: App
    slug: app
    ecosystem: javascript
    path: app
    metadata-path: package.json
    targets: [{id: api, extractor: javascript, path: index.js, role: public-api}]
    releases: {tag: 'app-v{version}'}
content:
  - {id: guide, path: shared.md, mount: ''}
"#,
    )
    .unwrap();
    fs::write(root.join("app/README.md"), "# App\n\nReplacement app.\n").unwrap();
    git(
        root,
        &["add", "shared.md", "diplodocus.yaml", "app/README.md"],
    );
    git(root, &["commit", "-m", "current project guide"]);
    git(root, &["replace", "app-v1.0.0", "HEAD"]);
    record(root, "project", "app-v1.0.0");
    fs::create_dir(root.join("temporary-files")).unwrap();
    successful(
        Command::new(env!("CARGO_BIN_EXE_diplodocus"))
            .current_dir(root)
            .env("GIT_DIR", root.join(".git"))
            .env("GIT_WORK_TREE", root)
            .env("GIT_NO_REPLACE_OBJECTS", "1")
            .env("TMPDIR", "temporary-files")
            .args(["--no-progress", "build", "--releases"])
            .output()
            .unwrap(),
    );
    assert!(
        fs::read_to_string(root.join("site/shared.html"))
            .unwrap()
            .contains("New project guide")
    );
    let overview =
        fs::read_to_string(root.join("site/packages/app/versions/1.0.0/index.html")).unwrap();
    assert!(overview.contains("Tagged app"));
    assert!(!overview.contains("Replacement app"));
    git(root, &["add", "site"]);
    git(root, &["commit", "-m", "published site"]);
    successful(cli(root, &["build", "--releases"]));
    let before = fs::read(root.join("site/index.html")).unwrap();
    let index = root.join("diplodocus.releases.json");
    let next = root.join("next.json");
    fs::copy(&index, &next).unwrap();
    git(root, &["tag", "app-v2.0.0"]);
    successful(cli(
        root,
        &[
            "release",
            "record",
            "--package",
            "project",
            "--tag",
            "app-v2.0.0",
            "--release-index",
            "next.json",
        ],
    ));

    let lock = fs::OpenOptions::new()
        .write(true)
        .open(root.join("diplodocus.releases.json.lock"))
        .unwrap();
    lock.lock().unwrap();
    let mut publisher = Command::new(env!("CARGO_BIN_EXE_diplodocus"))
        .current_dir(root)
        .args(["--no-progress", "build", "--releases"])
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        if fs::read_dir(root).unwrap().any(|entry| {
            let entry = entry.unwrap();
            entry
                .file_name()
                .to_string_lossy()
                .starts_with(".diplodocus-site-")
                && entry.path().join(".diplodocus-site").is_file()
        }) {
            break;
        }
        if publisher.try_wait().unwrap().is_some() || std::time::Instant::now() >= deadline {
            let _ = publisher.kill();
            let result = publisher.wait_with_output().unwrap();
            panic!(
                "release site did not reach publication: {}",
                String::from_utf8_lossy(&result.stderr)
            );
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    fs::rename(next, index).unwrap();
    drop(lock);
    let result = publisher.wait_with_output().unwrap();
    assert!(!result.status.success());
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("release configuration or index changed")
    );
    assert_eq!(fs::read(root.join("site/index.html")).unwrap(), before);
}

#[test]
#[cfg(unix)]
fn tagged_repository_symlinks_follow_each_release() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    git(root, &["init", "-q"]);
    for (name, version) in [("one", "1.0.0"), ("two", "2.0.0")] {
        let package = root.join(name).join("pkg");
        fs::create_dir_all(root.join(name).join("inner")).unwrap();
        fs::write(root.join(name).join("inner/.keep"), "").unwrap();
        fs::create_dir(&package).unwrap();
        npm_version(&root.join(name), "pkg", version);
        fs::write(package.join("index.js"), "export function read() {}").unwrap();
        fs::write(
            package.join("README.md"),
            format!("# Overview\n\n{name} overview. [Source details](details.md)\n"),
        )
        .unwrap();
        fs::write(package.join("details.md"), "# Source details\n").unwrap();
    }
    fs::create_dir(root.join("pkg")).unwrap();
    npm_version(root, "pkg", "1.0.0");
    fs::write(root.join("pkg/index.js"), "export function decoy() {}").unwrap();
    fs::write(root.join("pkg/README.md"), "# Wrong package\n").unwrap();
    symlink("one/inner", root.join("source")).unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-m", "first source"]);
    git(root, &["tag", "app-v1.0.0"]);
    fs::remove_file(root.join("source")).unwrap();
    symlink("two/inner", root.join("source")).unwrap();
    git(root, &["add", "source"]);
    git(root, &["commit", "-m", "second source"]);
    git(root, &["tag", "app-v2.0.0"]);
    fs::write(
        root.join("diplodocus.yaml"),
        r#"
project: {name: Symlink releases}
repositories:
  - {id: repo, path: source/../pkg, url: 'https://github.com/example/monorepo'}
packages:
  - id: app
    name: App
    slug: app
    repository: repo
    ecosystem: javascript
    path: .
    metadata-path: package.json
    targets: [{id: api, extractor: javascript, path: index.js, role: public-api}]
    releases: {tag: 'app-v{version}'}
"#,
    )
    .unwrap();
    record(root, "app", "app-v1.0.0");
    record(root, "app", "app-v2.0.0");
    fs::remove_file(root.join("two/pkg/README.md")).unwrap();
    symlink("missing.md", root.join("two/pkg/README.md")).unwrap();
    let output = cli(root, &["--quiet", "build", "--releases", "--no-cache"]);
    assert!(output.stdout.is_empty());
    assert!(
        output.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    successful(output);
    let archive = root.join("site/packages/app/versions/1.0.0/index.html");
    let archive = fs::read_to_string(archive).unwrap();
    assert!(archive.contains("one overview"));
    assert!(archive.contains("/one/pkg/details.md"));
    let active_config = root.join("diplodocus.yaml");
    let config = fs::read_to_string(&active_config).unwrap().replace(
        "url: 'https://github.com/example/monorepo'",
        "source-link-template: 'https://forge.example/monorepo/{kind}/{revision}/{path}'",
    );
    fs::write(active_config, config).unwrap();
    successful(cli(root, &["build", "--releases"]));
    for (version, scope) in [("1.0.0", "one"), ("2.0.0", "two")] {
        let archive = fs::read_to_string(
            root.join(format!("site/packages/app/versions/{version}/index.html")),
        )
        .unwrap();
        assert!(archive.contains("https://forge.example/monorepo/blob/"));
        assert!(archive.contains(&format!("/{scope}/pkg/details.md")));
    }
    for extension in ["html", "md"] {
        let home = fs::read_to_string(root.join(format!("site/index.{extension}"))).unwrap();
        assert!(home.contains("packages/app/versions/2.0.0/"));
        assert!(!home.contains("packages/app/versions/1.0.0/"));
    }
}

#[test]
#[cfg(unix)]
fn blobless_sparse_checkout_resolves_release_links_and_header_repositories() {
    let dir = tempfile::tempdir().unwrap();
    let upstream = &dir.path().join("upstream");
    let clone = &dir.path().join("clone");
    fs::create_dir(upstream).unwrap();
    git(upstream, &["init", "-q"]);
    git(upstream, &["config", "uploadpack.allowFilter", "true"]);
    for package in ["alpha", "beta"] {
        fs::create_dir(upstream.join(package)).unwrap();
        npm_version(upstream, package, "1.0.0");
        fs::write(
            upstream.join(package).join("index.js"),
            "export function read() {}",
        )
        .unwrap();
    }
    fs::write(
        upstream.join("alpha/README.md"),
        "# Alpha\n\n[Beta release](../beta/README.md)\n",
    )
    .unwrap();
    fs::write(upstream.join("beta/README.md"), "# Beta release\n").unwrap();
    std::os::unix::fs::symlink("beta", upstream.join("beta-source")).unwrap();
    fs::create_dir(upstream.join("docs")).unwrap();
    fs::write(
        upstream.join("docs/guide.md"),
        "# Project guide\n\n[Alpha release](../alpha/README.md)\n",
    )
    .unwrap();
    fs::write(
        upstream.join("diplodocus.yaml"),
        r#"
project: {name: Sparse releases}
presentation:
  header: {repositories: [beta]}
repositories:
  - {id: alpha, path: alpha, url: 'https://github.com/example/alpha'}
  - {id: beta, path: beta-source, url: 'https://github.com/example/beta'}
  - {id: docs, path: docs}
content:
  - {id: guide, repository: docs, path: guide.md, mount: ''}
packages:
  - id: alpha
    name: Alpha
    slug: alpha
    repository: alpha
    ecosystem: javascript
    path: .
    metadata-path: package.json
    targets: [{id: api, extractor: javascript, path: index.js, role: public-api}]
    releases: {tag: 'alpha-v{version}'}
    content:
      - path: generated.md
        mount: ''
        generate: {command: [printf, '# Generated guide\n\n[Project guide](../docs/guide.md)\n']}
  - id: beta
    name: Beta
    slug: beta
    repository: beta
    ecosystem: javascript
    path: .
    metadata-path: package.json
    targets: [{id: api, extractor: javascript, path: index.js, role: public-api}]
    releases: {tag: 'beta-v{version}'}
"#,
    )
    .unwrap();
    git(upstream, &["add", "."]);
    git(upstream, &["commit", "-m", "release sources"]);
    git(upstream, &["tag", "alpha-v1.0.0"]);
    git(upstream, &["tag", "beta-v1.0.0"]);
    let remote = url::Url::from_file_path(upstream).unwrap();
    git(
        dir.path(),
        &[
            "clone",
            "-q",
            "--filter=blob:none",
            "--sparse",
            remote.as_str(),
            clone.to_str().unwrap(),
        ],
    );
    assert!(!clone.join("alpha").exists());
    assert!(!clone.join("beta").exists());
    assert!(
        fs::symlink_metadata(clone.join("beta-source"))
            .unwrap()
            .is_symlink()
    );
    git(clone, &["sparse-checkout", "set", "docs"]);
    record(clone, "alpha", "alpha-v1.0.0");
    record(clone, "beta", "beta-v1.0.0");
    successful(cli(clone, &["build", "--releases"]));
    let alpha =
        fs::read_to_string(clone.join("site/packages/alpha/versions/1.0.0/index.html")).unwrap();
    assert!(alpha.contains("beta/versions/1.0.0/index.html"));
    assert!(alpha.contains(r#"href="https://github.com/example/beta"#));
    let generated =
        fs::read_to_string(clone.join("site/packages/alpha/versions/1.0.0/generated.html"))
            .unwrap();
    assert!(generated.contains("../../../../guide.html"));
    let guide = fs::read_to_string(clone.join("site/guide.html")).unwrap();
    assert!(guide.contains("packages/alpha/versions/1.0.0/index.html"));
}

#[test]
fn nested_config_builds_older_tag_with_checkout_wide_collection() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    git(root, &["init", "-q"]);
    npm_version(root, ".", "1.0.0");
    fs::write(root.join("index.js"), "export function read() {}").unwrap();
    fs::write(root.join("notes.md"), "# Original notes\n").unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-m", "release before docs directory"]);
    git(root, &["tag", "app-v1.0.0"]);
    let docs = root.join("docs");
    fs::create_dir(&docs).unwrap();
    fs::write(
        docs.join("diplodocus.yaml"),
        r#"
project: {name: Historical checkout}
repositories:
  - {id: root, path: ..}
packages:
  - id: app
    name: App
    slug: app
    repository: root
    ecosystem: javascript
    path: .
    metadata-path: package.json
    targets: [{id: api, extractor: javascript, path: index.js, role: public-api}]
    content:
      - {path: ., mount: guides}
    releases: {tag: 'app-v{version}'}
"#,
    )
    .unwrap();
    record(&docs, "app", "app-v1.0.0");
    successful(cli(&docs, &["extract", "--releases"]));
    let snapshot = docs.join(".diplodocus/released-documentation.sqlite");
    assert!(snapshot.is_file());
    successful(cli(
        &docs,
        &["generate", "--input", snapshot.to_str().unwrap()],
    ));
    let notes = fs::read_to_string(docs.join("site/packages/app/versions/1.0.0/guides/notes.html"))
        .unwrap();
    assert!(notes.contains("Original notes"));
}

#[test]
fn release_archive_keeps_links_to_removed_sibling_pages() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    git(root, &["init", "-q"]);
    for package in ["alpha", "beta"] {
        fs::create_dir(root.join(package)).unwrap();
        npm_version(root, package, "1.0.0");
        fs::write(
            root.join(package).join("index.js"),
            "export function read() {}",
        )
        .unwrap();
    }
    fs::write(
        root.join("alpha/README.md"),
        "# Alpha\n\n[Beta guide](../beta/guides/legacy.qmd#legacy-usage)\n",
    )
    .unwrap();
    fs::create_dir(root.join("beta/guides")).unwrap();
    fs::write(
        root.join("beta/guides/legacy.qmd"),
        "# Legacy\n\n## Legacy usage {#legacy-usage}\n",
    )
    .unwrap();
    fs::write(
        root.join("diplodocus.yaml"),
        r#"
project: {name: Sibling archives}
repositories:
  - {id: alpha, path: alpha}
  - {id: beta, path: beta}
packages:
  - id: alpha
    name: Alpha
    slug: alpha
    repository: alpha
    ecosystem: javascript
    path: .
    metadata-path: package.json
    targets: [{id: api, extractor: javascript, path: index.js, role: public-api}]
    releases: {tag: 'alpha-v{version}'}
  - id: beta
    name: Beta
    slug: beta
    repository: beta
    ecosystem: javascript
    path: .
    metadata-path: package.json
    targets: [{id: api, extractor: javascript, path: index.js, role: public-api}]
    content:
      - {path: guides, mount: guides, format: qmd}
    releases: {tag: 'beta-v{version}'}
"#,
    )
    .unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-m", "initial sibling releases"]);
    git(root, &["tag", "alpha-v1.0.0"]);
    git(root, &["tag", "beta-v1.0.0"]);
    record(root, "alpha", "alpha-v1.0.0");
    record(root, "beta", "beta-v1.0.0");
    successful(cli(root, &["build", "--releases"]));

    fs::remove_file(root.join("beta/guides/legacy.qmd")).unwrap();
    fs::write(root.join("beta/guides/current.qmd"), "# Current guide\n").unwrap();
    npm_version(root, "beta", "2.0.0");
    git(root, &["add", "-A", "beta"]);
    git(root, &["commit", "-m", "remove legacy guide"]);
    git(root, &["tag", "beta-v2.0.0"]);
    record(root, "beta", "beta-v2.0.0");
    successful(cli(root, &["build", "--releases"]));
    let archive =
        fs::read_to_string(root.join("site/packages/alpha/versions/1.0.0/index.html")).unwrap();
    assert!(archive.contains("beta/versions/1.0.0/guides/legacy.html#legacy-usage"));
}

#[test]
#[cfg(unix)]
fn path_runner_changes_invalidate_release_capture() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    git(root, &["init", "-q"]);
    npm_version(root, ".", "1.0.0");
    fs::write(root.join("index.js"), "export function read() {}").unwrap();
    fs::write(
        root.join("diplodocus.yaml"),
        r#"
project: {name: PATH runner}
packages:
  - id: app
    name: App
    slug: app
    ecosystem: javascript
    path: .
    metadata-path: package.json
    targets: [{id: api, extractor: javascript, path: index.js, role: public-api}]
    releases: {tag: 'app-v{version}', runner: [prepare-release-test]}
"#,
    )
    .unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-m", "release source"]);
    git(root, &["tag", "app-v1.0.0"]);
    record(root, "app", "app-v1.0.0");

    let bin = root.join("bin");
    fs::create_dir(&bin).unwrap();
    let path = std::env::join_paths(
        std::iter::once(bin.clone())
            .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
    )
    .unwrap();
    let runner = bin.join("prepare-release-test");
    for title in ["First runner", "Updated runner"] {
        fs::write(
            &runner,
            format!("#!/bin/sh\nprintf '# App\\n\\n{title}\\n' > README.md\nexec \"$@\"\n"),
        )
        .unwrap();
        fs::set_permissions(&runner, fs::Permissions::from_mode(0o755)).unwrap();
        successful(
            Command::new(env!("CARGO_BIN_EXE_diplodocus"))
                .current_dir(root)
                .env("PATH", &path)
                .args(["--no-progress", "build", "--releases"])
                .output()
                .unwrap(),
        );
        let archive =
            fs::read_to_string(root.join("site/packages/app/versions/1.0.0/index.html")).unwrap();
        assert!(archive.contains(title));
    }
}

#[test]
fn release_site_protects_transitive_inputs_on_cache_hits_and_misses() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    git(root, &["init", "-q"]);
    fs::create_dir(root.join("site")).unwrap();
    fs::write(root.join("site/.diplodocus-site"), "diplodocus-site-v1\n").unwrap();
    let source = root.join("site/module.js");
    fs::write(&source, "export function read() {}").unwrap();
    npm_version(root, ".", "1.0.0");
    fs::write(
        root.join("index.js"),
        "export { read } from './site/module.js'",
    )
    .unwrap();
    fs::write(
        root.join("diplodocus.yaml"),
        r#"
project: {name: Release output safety}
packages:
  - id: app
    name: App
    slug: app
    ecosystem: javascript
    path: .
    metadata-path: package.json
    targets: [{id: api, extractor: javascript, path: index.js, role: public-api}]
    releases: {tag: 'app-v{version}'}
"#,
    )
    .unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-m", "release sources"]);
    git(root, &["tag", "app-v1.0.0"]);
    record(root, "app", "app-v1.0.0");
    successful(cli(root, &["extract", "--releases"]));
    for args in [
        &["build", "--releases"][..],
        &["build", "--releases", "--no-cache"][..],
    ] {
        let output = cli(root, args);
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains("overlap"));
        assert_eq!(
            fs::read_to_string(&source).unwrap(),
            "export function read() {}"
        );
    }
}

#[test]
fn development_packages_and_project_guides_can_depend_on_releases() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    git(root, &["init", "-q"]);
    for package in ["app", "client"] {
        fs::create_dir(root.join(package)).unwrap();
        npm_version(root, package, "1.0.0");
        fs::write(
            root.join(package).join("index.js"),
            "export function read() {}",
        )
        .unwrap();
    }
    fs::write(root.join("guide.md"), "# Project guide\n").unwrap();
    fs::write(
        root.join("diplodocus.yaml"),
        r#"
project: {name: Mixed release and development packages}
packages:
  - id: app
    name: App
    slug: app
    ecosystem: javascript
    path: app
    metadata-path: package.json
    targets: [{id: api, extractor: javascript, path: index.js, role: public-api}]
    releases: {tag: 'app-v{version}'}
  - id: client
    name: Client
    slug: client
    ecosystem: javascript
    path: client
    metadata-path: package.json
    targets: [{id: api, extractor: javascript, path: index.js, role: public-api}]
    incremental: {depends-on: [app]}
content:
  - path: guide.md
    mount: ''
    incremental: {depends-on: [client, app]}
"#,
    )
    .unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-m", "release sources"]);
    git(root, &["tag", "app-v1.0.0"]);
    record(root, "app", "app-v1.0.0");
    successful(cli(root, &["build", "--releases", "--no-cache"]));
    successful(cli(root, &["build", "--releases"]));
    successful(cli(root, &["build", "--releases"]));
    assert!(root.join("site/guide.html").is_file());
    assert!(
        root.join("site/packages/app/versions/1.0.0/index.html")
            .is_file()
    );
    assert!(root.join("site/packages/client/index.html").is_file());
}

#[test]
#[ignore = "native Python release cache acceptance"]
fn relocated_checkout_reextracts_root_python_module() {
    let dir = tempfile::tempdir().unwrap();
    let old = dir.path().join("old_module");
    let new = dir.path().join("new_module");
    fs::create_dir(&old).unwrap();
    git(&old, &["init", "-q"]);
    fs::write(old.join("__init__.py"), "def answer():\n    return 42\n").unwrap();
    fs::write(
        old.join("pyproject.toml"),
        "[project]\nname = 'demo'\nversion = '1.0.0'\n",
    )
    .unwrap();
    fs::write(
        old.join("diplodocus.yaml"),
        r#"
project: {name: Relocatable releases}
packages:
  - id: demo
    name: Demo
    slug: demo
    ecosystem: python
    path: .
    metadata-path: pyproject.toml
    targets: [{id: api, extractor: python, path: ., role: public-api}]
    releases: {tag: 'demo-v{version}'}
"#,
    )
    .unwrap();
    git(&old, &["add", "."]);
    git(&old, &["commit", "-m", "release sources"]);
    git(&old, &["tag", "demo-v1.0.0"]);
    record(&old, "demo", "demo-v1.0.0");
    let names = |root: &Path| {
        let snapshot = diplodocus::snapshots::Snapshot::load(
            root.join(".diplodocus/released-documentation.sqlite"),
        )
        .unwrap();
        snapshot.workspace().packages["demo@1.0.0"]
            .items
            .values()
            .map(|item| item.qualified_name.clone())
            .collect::<Vec<_>>()
    };
    successful(cli(&old, &["extract", "--releases"]));
    assert!(names(&old).contains(&"old_module.answer".into()));
    fs::rename(old, &new).unwrap();
    successful(cli(&new, &["extract", "--releases"]));
    let relocated = names(&new);
    successful(cli(&new, &["extract", "--releases", "--no-cache"]));
    assert_eq!(relocated, names(&new));
    assert!(relocated.contains(&"new_module.answer".into()));
}
