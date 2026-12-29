mod support;

use diplodocus::assembly::assemble_workspace;
use diplodocus::snapshots::Snapshot;
use diplodocus::validation::resolve_workspace;

fn code_blocks(html: &str) -> Vec<(bool, String)> {
    use html5ever::tendril::TendrilSink;
    use markup5ever_rcdom::{Handle, NodeData, RcDom};

    fn text(node: &Handle) -> String {
        if let NodeData::Text { contents } = &node.data {
            return contents.borrow().to_string();
        }
        node.children.borrow().iter().map(text).collect()
    }

    fn visit(node: &Handle, blocks: &mut Vec<(bool, String)>) {
        if let NodeData::Element { name, attrs, .. } = &node.data
            && &*name.local == "pre"
        {
            let highlighted = attrs.borrow().iter().any(|attribute| {
                &*attribute.name.local == "class"
                    && attribute
                        .value
                        .split_whitespace()
                        .any(|c| c == "syntax-code")
            });
            blocks.push((highlighted, text(node)));
        }
        for child in node.children.borrow().iter() {
            visit(child, blocks);
        }
    }

    let document = html5ever::parse_document(RcDom::default(), Default::default()).one(html);
    let mut blocks = Vec::new();
    visit(&document.document, &mut blocks);
    blocks
}

#[test]
fn python_reexports_use_public_labels_and_retain_implementation_evidence() {
    use diplodocus::validation::resolve_item;

    let root = support::prepared_python_overloads_workspace();
    root.write("python/demo/_api.py", root.read("python/demo/_api.py").replace(
        "Retrieve one dataset, optionally returning its metadata.",
        "Retrieve one dataset, optionally returning its metadata.\n\n    See :func:`demo.load_data` and :func:`demo._api.fetch_data`.",
    ));
    root.write(
        "python/demo/__init__.py",
        "from ._api import Reader as DataReader\n\
        from ._api import fetch_data as load_data, fetch_data as z_data\n\
        from .native import native_value\n\
        __all__ = ['DataReader', 'load_data', 'z_data', 'native_value']\n",
    );
    let sources = assemble_workspace(root.path().join("diplodocus.yaml")).unwrap();
    let original_items = sources.workspace().packages["python"].items.clone();
    let snapshot = Snapshot::from_sources(&sources, &resolve_workspace(&sources).unwrap()).unwrap();
    let artifact = tempfile::tempdir().unwrap();
    let path = artifact.path().join("snapshot.sqlite");
    snapshot.publish(&path).unwrap();
    drop(sources);
    drop(root);
    let loaded = Snapshot::load(&path).unwrap();
    let rendered =
        diplodocus::rendering::render_site(&diplodocus::site::Site::new(&loaded).unwrap()).unwrap();
    assert_eq!(loaded.workspace().packages["python"].items, original_items);
    let search: Vec<serde_json::Value> =
        serde_json::from_slice(&rendered.files()["assets/search.json"].bytes).unwrap();

    for (public, canonical) in [
        ("demo.load_data", "demo._api.fetch_data"),
        ("demo.DataReader", "demo._api.Reader"),
        ("demo.DataReader.read", "demo._api.Reader.read"),
        ("demo.native_value", "demo.native.native_value"),
    ] {
        let reference = resolve_item(loaded.workspace(), Some("python"), public).unwrap();
        assert_eq!(
            reference,
            resolve_item(loaded.workspace(), Some("python"), canonical).unwrap()
        );
        let item = &loaded.workspace().packages["python"].items[&reference.item];
        assert_eq!(item.qualified_name, canonical);
        assert_eq!(
            item.source_location.as_ref().unwrap().path.as_str(),
            if canonical.starts_with("demo.native.") {
                "python/demo/native.py"
            } else {
                "python/demo/_api.py"
            }
        );
        let page_name = public.strip_suffix(".read").unwrap_or(public);
        let page_reference = resolve_item(loaded.workspace(), Some("python"), page_name).unwrap();
        let entries: Vec<_> = search
            .iter()
            .filter(|entry| entry["title"] == page_name)
            .collect();
        assert_eq!(entries.len(), 1);
        assert!(entries[0]["text"].as_str().unwrap().contains(canonical));
        let route = format!(
            "packages/python/reference/{}.html",
            diplodocus::provenance::fingerprint_bytes(page_reference.item.as_bytes()).value
        );
        let html = std::str::from_utf8(&rendered.files()[&route].bytes).unwrap();
        assert!(html.contains(&format!("<title>{page_name} · Python overloads</title>")));
        assert!(html.contains(&format!("<h1><code>{page_name}</code></h1>")));
        let label = page_name.rsplit('.').next().unwrap();
        assert!(
            html.contains(&format!("><code>{label}</code></a>"))
                || html.contains(&format!("<summary><code>{label}</code></summary>"))
        );
        assert!(!search.iter().any(|entry| entry["title"] == canonical));
        if public == "demo.load_data" {
            let destination = format!(
                "{}.html",
                route
                    .rsplit('/')
                    .next()
                    .unwrap()
                    .strip_suffix(".html")
                    .unwrap()
            );
            for spelling in [public, canonical] {
                assert!(html.contains(&format!(
                    "<a href=\"{destination}\"><code>{spelling}()</code></a>"
                )));
            }
            assert!(
                code_blocks(html)
                    .iter()
                    .all(|(_, source)| source.starts_with("load_data("))
            );
            assert_eq!(
                reference,
                resolve_item(loaded.workspace(), Some("python"), "demo.z_data").unwrap()
            );
            assert!(entries[0]["text"].as_str().unwrap().contains("demo.z_data"));
        }
    }
}

#[test]
fn python_reexport_labels_are_stable_and_prefer_public_modules() {
    use diplodocus::validation::resolve_item;

    let root = support::prepared_python_overloads_workspace();
    root.write(
        "python/demo/public_api.py",
        "from ._api import fetch_data as lookup\n",
    );
    for exports in [
        "from ._api import Reader as _PublicReader\n__all__ = ['_PublicReader']\n",
        "from ._api import fetch_data as z_data, fetch_data as a_data\n__all__ = ['z_data', 'a_data']\n",
        "from ._api import fetch_data as a_data, fetch_data as z_data\n__all__ = ['a_data', 'z_data']\n",
    ] {
        root.write("python/demo/__init__.py", exports);
        let sources = assemble_workspace(root.path().join("diplodocus.yaml")).unwrap();
        let snapshot =
            Snapshot::from_sources(&sources, &resolve_workspace(&sources).unwrap()).unwrap();
        let rendered =
            diplodocus::rendering::render_site(&diplodocus::site::Site::new(&snapshot).unwrap())
                .unwrap();
        let family =
            resolve_item(snapshot.workspace(), Some("python"), "demo._api.fetch_data").unwrap();
        let route = format!(
            "packages/python/reference/{}.html",
            diplodocus::provenance::fingerprint_bytes(family.item.as_bytes()).value
        );
        let html = std::str::from_utf8(&rendered.files()[&route].bytes).unwrap();
        let name = if exports.contains("_PublicReader") {
            "demo.public_api.lookup"
        } else {
            "demo.a_data"
        };
        assert!(html.contains(&format!("<h1><code>{name}</code></h1>")));
        if exports.contains("_PublicReader") {
            let search: Vec<serde_json::Value> =
                serde_json::from_slice(&rendered.files()["assets/search.json"].bytes).unwrap();
            assert!(search.iter().any(|entry| {
                entry["title"] == "demo._PublicReader"
                    && entry["text"]
                        .as_str()
                        .unwrap()
                        .contains("demo._PublicReader.read")
            }));
        }
    }
}

#[test]
fn python_overloads_share_one_page_navigation_entry_and_search_result() {
    use diplodocus::ir::{ItemLanguageData, PythonCallableRole, PythonDeclaration};
    use diplodocus::validation::resolve_item;

    let root = support::prepared_python_overloads_workspace();
    let sources = assemble_workspace(root.path().join("diplodocus.yaml")).unwrap();
    let snapshot = Snapshot::from_sources(&sources, &resolve_workspace(&sources).unwrap()).unwrap();
    let artifact = tempfile::tempdir().unwrap();
    let path = artifact.path().join("snapshot.sqlite");
    snapshot.publish(&path).unwrap();
    drop(sources);
    drop(root);
    let loaded = Snapshot::load(&path).unwrap();
    let rendered =
        diplodocus::rendering::render_site(&diplodocus::site::Site::new(&loaded).unwrap()).unwrap();
    let search: Vec<serde_json::Value> =
        serde_json::from_slice(&rendered.files()["assets/search.json"].bytes).unwrap();
    let overview =
        std::str::from_utf8(&rendered.files()["packages/python/index.html"].bytes).unwrap();
    let navigation = overview
        .split("<section class=\"nav-group\" role=\"group\" aria-label=\"API reference\">")
        .nth(1)
        .unwrap()
        .split("</nav>")
        .next()
        .unwrap();
    let sitemap = std::str::from_utf8(&rendered.files()["sitemap.xml"].bytes).unwrap();

    for (name, count, prose) in [
        ("demo.fetch_data", 3, Some("Retrieve one dataset")),
        ("demo.Reader.read", 2, Some("Return the artifact")),
        ("demo.native_value", 2, None),
    ] {
        let family = resolve_item(loaded.workspace(), Some("python"), name).unwrap();
        let item = &loaded.workspace().packages["python"].items[&family.item];
        let Some(ItemLanguageData::Python(data)) = &item.language_data else {
            panic!("missing Python semantics");
        };
        let PythonDeclaration::Callable {
            role: PythonCallableRole::Family { overloads },
            ..
        } = &data.declaration
        else {
            panic!("missing callable family");
        };
        assert_eq!(overloads.len(), count);
        let page_name = name.strip_suffix(".read").unwrap_or(name);
        let page_reference = resolve_item(loaded.workspace(), Some("python"), page_name).unwrap();
        let route = format!(
            "packages/python/reference/{}.html",
            diplodocus::provenance::fingerprint_bytes(page_reference.item.as_bytes()).value
        );
        let html = std::str::from_utf8(&rendered.files()[&route].bytes).unwrap();
        let expected = match name {
            "demo.fetch_data" => vec![
                "fetch_data(name: str, *, return_info: typing.Literal[False] = False) -> str",
                "fetch_data(name: str, *, return_info: typing.Literal[True]) -> tuple[str, str]",
                "fetch_data(name: str, *, return_info: bool) -> str | tuple[str, str]",
            ],
            "demo.Reader.read" => vec!["read(value: str) -> str", "read(value: bytes) -> bytes"],
            _ => vec![
                "native_value(value: int) -> int",
                "native_value(value: str) -> str",
            ],
        };
        assert_eq!(
            code_blocks(html),
            expected
                .iter()
                .map(|signature| (true, (*signature).into()))
                .collect::<Vec<_>>()
        );
        if let Some(prose) = prose {
            assert!(html.contains(prose));
        }
        assert_eq!(
            navigation
                .matches(&format!(
                    "><code>{}</code></a>",
                    loaded.workspace().packages["python"].items[&page_reference.item].name
                ))
                .count(),
            1
        );
        assert_eq!(
            search
                .iter()
                .filter(|entry| entry["title"] == page_name)
                .count(),
            1
        );
        assert!(sitemap.contains(&route));
        for (index, member) in overloads.iter().enumerate() {
            assert_eq!(
                resolve_item(loaded.workspace(), Some("python"), &member.item).unwrap(),
                *member
            );
            let digest = diplodocus::provenance::fingerprint_bytes(member.item.as_bytes()).value;
            assert!(html.contains(&format!("id=\"overload-{digest}\"")));
            let signature = html
                .split(&format!("id=\"overload-{digest}\""))
                .nth(1)
                .unwrap()
                .split("</div>")
                .next()
                .unwrap();
            assert_eq!(code_blocks(signature), [(true, expected[index].into())]);
            assert!(
                !rendered
                    .files()
                    .contains_key(&format!("packages/python/reference/{digest}.html"))
            );
            assert!(!sitemap.contains(&digest));
        }
    }
}

