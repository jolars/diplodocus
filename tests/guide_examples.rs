mod support;

use std::fs;
use std::process::{Command, Output};

const GUIDE: &str = r#"# Shared guide

```python run package=demo
from generated_demo import answer
from pathlib import Path
Path("executed").touch()
value = answer()
print("Python result:", value)
```

```r run
value <- answer()
cat("R result:", value, "\n")
plot(1:3, c(3, 1, 2))
```

```python run
print("Python continued:", value + 1)
```

```r run
cat("R continued:", value + 1L, "\n")
```

```python
raise AssertionError("illustrative fence ran")
```
"#;

const QMD_GUIDE: &str = r#"# Shared guide

[Jump to the result](#result) and see @lst-r-source, @fig-r-result and @fig-r-result-1.

```{python}
#| package: demo
#| include: false
from generated_demo import answer
from pathlib import Path
Path("executed").write_text("python")
value = answer()
print("hidden setup output")
```

```{python label=early}
#| label: result
#| echo: false
#| lst-label: lst-hidden
#| lst-cap: Hidden source caption
#| warning: false
import warnings
warnings.warn("hidden Python warning")
print("Python result:", value)
```

```{r}
#| label: fig-r-result
#| lst-label: lst-r-source
#| lst-cap: Plot the series
#| fig-width: 5
#| fig-height: 3.5
#| fig-cap: Native plot
#| fig-alt: Three observations
#| fig-subcap: [Series A]
#| out-width: 75%
stopifnot(readLines("executed", warn = FALSE) == "python")
writeLines("r", "executed")
value <- answer()
cat("R result:", value, "\n")
plot(1:3, c(3, 1, 2))
```

```{python}
#| eval: false
#| package: absent
raise AssertionError("illustrative fence ran")
```

```{python}
assert Path("executed").read_text().strip() == "r"
print("Python continued:", value + 1)
```

```{r}
#| output: false
#| echo: false
cat("hidden figure output")
plot(1:2)
```

```{r}
#| echo: false
#| warning: false
warning("hidden R warning")
message("visible R message")
```

```{r}
#| echo: false
#| message: false
warning("visible R warning")
message("hidden R message")
cat("R continued:", value + 1L, "\n")
```
"#;

fn command(root: &support::TestWorkspace, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_diplodocus"))
        .current_dir(root.path())
        .args(args)
        .output()
        .unwrap()
}

fn success(output: Output) {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
#[ignore = "native Python, Sphinx, and R guide acceptance"]
fn shared_guide_runs_against_both_checkouts_and_generates_offline() {
    assert_shared_guide("md", GUIDE, "", "```r run\nstop('broken guide')\n```");
}

#[test]
#[ignore = "native Python, Sphinx, and R guide acceptance"]
fn qmd_guide_runs_against_both_checkouts_and_generates_offline() {
    assert_shared_guide(
        "qmd",
        QMD_GUIDE,
        "    format: qmd\n",
        "```{r}\nstop('broken guide')\n```",
    );
}

fn assert_shared_guide(extension: &str, guide: &str, format: &str, failure: &str) {
    let root = support::TestWorkspace::from_fixture("generated-python");
    root.write(
        "generated_demo/__init__.py",
        "def answer():\n    return 42\n",
    );
    root.write("r/DESCRIPTION", "Package: guidedemo\nVersion: 0.1.0\nTitle: Guide Demo\nDescription: A guide fixture.\nLicense: MIT\nAuthor: Example Author\nMaintainer: Example Author <author@example.com>\nEncoding: UTF-8\n");
    root.write("r/NAMESPACE", "export(answer)\n");
    root.write("r/R/api.R", "answer <- function() 27L\n");
    root.write(
        "r/man/answer.Rd",
        "\\name{answer}\\alias{answer}\\title{Answer}\\usage{answer()}\\description{Answer.}\n",
    );
    root.write("diplodocus.yaml", format!("{}  - id: r\n    name: R demo\n    slug: r\n    ecosystem: r\n    repository: repo\n    path: r\n    metadata-path: DESCRIPTION\n    targets:\n      - id: api\n        extractor: r\n        path: .\n        role: public-api\ncontent:\n  - path: docs\n    mount: ''\n{format}    execution: {{ mode: execute, engine: native }}\n", root.read("diplodocus.yaml")));
    let guide_path = format!("docs/guide.{extension}");
    if extension == "qmd" {
        root.write(
            &guide_path,
            format!("{guide}\n[Overridden label](#early).\n"),
        );
        let output = command(&root, &["check"]);
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains("#early"));
    }
    root.write(&guide_path, guide);
    success(command(&root, &["check"]));
    assert!(!root.path().join("docs/executed").exists());

    success(command(&root, &["build"]));
    assert!(root.path().join("docs/executed").exists());
    let html = root.read("site/guide.html");
    if extension == "qmd" {
        assert!(html.contains("href=\"#result\""));
        assert!(html.contains("id=\"result\""));
        assert!(html.contains("href=\"#fig-r-result\">Figure 1</a>"));
        assert!(html.contains("id=\"fig-r-result\""));
        assert!(html.contains("href=\"#lst-r-source\">Listing 2</a>"));
        assert!(html.contains("Plot the series"));
        assert!(html.contains("illustrative fence ran"));
        assert!(html.contains("alt=\"Three observations\""));
        assert!(html.contains("Native plot"));
        assert!(html.contains("href=\"#fig-r-result-1\">Figure 1 (a)</a>"));
        assert!(html.contains("id=\"fig-r-result-1\""));
        assert!(html.contains("(a) Series A"));
        assert!(html.contains("width:75%"));
        let md = root.read("site/guide.md");
        assert!(md.contains("![Three observations]"));
        assert!(md.contains("Native plot") && md.contains("(a) Series A"));
        assert!(md.contains("id=\"fig-r-result-1\""));
        for page in [&html, &md] {
            assert!(!page.contains("Hidden source caption"));
            assert!(!page.contains("Listing 1"));
            assert!(page.contains("Plot the series"));
            assert!(!page.contains("hidden Python warning"));
            assert!(!page.contains("hidden R warning"));
            assert!(!page.contains("hidden R message"));
            assert!(page.contains("visible R message"));
            assert!(page.contains("visible R warning"));
        }
        assert!(!html.contains("hidden setup output"));
        assert!(!html.contains("hidden figure output"));
        assert_eq!(html.matches("<img ").count(), 1);
    }
    let mut previous = 0;
    for expected in [
        "Python result: 42",
        "R result: 27",
        "Python continued: 43",
        "R continued: 28",
    ] {
        let index = html
            .find(expected)
            .unwrap_or_else(|| panic!("missing {expected}"));
        assert!(index > previous);
        previous = index;
    }
    let plot = html[html.find("R result: 27").unwrap()..html.find("Python continued: 43").unwrap()]
        .split_once("<img ")
        .and_then(|(_, image)| image.split_once("src=\""))
        .and_then(|(_, source)| source.split_once('"'))
        .map(|(source, _)| source)
        .expect("R plot between the two output blocks");
    let figure = fs::read(root.path().join("site").join(plot)).unwrap();
    assert!(figure.starts_with(b"\x89PNG\r\n\x1a\n"));
    if extension == "qmd" {
        let image = image::load_from_memory(&figure).unwrap();
        assert_eq!((image.width(), image.height()), (480, 336));
    }
    let database = root.path().join(".diplodocus/documentation.sqlite");
    let snapshot = fs::read(&database).unwrap();

    if extension == "qmd" {
        let loaded = diplodocus::snapshots::Snapshot::load(&database).unwrap();
        let hidden = loaded
            .assets()
            .keys()
            .find(|digest| !plot.contains(digest.as_str()))
            .unwrap();
        let site = diplodocus::site::Site::new(&loaded).unwrap();
        let inventory = diplodocus::rendering::fragment_inventory(&site).unwrap();
        assert!(inventory.assets.iter().any(|asset| asset == plot));
        assert!(inventory.assets.iter().all(|asset| !asset.contains(hidden)));
        assert!(
            fs::read_dir(root.path().join("site/assets"))
                .unwrap()
                .all(|entry| {
                    !entry
                        .unwrap()
                        .file_name()
                        .to_string_lossy()
                        .contains(hidden)
                })
        );

        #[cfg(target_os = "linux")]
        {
            use diplodocus::assembly::{WorkspaceExecution, assemble_workspace};
            use diplodocus::snapshots::Snapshot;
            use diplodocus::validation::resolve_executed_workspace;

            let sources = assemble_workspace(root.path().join("diplodocus.yaml")).unwrap();
            let staging = tempfile::tempdir().unwrap();
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let executed = runtime
                .block_on(sources.execute(WorkspaceExecution {
                    staging_parent: staging.path(),
                    deadlines: Default::default(),
                    cancellation: Box::pin(std::future::pending()),
                }))
                .unwrap();
            let resolved = resolve_executed_workspace(&executed).unwrap();
            Snapshot::from_executed(&executed, &resolved).unwrap();
            executed.discard().unwrap();
        }
    }

    if extension == "qmd" {
        root.write(
            &guide_path,
            format!("{guide}\n{{{{< include ../parts/failing.md >}}}}\n"),
        );
        root.write(
            "parts/failing.md",
            "```{r}\n#| package: absent\nstop('should not run during check')\n```\n",
        );
        let output = command(&root, &["check"]);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success());
        assert!(stderr.contains("Package absent"), "{stderr}");
        assert!(stderr.contains("parts/failing.md"), "{stderr}");
        root.write("parts/failing.md", failure);
    } else {
        root.write(&guide_path, format!("{guide}\n{failure}\n"));
    }
    let output = command(&root, &["build"]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("broken guide"), "{stderr}");
    if extension == "qmd" {
        assert!(stderr.contains("parts/failing.md"), "{stderr}");
    }
    assert_eq!(fs::read(&database).unwrap(), snapshot);
    assert_eq!(root.read("site/guide.html"), html);

    if extension == "qmd" {
        root.write(
            &guide_path,
            format!("---\nexecute:\n  freeze: true\n---\n\n{guide}"),
        );
        success(command(&root, &["freeze", &guide_path]));
        fs::remove_file(root.path().join("docs/executed")).unwrap();
        success(command(&root, &["check"]));
        success(command(&root, &["build", "--no-cache"]));
        assert!(!root.path().join("docs/executed").exists());
        assert_eq!(root.read("site/guide.html"), html);
        // Switching policy changes the source. Refresh once, then reuse both
        // sessions and the visible and hidden R plots on the next build.
        root.write(
            &guide_path,
            format!("---\nexecute:\n  freeze: auto\n---\n\n{guide}"),
        );
        success(command(&root, &["extract"]));
        root.remove("docs/executed");
        success(command(&root, &["build"]));
        assert!(!root.path().join("docs/executed").exists());
        assert_eq!(root.read("site/guide.html"), html);
        root.write(
            "generated_demo/__init__.py",
            "def answer():\n    return 17\n",
        );
        let stale = command(&root, &["check"]);
        let error = String::from_utf8_lossy(&stale.stderr);
        assert!(
            !stale.status.success() && error.contains("diplodocus freeze"),
            "{error}"
        );
        fs::remove_dir_all(root.path().join("_freeze")).unwrap();
    }
    for directory in ["generated_demo", "r", "docs"] {
        fs::remove_dir_all(root.path().join(directory)).unwrap();
    }
    success(
        Command::new(env!("CARGO_BIN_EXE_diplodocus"))
            .current_dir(root.path())
            .env("PATH", "")
            .args([
                "generate",
                "--input",
                ".diplodocus/documentation.sqlite",
                "--output",
                "portable",
            ])
            .output()
            .unwrap(),
    );
    assert_eq!(root.read("portable/guide.html"), html);
    assert_eq!(
        fs::read(root.path().join("portable").join(plot)).unwrap(),
        figure
    );
    assert_eq!(root.read("portable/guide.md"), root.read("site/guide.md"));
}
