#![cfg(target_os = "linux")]
mod support;

use diplodocus::assembly::{AssemblyError, WorkspaceExecution, assemble_workspace};
use diplodocus::commands::{self, BuildOptions, GenerateOptions};
use diplodocus::diagnostics::{DiagnosticCode, DiagnosticSource};
use diplodocus::execution::{CellOutcome, ExecutionDeadlines, ExecutionFailureKind};
use diplodocus::ir::{ExecutionOrigin, ProvenanceActivity};
use diplodocus::snapshots::Snapshot;

fn workspace(kernel: &str) -> support::TestWorkspace {
    let root = support::TestWorkspace::new();
    root.write("diplodocus.yaml", format!("project:\n  name: Executable includes\nrepositories:\n  - id: docs\n    path: .\ncontent:\n  - id: guide\n    owner: project\n    repository: docs\n    path: pages/index.qmd\n    mount: ''\n    format: qmd\n    execution:\n      mode: execute\n      engine: jupyter\n      kernel: {kernel}\n"));
    root
}

fn build(root: &support::TestWorkspace, output: &std::path::Path) -> Snapshot {
    commands::build(BuildOptions {
        config: root.path().join("diplodocus.yaml"),
        output: output.to_owned(),
    })
    .unwrap();
    Snapshot::load(root.path().join(".diplodocus/documentation.sqlite")).unwrap()
}

fn origin(snapshot: &Snapshot) -> ExecutionOrigin {
    let id = snapshot.workspace().pages.keys().next().unwrap();
    let ProvenanceActivity::Execution { origin, .. } = snapshot
        .executed_page(id)
        .unwrap()
        .record()
        .provenance
        .as_ref()
        .unwrap()
        .execution
        .activity
    else {
        panic!("expected execution provenance");
    };
    origin
}

