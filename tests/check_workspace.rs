mod support;

use diplodocus::commands::{CheckOptions, check};
use diplodocus::diagnostics::{DiagnosticCode, Severity};
use snapbox::cmd::{Command, cargo_bin};

#[test]
fn qmd_table_errors_report_the_authored_source() {
    let root = support::TestWorkspace::new();
    root.write(
        "diplodocus.yaml",
        "project: {name: Tables}\ncontent: [{path: docs, mount: guide}]\n",
    );
    root.write(
        "docs/index.qmd",
        "# Guide\n\n| One | Two |\n|-----|-----|\n| 1   | 2   |\n\n: {tbl-colwidths=\"[0,60]\"}\n\n::: {.list-table}\n\n- - One\n  - Two\n\n- - Short row\n\n:::\n",
    );
    let output = std::process::Command::new(cargo_bin("diplodocus"))
        .current_dir(root.path())
        .arg("check")
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("docs/index.qmd"), "{stderr}");
    assert!(
        stderr.contains("tbl-colwidths must give one positive width"),
        "{stderr}"
    );
    assert!(
        stderr.contains("Each list-table row must have the same number of cells."),
        "{stderr}"
    );
}

#[test]
fn qmd_footnote_errors_report_the_authored_source() {
    let root = support::TestWorkspace::new();
    root.write(
        "diplodocus.yaml",
        "project: {name: Footnotes}\ncontent: [{path: docs, mount: guide}]\n",
    );
    root.write(
        "docs/index.qmd",
        "# Guide\n\nMissing[^missing]. Repeated[^duplicate].\n\n[^duplicate]: One.\n\n[^duplicate]: Two.\n",
    );
    let output = std::process::Command::new(cargo_bin("diplodocus"))
        .current_dir(root.path())
        .arg("check")
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("docs/index.qmd"), "{stderr}");
    assert!(
        stderr.contains("Footnote `missing` has no definition."),
        "{stderr}"
    );
    assert!(
        stderr.contains("Footnote `duplicate` has more than one definition."),
        "{stderr}"
    );
}

#[test]
fn default_quarto_guides_resolve_and_validate_citations() {
    let root = support::TestWorkspace::new();
    root.write(
        "diplodocus.yaml",
        "project: {name: Citations}\ncontent: [{path: docs, mount: guide}]\n",
    );
    root.write(
        "docs/study.md",
        "---\nbibliography: references.bib\n---\n# Study\n\nSee @smith or [@smith, p. 12].\n",
    );
    root.write(
        "docs/references.bib",
        "@book{smith, title={A Useful Study}, author={Jane Smith}, year={2020}}\n",
    );
    root.write(
        "docs/numbered.qmd",
        "---\nbibliography: [references.bib]\ncsl: numeric.csl\n---\n# Numbered\n\nSee [@smith]. See also @sec-study.\n\n## Study {#sec-study}\n",
    );
    root.write(
        "docs/numeric.csl",
        r#"<style xmlns="http://purl.org/net/xbiblio/csl" version="1.0" class="in-text"><info><title>Test</title><id>https://example.org/test</id></info><citation><layout><text value="NUMBER"/><text variable="citation-number"/></layout></citation><bibliography><layout><text variable="title"/></layout></bibliography></style>"#,
    );
    for command in ["check", "build"] {
        Command::new(cargo_bin("diplodocus"))
            .current_dir(root.path())
            .arg(command)
            .assert()
            .success();
    }
    let html = root.read("site/guide/study.html");
    assert!(html.contains("href=\"#ref-736d697468\""));
    assert!(html.contains("A Useful Study"));
    assert!(html.contains("References"));
    assert!(!html.contains("@smith"));
    let numbered = root.read("site/guide/numbered.html");
    assert!(numbered.contains("NUMBER1"), "{numbered}");
    assert!(numbered.contains("href=\"#sec-study\">Section 1</a>"));
    assert!(numbered.contains("A Useful Study"));

    root.write("docs/references.bib", "");
    let output = std::process::Command::new(cargo_bin("diplodocus"))
        .current_dir(root.path())
        .arg("check")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("Unknown bibliography key: smith"));

    root.write(
        "docs/study.md",
        "---\nbibliography: references.bib\nnocite: ['@missing']\n---\n# Study\n",
    );
    root.write(
        "docs/references.bib",
        "@book{smith, title={A Useful Study}, author={Jane Smith}, year={2020}}\n",
    );
    let output = Command::new(cargo_bin("diplodocus"))
        .current_dir(root.path())
        .arg("check")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("Unknown bibliography key in nocite: missing")
    );
}

#[test]
fn quarto_cross_references_reject_missing_and_ambiguous_targets() {
    let root = support::TestWorkspace::new();
    root.write(
        "diplodocus.yaml",
        "project: {name: Cross-references}\ncontent: [{path: docs, mount: guide}]\n",
    );
    root.write(
        "docs/index.qmd",
        "# Guide\n\nSee @sec-duplicate and @eq-missing.\n",
    );
    root.write("docs/one.qmd", "## One {#sec-duplicate}\n");
    root.write("docs/two.qmd", "## Two {#sec-duplicate}\n");
    let result = std::process::Command::new(cargo_bin("diplodocus"))
        .current_dir(root.path())
        .arg("check")
        .output()
        .unwrap();
    assert!(!result.status.success());
    let stderr = String::from_utf8_lossy(&result.stderr);
    for key in ["sec-duplicate", "eq-missing"] {
        assert!(
            stderr.contains(&format!("Cannot resolve Quarto cross-reference `@{key}`")),
            "{stderr}"
        );
    }
    root.write(
        "docs/index.qmd",
        "# Guide\n\nSee @sec-duplicate.\n\n## Local {#sec-duplicate}\n",
    );
    Command::new(cargo_bin("diplodocus"))
        .current_dir(root.path())
        .arg("check")
        .assert()
        .success();
}

