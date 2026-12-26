mod support;

#[cfg(target_os = "linux")]
use std::fs;
use std::process::{Command, Output};
use support::TestWorkspace;

const CONFIG: &str = "project: {name: Frozen}
repositories:
  - {id: repo, path: .}
content:
  - id: guide
    owner: project
    repository: repo
    path: docs
    mount: ''
    format: qmd
    execution:
      mode: execute
      engine: jupyter
      kernel: python3
      declared-environment-inputs: [data.txt]
";
const GUIDE: &str = r#"---
execute:
  freeze: true
params:
  count: 42
---

# Frozen

{{< include ../parts/prose.md >}}

```{python}
#| echo: false
#| fig-cap: Saved figure
from pathlib import Path
from IPython.display import display
Path('ran').touch()
display({'image/svg+xml': '<svg xmlns="http://www.w3.org/2000/svg"><circle r="3"/></svg>'}, raw=True)
```

The answer is `{python} count + 1`.

```{python}
#| echo: false
#| tbl-cap: Frozen counts
display({'text/html': '<table><tr><td>Observed</td></tr></table>'}, raw=True)
```
"#;
#[cfg(target_os = "linux")]
const MANIFEST: &str = "_freeze/repo/guide/docs/page.qmd/manifest.json";

fn workspace() -> TestWorkspace {
    let root = TestWorkspace::new();
    root.write("diplodocus.yaml", CONFIG);
    root.write("data.txt", "a");
    root.write("docs/page.qmd", GUIDE);
    root.write("parts/prose.md", "An included paragraph.\n");
    root
}

fn cli(root: &TestWorkspace, args: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_diplodocus"));
    if args[0] != "freeze" {
        command
            .env("PATH", "")
            .env("JUPYTER_PATH", root.path().join("missing"));
    }
    command
        .current_dir(root.path())
        .args(args)
        .output()
        .unwrap()
}

