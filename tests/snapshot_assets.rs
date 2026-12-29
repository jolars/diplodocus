mod support;

use std::io::Cursor;

use diplodocus::assembly::assemble_workspace;
use diplodocus::provenance::fingerprint_bytes;
use diplodocus::rendering::render_site;
use diplodocus::site::Site;
use diplodocus::snapshots::Snapshot;
use diplodocus::validation::{ReferenceTarget, resolve_workspace};
use image::{ImageFormat, RgbImage};

const SVG: &str = "<svg xmlns='http://www.w3.org/2000/svg'><circle r='3'/></svg>";

fn images() -> Vec<(&'static str, &'static str, Vec<u8>)> {
    let mut images = vec![("svg", "image/svg+xml", SVG.as_bytes().to_vec())];
    for (extension, media, format) in [
        ("png", "image/png", ImageFormat::Png),
        ("jpg", "image/jpeg", ImageFormat::Jpeg),
    ] {
        let mut bytes = Cursor::new(Vec::new());
        RgbImage::from_pixel(2, 2, image::Rgb([10, 20, 40]))
            .write_to(&mut bytes, format)
            .unwrap();
        images.push((extension, media, bytes.into_inner()));
    }
    images
}

fn workspace(execute: bool) -> support::TestWorkspace {
    let root = support::TestWorkspace::new();
    root.write(
        "diplodocus.yaml",
        format!(
            "project:\n  name: \"Assets\"\nrepositories:\n  - id: \"docs\"\n    path: \".\"\ncontent:\n  - id: \"guide\"\n    owner: \"project\"\n    repository: \"docs\"\n    path: \"guide\"\n    mount: \"guide\"\n    format: \"qmd\"\n    execution:\n      {}",
            if execute {
                "mode: \"execute\"\n      engine: \"jupyter\"\n      kernel: \"python3\"\n"
            } else {
                "mode: \"never\"\n"
            }
        ),
    );
    root
}

