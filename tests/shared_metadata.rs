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

#[test]
fn shortcodes_and_conditionals_survive_offline_generation() {
    let root = workspace();
    root.write("docs/_variables.yml", "product:\n  name: 'Cats & <Dogs>'\n");
    root.write("docs/_metadata.yml", "author: [Ada, Sam]\ntoc: true\n");
    root.write(
        "docs/nested/page.qmd",
        r#"---
title: Shortcuts
---
Press {{< kbd Ctrl-C >}} for {{< var product.name >}} by {{< meta author.2 >}}.

{{< kbd mac=Command-C win=Ctrl-C >}}

Literal `{{< meta title >}}` and {{{< var product.name >}}}.

::: {.content-visible when-format="html" when-meta="toc"}

Web only {{< meta title >}}.

:::

::: {.content-hidden unless-format="markdown"}

Markdown only.

:::

::: {.content-visible when-format="pdf"}

Print only.

:::
"#,
    );
    let config = root.path().join("diplodocus.yaml");
    commands::build(BuildOptions {
        config,
        output: root.path().join("site"),
    })
    .unwrap();
    let html = root.read("site/nested/page.html");
    assert!(html.contains("Press <kbd>Ctrl-C</kbd> for Cats &amp; &lt;Dogs&gt; by Sam."));
    assert!(html.contains("macOS <kbd>Command-C</kbd>, Windows <kbd>Ctrl-C</kbd>"));
    assert!(
        html.contains("Web only Shortcuts.")
            && !html.contains("Markdown only.")
            && !html.contains("Print only.")
    );
    assert!(
        html.contains("<code>{{&lt; meta title &gt;}}</code>")
            && html.contains("{{&lt; var product.name &gt;}}")
    );
    let md = root.read("site/nested/page.md");
    assert!(
        md.contains("`Ctrl-C`")
            && md.contains("Markdown only.")
            && !md.contains("Web only")
            && !md.contains("Print only."),
        "{md}"
    );
    root.remove("docs/_variables.yml");
    commands::generate(GenerateOptions {
        input: root.path().join(".diplodocus/documentation.sqlite"),
        output: root.path().join("offline"),
    })
    .unwrap();
    support::assert_output_tree(&root.path().join("site"), &root.path().join("offline"));
}

#[test]
fn rejects_missing_values_and_malformed_conditions() {
    let root = workspace();
    root.write("docs/_variables.yml", "name: example\n");
    for content in [
        "[Text]{.content-visible when-formt=html}",
        "[Text]{.content-hidden when-meta=variables.name}",
        "```{.python .content-visible whn-format=html}\nx\n```",
        "[Text]{.content-visible .content-hidden when-format=html}",
        "[Text]{.content-visible when-format=html when-format=md}",
        "```{.python .content-visible when-formt=html}\nx\n```",
        "```{.content-hidden .content-visible}\nx\n```",
        "{{< var absent >}}",
        "{{< meta missing >}}",
        "{{< kbd mac=A mac=B >}}",
        "::: {.content-visible when-formt=html}\n\nBody\n\n:::",
    ] {
        root.write("docs/index.qmd", format!("# Guide\n\n{content}\n"));
        assert!(
            assemble_workspace(root.path().join("diplodocus.yaml")).is_err(),
            "{content}"
        );
    }
}

#[test]
fn variable_files_are_validated_tracked_and_overridable() {
    let root = workspace();
    let config = root.path().join("diplodocus.yaml");
    root.write(
        "docs/index.qmd",
        r#"---
variables:
  tool:
    version: 3
---

# Tool

Version {{< var tool.version >}}.
"#,
    );
    let initial = assemble_workspace(&config).unwrap();
    root.write("docs/_variables.yaml", "tool: {version: 2, version: 1}\n");
    assert!(initial.revalidate().is_err());
    let error = assemble_workspace(&config).unwrap_err();
    assert!(
        format!("{error:?}").contains("_variables.yaml"),
        "{error:?}"
    );
    root.write("docs/_variables.yaml", "tool: {version: 2}\n");
    commands::build(BuildOptions {
        config,
        output: root.path().join("site"),
    })
    .unwrap();
    assert!(root.read("site/index.html").contains("Version 3."));
}