#[test]
fn qmd_guide_front_matter_controls_offline_html_and_markdown() {
    let root = support::TestWorkspace::new();
    root.write(
        "diplodocus.yaml",
        "project: {name: Metadata}\ncontent: [{path: docs, mount: guide, format: qmd}]\n",
    );
    root.write(
        "docs/index.qmd",
        include_str!("fixtures/qmd-guide-front-matter.qmd"),
    );
    root.write(
        "docs/without-toc.qmd",
        "---\ntitle: No table of contents\ntoc: false\nnumber-sections: false\n---\n\nSee @sec-details and @sec-inputs.\n\n## Details {#sec-details}\n",
    );
    let sources = assemble_workspace(root.path().join("diplodocus.yaml")).unwrap();
    let snapshot = Snapshot::from_sources(&sources, &resolve_workspace(&sources).unwrap()).unwrap();
    let artifact = tempfile::tempdir().unwrap();
    let path = artifact.path().join("snapshot.sqlite");
    snapshot.publish(&path).unwrap();
    drop(sources);
    drop(root);

    let loaded = Snapshot::load(&path).unwrap();
    let rendered =
        diplodocus::rendering::render_site(&diplodocus::site::Site::new(&loaded).unwrap()).unwrap();
    let html = std::str::from_utf8(&rendered.files()["guide/index.html"].bytes).unwrap();
    assert!(html.contains("name=\"description\" content=\"A guide to comparing prediction metrics on a shared dataset.\""));
    assert_eq!(html.matches("<h1").count(), 1);
    assert!(html.contains("A worked example using the same inputs"));
    assert!(html.contains("Maya Chen, Rafael Ortiz · 2026-03-05"));
    assert!(html.contains("href=\"#sec-inputs\">Section 1.1</a>"));
    assert!(html.contains("href=\"#sec-reading\">Further reading</a>"));
    let toc = html
        .split_once("aria-label=\"On this page\"")
        .unwrap()
        .1
        .split_once("</aside>")
        .unwrap()
        .0;
    assert!(toc.contains(">1 Setup<"));
    assert!(toc.contains(">3 Results<"));
    assert!(!toc.contains("Inputs"));
    assert!(!toc.contains("Background"));
    let markdown = std::str::from_utf8(&rendered.files()["guide/index.md"].bytes).unwrap();
    assert!(markdown.starts_with("# Comparing prediction metrics\n"));
    assert!(markdown.contains("Maya Chen, Rafael Ortiz · 2026-03-05"));
    assert!(markdown.contains("### 1.1 Inputs"));
    assert!(markdown.contains("#### Input checks"));
    assert!(markdown.contains("## Further reading"));
    let no_toc = std::str::from_utf8(&rendered.files()["guide/without-toc.html"].bytes).unwrap();
    assert!(!no_toc.contains("aria-label=\"On this page\""));
    assert!(no_toc.contains(">Details</h2>"));
    assert!(no_toc.contains("href=\"#sec-details\">Details</a>"));
    assert!(no_toc.contains("href=\"index.html#sec-inputs\">Section 1.1</a>"));
}