fn copy_tree(source: &std::path::Path, destination: &std::path::Path) {
    std::fs::create_dir_all(destination).unwrap();
    for entry in std::fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let target = destination.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

#[test]
fn nested_python_includes_share_state_invalidate_cache_and_generate_without_sources() {
    let root = workspace("python3");
    let main = "---\nexecute: {echo: false}\n---\n\n# Guide\n\n```{python}\nfrom pathlib import Path\nruns = Path('runs.txt')\nruns.write_text(runs.read_text() + 'run\\n' if runs.exists() else 'run\\n')\nvalue = 0\n```\n\n{{< include /parts/setup.qmd >}}\n\n{{< include /parts/setup.qmd >}}\n\n{{< include /parts/empty.md >}}\n\n```{python}\nprint(f'Final value: {value}')\n```\n";
    root.write("pages/index.qmd", main);
    root.write(
        "pages/parts/setup.qmd",
        "Shared setup.\n\n{{< include ../../shared/step.md >}}\n",
    );
    let partial = "Step.\n\n[Download](data.txt)\n\n![Included figure](figure.svg)\n\n```{python}\n#| echo: false\n#|\n{{< include-code step.py >}}\n```\n";
    root.write("shared/step.md", partial);
    root.write("shared/step.py", "#| echo: true\nvalue += 1\nprint(value)");
    root.write("shared/data.txt", "Download from the partial.\n");
    root.write("shared/figure.svg", "<svg xmlns='http://www.w3.org/2000/svg' width='10' height='10'><rect width='10' height='10'/></svg>");
    root.write("pages/parts/empty.md", "");
    root.write("pages/parts/other-empty.md", "");
    let output = tempfile::tempdir().unwrap();
    let first = build(&root, &output.path().join("first"));
    assert_eq!(origin(&first), ExecutionOrigin::Executed);
    assert_eq!(root.read("pages/runs.txt"), "run\n");
    let id = first.workspace().pages.keys().next().unwrap();
    let record = first.executed_page(id).unwrap().record();
    assert_eq!(record.cells.len(), 4);
    assert!(
        record
            .cells
            .iter()
            .all(|cell| !cell.options.execution.echo.value)
    );
    assert!(
        std::fs::read_to_string(output.path().join("first/index.html"))
            .unwrap()
            .contains("Final value: 2")
    );
    let second = build(&root, &output.path().join("cached"));
    assert_eq!(origin(&second), ExecutionOrigin::Cache);
    assert_eq!(root.read("pages/runs.txt"), "run\n");
    support::assert_output_tree(&output.path().join("first"), &output.path().join("cached"));

    root.write("shared/step.md", partial.replace("Step.", "Edited prose."));
    let third = build(&root, &output.path().join("edited"));
    assert_eq!(origin(&third), ExecutionOrigin::Executed);
    assert_eq!(root.read("pages/runs.txt"), "run\nrun\n");

    // An empty include's identity matters even when expanded bytes do not change.
    root.write(
        "pages/index.qmd",
        main.replace("/parts/empty.md", "/parts/other-empty.md"),
    );
    let fourth = build(&root, &output.path().join("retargeted"));
    assert_eq!(origin(&fourth), ExecutionOrigin::Executed);
    assert_eq!(root.read("pages/runs.txt"), "run\nrun\nrun\n");
    assert_eq!(
        third
            .executed_page(id)
            .unwrap()
            .record()
            .page
            .source_fingerprint,
        fourth
            .executed_page(id)
            .unwrap()
            .record()
            .page
            .source_fingerprint,
    );
    let cached = build(&root, &output.path().join("retargeted-cache"));
    assert_eq!(origin(&cached), ExecutionOrigin::Cache);
    assert_eq!(root.read("pages/runs.txt"), "run\nrun\nrun\n");

    let relocated = workspace("python3");
    for directory in ["pages", "shared", ".diplodocus/cache"] {
        copy_tree(
            &root.path().join(directory),
            &relocated.path().join(directory),
        );
    }
    std::fs::remove_file(relocated.path().join("pages/runs.txt")).unwrap();
    let relocated_snapshot = build(&relocated, &output.path().join("relocated"));
    assert_eq!(origin(&relocated_snapshot), ExecutionOrigin::Cache);
    assert!(!relocated.path().join("pages/runs.txt").exists());
    support::assert_output_tree(
        &output.path().join("retargeted-cache"),
        &output.path().join("relocated"),
    );

    let input = output.path().join("portable.sqlite");
    std::fs::copy(root.path().join(".diplodocus/documentation.sqlite"), &input).unwrap();
    let source_path = root.path().to_owned();
    drop(root);
    assert!(!source_path.exists());
    let loaded = Snapshot::load(&input).unwrap();
    assert_eq!(loaded.documents(), cached.documents());
    commands::generate(GenerateOptions {
        input,
        output: output.path().join("portable"),
    })
    .unwrap();
    support::assert_output_tree(
        &output.path().join("retargeted-cache"),
        &output.path().join("portable"),
    );
}

#[test]
fn included_r_cells_keep_page_options_and_share_the_main_working_directory() {
    let root = workspace("ir");
    root.write("pages/index.qmd", "---\nexecute: {echo: false}\n---\n\n# R guide\n\n```{r}\ncat('run\\n', file = 'runs.txt', append = TRUE)\nvalue <- 40\n```\n\n{{< include ../shared/first.qmd >}}\n\n```{r}\ncat('Final value:', value, '\\n')\n```\n");
    root.write(
        "shared/first.qmd",
        "```{r}\nvalue <- value + 2\n```\n\n{{< include second.md >}}\n",
    );
    root.write("shared/second.md", "```{r}\n#| eval: false\nstop('must not run')\n```\n\n```{r}\n#| error: true\nstop('allowed included error')\n```\n");
    let output = tempfile::tempdir().unwrap();
    let first = build(&root, &output.path().join("first"));
    assert_eq!(origin(&first), ExecutionOrigin::Executed);
    let id = first.workspace().pages.keys().next().unwrap();
    let record = first.executed_page(id).unwrap().record();
    assert!(matches!(
        record.cells[2].outcome,
        CellOutcome::Skipped { .. }
    ));
    assert_eq!(record.cells[3].outcome, CellOutcome::AllowedError);
    assert!(
        record
            .cells
            .iter()
            .all(|cell| !cell.options.execution.echo.value)
    );
    assert!(root.path().join("pages/runs.txt").exists());
    assert!(!root.path().join("shared/runs.txt").exists());
    let cached = build(&root, &output.path().join("cached"));
    assert_eq!(origin(&cached), ExecutionOrigin::Cache);
    assert_eq!(root.read("pages/runs.txt"), "run\n");
}

#[test]
fn execution_warnings_keep_original_locations_on_execution_and_cache_restore() {
    let root = workspace("python3");
    root.write(
        "pages/index.qmd",
        "# Main\n\n{{< include ../shared/warnings.md >}}\n",
    );
    let partial = "Warnings.\n\n```{python}\nfrom IPython.display import display\ndisplay({'text/html': '<script>unsafe()</script>', 'text/plain': 'fallback'}, raw=True)\ndisplay({'text/markdown': '<div>inert</div>'}, raw=True)\n```\n";
    root.write("shared/warnings.md", partial);
    let output = tempfile::tempdir().unwrap();
    let first = build(&root, &output.path().join("first"));
    let cached = build(&root, &output.path().join("cached"));
    assert_eq!(origin(&cached), ExecutionOrigin::Cache);
    assert_eq!(
        first.workspace().diagnostics,
        cached.workspace().diagnostics
    );
    let warning = first
        .workspace()
        .diagnostics
        .iter()
        .find(|d| d.code == DiagnosticCode::UnsafeKernelHtml)
        .unwrap();
    assert!(
        matches!(&warning.source, Some(DiagnosticSource::Repository { path, .. }) if path.as_str() == "shared/warnings.md")
    );
    let span = warning.span.unwrap();
    assert!(partial[span.start..span.end].starts_with("```{python}"));
    assert!(warning.message.contains("Included from pages/index.qmd"));
    let fragment = first
        .workspace()
        .diagnostics
        .iter()
        .find(|d| d.code == DiagnosticCode::UnsupportedAuthoredSyntax)
        .unwrap();
    assert!(fragment.source.is_none());
    assert!(!fragment.message.contains("Included from"));
}

#[tokio::test]
async fn execution_failures_identify_the_nested_partial_and_include_chain() {
    let root = workspace("python3");
    root.write(
        "pages/index.qmd",
        "# Main\n\n{{< include ../shared/first.qmd >}}\n",
    );
    root.write("shared/first.qmd", "First.\n\n{{< include nested.md >}}\n");
    let partial = "Nested.\n\n```{python}\nraise RuntimeError('included failure')\n```\n";
    root.write("shared/nested.md", partial);
    let sources = assemble_workspace(root.path().join("diplodocus.yaml")).unwrap();
    let staging = tempfile::tempdir().unwrap();
    let error = sources
        .execute(WorkspaceExecution {
            staging_parent: staging.path(),
            deadlines: ExecutionDeadlines::default(),
            cancellation: Box::pin(std::future::pending()),
        })
        .await
        .unwrap_err();
    let AssemblyError::Execution(failure) = error else {
        panic!("{error:?}");
    };
    assert_eq!(failure.kind, ExecutionFailureKind::CellError);
    let diagnostic = failure
        .diagnostics
        .iter()
        .find(|d| d.code == DiagnosticCode::ExecutionCellFailed)
        .unwrap();
    assert!(
        matches!(&diagnostic.source, Some(DiagnosticSource::Repository { path, .. }) if path.as_str() == "shared/nested.md")
    );
    let span = diagnostic.span.unwrap();
    assert!(partial[span.start..span.end].starts_with("```{python}"));
    assert!(diagnostic.message.contains("Included from pages/index.qmd"));
    assert!(
        diagnostic
            .message
            .contains("Included from shared/first.qmd")
    );
    assert_eq!(std::fs::read_dir(staging.path()).unwrap().count(), 0);
}

#[tokio::test]
async fn a_later_page_cannot_change_an_earlier_pages_included_input() {
    let root = workspace("python3");
    root.write(
        "diplodocus.yaml",
        root.read("diplodocus.yaml")
            .replace("path: pages/index.qmd", "path: pages"),
    );
    root.write(
        "pages/first.qmd",
        "# First\n\n{{< include ../shared/cell.md >}}\n",
    );
    root.write(
        "shared/cell.md",
        "```{python}\nprint('earlier page')\n```\n",
    );
    root.write("pages/last.qmd", "# Last\n\n```{python}\nfrom pathlib import Path\nPath('../shared/cell.md').write_text('Changed by a later page.\\n')\n```\n");
    let sources = assemble_workspace(root.path().join("diplodocus.yaml")).unwrap();
    let staging = tempfile::tempdir().unwrap();
    let error = sources
        .execute(WorkspaceExecution {
            staging_parent: staging.path(),
            deadlines: ExecutionDeadlines::default(),
            cancellation: Box::pin(std::future::pending()),
        })
        .await
        .unwrap_err();
    assert!(
        matches!(error, AssemblyError::InputsChanged { .. }),
        "{error:?}"
    );
    assert_eq!(std::fs::read_dir(staging.path()).unwrap().count(), 0);
}

#[test]
fn page_veto_and_collection_authority_apply_to_included_cells() {
    for veto in [false, true] {
        let root = workspace("python3");
        let metadata = if veto {
            "---\nexecute: false\n---\n\n"
        } else {
            ""
        };
        if !veto {
            root.write(
                "diplodocus.yaml",
                root.read("diplodocus.yaml").replace(
                    "mode: execute\n      engine: jupyter\n      kernel: python3",
                    "mode: never",
                ),
            );
        }
        root.write(
            "pages/index.qmd",
            format!("{metadata}# Main\n\n{{{{< include ../shared/cell.md >}}}}\n"),
        );
        root.write(
            "shared/cell.md",
            "```{python}\n#| eval: true\nraise RuntimeError('must not execute')\n```\n",
        );
        let output = tempfile::tempdir().unwrap();
        let snapshot = build(&root, &output.path().join("site"));
        let id = snapshot.workspace().pages.keys().next().unwrap();
        assert!(snapshot.executed_page(id).is_none());
        assert!(!root.path().join(".diplodocus/cache/execution").exists());
    }
}

#[test]
fn inline_values_share_parameters_and_fenced_state_across_cache_and_snapshot() {
    let root = workspace("python3");
    let source = r#"---
params:
  count: 6
  title_text: "<b>literal</b>"
  enabled: true
execute:
  error: true
---

# Report

```{python}
#| tags: [parameters]
count = 1
```

Starting with `{python} count` and **`{python} params['title_text']`**.

```{python}
#| echo: false
total = count * 7 if enabled else 0
print("cell result", total)
```

The answer is `{python} total`.

```{python}
total += 1
```

Next comes `{python} total`.

An allowed error: `{python} 1 / 0`.

{{< video https://youtu.be/abc-123 >}}
"#;
    root.write("pages/index.qmd", source);
    let output = tempfile::tempdir().unwrap();
    let first = build(&root, &output.path().join("first"));
    assert_eq!(origin(&first), ExecutionOrigin::Executed);
    let second = build(&root, &output.path().join("second"));
    assert_eq!(origin(&second), ExecutionOrigin::Cache);
    root.write("pages/index.qmd", source.replace("count: 6", "count: 8"));
    let edited = build(&root, &output.path().join("edited"));
    assert_eq!(origin(&edited), ExecutionOrigin::Executed);
    assert!(
        std::fs::read_to_string(output.path().join("edited/index.html"))
            .unwrap()
            .contains("The answer is 56.")
    );
    drop(root);
    let rendered =
        diplodocus::rendering::render_site(&diplodocus::site::Site::new(&second).unwrap()).unwrap();
    for path in ["index.html", "index.md"] {
        let text = std::str::from_utf8(&rendered.files()[path].bytes).unwrap();
        for expected in [
            "Starting with 6",
            "cell result 42",
            "The answer is 42.",
            "Next comes 43.",
            "ZeroDivisionError: division by zero",
        ] {
            assert!(text.contains(expected), "{expected} missing from {path}");
        }
        assert!(!text.contains("<b>literal</b>"));
        assert!(!text.contains("globals().update"));
    }
}

#[test]
fn inline_r_parameters_work_in_an_included_paragraph_without_fences() {
    let root = workspace("ir");
    root.write("pages/index.qmd", "---\nparams: {count: 21, active: true}\n---\n\n# R report\n\n{{< include ../shared/value.md >}}\n");
    root.write(
        "shared/value.md",
        "The value is `{r} if (active) params$count * 2 else 0`.\n",
    );
    let output = tempfile::tempdir().unwrap();
    let snapshot = build(&root, &output.path().join("site"));
    assert_eq!(origin(&snapshot), ExecutionOrigin::Executed);
    assert!(
        std::fs::read_to_string(output.path().join("site/index.html"))
            .unwrap()
            .contains("The value is 42.")
    );
}

#[test]
fn disabled_inline_code_is_literal_and_never_starts_a_kernel() {
    let root = workspace("missing-kernel");
    root.write("pages/index.qmd", "---\nexecute: false\nparams: {count: 21}\n---\n\n# Report\n\nValue `{python} count * 2`.\n");
    let output = tempfile::tempdir().unwrap();
    let snapshot = build(&root, &output.path().join("site"));
    let id = snapshot.workspace().pages.keys().next().unwrap();
    assert!(snapshot.executed_page(id).is_none());
    assert!(
        std::fs::read_to_string(output.path().join("site/index.html"))
            .unwrap()
            .contains("<code>{python} count * 2</code>")
    );
}

#[test]
fn shared_execution_defaults_merge_parameters_and_invalidate_auto_freeze() {
    let root = workspace("python3");
    let defaults = "execute:\n  freeze: auto\n  echo: false\nparams:\n  n: 20\n";
    root.write("pages/_metadata.yml", defaults);
    root.write(
        "pages/index.qmd",
        "---\nparams: {m: 2} # A\n---\n\n# Computed\n\nResult `{python} n + m`.\n",
    );
    let output = root.path().join("site");
    build(&root, &output);
    assert!(root.read("site/index.html").contains("Result 22"));
    let manifest = "_freeze/docs/guide/pages/index.qmd/manifest.json";
    let first = root.read(manifest);
    root.write(
        "pages/index.qmd",
        root.read("pages/index.qmd").replace("# A", "# B"),
    );
    build(&root, &output);
    assert_ne!(root.read(manifest), first);
    root.write("pages/_metadata.yml", defaults.replace("20", "40"));
    build(&root, &output);
    assert!(root.read("site/index.html").contains("Result 42"));
}

#[test]
fn conditional_divs_control_presentation_without_skipping_execution() {
    let root = workspace("python3");
    root.write("pages/_variables.yml", "layout: internal\n");
    root.write(
        "pages/index.qmd",
        r#"# Guide

::: {.content-hidden when-format="html"}

```{python}
answer = 42
print("Hidden result")
```

:::

The {{< var layout >}} result is [`{python} answer`]{.content-visible when-format="html"}[saved below]{.content-hidden when-format="html"}.

[Computed in Markdown: `{python} answer + 1`]{.content-visible when-format="markdown"}
"#,
    );
    build(&root, &root.path().join("site"));
    let html = root.read("site/index.html");
    assert!(html.contains("The internal result is 42."));
    assert!(!html.contains("Hidden result") && !html.contains("answer = 42"));
    assert!(!html.contains("Computed in Markdown") && !html.contains("saved below"));
    let md = root.read("site/index.md");
    assert!(md.contains("Hidden result"));
    assert!(md.contains("The internal result is saved below."));
    assert!(md.contains("Computed in Markdown: 43"));
}

#[test]
fn article_layouts_keep_executable_cells_and_inline_note_values() {
    let root = workspace("python3");
    root.write(
        "pages/index.qmd",
        r#"# Layout

:::: {.column-page}

::: {layout-nrow=1}

```{python}
answer = 42
print(answer)
```

The result is `{python} answer`.

:::

::::

Check the calculation. [Half is `{python} answer // 2`.]{.aside}
"#,
    );
    build(&root, &root.path().join("site"));
    let html = root.read("site/index.html");
    assert!(html.contains("--layout-columns:2"));
    assert!(html.contains("The result is 42."));
    assert!(html.contains("Half is 21."));
    assert!(root.read("site/index.md").contains("(Half is 21.)"));
}

#[test]
fn jupyter_hides_stderr_without_losing_evidence_or_errors() {
    let root = workspace("python3");
    root.write(
        "pages/index.qmd",
        r#"---
execute: {warning: false, echo: false}
---

# Guide

```{python}
import sys
print("visible stdout")
print("hidden stderr", file=sys.stderr)
```

```{python}
#| warning: true
print("visible stderr", file=sys.stderr)
```

```{python}
#| error: true
raise ValueError("visible exception")
```
"#,
    );
    for expected in [ExecutionOrigin::Executed, ExecutionOrigin::Cache] {
        let snapshot = build(&root, &root.path().join("site"));
        assert_eq!(origin(&snapshot), expected);
        let id = snapshot.workspace().pages.keys().next().unwrap();
        let record = snapshot.executed_page(id).unwrap().record();
        assert_eq!(record.cells[0].outputs.len(), 2);
        for page in [root.read("site/index.html"), root.read("site/index.md")] {
            assert!(page.contains("visible stdout"));
            assert!(page.contains("visible stderr"));
            assert!(page.contains("visible exception"));
            assert!(!page.contains("hidden stderr"));
        }
    }
}

#[test]
fn document_relative_partials_keep_jupyter_cache_and_offline_assets_consistent() {
    let root = workspace("python3");
    root.write(
        "pages/_metadata.yml",
        "include-paths: document\nexecute: {echo: false}\n",
    );
    root.write(
        "pages/index.qmd",
        "# Guide\n\n{{< include ../parts/first.md >}}\n",
    );
    root.write("parts/_compute.md", "Wrong partial.\n");
    root.write(
        "pages/_compute.md",
        "[Download](data.txt)\n\n```{python}\n{{< include-code demo.py >}}\n```\n",
    );
    // A reference originating in a different directory must also replay offline.
    root.write(
        "parts/first.md",
        "[Input](data.txt)\n\n{{< include _compute.md >}}\n",
    );
    root.write("pages/demo.py", "print('Result', 42)\n");
    root.write("pages/data.txt", "Document asset");
    let output = tempfile::tempdir().unwrap();
    for expected in [ExecutionOrigin::Executed, ExecutionOrigin::Cache] {
        let snapshot = build(&root, &output.path().join("site"));
        assert_eq!(origin(&snapshot), expected);
    }
    root.write("pages/demo.py", "print('Result', 43)\n");
    let snapshot = build(&root, &output.path().join("site"));
    assert_eq!(origin(&snapshot), ExecutionOrigin::Executed);
    assert!(
        std::fs::read_to_string(output.path().join("site/index.html"))
            .unwrap()
            .contains("Result 43")
    );
    root.remove("pages/_compute.md");
    root.remove("pages/demo.py");
    root.remove("pages/index.qmd");
    root.remove("pages/_metadata.yml");
    root.remove("pages/data.txt");
    root.remove("parts/first.md");
    commands::generate(GenerateOptions {
        input: root.path().join(".diplodocus/documentation.sqlite"),
        output: output.path().join("offline"),
    })
    .unwrap();
    support::assert_output_tree(&output.path().join("site"), &output.path().join("offline"));
}

#[test]
fn executable_listing_and_table_have_independent_captions_and_anchors() {
    let root = workspace("python3");
    root.write(
        "pages/index.qmd",
        r#"# Guide

See @lst-data and @tbl-data.

```{#lst-first .python lst-cap="Setup"}
x = 1
```

```{python}
#| lst-label: lst-data
#| lst-cap: 'Build <data> & report'
#| code-fold: true
#| label: tbl-data
#| tbl-cap: Observations
display({"text/markdown": "| Value |\n| --- |\n| 42 |"}, raw=True)
```

```{python}
#| echo: false
#| lst-label: lst-hidden
#| lst-cap: Hidden caption
print("visible output")
```
"#,
    );
    let output = tempfile::tempdir().unwrap();
    for expected in [ExecutionOrigin::Executed, ExecutionOrigin::Cache] {
        assert_eq!(origin(&build(&root, &output.path().join("site"))), expected);
    }
    for ext in ["html", "md"] {
        let page =
            std::fs::read_to_string(output.path().join(format!("site/index.{ext}"))).unwrap();
        for id in ["lst-data", "tbl-data"] {
            assert_eq!(page.matches(&format!("id=\"{id}\"")).count(), 1);
        }
        assert!(page.contains("Listing 2: Build"));
        assert!(page.contains("Table 1"));
        assert!(page.contains("Observations"));
        assert!(page.contains("visible output"));
        assert!(!page.contains("Hidden caption"));
        let listing = page.find("id=\"lst-data\"").unwrap();
        let table = page.find("id=\"tbl-data\"").unwrap();
        assert!(page[listing..table].contains("display"));
        assert!(page[table..].contains("Observations"));
        if ext == "html" {
            assert!(page.contains("href=\"#lst-data\">Listing 2</a>"));
            assert!(page.contains("href=\"#tbl-data\">Table 1</a>"));
            assert!(page.contains("Build &lt;data&gt; &amp; report"));
            assert!(page[listing..table].contains("class=\"code-fold\""));
        }
    }
    root.remove("pages/index.qmd");
    commands::generate(GenerateOptions {
        input: root.path().join(".diplodocus/documentation.sqlite"),
        output: output.path().join("offline"),
    })
    .unwrap();
    support::assert_output_tree(&output.path().join("site"), &output.path().join("offline"));
}

#[test]
fn computed_captions_follow_execution_order_even_when_displayed_first() {
    let root = workspace("python3");
    root.write("pages/index.qmd", include_str!("fixtures/captions.qmd"));
    let output = tempfile::tempdir().unwrap();
    for expected in [ExecutionOrigin::Executed, ExecutionOrigin::Cache] {
        assert_eq!(origin(&build(&root, &output.path().join("site"))), expected);
    }
    root.remove("pages/index.qmd");
    commands::generate(GenerateOptions {
        input: root.path().join(".diplodocus/documentation.sqlite"),
        output: output.path().join("offline"),
    })
    .unwrap();
    support::assert_output_tree(&output.path().join("site"), &output.path().join("offline"));
    let html = std::fs::read_to_string(output.path().join("offline/index.html")).unwrap();
    let md = std::fs::read_to_string(output.path().join("offline/index.md")).unwrap();
    let figure = html.split_once("id=\"fig-sizes\"").unwrap().1;
    assert!(
        figure
            .find("Sizes of the <strong>2 samples</strong>")
            .unwrap()
            < figure.find("<img").unwrap()
    );
    assert!(
        html.contains("<figcaption>Table 1: The samples contain 30 observations.</figcaption>")
    );
    assert!(
        html.contains("class=\"caption-margin\">Table 2: Each count divided by the total of 30.")
    );
    assert!(html.contains("<caption style=\"caption-side:bottom\">Overall sample size</caption>"));
    assert!(md.find("Sizes of the **2 samples**").unwrap() < md.find("![").unwrap());
    assert!(
        md.find("| A | 12 |").unwrap() < md.find("The samples contain 30 observations.").unwrap()
    );
    assert!(md.find("60%").unwrap() < md.find("Each count divided").unwrap());
    assert!(!md.contains("{python}"));
}