#[cfg(target_os = "linux")]
fn success(root: &TestWorkspace, args: &[&str]) {
    let output = cli(root, args);
    assert!(
        output.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn rejected(root: &TestWorkspace, args: &[&str]) {
    let output = cli(root, args);
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.status.success()
            && error.contains("diplodocus freeze")
            && error.contains("docs/page.qmd"),
        "{args:?}: {error}"
    );
}

#[test]
fn missing_results_never_execute_and_refresh_requires_an_opted_in_page() {
    let root = workspace();
    rejected(&root, &["check"]);
    rejected(&root, &["build"]);
    root.write(
        "docs/page.qmd",
        GUIDE.replace("freeze: true", "freeze: false"),
    );
    assert!(!cli(&root, &["freeze", "docs/page.qmd"]).status.success());
    assert!(!root.path().join("docs/ran").exists());
    assert!(!root.path().join("_freeze").exists());
}

#[test]
#[cfg(target_os = "linux")]
fn frozen_results_are_portable_checked_and_refreshed_explicitly() {
    let root = workspace();
    root.write(
        "docs/live.qmd",
        "# Live\n\n```{python}\nraise Exception('not selected')\n```\n",
    );
    root.write("docs/other.qmd", GUIDE.replace("# Frozen", "# Other"));
    success(&root, &["freeze", "docs/page.qmd"]);
    assert!(
        !root
            .path()
            .join("_freeze/repo/guide/docs/other.qmd")
            .exists()
    );
    root.remove("docs/other.qmd");
    success(&root, &["check"]);
    root.remove("docs/ran");
    root.write(
        "docs/live.qmd",
        "# Live\n\n```{python}\nprint('live result')\n```\n",
    );
    let mixed = Command::new(env!("CARGO_BIN_EXE_diplodocus"))
        .current_dir(root.path())
        .arg("build")
        .output()
        .unwrap();
    assert!(
        mixed.status.success(),
        "{}",
        String::from_utf8_lossy(&mixed.stderr)
    );
    assert!(root.read("site/live.html").contains("live result"));
    assert!(!root.path().join("docs/ran").exists());
    root.remove("docs/live.qmd");
    let manifest = root.read(MANIFEST);
    assert!(!manifest.contains(root.path().to_str().unwrap()));
    success(&root, &["build", "--no-cache"]);
    assert!(!root.path().join("docs/ran").exists());
    let html = root.read("site/page.html");
    assert!(
        html.contains("Saved figure") && html.contains("The answer is 43."),
        "{html}"
    );
    assert!(html.contains("<caption>Frozen counts</caption>"));
    let snapshot = root.read("site/page.md");
    root.write(
        "diplodocus.yaml",
        CONFIG.replace("python3", "different-kernel"),
    );
    rejected(&root, &["check"]);
    root.write("diplodocus.yaml", CONFIG);
    root.write("parts/prose.md", "Changed.\n");
    rejected(&root, &["extract"]);
    root.write("parts/prose.md", "An included paragraph.\n");
    root.write("data.txt", "b");
    rejected(&root, &["check"]);
    root.write("data.txt", "a");
    root.write("docs/page.qmd", GUIDE.replace("count: 42", "count: 9"));
    rejected(&root, &["build"]);
    root.write(
        "docs/page.qmd",
        GUIDE.replace("Path('ran').touch()", "raise ValueError('failed refresh')"),
    );
    assert!(!cli(&root, &["freeze", "--all"]).status.success());
    assert_eq!(manifest, root.read(MANIFEST));
    root.write("docs/page.qmd", GUIDE);
    root.write(
        MANIFEST,
        manifest.replace("diplodocus-freeze-v1", "unknown"),
    );
    rejected(&root, &["check"]);
    root.write(MANIFEST, manifest.replace("Frozen counts", "Edited result"));
    rejected(&root, &["check"]);
    root.write(MANIFEST, &manifest);
    let asset = fs::read_dir(root.path().join(MANIFEST).parent().unwrap())
        .unwrap()
        .flatten()
        .find(|f| f.file_name().len() == 64)
        .unwrap()
        .path();
    fs::write(&asset, "corrupt").unwrap();
    rejected(&root, &["check"]);
    fs::remove_file(asset).unwrap();
    rejected(&root, &["build"]);
    success(&root, &["freeze", "--all"]);
    success(&root, &["extract"]);
    fs::remove_dir_all(root.path().join("_freeze")).unwrap();
    success(
        &root,
        &[
            "generate",
            "--input",
            ".diplodocus/documentation.sqlite",
            "--output",
            "offline",
        ],
    );
    assert_eq!(root.read("offline/page.md"), snapshot);
    assert_eq!(root.read("offline/page.html"), html);
}

#[test]
#[cfg(target_os = "linux")]
fn auto_refreshes_only_missing_or_stale_guides_after_validation() {
    let root = workspace();
    let guide = GUIDE.replace("freeze: true", "freeze: auto");
    root.write("docs/page.qmd", &guide);
    let live = |command: &str| {
        Command::new(env!("CARGO_BIN_EXE_diplodocus"))
            .current_dir(root.path())
            .arg(command)
            .output()
            .unwrap()
    };
    let run = |command: &str| {
        let output = live(command);
        assert!(
            output.status.success(),
            "{command}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    rejected(&root, &["check"]);
    assert!(!root.path().join("_freeze").exists());
    run("build");
    root.remove("docs/ran");
    let first = root.read(MANIFEST);
    assert!(root.read("site/page.html").contains("The answer is 43."));
    success(&root, &["check"]);
    success(&root, &["build", "--no-cache"]);
    assert!(!root.path().join("docs/ran").exists());
    assert_eq!(root.read(MANIFEST), first);

    // Reuse a current page even while another page needs a kernel.
    root.write(
        "docs/second.qmd",
        guide
            .replace("# Frozen", "# Second")
            .replace("'ran'", "'second'"),
    );
    run("extract");
    root.remove("docs/second");
    assert!(!root.path().join("docs/ran").exists());
    root.remove("docs/second.qmd");

    let edited = guide.replace("count: 42", "count: 9");
    root.write("docs/page.qmd", &edited);
    rejected(&root, &["check"]);
    assert_eq!(root.read(MANIFEST), first);
    run("extract");
    root.remove("docs/ran");
    let updated = root.read(MANIFEST);
    assert_ne!(updated, first);
    success(&root, &["build"]);
    assert!(root.read("site/page.html").contains("The answer is 10."));

    root.write("data.txt", "changed");
    run("build");
    root.remove("docs/ran");
    let current = root.read(MANIFEST);
    assert_ne!(current, updated);

    root.write(
        "docs/page.qmd",
        edited.replace("Path('ran').touch()", "raise ValueError('bad refresh')"),
    );
    assert!(!live("build").status.success());
    assert_eq!(root.read(MANIFEST), current);
    // A successful kernel run can still produce invalid documentation.
    root.write("docs/page.qmd", edited.replace("Path('ran').touch()",
        "from IPython.display import Markdown\ndisplay(Markdown('[`missing-generated-reference`]'))"));
    let invalid = live("extract");
    let error = String::from_utf8_lossy(&invalid.stderr);
    assert!(
        !invalid.status.success() && error.contains("unresolved-item-reference"),
        "{error}"
    );
    assert_eq!(root.read(MANIFEST), current);
    root.write("docs/page.qmd", &edited);
    success(&root, &["build"]);

    // Reject tampered results without silently authorizing a fallback run.
    root.write(MANIFEST, current.replace("Frozen counts", "Damaged counts"));
    rejected(&root, &["build"]);
    assert!(!root.path().join("docs/ran").exists());
    success(&root, &["freeze", "docs/page.qmd"]);
    root.remove("docs/ran");
    success(&root, &["check"]);
    success(&root, &["freeze", "--all"]);
    root.remove("docs/ran");
}
