mod support;

use diplodocus::assembly::assemble_workspace;
use diplodocus::snapshots::Snapshot;
use diplodocus::validation::resolve_workspace;

fn workspace(source: &str) -> support::TestWorkspace {
    let root = support::TestWorkspace::new();
    root.write(
        "diplodocus.yaml",
        "project: {name: Code}\ncontent: [{path: docs, mount: guide, format: qmd}]\n",
    );
    root.write("docs/index.qmd", source);
    root.write(
        "docs/other.qmd",
        "# Other\n\n```{python}\n#| label: demo\nexample_source()\n```\n",
    );
    root.write("docs/data.ipynb", include_str!("fixtures/embeds.ipynb"));
    root.write("docs/clip.mp4", "example bytes");
    root
}

#[test]
fn embeds_survive_offline_rendering() {
    let root = workspace(
        r#"# Examples

{{< video clip.mp4 title="Project overview" width="640" start="3" >}}

{{< video https://youtu.be/abc-123 aria-label="Watch it" >}}

{{< embed other.qmd#demo >}}

{{< embed data.ipynb#total echo=true >}}

{{< embed data.ipynb#results >}}
"#,
    );
    root.write(
        "docs/_metadata.yml",
        "code-overflow: wrap\ncode-tools: true\n",
    );
    root.write(
        "docs/other.qmd",
        format!(
            "---\ncode-overflow: scroll\ncode-tools: false\n---\n{}",
            root.read("docs/other.qmd")
        ),
    );
    let sources = assemble_workspace(root.path().join("diplodocus.yaml")).unwrap();
    let snapshot = Snapshot::from_sources(&sources, &resolve_workspace(&sources).unwrap()).unwrap();
    let artifact = tempfile::tempdir().unwrap();
    let database = artifact.path().join("code.sqlite");
    snapshot.publish(&database).unwrap();
    drop(sources);
    drop(root);
    let loaded = Snapshot::load(&database).unwrap();
    let site = diplodocus::site::Site::new(&loaded).unwrap();
    let rendered = diplodocus::rendering::render_site(&site).unwrap();
    let file = |path: &str| String::from_utf8(rendered.files()[path].bytes.clone()).unwrap();
    let html = file("guide/index.html");
    let md = file("guide/index.md");
    let other = file("guide/other.html");
    assert!(!other.contains("class=\"code-tools\""));
    assert!(other.contains("class=\"code-source code-overflow-scroll\""));
    assert!(html.contains("class=\"code-tools\""));
    assert_eq!(
        html.matches("class=\"code-source code-overflow-wrap\"")
            .count(),
        2
    );
    assert!(html.contains("<video "), "{md}");
    assert!(html.contains(".mp4#t=3"));
    assert!(html.contains("title=\"Project overview\""));
    assert!(html.contains("https://www.youtube-nocookie.com/embed/abc-123"));
    assert!(html.contains("&lt;second&gt;"));
    assert!(md.contains("example_source()"), "{md}");
    assert!(md.contains("print(19 + 23)"));
    assert_eq!(md.matches("<second>").count(), 1);
    assert!(!md.contains("other_source") && !html.contains("unsafe()"));
    assert!(
        rendered
            .files()
            .values()
            .any(|file| file.bytes == b"example bytes")
    );
}

#[test]
fn invalid_embeds_fail_before_rendering() {
    for target in [
        "video javascript:bad.mp4",
        "video https://youtube.com.evil.test/watch?v=id",
        "embed other.qmd#missing",
        "embed data.ipynb#missing",
        "embed data.ipynb",
        "embed https://example.com/data.ipynb#total",
    ] {
        let root = workspace(&format!("# Test\n\n{{{{< {target} >}}}}\n"));
        if let Ok(sources) = assemble_workspace(root.path().join("diplodocus.yaml")) {
            assert!(resolve_workspace(&sources).is_err(), "{target}");
        }
    }
}

#[test]
fn notebook_inputs_are_tracked_without_publishing_the_whole_file() {
    let root = workspace("# Guide\n\n{{< embed data.ipynb#addition output=false >}}\n");
    let sources = assemble_workspace(root.path().join("diplodocus.yaml")).unwrap();
    let resolved = resolve_workspace(&sources).unwrap();
    assert!(resolved.assets().is_empty());
    let selected = serde_json::to_string(resolved.records()).unwrap();
    assert!(selected.contains("print(19 + 23)"));
    assert!(!selected.contains("other_source"));
    root.write("docs/data.ipynb", "{}");
    assert!(resolved.revalidate().is_err());
}

#[test]
fn saved_plots_use_validated_images_and_ignore_active_content() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let mut image = std::io::Cursor::new(Vec::new());
    image::RgbImage::new(2, 2)
        .write_to(&mut image, image::ImageFormat::Png)
        .unwrap();
    let png = STANDARD.encode(image.into_inner());
    let root =
        workspace("# Guide\n\n{{< embed data.ipynb#plot >}}\n\n{{< embed data.ipynb#widget >}}\n");
    let book = serde_json::json!({"cells": [{
        "cell_type": "code", "id": "plot", "source": "draw()",
        "outputs": [
            {"data": {"image/png": png, "text/plain": "fallback"}},
            {"data": {"image/png": "ZmFrZQ==", "text/plain": "invalid image"}},
            {"data": {"text/html": "<script>unsafe()</script>"}}
        ]
    }, {
        "cell_type": "code", "id": "widget", "source": "hidden_source()",
        "outputs": [{"data": {"text/html": "<script>unsafe()</script>"}}]
    }]});
    root.write("docs/data.ipynb", book.to_string());
    let sources = assemble_workspace(root.path().join("diplodocus.yaml")).unwrap();
    let snapshot = Snapshot::from_sources(&sources, &resolve_workspace(&sources).unwrap()).unwrap();
    let site = diplodocus::site::Site::new(&snapshot).unwrap();
    let rendered = diplodocus::rendering::render_site(&site).unwrap();
    for file in ["guide/index.html", "guide/index.md"] {
        let content = std::str::from_utf8(&rendered.files()[file].bytes).unwrap();
        assert!(content.contains(&format!("data:image/png;base64,{png}")));
        assert!(content.contains("invalid image"));
        assert!(content.contains("No supported notebook output."));
        for unexpected in [
            "draw()",
            "hidden_source()",
            "unsafe()",
            "ZmFrZQ==",
            "fallback",
        ] {
            assert!(!content.contains(unexpected), "{unexpected}");
        }
    }
}
