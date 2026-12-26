mod support;

use diplodocus::assembly::assemble_workspace;
use diplodocus::commands::{self, BuildOptions, GenerateOptions};
use support::TestWorkspace;

fn workspace() -> TestWorkspace {
    let root = TestWorkspace::new();
    root.write(
        "diplodocus.yaml",
        "project: {name: Defaults}
repositories:
  - {id: repo, path: .}
content:
  - {id: guide, owner: project, repository: repo, path: docs, mount: '', format: qmd}
",
    );
    root
}

#[test]
fn nested_defaults_preserve_citation_paths_and_body_locations() {
    let root = workspace();
    root.write("_metadata.yml", "toc-depth: 9\n");
    root.write(
        "docs/_metadata.yml",
        "toc-depth: 2\nauthor: [Ada]\nbibliography: [references.bib]\nexecute: {echo: false}\n",
    );
    root.write(
        "docs/nested/_metadata.yaml",
        "---\nauthor: Bob\nbibliography: references.bib\ntoc-depth: 3\n---\n",
    );
    root.write(
        "docs/references.bib",
        "@book{a, title={Primary Reference}, author={Jane Smith}, year={2020}}\n",
    );
    root.write(
        "docs/nested/references.bib",
        "@book{b, title={Second Reference}, author={John Doe}, year={2021}}\n",
    );
    root.write("docs/index.qmd", "# First\n\nSee [@a].\n");
    root.write(
        "docs/nested/page.qmd",
        "---\ntitle: Nested\ntoc-depth: 1\nexecute: {output: false}\n---\n\nSee [@a; @b].\n",
    );
    let config = root.path().join("diplodocus.yaml");
    let sources = assemble_workspace(&config).unwrap();
    for page in sources.prepared_pages().values() {
        let defaults = &page.preparation().unwrap().defaults;
        assert!(!defaults.echo.value);
        let text = page.source();
        if text.contains("Nested") {
            assert_eq!(
                defaults.output.value,
                diplodocus::execution::OutputVisibility::Hide
            );
            assert!(text.contains("toc-depth: 1"), "{text}");
            assert!(text.contains("Bob") && text.contains("Ada"));
            assert_eq!(page.source_ranges()[1].line, 6);
        } else {
            assert!(
                text.contains("toc-depth: 2") && !text.contains("Bob"),
                "{text}"
            );
            assert_eq!(page.source_ranges()[1].line, 1);
        }
    }
    commands::build(BuildOptions {
        config,
        output: root.path().join("site"),
    })
    .unwrap();
    let html = root.read("site/nested/page.html").to_lowercase();
    assert!(html.contains("primary reference") && html.contains("second reference"));
    root.remove("docs/_metadata.yml");
    assert!(sources.revalidate().is_err());
    std::fs::rename(root.path().join("docs"), root.path().join("saved")).unwrap();
    commands::generate(GenerateOptions {
        input: root.path().join(".diplodocus/documentation.sqlite"),
        output: root.path().join("offline"),
    })
    .unwrap();
    support::assert_output_tree(&root.path().join("site"), &root.path().join("offline"));
}

#[test]
fn detects_new_defaults_and_reports_invalid_overridden_layer() {
    let root = workspace();
    root.write("docs/index.qmd", "---\ntoc-depth: 2\n---\n\n# Page\n");
    let config = root.path().join("diplodocus.yaml");
    let sources = assemble_workspace(&config).unwrap();
    root.write("docs/_metadata.yml", "toc-depth: 9\n");
    assert!(sources.revalidate().is_err());
    let error = assemble_workspace(&config).unwrap_err();
    assert!(format!("{error:?}").contains("_metadata.yml"), "{error:?}");
    root.write("docs/_metadata.yml", "execute: {kernel: python3}\n");
    assert!(assemble_workspace(&config).is_err());
    root.write("docs/_metadata.yml", "toc-depth: 3\n");
    root.write("docs/_metadata.yaml", "toc-depth: 4\n");
    assert!(assemble_workspace(&config).is_err());
}