#[test]
fn qmd_extended_citations_preserve_bibliography_placement_offline() {
    let root = support::TestWorkspace::new();
    root.write(
        "diplodocus.yaml",
        "project: {name: Citations}\ncontent: [{path: docs, mount: guide, format: qmd}]\n",
    );
    root.write(
        "docs/references.bib",
        "@book{study, title={Primary Reference}, author={Jane Smith}, year={2020}}\n\
         @book{extra, title={Extra Reference}, author={John Gray}, year={2021}}\n\
         @book{other, title={Other Reference}, author={Anna Jones}, year={2022}}\n",
    );
    root.write(
        "docs/locator.csl",
        r#"<style xmlns="http://purl.org/net/xbiblio/csl" version="1.0" class="in-text">
  <info><title>Locator test</title><id>https://example.org/locator</id></info>
  <citation><layout delimiter="; "><group delimiter=" ">
    <text variable="citation-number"/>
    <label variable="locator" form="long"/>
    <text variable="locator"/>
  </group></layout></citation>
  <bibliography><layout><text variable="title"/></layout></bibliography>
</style>"#,
    );
    root.write(
        "docs/index.qmd",
        r##"---
bibliography: references.bib
csl: locator.csl
nocite: |
  @extra, @study
---
# Guide

## Intro

Compare [@study, chap. 3; @study, sec. 2.1; @study, p. 12].

## Reading list

::: {#refs}
Recommended reading.
:::

## Appendix
"##,
    );
    root.write(
        "docs/reading.qmd",
        "---\nbibliography: references.bib\nnocite: \"@*\"\n---\n# Reading\n",
    );
    let sources = assemble_workspace(root.path().join("diplodocus.yaml")).unwrap();
    let snapshot = Snapshot::from_sources(&sources, &resolve_workspace(&sources).unwrap()).unwrap();
    let artifact = tempfile::tempdir().unwrap();
    let path = artifact.path().join("snapshot.sqlite");
    snapshot.publish(&path).unwrap();
    drop(sources);
    drop(root);

    let loaded = Snapshot::load(&path).unwrap();
    let rendered =
        diplodocus::rendering::render_site(&diplodocus::site::Site::new(&loaded).unwrap()).unwrap();
    for extension in ["html", "md"] {
        let guide =
            std::str::from_utf8(&rendered.files()[&format!("guide/index.{extension}")].bytes)
                .unwrap();
        let before = guide.find("Recommended reading.").unwrap();
        let after = guide.rfind("Appendix").unwrap();
        let bibliography = &guide[before..after];
        assert!(bibliography.contains("id=\"refs\"") || guide[..before].contains("id=\"refs\""));
        assert!(!guide.contains("Other Reference"));
        assert_eq!(bibliography.matches("Primary Reference").count(), 1);
        assert_eq!(bibliography.matches("Extra Reference").count(), 1);
        assert!(guide[..before].contains("#ref-7374756479"));
        assert!(!guide[..before].contains("#ref-6578747261"));
        for locator in ["chapter 3", "section 2.1", "page 12"] {
            assert!(guide[..before].contains(locator), "missing {locator}");
        }
        let reading =
            std::str::from_utf8(&rendered.files()[&format!("guide/reading.{extension}")].bytes)
                .unwrap();
        for title in ["Primary Reference", "Extra Reference", "Other Reference"] {
            assert!(reading.contains(title));
        }
    }
}

#[test]
fn qmd_grid_and_list_tables_keep_widths_spans_and_rich_cells_offline() {
    let root = support::TestWorkspace::new();
    root.write(
        "diplodocus.yaml",
        "project: {name: Tables}\ncontent: [{path: docs, mount: guide, format: qmd}]\n",
    );
    root.write("docs/info.md", "# Details\n");
    let line = |left: &str, right: &str| format!("| {left:<4} | {right:<30} |\n");
    root.write(
        "parts/grid.qmd",
        format!(
            "+------+--------------------------------+\n{}+:=====+===============================:+\n{}{}{}+------+--------------------------------+\n\n: Grid caption {{#tbl-grid tbl-colwidths=\"[30.5,69.5]\"}}\n",
            line("Item", "Details"),
            line("One", "First paragraph."),
            line("", ""),
            line("", "- [Details](../docs/info.md)"),
        ),
    );
    root.write(
        "docs/index.qmd",
        r##"---
tbl-colwidths: [25,75]
---
# Tables

See @tbl-grid and @tbl-list.

{{< include ../parts/grid.qmd >}}

+-----+-----+
| Group     |
+=====+=====+
| Left| C   |
|     +-----+
|     | D   |
+-----+-----+

::: {.list-table #tbl-list aligns="l,r" header-rows=0}

A *list table*.

- - Apple
  - First paragraph.

    - Nested list

- - Orange
  - 2

:::

| Fruit | Price |
|-------|------:|
| Lime  | 1     |

: {tbl-colwidths="[60,40]"}
"##,
    );
    let sources = assemble_workspace(root.path().join("diplodocus.yaml")).unwrap();
    let snapshot = Snapshot::from_sources(&sources, &resolve_workspace(&sources).unwrap()).unwrap();
    let artifact = tempfile::tempdir().unwrap();
    let database = artifact.path().join("tables.sqlite");
    snapshot.publish(&database).unwrap();
    drop(sources);
    drop(root);

    let loaded = Snapshot::load(&database).unwrap();
    let rendered =
        diplodocus::rendering::render_site(&diplodocus::site::Site::new(&loaded).unwrap()).unwrap();
    let html = std::str::from_utf8(&rendered.files()["guide/index.html"].bytes).unwrap();
    assert!(html.contains("href=\"#tbl-grid\">Table 1</a>"));
    assert!(html.contains("href=\"#tbl-list\">Table 2</a>"));
    assert!(html.contains("<caption>Table 1: Grid caption"));
    assert!(html.contains("<caption>Table 2: A <em>list table</em>."));
    assert!(html.contains("href=\"info.html\">Details</a>"));
    assert!(html.contains("colspan=\"2\""));
    assert!(html.contains("rowspan=\"2\""));
    assert!(html.contains("<td class=\"align-right\"><p>2"));
    assert!(html.contains("<col style=\"width:30.500000%\">"));
    assert!(html.contains("<col style=\"width:25.000000%\">"));
    assert!(html.contains("<col style=\"width:60.000000%\">"));
    assert!(!html.contains("tbl-colwidths"));
    let markdown = std::str::from_utf8(&rendered.files()["guide/index.md"].bytes).unwrap();
    assert!(markdown.contains("Nested list"));
    assert!(markdown.contains("[Details](<info.html>)"));
    assert!(markdown.contains("| --- | ---: |"));
}

#[test]
fn qmd_footnotes_keep_stable_links_in_offline_html_and_markdown() {
    let root = support::TestWorkspace::new();
    root.write(
        "diplodocus.yaml",
        "project: {name: Footnotes}\ncontent: [{path: docs, mount: guide}]\n",
    );
    root.write(
        "docs/index.qmd",
        "# Guide\n\nFirst[^source], then an inline note.^[Inline *explanation*.] Again[^source].\n\n{{< include ../parts/notes.qmd >}}\n",
    );
    root.write(
        "parts/notes.qmd",
        "[^unused]: An unused note.\n\n[^source]: See the [details](../docs/details.qmd).\n\n    Second paragraph.\n\n    - A list inside the note\n",
    );
    root.write("docs/details.qmd", "# Details\n");
    let sources = assemble_workspace(root.path().join("diplodocus.yaml")).unwrap();
    let snapshot = Snapshot::from_sources(&sources, &resolve_workspace(&sources).unwrap()).unwrap();
    let artifact = tempfile::tempdir().unwrap();
    let database = artifact.path().join("footnotes.sqlite");
    snapshot.publish(&database).unwrap();
    drop(sources);
    drop(root);

    let loaded = Snapshot::load(&database).unwrap();
    let rendered =
        diplodocus::rendering::render_site(&diplodocus::site::Site::new(&loaded).unwrap()).unwrap();
    let html = std::str::from_utf8(&rendered.files()["guide/index.html"].bytes).unwrap();
    assert!(html.contains("href=\"#fn-source\" id=\"fnref-source-1\" role=\"doc-noteref\""));
    assert!(html.contains("href=\"#fn-source\" id=\"fnref-source-2\" role=\"doc-noteref\""));
    assert!(html.contains("href=\"#fnref-source-1\" role=\"doc-backlink\""));
    assert!(html.contains("href=\"#fnref-source-2\" role=\"doc-backlink\""));
    assert!(html.contains("href=\"#fni-2\" id=\"fnrefi-2-1\" role=\"doc-noteref\""));
    assert_eq!(html.matches("id=\"fn-source\"").count(), 1);
    assert!(html.contains("href=\"details.html\">details</a>"));
    assert!(html.contains("<p>Second paragraph."));
    assert!(html.contains("<li><p>A list inside the note"));
    assert!(html.contains("<em>explanation</em>"));
    assert!(!html.contains("An unused note."));

    let markdown = std::str::from_utf8(&rendered.files()["guide/index.md"].bytes).unwrap();
    assert!(markdown.contains("<a id=\"fnref-source-2\"></a>[1](<#fn-source>)"));
    assert!(markdown.contains("<a id=\"fn-source\"></a>"));
    assert!(markdown.contains("[↩](<#fnref-source-2>)"));
}

#[test]
fn qmd_figures_preserve_captions_alt_text_panels_and_lightbox_links() {
    let root = support::TestWorkspace::new();
    root.write(
        "diplodocus.yaml",
        "project: {name: Figures}\ncontent: [{path: docs, mount: guide}]\n",
    );
    root.write(
        "docs/index.qmd",
        r##"---
lightbox: auto
---
# Figures

See @fig-panel, @fig-right, and @fig-next.

![An *unnumbered* caption](plot.svg){fig-alt="Two bars, one twice as tall" width=45% height=5rem fig-align=right}

::: {#fig-panel layout-ncol=2}

![First panel](plot.svg){.nolightbox}

![Second panel](plot.svg){#fig-right fig-alt="" width="4px;display:none"}

The grouped caption.

:::

![Next figure](plot.svg){#fig-next}
"##,
    );
    root.write(
        "docs/plot.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100"><rect width="100" height="100"/></svg>"#,
    );
    let sources = assemble_workspace(root.path().join("diplodocus.yaml")).unwrap();
    let snapshot = Snapshot::from_sources(&sources, &resolve_workspace(&sources).unwrap()).unwrap();
    let artifact = tempfile::tempdir().unwrap();
    let database = artifact.path().join("figures.sqlite");
    snapshot.publish(&database).unwrap();
    drop(sources);
    drop(root);
    let loaded = Snapshot::load(&database).unwrap();
    let site = diplodocus::site::Site::new(&loaded).unwrap();
    let rendered = diplodocus::rendering::render_site(&site).unwrap();
    let html = std::str::from_utf8(&rendered.files()["guide/index.html"].bytes).unwrap();
    assert!(html.contains("authored-figure figure-right"));
    assert!(html.contains("alt=\"Two bars, one twice as tall\""));
    assert!(html.contains("style=\"width:45%;height:5rem;\""));
    assert!(html.contains("<figcaption>An <em>unnumbered</em> caption</figcaption>"));
    assert!(html.contains("style=\"--figure-columns:2\""));
    assert!(html.contains("<figcaption>Figure 1: The grouped caption.</figcaption>"));
    assert!(html.contains("href=\"#fig-right\">Figure 1 (b)</a>"));
    assert!(html.contains("<figcaption>Figure 1 (b): Second panel</figcaption>"));
    assert!(html.contains("href=\"#fig-next\">Figure 2</a>"));
    assert!(html.contains("alt=\"\""));
    assert!(!html.contains("display:none"));
    assert_eq!(html.matches("data-figure-lightbox").count(), 3);
    assert!(rendered.files().contains_key("assets/lightbox.js"));
    let markdown = std::str::from_utf8(&rendered.files()["guide/index.md"].bytes).unwrap();
    assert!(markdown.contains("![Two bars, one twice as tall]("));
    assert!(markdown.contains("An *unnumbered* caption"));
    assert!(markdown.contains("The grouped caption."));
}

#[test]
fn quarto_cross_references_survive_snapshot_generation_without_sources() {
    let root = support::TestWorkspace::new();
    root.write(
        "diplodocus.yaml",
        "project: {name: Cross-references}\ncontent: [{path: docs, mount: guide}]\n",
    );
    root.write(
        "docs/index.qmd",
        "# Guide\n\nSee @fig-plot, @sec-analysis, @lst-compute, and [@eq-loss; -@tbl-results].\n",
    );
    root.write(
        "docs/results.qmd",
        r##"---
callout-appearance: simple
callout-icon: false
---

# Results

## Analysis {#sec-analysis}

See @tip-example, @lst-setup, @lst-sample, and @Fig-plot.

::: {#tip-example .callout-tip collapse="true" appearance=default icon=true}
## Check *this* {#check-this}

Check the result.
:::

::: {.callout-warning title="A & B" collapse=false appearance=simple icon=false}
Take care.
:::

::: {.callout-note}
Page defaults.
:::

::: {.callout-note appearance=minimal}
More detail.
:::

![First plot](https://example.com/first.png){#fig-first}

![Loss plot](https://example.com/loss.png){#fig-plot}

$$
L = x^2
$$ {#eq-loss}

| Input | Loss |
|-------|------|
| 2     | 4    |

: Calculated results {#tbl-results}

```{#lst-setup .python lst-cap="Define the input"}
x = 2
```

```{python}
#| label: lst-sample
print(x)
```

```{python lst-label=lst-compute}
#| lst-cap: >-
#|   Compute the
#|   square
print(x ** 2)
```
"##,
    );
    let sources = assemble_workspace(root.path().join("diplodocus.yaml")).unwrap();
    let snapshot = Snapshot::from_sources(&sources, &resolve_workspace(&sources).unwrap()).unwrap();
    let artifact = tempfile::tempdir().unwrap();
    let path = artifact.path().join("snapshot.sqlite");
    snapshot.publish(&path).unwrap();
    drop(sources);
    drop(root);

    let loaded = Snapshot::load(&path).unwrap();
    let rendered =
        diplodocus::rendering::render_site(&diplodocus::site::Site::new(&loaded).unwrap()).unwrap();
    let file = |path: &str| std::str::from_utf8(&rendered.files()[path].bytes).unwrap();
    let guide = file("guide/index.html");
    let results = file("guide/results.html");
    for (id, label) in [
        ("fig-plot", "Figure 2"),
        ("sec-analysis", "Section 1"),
        ("eq-loss", "Equation 1"),
        ("tbl-results", "1"),
        ("lst-compute", "Listing 3"),
    ] {
        assert!(
            guide.contains(&format!("href=\"results.html#{id}\">{label}</a>")),
            "{id}"
        );
        assert_eq!(results.matches(&format!("id=\"{id}\"")).count(), 1, "{id}");
    }
    for (id, label) in [
        ("tip-example", "Tip 1"),
        ("lst-setup", "Listing 1"),
        ("lst-sample", "Listing 2"),
    ] {
        assert!(
            results.contains(&format!("href=\"#{id}\">{label}</a>")),
            "{id}"
        );
        assert_eq!(results.matches(&format!("id=\"{id}\"")).count(), 1, "{id}");
    }
    assert!(results.contains(r#"<details class="callout callout-default" id="tip-example"><summary class="callout-title" id="check-this">"#));
    assert!(
        results
            .contains(r#"<span aria-hidden="true">✧</span> Tip 1: Check <em>this</em></summary>"#)
    );
    assert!(results.contains(
        r#"<aside class="callout callout-simple"><div class="callout-title">Note</div>"#
    ));
    assert!(results.contains(r#"<details class="callout callout-simple" open><summary class="callout-title">A &amp; B</summary>"#));
    assert!(results.contains(
        r#"<aside class="callout callout-minimal"><div class="callout-title">Note</div>"#
    ));
    assert!(file("guide/results.md").contains("> **Tip 1: Check *this***"));
    assert!(results.contains("<figcaption>Figure 2: Loss plot</figcaption>"));
    assert!(results.contains("<caption>Table 1: Calculated results"));
    assert!(results.contains("Define the input"));
    assert!(results.contains("Listing 3: Compute the square"));
    assert!(file("guide/results.md").contains("Listing 3: Compute the square"));
    assert!(file("guide/index.md").contains("[Figure 2](<results.html#fig-plot>)"));
    assert!(file("guide/results.md").contains("<a id=\"tip-example\"></a>"));
}

#[test]
fn highlighting_survives_snapshot_generation_without_sources() {
    let root = support::TestWorkspace::new();
    root.write(
        "diplodocus.yaml",
        "project:\n  name: \"Highlighting\"\nrepositories:\n  - id: \"docs\"\n    path: \".\"\ncontent:\n  - id: \"guide\"\n    owner: \"project\"\n    repository: \"docs\"\n    path: \"guide\"\n    mount: \"guide\"\n    format: \"qmd\"\n",
    );
    root.write(
        "guide/index.qmd",
        "# Examples\n\n\
         ```python\nmessage = '<script>& café</script>'\n```\n\n\
         > ```r\n> x <- 42\n> ```\n\n\
         ```julia\nx = 42\n```\n\n\
         ```{python, echo=false}\nx = 1\n```\n\n\
         ```unknown\nliteral <markup>\n```\n\n\
         ```text\nplain text\n```\n",
    );
    let sources = assemble_workspace(root.path().join("diplodocus.yaml")).unwrap();
    let snapshot = Snapshot::from_sources(&sources, &resolve_workspace(&sources).unwrap()).unwrap();
    let artifact = tempfile::tempdir().unwrap();
    let path = artifact.path().join("snapshot.sqlite");
    snapshot.publish(&path).unwrap();
    drop(sources);
    drop(root);
    let loaded = Snapshot::load(&path).unwrap();
    let rendered =
        diplodocus::rendering::render_site(&diplodocus::site::Site::new(&loaded).unwrap()).unwrap();
    let html = std::str::from_utf8(&rendered.files()["guide/index.html"].bytes).unwrap();
    assert_eq!(
        code_blocks(html),
        [
            (true, "message = '<script>& café</script>'\n".into()),
            (true, "x <- 42\n".into()),
            (true, "x = 42\n".into()),
            (true, "x = 1\n".into()),
            (false, "literal <markup>\n".into()),
            (false, "plain text\n".into()),
        ]
    );
    assert!(!html.contains("<script>& café</script>"));
    let css = std::str::from_utf8(&rendered.files()["assets/site.css"].bytes).unwrap();
    assert!(css.contains(".syntax-code"));
    assert!(css.contains(".syntax-keyword"));
    assert!(!html.contains("highlight.js"));
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn executed_source_is_highlighted_while_hidden_source_and_literal_outputs_stay_plain() {
    use diplodocus::assembly::WorkspaceExecution;
    use diplodocus::execution::ExecutionDeadlines;
    use diplodocus::validation::resolve_executed_workspace;

    let root = support::TestWorkspace::new();
    root.write(
        "diplodocus.yaml",
        "project:\n  name: \"Execution highlighting\"\nrepositories:\n  - id: \"docs\"\n    path: \".\"\ncontent:\n  - id: \"guide\"\n    owner: \"project\"\n    repository: \"docs\"\n    path: \"guide\"\n    mount: \"guide\"\n    format: \"qmd\"\n    execution:\n      mode: \"execute\"\n      engine: \"jupyter\"\n      kernel: \"python3\"\n",
    );
    root.write(
        "guide/index.qmd",
        "# Execution\n\n\
         ```{python}\nprint('<script>& output</script>')\n```\n\n\
         ```{python, echo=false}\nsecret = 'hidden-echo-source'\n```\n\n\
         ```{python, include=false}\nsecret = 'hidden-include-source'\nprint(secret)\n```\n\n\
         ```{python}\nimport sys\nprint('<stderr>', file=sys.stderr)\n```\n\n\
         ```{python, error=true}\nraise ValueError('literal-error')\n```\n\n\
         ```{python}\nfrom IPython.display import Markdown\nMarkdown('```python\\nx = 7\\n```')\n```\n",
    );
    let sources = assemble_workspace(root.path().join("diplodocus.yaml")).unwrap();
    let stage = tempfile::tempdir().unwrap();
    let executed = sources
        .execute(WorkspaceExecution {
            staging_parent: stage.path(),
            deadlines: ExecutionDeadlines::default(),
            cancellation: Box::pin(std::future::pending()),
        })
        .await
        .unwrap();
    let snapshot =
        Snapshot::from_executed(&executed, &resolve_executed_workspace(&executed).unwrap())
            .unwrap();
    executed.discard().unwrap();
    let artifact = tempfile::tempdir().unwrap();
    let path = artifact.path().join("snapshot.sqlite");
    snapshot.publish(&path).unwrap();
    drop(root);
    let loaded = Snapshot::load(&path).unwrap();
    let rendered =
        diplodocus::rendering::render_site(&diplodocus::site::Site::new(&loaded).unwrap()).unwrap();
    let html = std::str::from_utf8(&rendered.files()["guide/index.html"].bytes).unwrap();
    let blocks = code_blocks(html);
    assert_eq!(
        blocks
            .iter()
            .filter(|(highlighted, _)| *highlighted)
            .count(),
        5
    );
    assert!(blocks.contains(&(true, "print('<script>& output</script>')\n".into())));
    assert!(blocks.contains(&(false, "<script>& output</script>\n".into())));
    assert!(blocks.contains(&(false, "<stderr>\n".into())));
    assert!(blocks.contains(&(true, "x = 7\n".into())));
    assert!(
        blocks
            .iter()
            .any(|(highlighted, text)| !highlighted && text.contains("ValueError: literal-error"))
    );
    assert!(!html.contains("hidden-echo-source"));
    assert!(!html.contains("hidden-include-source"));
    assert!(!html.contains("<script>& output</script>"));
    assert_eq!(html.matches("<div class=\"code-output\">").count(), 3);
}

#[test]
fn footer_survives_snapshot_generation_without_sources_and_escapes_its_content() {
    let root = support::TestWorkspace::new();
    root.write(
        "diplodocus.yaml",
        r#"project:
  name: "Footer"
presentation:
  footer:
    docs-version: "dev <preview>"
    copyright: "© 2026 A & B"
    licenses:
      - label: "MIT"
        url: "https://example.test/LICENSE-MIT"
      - label: "Apache-2.0"
        url: "https://example.test/LICENSE-APACHE"
    links:
      - label: "<GitHub>"
        url: "https://example.test/repo?a=1&b=2"
      - label: "Report an issue"
        url: "https://example.test/issues"
    built-with: true
repositories:
  - id: "docs"
    path: "."
    url: "https://example.test/repo?a=1&b=2"
content:
  - id: "guide"
    owner: "project"
    repository: "docs"
    path: "docs"
    mount: ""
    format: "gfm"
"#,
    );
    root.write("docs/index.md", "# Home\n\nWelcome.\n");
    root.write(
        "docs/guide/nested.md",
        "# Nested\n\n## Examples\n\nAn example.\n",
    );
    let sources = assemble_workspace(root.path().join("diplodocus.yaml")).unwrap();
    let snapshot = Snapshot::from_sources(&sources, &resolve_workspace(&sources).unwrap()).unwrap();
    let artifact = tempfile::tempdir().unwrap();
    let path = artifact.path().join("snapshot.sqlite");
    snapshot.publish(&path).unwrap();
    let footer = snapshot.presentation().footer.clone();
    drop(sources);
    drop(root);
    let loaded = Snapshot::load(&path).unwrap();
    assert_eq!(loaded.presentation().footer, footer);
    let rendered =
        diplodocus::rendering::render_site(&diplodocus::site::Site::new(&loaded).unwrap()).unwrap();
    for route in ["index.html", "guide/nested.html"] {
        let html = std::str::from_utf8(&rendered.files()[route].bytes).unwrap();
        assert_eq!(html.matches("<footer class=\"site-footer\">").count(), 1);
        let footer = html.split("<footer class=\"site-footer\">").nth(1).unwrap();
        assert!(html.find("</main>").unwrap() < html.find("<footer").unwrap());
        assert!(footer.contains("Docs: dev &lt;preview&gt;"));
        assert!(footer.contains("© 2026 A &amp; B"));
        let header = html.split("</header>").next().unwrap();
        assert!(
            header.contains("href=\"https://example.test/repo?a=1&amp;b=2\">&lt;GitHub&gt;<svg")
        );
        assert!(!footer.contains("&lt;GitHub&gt;"));
        assert!(footer.contains("href=\"https://example.test/LICENSE-MIT\">MIT</a> or <a"));
        assert!(footer.contains("href=\"https://example.test/LICENSE-APACHE\">Apache-2.0</a>"));
        assert!(footer.contains("href=\"https://example.test/issues\">Report an issue</a>"));
        assert!(footer.contains("Built with <a href=\"https://diplodocus.cc/\">Diplodocus</a>"));
    }
    let search = std::str::from_utf8(&rendered.files()["assets/search.json"].bytes).unwrap();
    assert!(!search.contains("preview"));
    assert!(!search.contains("Report an issue"));
}

#[test]
fn footer_omits_unconfigured_content_and_credit_is_optional() {
    for (settings, expected) in [
        ("", None),
        ("presentation:\n  footer: {}\n", None),
        ("presentation:\n  footer:\n    built-with: false\n", None),
        (
            "presentation:\n  footer:\n    docs-version: \"main\"\n",
            Some("<p>Docs: main</p>"),
        ),
        (
            "presentation:\n  footer:\n    built-with: true\n",
            Some("<p>Built with <a href=\"https://diplodocus.cc/\">Diplodocus</a></p>"),
        ),
    ] {
        let root = support::TestWorkspace::new();
        root.write(
            "diplodocus.yaml",
            format!("project:\n  name: \"Footer\"\n{settings}"),
        );
        let sources = assemble_workspace(root.path().join("diplodocus.yaml")).unwrap();
        let snapshot =
            Snapshot::from_sources(&sources, &resolve_workspace(&sources).unwrap()).unwrap();
        let rendered =
            diplodocus::rendering::render_site(&diplodocus::site::Site::new(&snapshot).unwrap())
                .unwrap();
        let html = std::str::from_utf8(&rendered.files()["index.html"].bytes).unwrap();
        match expected {
            Some(content) => {
                assert!(html.contains(&format!("<footer class=\"site-footer\">{content}</footer>")))
            }
            None => {
                assert!(!html.contains("<footer"));
                assert!(!snapshot.canonical_export().unwrap().contains("\"footer\""));
            }
        }
    }
}

#[test]
fn eulerr_datasets_survive_snapshots_and_render_bare_usage_format_and_source() {
    let root = support::prepared_acceptance_workspace();
    support::add_r_datasets(&root);
    let sources = assemble_workspace(root.path().join("core/diplodocus.yaml")).unwrap();
    let snapshot = Snapshot::from_sources(&sources, &resolve_workspace(&sources).unwrap()).unwrap();
    let artifact = tempfile::tempdir().unwrap();
    let path = artifact.path().join("snapshot.sqlite");
    snapshot.publish(&path).unwrap();
    drop(root);
    let loaded = Snapshot::load(&path).unwrap();
    let site = diplodocus::site::Site::new(&loaded).unwrap();
    let rendered = diplodocus::rendering::render_site(&site).unwrap();
    let search = std::str::from_utf8(&rendered.files()["assets/search.json"].bytes).unwrap();
    for (name, format, source) in [
        ("fruits", "100 observations of 5 variables", None),
        (
            "organisms",
            "7 observations",
            Some("VennMaster/blob/master/data_examples/deploy/example1.list"),
        ),
        (
            "pain",
            "pain distribution in rows",
            Some("Westergren H, Larsson J, Freeman M"),
        ),
        (
            "plants",
            "33,721 plants",
            Some("National Plant Data Center"),
        ),
    ] {
        let html = rendered
            .files()
            .values()
            .filter(|file| file.media_type.starts_with("text/html"))
            .map(|file| std::str::from_utf8(&file.bytes).unwrap())
            .find(|html| html.contains(&format!("<p class=\"api-name\"><code>{name}</code></p>")))
            .unwrap();
        assert!(html.contains(format));
        assert_eq!(
            code_blocks(html)
                .iter()
                .filter(|(highlighted, text)| *highlighted && text == name)
                .count(),
            1
        );
        assert!(!html.contains(&format!("{name}()")));
        assert!(html.contains(">Format</h2>"));
        assert!(html.contains(">Usage</h2>"));
        if let Some(source) = source {
            assert!(html.contains(">Source</h2>"));
            assert!(html.contains(source));
        }
        assert!(search.contains(&format!("\"title\":\"{name}\"")));
        let navigation = html
            .split("<nav aria-label=\"Documentation\">")
            .nth(1)
            .unwrap()
            .split("<main")
            .next()
            .unwrap();
        assert!(navigation.contains(&format!("><code>{name}</code></a>")));
    }
}

#[test]
fn shared_r_topics_and_method_navigation_survive_generation_without_sources() {
    use diplodocus::ir::ItemLanguageData;
    use diplodocus::validation::resolve_item;

    let root = support::shared_r_workspace();
    let sources = assemble_workspace(root.path().join("core/diplodocus.yaml")).unwrap();
    let snapshot = Snapshot::from_sources(&sources, &resolve_workspace(&sources).unwrap()).unwrap();
    let artifact = tempfile::tempdir().unwrap();
    let path = artifact.path().join("snapshot.sqlite");
    snapshot.publish(&path).unwrap();
    drop(sources);
    drop(root);
    let loaded = Snapshot::load(&path).unwrap();
    let site = diplodocus::site::Site::new(&loaded).unwrap();
    let rendered = diplodocus::rendering::render_site(&site).unwrap();
    for alias in [
        "fit",
        "fit.default",
        "fit.model",
        "model-fitting",
        "eulergram-compose",
        "|.eulergram",
        "/.eulergram",
    ] {
        let reference = resolve_item(loaded.workspace(), Some("rfoo"), alias).unwrap();
        let item = &loaded.workspace().packages["rfoo"].items[&reference.item];
        let html = rendered
            .files()
            .values()
            .filter(|file| file.media_type.starts_with("text/html"))
            .map(|file| std::str::from_utf8(&file.bytes).unwrap())
            .find(|html| {
                html.contains(&format!(
                    "<p class=\"api-name\"><code>{}</code></p>",
                    item.qualified_name
                ))
            })
            .unwrap();
        let blocks = code_blocks(html);
        let Some(ItemLanguageData::R(data)) = &item.language_data else {
            panic!()
        };
        let topic = data.help_topic.as_ref().unwrap();
        let method_names = if topic.name == "fit" {
            assert!(html.contains("Observation weights for the model method."));
            assert_eq!(blocks.len(), 3);
            vec!["fit.default", "fit.model"]
        } else {
            assert_eq!(blocks.len(), 3);
            assert!(
                blocks
                    .iter()
                    .any(|(_, source)| source == "`|.eulergram`(e1, e2)")
            );
            assert!(
                blocks
                    .iter()
                    .any(|(_, source)| source == "`/.eulergram`(e1, e2)")
            );
            vec!["|.eulergram", "/.eulergram"]
        };
        assert!(html.contains("aria-label=\"S3 methods by class\""));
        for name in method_names {
            let member = resolve_item(loaded.workspace(), Some("rfoo"), name).unwrap();
            assert!(topic.members.contains(&member));
            let (target, _) = rendered
                .files()
                .iter()
                .filter(|(_, file)| file.media_type.starts_with("text/html"))
                .find(|(_, file)| {
                    std::str::from_utf8(&file.bytes)
                        .unwrap()
                        .contains(&format!("<p class=\"api-name\"><code>{name}</code></p>"))
                })
                .unwrap();
            let filename = target.rsplit('/').next().unwrap();
            let href = filename;
            assert!(html.contains(&format!("href=\"{href}\"")));
        }
    }
    assert_eq!(
        resolve_item(loaded.workspace(), Some("rfoo"), "model-fitting").unwrap(),
        resolve_item(loaded.workspace(), Some("rfoo"), "fit").unwrap()
    );
    assert_eq!(
        resolve_item(loaded.workspace(), Some("rfoo"), "eulergram-compose").unwrap(),
        resolve_item(loaded.workspace(), Some("rfoo"), "|.eulergram").unwrap()
    );
}

#[test]
fn internal_r_topics_survive_snapshots_without_public_navigation_or_search() {
    let root = support::prepared_acceptance_workspace();
    let fixture = support::fixture_path("r-internal-topics");
    for directory in ["R", "man"] {
        for file in support::files_under(&fixture.join(directory)) {
            root.write(
                std::path::Path::new("r").join(directory).join(&file),
                std::fs::read(fixture.join(directory).join(&file)).unwrap(),
            );
        }
    }
    root.write(
        "r/NAMESPACE",
        format!(
            "{}\nimport(grid)\nS3method(makeContent, EulerGlyphs)\n",
            root.read("r/NAMESPACE")
        ),
    );
    let sources = assemble_workspace(root.path().join("core/diplodocus.yaml")).unwrap();
    let snapshot = Snapshot::from_sources(&sources, &resolve_workspace(&sources).unwrap()).unwrap();
    let artifact = tempfile::tempdir().unwrap();
    let path = artifact.path().join("snapshot.sqlite");
    snapshot.publish(&path).unwrap();
    drop(root);
    let loaded = Snapshot::load(&path).unwrap();
    let site = diplodocus::site::Site::new(&loaded).unwrap();
    let rendered = diplodocus::rendering::render_site(&site).unwrap();
    let search = std::str::from_utf8(&rendered.files()["assets/search.json"].bytes).unwrap();
    assert!(search.contains("mean_squared_error"));
    for name in ["makeContent.EulerGlyphs", "setup_gpar"] {
        assert!(!search.contains(name));
        let mut found = false;
        for file in rendered
            .files()
            .iter()
            .filter(|(path, file)| *path != "404.html" && file.media_type.starts_with("text/html"))
            .map(|(_, file)| file)
        {
            let html = std::str::from_utf8(&file.bytes).unwrap();
            let nav = html
                .split("<nav aria-label=\"Documentation\">")
                .nth(1)
                .unwrap()
                .split("</nav>")
                .next()
                .unwrap();
            assert!(!nav.contains(name));
            found |= html.contains(&format!("<p class=\"api-name\"><code>{name}</code></p>"));
        }
        assert!(found, "The internal topic remains addressable: {name}");
    }
}

#[test]
fn unsupported_rd_renders_compact_markers_and_authored_source_stays_visible() {
    let root = support::prepared_acceptance_case("unsupported-rd");
    let rd = root.read("r/man/experimental_summary.Rd");
    root.write(
        "r/man/experimental_summary.Rd",
        rd.replace(
            "experimental_summary(c(3, 1, 2))",
            "\\Sexpr{stop('must not execute')}",
        ),
    );
    root.write(
        "python/docs/fallbacks.qmd",
        "# Authored fallbacks\n\n<aside>Authored block</aside>\n\nText $x^2$.\n",
    );
    let sources = assemble_workspace(root.path().join("core/diplodocus.yaml")).unwrap();
    let snapshot = Snapshot::from_sources(&sources, &resolve_workspace(&sources).unwrap()).unwrap();
    let artifact = tempfile::tempdir().unwrap();
    let path = artifact.path().join("snapshot.sqlite");
    snapshot.publish(&path).unwrap();
    drop(root);
    let loaded = Snapshot::load(&path).unwrap();
    let site = diplodocus::site::Site::new(&loaded).unwrap();
    let rendered = diplodocus::rendering::render_site(&site).unwrap();
    let html = rendered
        .files()
        .values()
        .filter(|file| file.media_type.starts_with("text/html"))
        .map(|file| std::str::from_utf8(&file.bytes).unwrap())
        .find(|html| html.contains("<p class=\"api-name\"><code>experimental_summary</code></p>"))
        .unwrap();
    assert!(html.contains("[Unsupported Rd: \\Sexpr]"));
    assert!(html.contains("[Unsupported Rd: examples]"));
    assert!(html.contains("Compute three summary statistics"));
    assert!(!html.contains("\\name{experimental_summary}"));
    assert!(!html.contains("must not execute"));
    let authored =
        std::str::from_utf8(&rendered.files()["packages/python/guide/fallbacks.html"].bytes)
            .unwrap();
    assert!(authored.contains("&lt;aside&gt;Authored block&lt;/aside&gt;"));
    assert!(authored.contains("class=\"math math-rendered\""));
    assert!(authored.contains("<annotation encoding=\"application/x-tex\">x^2</annotation>"));
    assert!(!authored.contains("[Unsupported Rd:"));
}

#[test]
fn page_navigation_preserves_authored_ids_and_disambiguates_repeated_headings() {
    let root = support::TestWorkspace::new();
    root.write("diplodocus.yaml", "project:\n  name: \"Navigation\"\nrepositories:\n  - id: \"docs\"\n    path: \".\"\ncontent:\n  - id: \"guide\"\n    owner: \"project\"\n    repository: \"docs\"\n    path: \"docs\"\n    mount: \"\"\n    format: \"qmd\"\n");
    root.write("docs/index.qmd", "# Guide\n\n## **Examples**\n\nFirst.\n\n## Examples {#examples}\n\nSecond.\n\n### Examples\n\nThird.\n");
    let sources = assemble_workspace(root.path().join("diplodocus.yaml")).unwrap();
    let snapshot = Snapshot::from_sources(&sources, &resolve_workspace(&sources).unwrap()).unwrap();
    let rendered =
        diplodocus::rendering::render_site(&diplodocus::site::Site::new(&snapshot).unwrap())
            .unwrap();
    let html = std::str::from_utf8(&rendered.files()["index.html"].bytes).unwrap();
    assert!(html.contains("aria-label=\"On this page\""));
    for identifier in ["examples", "examples-2", "examples-3"] {
        assert_eq!(html.matches(&format!("id=\"{identifier}\"")).count(), 1);
        assert!(html.contains(&format!("href=\"#{identifier}\"")));
    }
    assert!(html.contains("<h2 id=\"examples\">Examples</h2>"));
}

#[test]
fn tabsets_preserve_snapshot_content_links_and_markdown_fallback() {
    let root = support::TestWorkspace::new();
    root.write("diplodocus.yaml", "project:\n  name: \"Tabs\"\nrepositories:\n  - id: \"docs\"\n    path: \".\"\ncontent:\n  - id: \"guide\"\n    owner: \"project\"\n    repository: \"docs\"\n    path: \"docs\"\n    mount: \"\"\n    format: \"gfm\"\n");
    root.write("docs/index.md", "# Guide\n\n[Read R](#r)\n\n::: {#languages .panel-tabset group=\"language\"}\n\n### Python {icon=\"python\"}\n\n```python\nprint(1)\n```\n\n### R {#r .active}\n\nR content.\n\n:::\n");
    root.write(
        "docs/platforms.md",
        "# Platforms\n\n::: {.panel-tabset}\n\n## Linux {icon=\"linux\"}\n\n### Details {icon=\"windows\"}\n\nRead more.\n\n## Other {icon=\"custom\"}\n\nOther platforms.\n\n:::\n",
    );
    let sources = assemble_workspace(root.path().join("diplodocus.yaml")).unwrap();
    let snapshot = Snapshot::from_sources(&sources, &resolve_workspace(&sources).unwrap()).unwrap();
    let artifact = tempfile::tempdir().unwrap();
    let path = artifact.path().join("snapshot.sqlite");
    snapshot.publish(&path).unwrap();
    drop(sources);
    drop(root);
    let snapshot = Snapshot::load(&path).unwrap();
    let site = diplodocus::site::Site::new(&snapshot).unwrap();
    let rendered = diplodocus::rendering::render_site(&site).unwrap();
    let html = std::str::from_utf8(&rendered.files()["index.html"].bytes).unwrap();
    assert!(
        html.contains("class=\"panel-tabset\" id=\"languages\" data-tabset-group=\"language\"")
    );
    assert_eq!(html.matches("class=\"tabset-panel\"").count(), 2);
    assert!(html.contains("data-tab-active=\"false\" data-tab-icon=\"python\">Python"));
    assert!(html.contains("id=\"r\" data-tab-active=\"true\""));
    let platforms = std::str::from_utf8(&rendered.files()["platforms.html"].bytes).unwrap();
    assert!(platforms.contains("data-tab-icon=\"linux\">Linux"));
    assert!(platforms.contains("data-tab-icon=\"custom\">Other"));
    assert_eq!(navigation_shell(html), navigation_shell(platforms));
    assert!(!html.contains("aria-label=\"On this page\""));
    assert!(rendered.files().contains_key("assets/tabsets.js"));
    let markdown = std::str::from_utf8(&rendered.files()["index.md"].bytes).unwrap();
    assert!(markdown.contains("### Python"));
    assert!(markdown.contains("### R"));
    assert!(markdown.contains("R content."));
    assert!(!markdown.contains("icon="));

    let fragments = diplodocus::rendering::render_fragments(&site).unwrap();
    for css in [
        &rendered.files()["assets/site.css"].bytes,
        &fragments.files()["assets/content.css"].bytes,
    ] {
        let css = std::str::from_utf8(css).unwrap();
        assert!(css.contains("[data-tab-icon=\"python\"]::before"));
        assert!(css.contains("[data-tab-icon=\"linux\"]::before"));
        assert_eq!(css.matches("url(\"data:image/svg+xml;base64,").count(), 2);
    }
}

#[test]
fn authored_titles_reuse_matching_headings_and_preserve_their_anchors() {
    for (source, heading_count, preserved) in [
        (
            "# **Guide** {#overview}\n\n[Top](#overview)\n",
            1,
            "<h1 id=\"overview\"><strong>Guide</strong></h1>",
        ),
        (
            "---\ntitle: Guide\n---\n\n# Guide {#overview}\n",
            1,
            "<h1 id=\"overview\">Guide</h1>",
        ),
        ("---\ntitle: Guide\n---\n\nWelcome.\n", 1, "<h1>Guide</h1>"),
        (
            "---\ntitle: Guide\n---\n\n# Different heading\n",
            2,
            "<h1>Guide</h1>",
        ),
        ("## Guide {#guide}\n", 1, "<h2 id=\"guide\">Guide</h2>"),
    ] {
        let root = support::TestWorkspace::new();
        root.write("diplodocus.yaml", "project:\n  name: \"Titles\"\nrepositories:\n  - id: \"docs\"\n    path: \".\"\ncontent:\n  - id: \"guide\"\n    owner: \"project\"\n    repository: \"docs\"\n    path: \"docs\"\n    mount: \"\"\n    format: \"qmd\"\n");
        root.write("docs/index.qmd", source);
        let sources = assemble_workspace(root.path().join("diplodocus.yaml")).unwrap();
        let snapshot =
            Snapshot::from_sources(&sources, &resolve_workspace(&sources).unwrap()).unwrap();
        let rendered =
            diplodocus::rendering::render_site(&diplodocus::site::Site::new(&snapshot).unwrap())
                .unwrap();
        let html = std::str::from_utf8(&rendered.files()["index.html"].bytes).unwrap();
        assert_eq!(html.matches("<h1").count(), heading_count, "{source}");
        assert!(html.contains(preserved), "{html}");
        assert!(html.contains("<title>Guide · Titles</title>"));
    }
}

#[test]
fn static_site_uses_only_snapshot_bytes_and_preserves_output_on_failure() {
    let root = support::prepared_acceptance_workspace();
    let sources = assemble_workspace(root.path().join("core/diplodocus.yaml")).unwrap();
    let resolved = resolve_workspace(&sources).unwrap();
    let snapshot = Snapshot::from_sources(&sources, &resolved).unwrap();
    drop(root);
    let site = diplodocus::site::Site::new(&snapshot).unwrap();
    let rendered = diplodocus::rendering::render_site(&site).unwrap();
    assert!(rendered.files().contains_key("index.html"));
    assert!(rendered.files().contains_key("guide/index.html"));
    assert!(rendered.files().contains_key("packages/python/index.html"));
    let html = std::str::from_utf8(&rendered.files()["guide/index.html"].bytes).unwrap();
    assert!(html.contains("<html lang=\"en\">"));
    assert!(html.contains("../assets/"));
    assert!(!html.contains("src=\"/"));
    let output = tempfile::tempdir().unwrap();
    let path = output.path().join("site");
    rendered.publish(&path).unwrap();
    let before = std::fs::read(path.join("index.html")).unwrap();
    std::fs::write(path.join("obsolete.html"), "old").unwrap();
    rendered.publish(&path).unwrap();
    assert!(!path.join("obsolete.html").exists());
    assert_eq!(std::fs::read(path.join("index.html")).unwrap(), before);
    assert_eq!(std::fs::read_dir(output.path()).unwrap().count(), 1);
}

#[test]
fn all_rendered_local_links_and_images_resolve_beneath_a_hosting_prefix() {
    use html5ever::tendril::TendrilSink;
    use markup5ever_rcdom::{Handle, NodeData, RcDom};
    fn links(node: &Handle, urls: &mut Vec<String>, ids: &mut std::collections::BTreeSet<String>) {
        if let NodeData::Element { attrs, .. } = &node.data {
            for attribute in attrs.borrow().iter() {
                match attribute.name.local.as_ref() {
                    "href" | "src" => urls.push(attribute.value.to_string()),
                    "id" => {
                        ids.insert(attribute.value.to_string());
                    }
                    _ => {}
                }
            }
        }
        for child in node.children.borrow().iter() {
            links(child, urls, ids);
        }
    }
    let root = support::prepared_acceptance_workspace();
    let config = "core/diplodocus.yaml";
    root.write(
        config,
        format!(
            "{}\npresentation:\n  site-url: https://example.test/diplodocus/\n",
            root.read(config)
        ),
    );
    let sources = assemble_workspace(root.path().join(config)).unwrap();
    let snapshot = Snapshot::from_sources(&sources, &resolve_workspace(&sources).unwrap()).unwrap();
    let rendered =
        diplodocus::rendering::render_site(&diplodocus::site::Site::new(&snapshot).unwrap())
            .unwrap();
    let mut records = std::collections::BTreeMap::new();
    for (path, file) in rendered
        .files()
        .iter()
        .filter(|(p, _)| p.ends_with(".html"))
    {
        let dom = html5ever::parse_document(RcDom::default(), Default::default())
            .one(std::str::from_utf8(&file.bytes).unwrap());
        let mut urls = Vec::new();
        let mut ids = std::collections::BTreeSet::new();
        links(&dom.document, &mut urls, &mut ids);
        records.insert(path.clone(), (urls, ids));
    }
    for (path, (links, _)) in &records {
        let request_path = if path == "404.html" {
            "missing/deep/page/"
        } else {
            path
        };
        let mut base =
            url::Url::parse(&format!("https://example.test/diplodocus/{request_path}")).unwrap();
        if path == "404.html" {
            assert_eq!(links.first().map(String::as_str), Some("/diplodocus/"));
            base = base.join(&links[0]).unwrap();
        }
        for link in links {
            let target = base.join(link).unwrap();
            if target.host_str() != Some("example.test") {
                continue;
            }
            let route = percent_encoding::percent_decode_str(
                target.path().strip_prefix("/diplodocus/").unwrap(),
            )
            .decode_utf8()
            .unwrap();
            let route = if route.is_empty() {
                "index.html"
            } else {
                route.as_ref()
            };
            assert!(rendered.files().contains_key(route), "{path} -> {link}");
            if let Some(fragment) = target.fragment() {
                let fragment = percent_encoding::percent_decode_str(fragment)
                    .decode_utf8()
                    .unwrap();
                assert!(
                    records[route].1.contains(fragment.as_ref()),
                    "{path} -> {link}"
                );
            }
        }
    }
}

fn global_sections(html: &str) -> &str {
    html.split("class=\"global-nav desktop-sections\"")
        .nth(1)
        .unwrap()
        .split("</nav>")
        .next()
        .unwrap()
}

#[test]
fn section_labels_distinguish_packages_and_ignore_hidden_packages() {
    let root = support::prepared_acceptance_workspace();
    let path = "workspace/variants/visibility.yaml";
    let mut configuration: serde_json::Value = serde_saphyr::from_str(&root.read(path)).unwrap();
    let packages = configuration["packages"].as_array_mut().unwrap();
    packages[0]["name"] = serde_json::Value::String("Foo <public> & API".into());
    for package in packages {
        package["targets"] = serde_json::Value::Array(Vec::new());
    }
    let configuration = serde_saphyr::to_string(&configuration).unwrap();
    root.write(path, &configuration);
    let sources = assemble_workspace(root.path().join(path)).unwrap();
    let snapshot = Snapshot::from_sources(&sources, &resolve_workspace(&sources).unwrap()).unwrap();
    let rendered =
        diplodocus::rendering::render_site(&diplodocus::site::Site::new(&snapshot).unwrap())
            .unwrap();
    let home = std::str::from_utf8(&rendered.files()["index.html"].bytes).unwrap();
    let sections = global_sections(home);
    assert!(sections.contains("Foo &lt;public&gt; &amp; API"));
    assert!(sections.contains("Foo internal interfaces"));
    assert!(!sections.contains("Foo hidden native interface"));
    assert!(!sections.contains(">Python</a>"));
    let package =
        std::str::from_utf8(&rendered.files()["packages/python/index.html"].bytes).unwrap();
    assert!(
        global_sections(package).contains("aria-current=\"true\">Foo &lt;public&gt; &amp; API")
    );
    assert!(!global_sections(package).contains("aria-current=\"true\">Guide"));

    root.write(
        path,
        configuration.replace("visibility: internal", "visibility: hidden"),
    );
    let sources = assemble_workspace(root.path().join(path)).unwrap();
    let snapshot = Snapshot::from_sources(&sources, &resolve_workspace(&sources).unwrap()).unwrap();
    let rendered =
        diplodocus::rendering::render_site(&diplodocus::site::Site::new(&snapshot).unwrap())
            .unwrap();
    let home = std::str::from_utf8(&rendered.files()["index.html"].bytes).unwrap();
    let sections = global_sections(home);
    assert!(sections.contains(">Python</a>"));
    assert!(!sections.contains("Foo internal interfaces"));
}

#[test]
fn package_sidebar_groups_authored_pages_and_omits_empty_api_sections() {
    let root = support::TestWorkspace::new();
    root.write(
        "diplodocus.yaml",
        r#"project:
  name: "Navigation"
repositories:
  - id: "docs"
    path: "."
packages:
  - id: "rstats"
    name: "Stats for R"
    slug: "r"
    ecosystem: "r"
    repository: "docs"
    path: "."
    metadata-path: "DESCRIPTION"
    targets: []
content:
  - id: "shared"
    owner: "project"
    repository: "docs"
    path: "docs"
    mount: ""
    format: "gfm"
  - id: "vignettes"
    owner: "rstats"
    repository: "docs"
    path: "r-docs"
    mount: "vignettes"
    format: "gfm"
"#,
    );
    root.write(
        "DESCRIPTION",
        support::load_fixture("acceptance/r/DESCRIPTION"),
    );
    root.write("docs/index.md", "# Shared introduction\n");
    root.write("docs/concepts/index.md", "# Shared concepts\n");
    root.write("r-docs/index.md", "# R workflows\n");
    root.write("r-docs/evaluating.md", "# Evaluating a model\n");
    let sources = assemble_workspace(root.path().join("diplodocus.yaml")).unwrap();
    let snapshot = Snapshot::from_sources(&sources, &resolve_workspace(&sources).unwrap()).unwrap();
    let rendered =
        diplodocus::rendering::render_site(&diplodocus::site::Site::new(&snapshot).unwrap())
            .unwrap();
    let page = std::str::from_utf8(&rendered.files()["packages/r/vignettes/evaluating.html"].bytes)
        .unwrap();
    assert!(
        global_sections(page).contains("href=\"../../../index.html\""),
        "{}",
        global_sections(page)
    );
    assert!(global_sections(page).contains("href=\"../index.html\" aria-current=\"true\">R"));
    assert!(page.contains("aria-label=\"Overview\""));
    assert!(page.contains("href=\"../index.html\">Stats for R</a>"));
    assert!(page.contains("aria-label=\"R workflows\""));
    assert!(page.contains("href=\"evaluating.html\" aria-current=\"page\">Evaluating a model"));
    assert!(!page.contains("aria-label=\"API reference\""));
    assert!(!page.contains("aria-label=\"Shared concepts\""));
    let home = std::str::from_utf8(&rendered.files()["index.html"].bytes).unwrap();
    assert!(home.contains("aria-label=\"Shared concepts\""));
    assert!(!home.contains("aria-label=\"R workflows\""));

    root.remove("r-docs/index.md");
    let sources = assemble_workspace(root.path().join("diplodocus.yaml")).unwrap();
    let snapshot = Snapshot::from_sources(&sources, &resolve_workspace(&sources).unwrap()).unwrap();
    let rendered =
        diplodocus::rendering::render_site(&diplodocus::site::Site::new(&snapshot).unwrap())
            .unwrap();
    let page = std::str::from_utf8(&rendered.files()["packages/r/vignettes/evaluating.html"].bytes)
        .unwrap();
    assert!(page.contains("aria-label=\"Vignettes\""));
}

#[test]
fn julia_methods_share_function_pages_and_preserve_reference_context() {
    use diplodocus::ir::{ItemKind, ItemLanguageData, JuliaCallableRole, JuliaDeclaration};

    let root = support::TestWorkspace::new();
    root.write(
        "diplodocus.yaml",
        r#"project:
  name: "Julia methods"
repositories:
  - id: "repo"
    path: "."
packages:
  - id: "demo"
    name: "Demo"
    slug: "julia"
    ecosystem: "julia"
    repository: "repo"
    path: "."
    metadata-path: "Project.toml"
    targets:
      - id: "api"
        extractor: "julia"
        path: "src/Demo.jl"
        role: "public-api"
"#,
    );
    root.write(
        "Project.toml",
        "name = \"Demo\"\nuuid = \"12345678-1234-1234-1234-123456789abc\"\nversion = \"1.0.0\"\n",
    );
    root.write(
        "src/Demo.jl",
        r#"
module Demo
export score, Point
"""
Calculate a score.

See [integer method](@ref score(::Int)).
"""
function score end
"""
Score an integer.

# Details

See [details](#details) and [`score`](@ref).
"""
score(x::Int) = x
"""
Score a string.

# Details

See [details](#details).
"""
score(x::String) = length(x)
"A point."
struct Point
    x::Int
end
"Construct a point from text."
Point(x::String) = Point(parse(Int, x))
end
"#,
    );
    let sources = assemble_workspace(root.path().join("diplodocus.yaml")).unwrap();
    let snapshot = Snapshot::from_sources(&sources, &resolve_workspace(&sources).unwrap()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("snapshot.sqlite");
    snapshot.publish(&path).unwrap();
    drop(sources);
    drop(root);
    let snapshot = Snapshot::load(&path).unwrap();
    let site = diplodocus::site::Site::new(&snapshot).unwrap();
    let rendered = diplodocus::rendering::render_site(&site).unwrap();
    let fragments = diplodocus::rendering::render_fragments(&site).unwrap();
    let package = &snapshot.workspace().packages["demo"];
    let search: Vec<serde_json::Value> =
        serde_json::from_slice(&rendered.files()["assets/search.json"].bytes).unwrap();
    assert!(
        !search
            .iter()
            .any(|entry| entry["title"].as_str().unwrap().contains("(::"))
    );
    for (id, method) in &package.items {
        if method.kind != ItemKind::Method {
            continue;
        }
        let Some(ItemLanguageData::Julia(data)) = &method.language_data else {
            panic!("Julia method");
        };
        let JuliaDeclaration::Callable {
            role: JuliaCallableRole::Method { family, .. },
            ..
        } = &data.declaration
        else {
            panic!("method family");
        };
        let route = format!(
            "packages/julia/reference/{}.html",
            diplodocus::provenance::fingerprint_bytes(family.item.as_bytes()).value
        );
        let fingerprint = diplodocus::provenance::fingerprint_bytes(id.as_bytes()).value;
        let anchor = format!("method-{fingerprint}");
        assert!(
            !rendered
                .files()
                .contains_key(&format!("packages/julia/reference/{fingerprint}.html"))
        );
        let html = std::str::from_utf8(&rendered.files()[&route].bytes).unwrap();
        assert!(html.contains(&format!("<section id=\"{anchor}\">")));
        let markdown =
            std::str::from_utf8(&fragments.files()[&route.replace(".html", ".md")].bytes).unwrap();
        assert!(markdown.contains(&format!("id=\"{anchor}\"")));
        if method.name == "score" {
            assert!(html.contains(&format!("id=\"{anchor}-details\"")));
            assert!(html.contains(&format!("href=\"#{anchor}-details\"")));
            assert!(markdown.contains(&format!("id=\"{anchor}-details\"")));
            assert!(markdown.contains(&format!("#{anchor}-details")));
        }
    }
}

#[test]
fn standalone_pages_include_the_same_markdown_as_fragments() {
    let root = support::prepared_python_overloads_workspace();
    let sources = assemble_workspace(root.path().join("diplodocus.yaml")).unwrap();
    let snapshot = Snapshot::from_sources(&sources, &resolve_workspace(&sources).unwrap()).unwrap();
    let site = diplodocus::site::Site::new(&snapshot).unwrap();
    let standalone = diplodocus::rendering::render_site(&site).unwrap();
    let fragments = diplodocus::rendering::render_fragments(&site).unwrap();
    let mut count = 0;
    for (path, file) in standalone.files() {
        if path == "404.html" {
            continue;
        }
        if let Some(stem) = path.strip_suffix(".html") {
            let markdown = &standalone.files()[&format!("{stem}.md")];
            assert_eq!(markdown.media_type, "text/markdown; charset=utf-8");
            assert_eq!(
                markdown.bytes,
                fragments.files()[&format!("{stem}.md")].bytes
            );
            let html = std::str::from_utf8(&file.bytes).unwrap();
            assert!(html.contains("rel=\"alternate\" type=\"text/markdown\""));
            assert!(
                !std::str::from_utf8(&markdown.bytes)
                    .unwrap()
                    .contains("<!doctype html>")
            );
            count += 1;
        }
    }
    assert!(count > 0);
    assert!(standalone.files().contains_key("__diplodocus/worker.js"));
}

fn navigation_shell(html: &str) -> &str {
    html.split_once("data-diplodocus-shell=\"")
        .unwrap()
        .1
        .split('"')
        .next()
        .unwrap()
}

#[test]
fn standalone_navigation_preserves_static_links_and_shares_a_shell_across_sections() {
    let root = support::prepared_python_overloads_workspace();
    let sources = assemble_workspace(root.path().join("diplodocus.yaml")).unwrap();
    let snapshot = Snapshot::from_sources(&sources, &resolve_workspace(&sources).unwrap()).unwrap();
    let site = diplodocus::site::Site::new(&snapshot).unwrap();
    let standalone = diplodocus::rendering::render_site(&site).unwrap();
    let fragments = diplodocus::rendering::render_fragments(&site).unwrap();
    let home = std::str::from_utf8(&standalone.files()["index.html"].bytes).unwrap();
    let fingerprint = navigation_shell(home);
    assert!(!fingerprint.is_empty());
    assert!(home.contains("<div class=\"contextual-nav\" data-section=\"\">"));
    assert!(home.contains("href=\"packages/python/index.html\""));

    for (path, file) in standalone.files() {
        if path == "404.html" || !path.ends_with(".html") {
            continue;
        }
        let html = std::str::from_utf8(&file.bytes).unwrap();
        assert!(html.contains("<body data-diplodocus-navigation=\"1\""));
        assert_eq!(navigation_shell(html), fingerprint, "{path}");
        let fragment = std::str::from_utf8(&fragments.files()[path].bytes).unwrap();
        assert!(!fragment.contains("data-diplodocus-navigation"));
        assert!(!fragment.contains("data-diplodocus-shell"));
        assert!(!fragment.contains("class=\"contextual-nav\""));
    }

    let package =
        std::str::from_utf8(&standalone.files()["packages/python/index.html"].bytes).unwrap();
    assert!(package.contains("<div class=\"contextual-nav\" data-section=\"python\">"));
    assert!(package.contains("<a class=\"brand\" href=\"../../index.html\">"));
    assert!(package.contains("href=\"index.html\" aria-current=\"page\""));
}

#[test]
fn navigation_shell_changes_with_retained_presentation_but_not_document_content() {
    let root = support::TestWorkspace::new();
    let configuration = "project:\n  name: \"Navigation\"\nrepositories:\n  - id: \"docs\"\n    path: \".\"\ncontent:\n  - id: \"guide\"\n    owner: \"project\"\n    repository: \"docs\"\n    path: \"docs\"\n    mount: \"\"\n    format: \"gfm\"\n";
    root.write("diplodocus.yaml", configuration);
    root.write("docs/index.md", "# Home\n\nWelcome.\n");
    root.write("docs/guide.md", "# Guide\n\nRead more.\n");
    let render = || {
        let sources = assemble_workspace(root.path().join("diplodocus.yaml")).unwrap();
        let snapshot =
            Snapshot::from_sources(&sources, &resolve_workspace(&sources).unwrap()).unwrap();
        diplodocus::rendering::render_site(&diplodocus::site::Site::new(&snapshot).unwrap())
            .unwrap()
    };
    let render_fingerprint = || {
        navigation_shell(std::str::from_utf8(&render().files()["index.html"].bytes).unwrap())
            .to_owned()
    };
    let original_site = render();
    let original =
        navigation_shell(std::str::from_utf8(&original_site.files()["index.html"].bytes).unwrap());
    let css = std::str::from_utf8(&original_site.files()["assets/site.css"].bytes).unwrap();
    assert!(!css.contains("url(\"data:image/svg+xml;base64,"));
    root.write(
        "docs/guide.md",
        "# Updated guide\n\nDifferent page content.\n",
    );
    assert_eq!(render_fingerprint(), original);
    let tabs = "# Guide\n\n::: {.panel-tabset}\n\n## Linux {icon=\"linux\"}\n\nLinux instructions.\n\n:::\n";
    root.write("docs/guide.md", tabs);
    assert_ne!(render_fingerprint(), original);
    root.write(
        "docs/guide.md",
        tabs.replace("icon=\"linux\"", "icon=\"custom\""),
    );
    assert_eq!(render_fingerprint(), original);

    for changed in [
        configuration.replace("name: \"Navigation\"", "name: \"Renamed site\""),
        format!("{configuration}\npresentation:\n  footer:\n    docs-version: v2\n"),
        configuration.replace(
            "path: \".\"",
            "path: \".\"\n    url: \"https://example.test/repo\"",
        ),
        format!(
            "{configuration}\npresentation:\n  logo:\n    repository: docs\n    path: logo.svg\n"
        ),
    ] {
        root.write(
            "logo.svg",
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 10 10\"><circle cx=\"5\" cy=\"5\" r=\"4\"/></svg>",
        );
        root.write("diplodocus.yaml", changed);
        assert_ne!(render_fingerprint(), original);
    }
}

#[test]
fn standalone_navigation_supports_mapped_document_and_runtime_urls() {
    let root = support::prepared_python_overloads_workspace();
    let sources = assemble_workspace(root.path().join("diplodocus.yaml")).unwrap();
    let snapshot = Snapshot::from_sources(&sources, &resolve_workspace(&sources).unwrap()).unwrap();
    let original =
        diplodocus::rendering::render_site(&diplodocus::site::Site::new(&snapshot).unwrap())
            .unwrap();
    let urls = diplodocus::site::UrlMap {
        format_version: 1,
        documents: original
            .files()
            .keys()
            .filter(|path| *path != "404.html" && path.ends_with(".html"))
            .enumerate()
            .map(|(index, path)| (path.clone(), format!("/manual/v1/documents/{index}/")))
            .collect(),
        assets: original
            .files()
            .keys()
            .filter(|path| path.starts_with("assets/"))
            .map(|path| {
                (
                    path.clone(),
                    format!(
                        "/manual/v1/static/{}",
                        path.strip_prefix("assets/").unwrap()
                    ),
                )
            })
            .collect(),
    };
    let site = diplodocus::site::Site::new(&snapshot)
        .unwrap()
        .with_url_map(urls.clone())
        .unwrap();
    let mapped = diplodocus::rendering::render_site(&site).unwrap();
    let home = std::str::from_utf8(&mapped.files()["index.html"].bytes).unwrap();
    let not_found = std::str::from_utf8(&mapped.files()["404.html"].bytes).unwrap();
    assert!(not_found.contains(&format!("href=\"{}\"", urls.documents["index.html"])));
    assert!(home.contains("src=\"/manual/v1/static/nav.js\""));
    assert!(home.contains("href=\"/manual/v1/static/site.css\""));
    for (path, file) in mapped.files() {
        if path == "404.html" || !path.ends_with(".html") {
            continue;
        }
        let html = std::str::from_utf8(&file.bytes).unwrap();
        assert_eq!(navigation_shell(html), navigation_shell(home));
        assert!(html.contains(&format!(
            "<a class=\"brand\" href=\"{}\">",
            urls.documents["index.html"]
        )));
        assert!(html.contains(&format!(
            "href=\"{}\"",
            urls.documents["packages/python/index.html"]
        )));
    }
}

fn render_code_guide(source: &str) -> (String, String) {
    let root = support::TestWorkspace::new();
    root.write(
        "diplodocus.yaml",
        "project: {name: Code}\ncontent: [{path: docs, mount: guide, format: qmd}]\n",
    );
    root.write("docs/index.qmd", source);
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
    (file("guide/index.html"), file("guide/index.md"))
}

#[test]
fn qmd_code_presentation_preserves_copyable_source() {
    let (html, md) = render_code_guide(
        r###"---
code-line-numbers: true
---
# Code

```{.python filename="a&b.py" startFrom="8" code-highlight-lines="1,3-4"}
x = """a
b
c"""
print(x)
```

```{python}
#| filename: cell.py
#| code-line-numbers: false
#| code-highlight-lines: "2"
a = 1
print(a)
```
"###,
    );
    assert!(html.contains("class=\"code-filename\">a&amp;b.py"), "{md}");
    assert!(html.contains("class=\"code-filename\">cell.py"));
    assert_eq!(html.matches("data-line=\"").count(), 4);
    assert!(html.contains("class=\"code-line highlighted\" data-line=\"8\""));
    assert_eq!(html.matches("class=\"code-line highlighted\"").count(), 4);
    assert!(html.contains("syntax-python"));
    assert_eq!(
        code_blocks(&html)[0].1,
        "x = \"\"\"a\nb\nc\"\"\"\nprint(x)\n"
    );
    assert!(md.contains("**cell.py**"));
}

#[test]
fn qmd_code_folds_only_visible_cell_source() {
    let (html, md) = render_code_guide(
        r###"---
code-fold: true
code-summary: "A & B"
---
# Folds

```{python}
print(1)
```

```{python}
#| code-fold: show
#| code-summary: Expanded
print(2)
```

```{python}
#| code-fold: false
print(3)
```

```python
print(4)
```
"###,
    );
    assert_eq!(html.matches("class=\"code-fold\"").count(), 2);
    assert!(html.contains("<details class=\"code-fold\"><summary>A &amp; B</summary>"));
    assert!(html.contains("<details class=\"code-fold\" open><summary>Expanded</summary>"));
    assert_eq!(code_blocks(&html).len(), 4);
    assert!(md.contains("print(1)"));
    assert!(!md.contains("<details"));
}

#[test]
fn qmd_code_annotations_match_lists_without_changing_execution_source() {
    let (html, md) = render_code_guide(
        r###"# Notes

```python
a = 1  # <1>
b = 2  # <1>
print(a+b)  # <2>
```

1. Set *both* values.
2. Print the sum.

```{python}
#| code-annotations: select
#| code-fold: show
print(3)  # <1>
```

1. Print three.

```{.rust code-annotations="none"}
let x = 4; // <1>
```

1. Removed explanation.

```python
print(5)  # <2>
```

1. Ordinary list.
"###,
    );
    assert_eq!(html.matches("data-marker=\"1\"").count(), 3);
    assert_eq!(html.matches("data-marker=\"2\"").count(), 1);
    assert!(html.contains("data-annotations=\"select\""));
    assert!(html.contains("Set <em>both</em> values."));
    let blocks = code_blocks(&html);
    assert_eq!(blocks[0].1, "a = 1\nb = 2\nprint(a+b)\n");
    assert_eq!(blocks[1].1, "print(3)\n");
    assert_eq!(blocks[2].1, "let x = 4;\n");
    assert_eq!(blocks[3].1, "print(5)  # <2>\n");
    assert!(md.contains("print(3)  # <1>"));
    assert!(md.contains("Print three."));
    for output in [html, md] {
        assert!(!output.contains("Removed explanation."));
        assert!(output.contains("Ordinary list."));
    }
}

#[test]
fn qmd_code_annotations_allow_page_defaults_and_local_opt_out() {
    let (html, md) = render_code_guide(
        r###"---
code-annotations: hover
---
# Examples

```julia
nothing # <1>
```

1. No value.

```{.cpp code-annotations="false"}
int x = 1; // <1>
```

1. Retain the comment.
"###,
    );
    assert_eq!(html.matches("data-annotations=\"hover\"").count(), 1);
    assert_eq!(html.matches("data-marker=\"1\"").count(), 1);
    assert_eq!(code_blocks(&html)[1].1, "int x = 1; // <1>\n");
    assert!(md.contains("nothing # <1>"));
    assert!(md.contains("int x = 1; // <1>"));
}

#[test]
fn qmd_diagrams_render_offline_and_export_source() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let (html, md) = render_code_guide(
        r###"# Diagrams

See @fig-flow and @fig-dot.

```{mermaid}
%%| label: fig-flow
%%| fig-cap: Input to output
%%| fig-alt: "A & B"
flowchart LR
  A[Input] --> B[Output]
```

```{dot}
//| label: fig-dot
//| fig-cap: Dependencies
digraph G { build -> test; }
```

```mermaid
sequenceDiagram
    Alice->>Bob: Hello
```

```graphviz
graph { a -- b }
```
"###,
    );
    let diagrams = html
        .split("src=\"data:image/svg+xml;base64,")
        .skip(1)
        .map(|part| {
            String::from_utf8(STANDARD.decode(part.split_once('"').unwrap().0).unwrap()).unwrap()
        })
        .collect::<Vec<_>>();
    assert_eq!(diagrams.len(), 4, "{md}");
    for diagram in &diagrams {
        let xml = roxmltree::Document::parse(diagram).unwrap();
        assert_eq!(xml.root_element().tag_name().name(), "svg");
    }
    assert!(diagrams[0].contains("Input"));
    assert!(diagrams[1].contains("build"));
    assert!(diagrams[2].contains("Alice"));
    assert!(html.contains("alt=\"A &amp; B\""));
    assert!(html.contains("<figcaption>Figure 1: Input to output</figcaption>"));
    assert!(html.contains("<figcaption>Figure 2: Dependencies</figcaption>"));
    assert!(html.contains("href=\"#fig-dot\">Figure 2</a>"));
    assert!(code_blocks(&html).is_empty());
    assert!(md.contains("```mermaid\nflowchart LR"));
    assert!(md.contains("```dot\ndigraph G"));
    assert!(!md.contains("data:image"));
}

#[test]
fn qmd_diagrams_echo_source_and_preserve_unrenderable_examples() {
    let (html, md) = render_code_guide(
        r###"# Diagrams

```{dot}
//| echo: true
digraph G { A -> B; }
```

```{mermaid}
unknownDiagram <script>alert(1)</script>
```

```{dot}
not a graph
```
"###,
    );
    assert_eq!(html.matches("class=\"diagram\"").count(), 1);
    assert!(!html.contains("<script>alert(1)</script>"));
    let blocks = code_blocks(&html);
    assert_eq!(blocks.len(), 3);
    for (_, text) in &blocks {
        assert!(md.contains(text));
    }
}

#[test]
fn qmd_code_overflow_and_tools_survive_offline_generation() {
    let (html, md) = render_code_guide(
        r###"---
code-tools: true
code-overflow: wrap
---
# Long lines

```{.python .code-overflow-scroll filename="example.py"}
print(1)
```

```{.code-overflow-wrap .python .numberLines}
print(2)
```

```{python}
#| code-overflow: scroll
print(3)
```

```text
inherited
```
"###,
    );
    assert_eq!(html.matches("class=\"code-tools\"").count(), 1);
    assert!(html.contains("Show all code") && html.contains("Hide all code"));
    assert_eq!(
        html.matches("class=\"code-source code-overflow-wrap\"")
            .count(),
        2
    );
    assert_eq!(
        html.matches("class=\"code-source code-overflow-scroll\"")
            .count(),
        2
    );
    assert!(html.contains("class=\"code-filename\">example.py"));
    let blocks = code_blocks(&html);
    assert!(blocks[0].0 && blocks[1].0);
    assert_eq!(blocks[1].1, "print(2)\n");
    assert_eq!(blocks[2].1, "print(3)\n");
    assert!(md.contains("print(3)") && !md.contains("Show all code"));
    let (html, _) =
        render_code_guide("---\ncode-tools: false\n---\n# Default\n\n```text\nsource\n```\n");
    assert!(!html.contains("class=\"code-tools\""));
    assert!(!html.contains("class=\"code-source"));
}

#[test]
fn qmd_subtables_keep_independent_labels_and_shared_numbering_offline() {
    let root = support::TestWorkspace::new();
    root.write(
        "diplodocus.yaml",
        "project: {name: Subtables}\ncontent: [{path: docs, mount: guide, format: qmd}]\n",
    );
    root.write(
        "docs/index.qmd",
        "# Guide\n\nSee @tbl-pair, @tbl-left and [-@tbl-right].\n",
    );
    root.write(
        "docs/results.qmd",
        r#"# Results

See @tbl-pair, @tbl-left, @tbl-right, @tbl-last, @tbl-extra and @tbl-alone.

::: {#tbl-pair layout-nrow=1}

| Item | Count |
|------|------:|
| A    | 3     |

: *First* table {#tbl-left}

| Item | Count |
|------|------:|
| B    | 4     |

: {#tbl-right}

Results for **both** samples.
:::

::: {#tbl-more}

| Item | Count |
|------|------:|
| C    | 5     |

: Unlabeled

::: {.list-table #tbl-extra}

Other results

- - Item
  - Count
- - D
  - 6

:::

:::

| Item | Count |
|------|------:|
| E    | 7     |

: More {#tbl-last}

::: {#tbl-alone}

| Item | Count |
|------|------:|
| F    | 8     |

:::
"#,
    );
    let sources = assemble_workspace(root.path().join("diplodocus.yaml")).unwrap();
    let snapshot = Snapshot::from_sources(&sources, &resolve_workspace(&sources).unwrap()).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("tables.sqlite");
    snapshot.publish(&path).unwrap();
    drop(sources);
    drop(root);
    let loaded = Snapshot::load(&path).unwrap();
    let rendered =
        diplodocus::rendering::render_site(&diplodocus::site::Site::new(&loaded).unwrap()).unwrap();
    let file = |path: &str| std::str::from_utf8(&rendered.files()[path].bytes).unwrap();
    let html = file("guide/results.html");
    let md = file("guide/results.md");
    for (id, label) in [
        ("tbl-pair", "Table 1"),
        ("tbl-left", "Table 1 (a)"),
        ("tbl-right", "Table 1 (b)"),
        ("tbl-extra", "Table 2 (b)"),
        ("tbl-last", "Table 3"),
        ("tbl-alone", "Table 4"),
    ] {
        assert!(
            html.contains(&format!("href=\"#{id}\">{label}</a>")),
            "{id}"
        );
        for page in [html, md] {
            assert_eq!(page.matches(&format!("id=\"{id}\"")).count(), 1, "{id}");
        }
    }
    assert!(html.contains("style=\"--layout-columns:2\""));
    assert!(html.contains("<caption>(a) <em>First</em> table</caption>"));
    assert!(html.contains("<caption>(b)</caption>"));
    assert!(
        html.contains(
            "<figcaption>Table 1: Results for <strong>both</strong> samples.</figcaption>"
        )
    );
    assert!(md.contains("**(a)** *First* table"));
    assert!(md.contains("**(b)**\n\n|"));
    assert!(md.contains("**Table 1**: Results for **both** samples."));
    assert!(file("guide/index.html").contains("href=\"results.html#tbl-right\">1 (b)</a>"));
    assert!(file("guide/index.md").contains("[Table 1 (a)](<results.html#tbl-left>)"));
}

#[test]
fn quarto_statements_have_independent_counters_and_proofs_are_unnumbered() {
    let statements = [
        ("thm", "Theorem"),
        ("lem", "Lemma"),
        ("cor", "Corollary"),
        ("prp", "Proposition"),
        ("cnj", "Conjecture"),
        ("def", "Definition"),
        ("exm", "Example"),
        ("exr", "Exercise"),
        ("sol", "Solution"),
        ("rem", "Remark"),
        ("alg", "Algorithm"),
    ];
    let mut source = String::from("# Results\n\nSee [@Thm-first; -@thm-second].\n\n");
    for (prefix, _) in statements {
        source.push_str(&format!(
            "See @{prefix}-first.\n\n::: {{#{prefix}-first}}\n\nBody for {prefix}.\n\n:::\n\n"
        ));
    }
    source.push_str(
        r#"
::: {.proof}

### Using @lem-first

1. First step
2. Second step

:::

::: {#thm-second name="A & B"}

See @thm-first.

:::

::: {.proof}
Immediate.
:::
"#,
    );
    let (html, md) = render_code_guide(&source);
    for (prefix, title) in statements {
        let id = format!("{prefix}-first");
        assert!(
            html.contains(&format!("href=\"#{id}\">{title} 1</a>")),
            "{id}"
        );
        assert!(md.contains(&format!("[{title} 1](<#{id}>)")), "{id}");
        for page in [&html, &md] {
            assert_eq!(page.matches(&format!("id=\"{id}\"")).count(), 1);
            assert!(page.contains(&format!("Body for {prefix}.")));
        }
    }
    assert!(html.contains("href=\"#thm-second\">2</a>"));
    assert!(html.contains("<strong>Theorem 2</strong> (A &amp; B)"));
    assert!(html.contains("<strong>Proof</strong> (Using <a class=\"cross-reference\" href=\"#lem-first\">Lemma 1</a>)"));
    assert!(md.contains("**Proof** (Using [Lemma 1](<#lem-first>))"));
    assert_eq!(md.matches("**Proof**").count(), 2);
    assert_eq!(md.matches('□').count(), 2);
    assert!(md.contains("First step") && md.contains("Second step"));
}

#[test]
fn authored_caption_locations_survive_snapshot_reload_and_local_overrides() {
    let (html, md) = render_code_guide(
        r#"---
cap-location: bottom
fig-cap-location: top
---

# Placement

![First *caption*](https://example.com/first.png){#fig-one fig-alt="First view"}

![Second caption](https://example.com/second.png){#fig-two fig-cap-location=bottom fig-alt="Second view"}

| A | B |
|---|---|
| 1 | 2 |

: Below {#tbl-one}

| C | D |
|---|---|
| 3 | 4 |

: Above {#tbl-two tbl-cap-location=top}

::: {#tbl-three tbl-cap-location=top}

| E | F |
|---|---|
| 5 | 6 |

Shared *caption*.
:::
"#,
    );
    let first = html.split_once("id=\"fig-one\"").unwrap().1;
    assert!(first.starts_with("><figcaption>Figure 1: First <em>caption</em></figcaption>"));
    let second = html.split_once("id=\"fig-two\"").unwrap().1;
    assert!(second.find("<img").unwrap() < second.find("<figcaption>").unwrap());
    assert!(html.contains("<caption style=\"caption-side:bottom\">Table 1: Below"));
    assert!(html.contains("<caption>Table 2: Above"));
    assert!(html.contains(
        "id=\"tbl-three\"><figcaption>Table 3: Shared <em>caption</em>.</figcaption><table"
    ));
    assert!(md.find("First *caption*").unwrap() < md.find("first.png").unwrap());
    assert!(md.find("second.png").unwrap() < md.find("Second caption").unwrap());
    assert!(md.find("| 1 | 2 |").unwrap() < md.find("Below").unwrap());
    assert!(md.find("Above").unwrap() < md.find("| 3 | 4 |").unwrap());
}

#[test]
fn crossref_formats_titles_links_sections_and_number_only_references() {
    let (html, md) = render_code_guide(
        r#"---
number-sections: true
crossref:
  labels: roman i
  fig-title: "Plot & data"
  fig-prefix: Fig.
  fig-labels: alpha Y
  sec-prefix: Part
  title-delim: "!"
  ref-hyperlink: false
---

# Report

## Results {#sec-results}

See @fig-one, [-@fig-two], @fig-three, @tbl-data and @sec-results.

![First](https://example.com/first.png){#fig-one}

![Second](https://example.com/second.png){#fig-two}

![Third](https://example.com/third.png){#fig-three}

| A | B |
|---|---|
| 1 | 2 |

: Values {#tbl-data}
"#,
    );
    assert!(html.contains("Plot &amp; data Y! First"));
    assert!(html.contains("Table i! Values"));
    assert!(!html.contains("class=\"cross-reference\""));
    for page in [html, md] {
        assert!(page.contains("See Fig. Y, Z, Fig. AA, Table i and Part i."));
    }
}