fn handoff(snapshot: Snapshot, expected: &[(&str, &str, Vec<u8>)]) -> Snapshot {
    let export = snapshot.canonical_export().unwrap();
    let producer = tempfile::tempdir().unwrap();
    let original = producer.path().join("original.sqlite");
    snapshot.publish(&original).unwrap();
    let consumer = tempfile::tempdir().unwrap();
    let copy = consumer.path().join("copy.sqlite");
    std::fs::copy(original, &copy).unwrap();
    drop(snapshot);
    producer.close().unwrap();

    let database =
        rusqlite::Connection::open_with_flags(&copy, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    let count: i64 = database
        .query_row("SELECT count(*) FROM assets", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, expected.len() as i64);
    for (_, media, bytes) in expected {
        let (stored_media, stored_bytes): (String, Vec<u8>) = database
            .query_row(
                "SELECT media_type, bytes FROM assets WHERE digest = ?1",
                [fingerprint_bytes(bytes).value],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(stored_media, *media);
        assert_eq!(stored_bytes, *bytes);
    }
    drop(database);
    let loaded = Snapshot::load(&copy).unwrap();
    assert_eq!(loaded.canonical_export().unwrap(), export);
    assert_eq!(std::fs::read_dir(consumer.path()).unwrap().count(), 1);
    loaded
}

fn assert_rendered_assets(snapshot: &Snapshot, expected: &[(&str, &str, Vec<u8>)]) {
    let rendered = render_site(&Site::new(snapshot).unwrap()).unwrap();
    assert_eq!(snapshot.assets().len(), expected.len());
    for (extension, media, bytes) in expected {
        let fingerprint = fingerprint_bytes(bytes);
        let asset = &snapshot.assets()[&fingerprint.value];
        assert_eq!(asset.fingerprint, fingerprint);
        assert_eq!(asset.bytes, *bytes);
        assert_eq!(asset.media_type, *media);
        let route = format!("assets/{}.{extension}", fingerprint.value);
        assert_eq!(rendered.files()[&route].bytes, *bytes);
        assert_eq!(rendered.files()[&route].media_type, *media);
    }
}

#[test]
fn checked_in_images_and_downloads_survive_without_a_checkout() {
    let root = workspace(false);
    let mut expected = images();
    expected.push((
        "bin",
        "application/octet-stream",
        b"\0\xffdownload\r\n".to_vec(),
    ));
    expected.push(("bin", "application/octet-stream", Vec::new()));
    for (extension, _, bytes) in &expected[..3] {
        root.write(format!("guide/picture.{extension}"), bytes);
    }
    root.write("guide/alias.bin", &expected[1].2);
    root.write("guide/report.pdf", &expected[3].2);
    root.write("guide/empty.bin", &expected[4].2);
    let source = "# Assets\n\n[PNG download](alias.bin)\n\n\
        ![SVG](picture.svg) ![PNG](picture.png) ![JPEG](picture.jpg)\n\n\
        [Report](report.pdf#page=2) [Empty](empty.bin)\n";
    root.write("guide/index.qmd", source);
    root.write("guide/another.qmd", source);
    let sources = assemble_workspace(root.path().join("diplodocus.yaml")).unwrap();
    let resolved = resolve_workspace(&sources).unwrap();
    let snapshot = Snapshot::from_sources(&sources, &resolved).unwrap();
    let source_path = root.path().to_owned();
    drop((sources, resolved, root));
    assert!(!source_path.exists());

    let loaded = handoff(snapshot, &expected);
    assert_rendered_assets(&loaded, &expected);
    assert_eq!(loaded.documents().len(), 2);
    let rendered = render_site(&Site::new(&loaded).unwrap()).unwrap();
    let html = std::str::from_utf8(&rendered.files()["guide/index.html"].bytes).unwrap();
    for document in loaded.documents() {
        assert_eq!(document.references.len(), 6);
        for reference in &document.references {
            let ReferenceTarget::Asset { asset, fragment } = &reference.target else {
                panic!("expected an asset for {}", reference.spelling);
            };
            let index = match reference.spelling.as_str() {
                "picture.svg" => 0,
                "alias.bin" | "picture.png" => 1,
                "picture.jpg" => 2,
                "report.pdf#page=2" => 3,
                "empty.bin" => 4,
                spelling => panic!("unexpected asset reference: {spelling}"),
            };
            let (extension, _, bytes) = &expected[index];
            assert_eq!(asset.fingerprint, fingerprint_bytes(bytes));
            assert_eq!(loaded.assets()[&asset.fingerprint.value].bytes, *bytes);
            assert_eq!(
                asset.path.as_str(),
                format!("content-assets/sha256/{}", asset.fingerprint.value)
            );
            let mut url = format!("../assets/{}.{extension}", asset.fingerprint.value);
            if reference.spelling == "report.pdf#page=2" {
                assert_eq!(fragment.as_deref(), Some("page=2"));
                url.push_str("#page%3D2");
            } else {
                assert!(fragment.is_none());
            }
            assert!(html.contains(&format!("\"{url}\"")), "{url}");
        }
    }
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn generated_figures_survive_without_sources_staging_or_execution_cache() {
    use std::collections::{BTreeMap, BTreeSet};

    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;
    use diplodocus::assembly::WorkspaceExecution;
    use diplodocus::execution::{ExecutionDeadlines, ValidatedRepresentationRef};
    use diplodocus::ir::{ExecutionOrigin, ProvenanceActivity};
    use diplodocus::validation::resolve_executed_workspace;

    let root = workspace(true);
    let mut expected = images();
    let visible = "<svg xmlns='http://www.w3.org/2000/svg'><circle r='7'/></svg>";
    expected.push(("svg", "image/svg+xml", visible.as_bytes().to_vec()));
    let bundle = serde_json::json!({
        "image/svg+xml": SVG,
        "image/png": STANDARD.encode(&expected[1].2),
        "image/jpeg": STANDARD.encode(&expected[2].2),
    });
    root.write("guide/download.bin", &expected[1].2);
    let source = format!(
        "# Figures\n\n[PNG download](download.bin)\n\n\
         ```{{python}}\n#| include: false\n\
         from IPython.display import display\ndisplay({bundle}, raw=True)\n```\n\n\
         ```{{python}}\n#| echo: false\n\
         display({{'image/svg+xml': {}}}, raw=True)\n```\n",
        serde_json::to_string(visible).unwrap(),
    );
    root.write("guide/index.qmd", &source);
    root.write("guide/another.qmd", &source);
    let stage = tempfile::tempdir().unwrap();
    let mut snapshot = None;
    for origin in [ExecutionOrigin::Executed, ExecutionOrigin::Cache] {
        let sources = assemble_workspace(root.path().join("diplodocus.yaml")).unwrap();
        let executed = sources
            .execute(WorkspaceExecution {
                staging_parent: stage.path(),
                deadlines: ExecutionDeadlines::default(),
                cancellation: Box::pin(std::future::pending()),
            })
            .await
            .unwrap();
        assert_eq!(executed.executed_pages().len(), 2);
        for page in executed.executed_pages().values() {
            assert!(matches!(
                page.validated().record().provenance.as_ref().unwrap().execution.activity,
                ProvenanceActivity::Execution { origin: actual, .. } if actual == origin
            ));
        }
        let resolved = resolve_executed_workspace(&executed).unwrap();
        snapshot = Some(Snapshot::from_executed(&executed, &resolved).unwrap());
        executed.discard().unwrap();
        assert_eq!(std::fs::read_dir(stage.path()).unwrap().count(), 0);
    }
    assert!(!support::files_under(&root.path().join(".diplodocus/cache/execution")).is_empty());
    let source_path = root.path().to_owned();
    let stage_path = stage.path().to_owned();
    drop(root);
    stage.close().unwrap();
    assert!(!source_path.exists());
    assert!(!stage_path.exists());

    let loaded = handoff(snapshot.unwrap(), &expected);
    assert_rendered_assets(&loaded, &expected);
    let mut paths_by_digest: BTreeMap<_, BTreeSet<_>> = BTreeMap::new();
    for id in loaded.workspace().pages.keys() {
        let page = loaded.executed_page(id).unwrap();
        assert_eq!(page.record().assets.len(), 4);
        assert_eq!(page.record().cells.len(), 2);
        for cell in &page.record().cells {
            assert_eq!(cell.outputs.len(), 1);
            let output = &cell.outputs[0];
            assert_eq!(
                output.output.representations.len(),
                if cell.ordinal == 0 { 3 } else { 1 }
            );
            for index in 0..output.output.representations.len() {
                let Some(ValidatedRepresentationRef::Asset(asset)) =
                    page.representation(cell.ordinal, output.slot, index)
                else {
                    panic!("missing restored figure");
                };
                let stored = &loaded.assets()[&asset.reference.fingerprint.value];
                assert_eq!(asset.media_type, stored.media_type);
                assert_eq!(asset.byte_size, stored.bytes.len() as u64);
                paths_by_digest
                    .entry(asset.reference.fingerprint.value.clone())
                    .or_default()
                    .insert(asset.reference.path.clone());
            }
        }
    }
    assert_eq!(paths_by_digest.len(), 4);
    assert!(paths_by_digest.values().all(|paths| paths.len() == 2));
    let rendered = render_site(&Site::new(&loaded).unwrap()).unwrap();
    let html = std::str::from_utf8(&rendered.files()["guide/index.html"].bytes).unwrap();
    let visible_digest = fingerprint_bytes(visible.as_bytes()).value;
    assert!(html.contains(&format!("src=\"../assets/{visible_digest}.svg\"")));
    for (extension, _, bytes) in &expected[..3] {
        let digest = fingerprint_bytes(bytes).value;
        assert!(!html.contains(&format!("src=\"../assets/{digest}.{extension}\"")));
    }
    let png_digest = fingerprint_bytes(&expected[1].2).value;
    assert!(html.contains(&format!("href=\"../assets/{png_digest}.png\"")));
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn output_layout_and_table_captions_survive_cache_and_offline_generation() {
    use diplodocus::assembly::WorkspaceExecution;
    use diplodocus::validation::resolve_executed_workspace;
    let root = workspace(true);
    let trends = include_str!("fixtures/output-layout.qmd")
        .replacen(
            "---\n",
            "---\ncrossref:\n  fig-prefix: Fig.\n  fig-labels: roman\n  subref-labels: roman i\n",
            1,
        )
        .replace(
            "#| label: fig-trends",
            "#| label: fig-trends\n#| fig-cap-location: top",
        );
    let source = format!(
        "{trends}\n{}",
        r#"
```{python}
#| echo: false
#| label: tbl-auto
#| tbl-subcap: true
from IPython.display import clear_output
display({"text/html":"<table><tr><td>Discarded</td></tr></table>"}, raw=True)
clear_output()
display({"text/html":"<table><tr><td>One</td></tr></table><table><tr><td>Two</td></tr></table>"}, raw=True)
```

```{python}
#| echo: false
#| tbl-cap: 'Values <by> group'
#| layout: [[2, -1, 1]]
display({"text/markdown": "| Group | Value |\n| --- | --- |\n| A | 2 |"}, raw=True)
display({"text/html": "<table><caption>Original</caption><tr><td>Other</td></tr></table>"}, raw=True)
```

```{python}
#| echo: false
#| layout-nrow: 3
#| layout-valign: bottom
#| layout-align: right
#| fig-cap: Not a figure
#| tbl-cap: Not a table
for i in range(4):
    display({"text/plain":str(i)}, raw=True)
```
"#
    );
    root.write("guide/index.qmd", source);
    root.write(
        "guide/other.qmd",
        "# Other\n\nCompare @fig-trends-2 and [-@fig-trends-1]. See [-@tbl-samples-2]. [Details](index.qmd#fig-trends-2)\n",
    );
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("outputs.sqlite");
    for cached in [false, true] {
        let sources = assemble_workspace(root.path().join("diplodocus.yaml")).unwrap();
        resolve_workspace(&sources).unwrap();
        let executed = sources
            .execute(WorkspaceExecution {
                staging_parent: temp.path(),
                deadlines: Default::default(),
                cancellation: Box::pin(std::future::pending()),
            })
            .await
            .unwrap();
        let page = executed
            .executed_pages()
            .values()
            .next()
            .unwrap()
            .validated();
        assert_eq!(
            cached,
            matches!(
                page.record()
                    .provenance
                    .as_ref()
                    .unwrap()
                    .execution
                    .activity,
                diplodocus::ir::ProvenanceActivity::Execution {
                    origin: diplodocus::ir::ExecutionOrigin::Cache,
                    ..
                }
            )
        );
        let resolved = resolve_executed_workspace(&executed).unwrap();
        let snapshot = Snapshot::from_executed(&executed, &resolved).unwrap();
        if cached {
            snapshot.publish(&path).unwrap();
        }
        executed.discard().unwrap();
    }
    drop(root);
    let snapshot = Snapshot::load(&path).unwrap();
    let site = Site::new(&snapshot).unwrap();
    let rendered = render_site(&site).unwrap();
    let file = |name: &str| std::str::from_utf8(&rendered.files()[name].bytes).unwrap();
    let html = file("guide/index.html");
    let md = file("guide/index.md");
    assert!(file("guide/other.html").contains("href=\"index.html#fig-trends-2\">Fig. I (ii)</a>"));
    assert!(file("guide/other.html").contains("href=\"index.html#fig-trends-1\">I (i)</a>"));
    assert!(file("guide/other.html").contains("href=\"index.html#tbl-samples-2\">3 (ii)</a>"));
    for page in [html, md] {
        assert!(page.contains("(i) Training"));
        assert!(page.contains("(ii) Validation"));
        assert_eq!(
            page.matches("Table 3: Errors on the two samples.").count(),
            1
        );
        for id in ["tbl-samples-1", "tbl-samples-2", "tbl-auto-1", "tbl-auto-2"] {
            assert_eq!(page.matches(&format!("id=\"{id}\"")).count(), 1, "{id}");
        }
        assert!(page.contains("<caption>(i)</caption>"));
        assert!(page.contains("<caption>(ii)</caption>"));
        assert!(
            page.find("The curved fit follows").unwrap() < page.find("(i) Linear fit").unwrap()
        );
        assert!(page.contains("(ii) Curved fit"));
        assert_eq!(page.matches("id=\"fig-trends-1\"").count(), 1);
        assert_eq!(page.matches("id=\"fig-trends-2\"").count(), 1);
    }
    assert_eq!(
        html.matches("class=\"output-figure figure-center\"")
            .count(),
        2
    );
    assert_eq!(html.matches("--plot-width:100%").count(), 2);
    assert_eq!(html.matches("--output-columns:repeat(2,").count(), 3);
    assert!(html.contains("class=\"output-spacer\""));
    assert_eq!(html.matches("grid-column-start:1").count(), 3);
    assert!(html.contains("align-items:end;justify-items:end"));
    assert!(html.contains("<caption>Mean absolute error by model</caption>"));
    assert_eq!(
        html.matches("<caption>Values &lt;by&gt; group</caption>")
            .count(),
        2,
        "{md}"
    );
    for text in [html, md] {
        for caption in [
            "Linear fit",
            "Curved fit",
            "The curved fit follows",
            "Mean absolute error by model",
            "Observed values and fitted trend",
        ] {
            assert!(text.contains(caption), "{caption}");
        }
        for absent in ["Not a figure", "Not a table", "Original"] {
            assert!(!text.contains(absent), "{absent}");
        }
    }
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn automatic_panels_follow_final_visible_images_and_validate_references_after_execution() {
    use diplodocus::assembly::WorkspaceExecution;
    use diplodocus::validation::resolve_executed_workspace;

    let root = workspace(true);
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("panels.sqlite");
    let source = r#"# Guide

See @fig-demo, @fig-demo-1 and @fig-demo-2. [First](#fig-demo-1)

```{python}
#| echo: false
#| label: fig-demo
#| fig-cap: Two panels
#| fig-subcap: true
from IPython.display import display, clear_output
image = {"image/svg+xml": "<svg xmlns='http://www.w3.org/2000/svg' width='40' height='40'><circle r='3'/></svg>"}
display(image, raw=True)
clear_output()
display(image, raw=True)
print("between")
display(image, raw=True)
```
"#;
    for (extra, valid) in [
        ("", true),
        ("", true),
        ("See @fig-demo-3.", false),
        ("## Conflict {#fig-demo-2}", false),
    ] {
        root.write("guide/index.qmd", format!("{source}\n{extra}\n"));
        let sources = assemble_workspace(root.path().join("diplodocus.yaml")).unwrap();
        resolve_workspace(&sources).unwrap();
        let executed = sources
            .execute(WorkspaceExecution {
                staging_parent: temp.path(),
                deadlines: Default::default(),
                cancellation: Box::pin(std::future::pending()),
            })
            .await
            .unwrap();
        let resolved = resolve_executed_workspace(&executed);
        if valid {
            let snapshot = Snapshot::from_executed(&executed, &resolved.unwrap()).unwrap();
            snapshot.publish(&path).unwrap();
        } else {
            assert!(resolved.is_err(), "{extra}");
        }
        executed.discard().unwrap();
    }
    drop(root);
    let loaded = Snapshot::load(&path).unwrap();
    let rendered = render_site(&Site::new(&loaded).unwrap()).unwrap();
    let html = std::str::from_utf8(&rendered.files()["guide/index.html"].bytes).unwrap();
    assert!(html.contains("href=\"#fig-demo-2\">Figure 1 (b)</a>"));
    assert!(html.contains("<figcaption>(a)</figcaption>"));
    assert!(html.contains("<figcaption>(b)</figcaption>"));
    for ext in ["html", "md"] {
        let page =
            std::str::from_utf8(&rendered.files()[&format!("guide/index.{ext}")].bytes).unwrap();
        let first = page.find("id=\"fig-demo-1\"").unwrap();
        let second = page.find("id=\"fig-demo-2\"").unwrap();
        assert!(page[first..second].contains("between"));
        assert!(page[second..].contains("(b)"));
        assert!(!page.contains("fig-demo-3"));
    }
}

#[test]
fn source_checks_only_defer_possible_panels() {
    for prefix in ["fig", "tbl"] {
        for (option, reference, valid) in [
            ("true", "demo-27", true),
            ("true", "demo-0", false),
            ("true", "demo-01", false),
            ("true", "other-1", false),
            ("[A, B]", "demo-3", false),
            ("[A, B]", "demo-2", true),
            ("true\n#| output: false", "demo-1", false),
            ("true\n#| eval: false", "demo-1", false),
        ] {
            let reference = format!("{prefix}-{reference}");
            let root = workspace(true);
            root.write("guide/index.qmd", format!("# Page\n\nSee @{reference}.\n\n```{{python}}\n#| label: {prefix}-demo\n#| {prefix}-subcap: {option}\npass\n```\n"));
            let sources = assemble_workspace(root.path().join("diplodocus.yaml")).unwrap();
            assert_eq!(
                resolve_workspace(&sources).is_ok(),
                valid,
                "{option} {reference}"
            );
        }
    }
}

#[test]
fn explicit_subcaption_ids_cannot_shadow_authored_anchors() {
    let root = workspace(true);
    root.write("guide/index.qmd", "# Page\n\n## Heading {#fig-demo-1}\n\n```{python}\n#| label: fig-demo\n#| fig-subcap: [First, Second]\npass\n```\n");
    let sources = assemble_workspace(root.path().join("diplodocus.yaml")).unwrap();
    let err = resolve_workspace(&sources).unwrap_err();
    assert!(
        err.diagnostics()
            .iter()
            .any(|d| d.message.contains("Generated subfigure `fig-demo-1`"))
    );
}