#[test]
fn nested_conditions_in_includes_use_the_pages_current_variables() {
    let root = workspace();
    root.write(
        "docs/index.qmd",
        "# Guide\n\n{{< include ../parts/example.md >}}\n",
    );
    root.write(
        "parts/example.md",
        r#":::: {.content-visible when-meta="variables.examples"}

::: {.content-visible unless-format="markdown"}

Example {{< var example >}}.

:::

::::
"#,
    );
    for enabled in [false, true, false] {
        root.write(
            "docs/_variables.yml",
            format!("examples: {enabled}\nexample: Zebra\n"),
        );
        commands::build(BuildOptions {
            config: root.path().join("diplodocus.yaml"),
            output: root.path().join("site"),
        })
        .unwrap();
        assert_eq!(
            root.read("site/index.html").contains("Example Zebra."),
            enabled
        );
        assert!(!root.read("site/index.md").contains("Example Zebra."));
    }
}

#[test]
fn conditional_spans_and_static_fences_survive_offline_generation() {
    let root = workspace();
    root.write("docs/_variables.yml", "examples: true\n");
    root.write("docs/index.qmd", r###"# Guide

Read [**online**]{.content-visible when-format="html"}[offline]{.content-hidden when-format="html"}.

## More [browser]{.content-visible when-format=html5}[companion]{.content-hidden when-format=html}

[A *nested* [secret]{.content-hidden when-meta="variables.examples"} span]{.content-visible when-meta="variables.examples"}.

```{.python .content-visible when-format="html" when-meta="variables.examples" filename="web.py" .numberLines}
print('web fence')  # <1>
```

1. Browser annotation.

```{.content-hidden .python when-format="html"}
print('companion fence')
```

```{.content-visible unless-format="markdown"}
plain fence
```

```{.python #lst-example .content-hidden unless-format="markdown" lst-cap="Offline caption"}
print('listed fence')
```

```{.python .content-visible when-meta="variables.missing"}
never shown
```
"###);
    commands::build(BuildOptions {
        config: root.path().join("diplodocus.yaml"),
        output: root.path().join("site"),
    })
    .unwrap();
    let html = root.read("site/index.html");
    let md = root.read("site/index.md");
    assert!(html.contains("Read <strong>online</strong>."));
    assert!(md.contains("Read offline."));
    for text in [
        "web.py",
        "web fence",
        "Browser annotation.",
        "plain fence",
        "More browser",
    ] {
        assert!(html.contains(text), "{text}");
        assert!(!md.contains(text), "{text}");
    }
    for text in ["companion fence", "Offline caption", "listed fence"] {
        assert!(md.contains(text), "{text}");
        assert!(!html.contains(text), "{text}");
    }
    assert!(html.contains("class=\"code-marker\""));
    assert!(html.contains("data-line=\"1\""));
    assert!(md.contains("```python\nprint('companion fence')"));
    assert!(md.contains("More companion"));
    assert!(!html.contains("More companion"));
    assert!(html.contains("A <em>nested</em>"));
    assert!(md.contains("A *nested*"));
    for output in [&html, &md] {
        assert!(!output.contains("secret"));
        assert!(!output.contains("never shown"));
        assert!(!output.contains("when-format"));
    }
    root.remove("docs/_variables.yml");
    root.remove("docs/index.qmd");
    commands::generate(GenerateOptions {
        input: root.path().join(".diplodocus/documentation.sqlite"),
        output: root.path().join("offline"),
    })
    .unwrap();
    support::assert_output_tree(&root.path().join("site"), &root.path().join("offline"));
}