#[test]
fn check_runs_the_static_pipeline_with_missing_kernels_and_preserves_sources() {
    let root = support::prepared_acceptance_workspace();
    let config = root
        .read("core/diplodocus.yaml")
        .replace("kernel: \"python3\"", "kernel: \"must-not-be-discovered\"")
        .replace("kernel: \"ir\"", "kernel: \"also-missing\"");
    root.write("core/diplodocus.yaml", config);
    root.write("python/execution/must-not-run.qmd", "```{python}\nfrom pathlib import Path\nPath('execution-marker').write_text('executed')\n```\n");
    let before = tree(root.path());
    check(CheckOptions {
        config: root.path().join("core/diplodocus.yaml"),
    })
    .unwrap();
    assert_eq!(tree(root.path()), before);
    Command::new(cargo_bin("diplodocus"))
        .current_dir(root.path())
        .args(["check", "--config", "core/diplodocus.yaml"])
        .assert()
        .success()
        .stdout_eq("");
    assert_eq!(tree(root.path()), before);
}

#[test]
fn check_reports_reference_failures_repeatedly_without_publishing() {
    let root = support::prepared_acceptance_workspace();
    root.write("core/docs/bad.md", "[`missing-name`]\n");
    let before = tree(root.path());
    let mut previous = None;
    for _ in 0..2 {
        let result = std::process::Command::new(cargo_bin("diplodocus"))
            .current_dir(root.path())
            .args(["check", "--quiet", "--config", "core/diplodocus.yaml"])
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(1));
        assert!(result.stdout.is_empty());
        assert!(String::from_utf8_lossy(&result.stderr).contains("unresolved-item-reference"));
        if let Some(previous) = previous {
            assert_eq!(result.stderr, previous);
        }
        previous = Some(result.stderr);
        assert_eq!(tree(root.path()), before);
    }
}

#[test]
fn check_warns_about_duplicate_visible_titles_without_writing_files() {
    let root = support::TestWorkspace::new();
    root.write("diplodocus.yaml", "project:\n  name: Titles\nrepositories:\n  - id: docs\n    path: .\ncontent:\n  - id: guide\n    owner: project\n    repository: docs\n    path: docs\n    mount: \"\"\n    format: gfm\n");
    root.write("docs/index.md", "# Repeated title\n");
    root.write("docs/guide/index.md", "# Repeated   title\n");
    let before = tree(root.path());
    let options = CheckOptions {
        config: root.path().join("diplodocus.yaml"),
    };
    let report = check(options.clone()).unwrap();
    assert_eq!(report.diagnostics.len(), 1);
    let warning = &report.diagnostics[0];
    assert_eq!(warning.code, DiagnosticCode::DuplicatePageTitle);
    assert_eq!(warning.severity, Severity::Warning);
    assert!(warning.message.contains("guide/index.html"));
    assert!(warning.message.contains("index.html"));
    assert_eq!(check(options.clone()).unwrap(), report);
    assert_eq!(tree(root.path()), before);
    let output = std::process::Command::new(cargo_bin("diplodocus"))
        .current_dir(root.path())
        .args(["check"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("warning[duplicate-page-title]"));
    root.write("docs/guide/index.md", "# Guide\n");
    assert!(check(options).unwrap().diagnostics.is_empty());
}

fn tree(root: &std::path::Path) -> Vec<(std::path::PathBuf, Option<Vec<u8>>)> {
    fn walk(
        root: &std::path::Path,
        dir: &std::path::Path,
        files: &mut Vec<(std::path::PathBuf, Option<Vec<u8>>)>,
    ) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let relative = path.strip_prefix(root).unwrap().to_owned();
            if path.file_name().is_some_and(|name| name == "cache")
                && path
                    .parent()
                    .and_then(std::path::Path::file_name)
                    .is_some_and(|name| name == ".diplodocus")
            {
                continue;
            }
            if path.is_dir() {
                if !path.file_name().is_some_and(|name| name == ".diplodocus") {
                    files.push((relative, None));
                }
                walk(root, &path, files);
            } else {
                files.push((relative, Some(std::fs::read(path).unwrap())));
            }
        }
    }
    let mut files = vec![];
    walk(root, root, &mut files);
    files.sort();
    files
}

#[test]
fn quarto_subtables_reject_duplicate_targets_and_invalid_layouts() {
    let root = support::TestWorkspace::new();
    root.write(
        "diplodocus.yaml",
        "project: {name: Subtables}\ncontent: [{path: docs, mount: guide, format: qmd}]\n",
    );
    for (columns, second, expected) in [
        (2, "tbl-first", "conflicts with another authored anchor"),
        (0, "tbl-second", "layout-ncol"),
    ] {
        root.write(
            "docs/index.qmd",
            format!(
                r#"# Guide

See @tbl-first.

::: {{#tbl-group layout-ncol={columns}}}

| A | B |
|---|---|
| 1 | 2 |

: First {{#tbl-first}}

| C | D |
|---|---|
| 3 | 4 |

: Second {{#{second}}}

Results
:::
"#
            ),
        );
        let output = std::process::Command::new(cargo_bin("diplodocus"))
            .current_dir(root.path())
            .arg("check")
            .output()
            .unwrap();
        assert!(!output.status.success(), "{expected}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains(expected), "{stderr}");
    }
}
