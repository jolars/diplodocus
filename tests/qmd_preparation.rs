use diplodocus::configuration::{
    ContentConfiguration, ExecutionConfigurationError, ExecutionEngine,
};
use diplodocus::diagnostics::{DiagnosticCode, Severity};
use diplodocus::documents::{
    AuthoredFormat, PreparedDocument, parse_authored_document, parse_collection_document,
    prepare_collection_document,
};
use diplodocus::execution::{OptionOrigin, OutputVisibility};
use diplodocus::ir::SourceSpan;
use serde_json::json;

mod support;

fn collection(execute: bool) -> ContentConfiguration {
    let execution = if execute {
        "execution:\n  mode: \"execute\"\n  engine: \"jupyter\"\n  kernel: \"uninstalled-kernel\"\n  declared-environment-inputs:\n    - \"missing.lock\"\n"
    } else {
        ""
    };
    serde_saphyr::from_str(&format!(
        "id: \"examples\"\nowner: \"project\"\nrepository: \"docs\"\npath: \"missing\"\nmount: \"examples\"\nformat: \"qmd\"\n{execution}"
    ))
    .unwrap()
}

fn prepare(source: &str, execute: bool) -> PreparedDocument {
    let collection = collection(execute);
    let result = prepare_collection_document(source, &collection).unwrap();
    assert_eq!(
        result.parsed,
        parse_collection_document(source, &collection).unwrap()
    );
    assert_eq!(
        result.parsed.document,
        parse_authored_document(source, AuthoredFormat::Qmd).document
    );
    result
}

fn text(source: &str, span: SourceSpan) -> &str {
    source[span.start..span.end].trim()
}

#[test]
fn native_qmd_prepares_package_options_and_core_controls() {
    let source = "---\nexecute: {eval: false, echo: false}\n---\n\n```{python package=first}\n#| package: second\n#| eval: true\n#| output: false\nprint(1)\n```\n";
    let mut native = collection(true);
    native.execution.engine = Some(ExecutionEngine::Native);
    native.execution.kernel = None;
    let prepared = prepare_collection_document(source, &native)
        .unwrap()
        .preparation
        .unwrap();
    assert!(prepared.execution_eligible);
    let options = &prepared.cells[0].options;
    assert_eq!(options.package.as_deref(), Some("second"));
    assert!(options.execution.eval.value);
    assert!(!options.execution.echo.value);
    assert_eq!(options.execution.output.value, OutputVisibility::Hide);

    assert!(prepare(source, false).preparation.is_some());
    assert!(prepare(source, true).preparation.is_none());
    for declarations in [
        "#| error: true",
        "#| output: asis",
        "#| tbl-cap: Table",
        "#| package: false",
        "#| package: ''",
        "#| package: first\n#| package: second",
    ] {
        let source = format!("```{{python}}\n{declarations}\npass\n```\n");
        let result = prepare_collection_document(&source, &native).unwrap();
        assert!(result.preparation.is_none(), "{declarations}");
    }
}

#[test]
fn tabsets_prepare_cells_in_every_panel_in_source_order() {
    let source = "::: {.panel-tabset}\n\n### Python\n\n```{python}\n#| label: python-example\nprint(1)\n```\n\n### R\n\n```{r}\n#| label: r-example\nprint(2)\n```\n\n:::\n";
    let result = prepare(source, true);
    assert!(
        result.parsed.diagnostics.is_empty(),
        "{:?}",
        result.parsed.diagnostics
    );
    let cells = result.preparation.unwrap().cells;
    assert_eq!(cells.len(), 2);
    assert_eq!(cells[0].cell.source, "print(1)\n");
    assert_eq!(cells[1].cell.source, "print(2)\n");
}

#[test]
fn defaults_and_all_precedence_tiers_retain_their_origins() {
    let source = "---\ntitle: Résumé 🦕\nlayout: full\naudience: [Python, R]\nexecute: {eval: false, echo: false, output: false}\n---\n\n```{python #setup, echo=true, output=asis}\n#| echo: false\n#| eval: true\n#| fig-alt: 'A **literal** figure'\n#| fig-cap: Caption\n#| fig-subcap: [Second, First]\nprint('unchanged')\n```\n";
    let result = prepare(source, true);
    assert!(
        result.parsed.diagnostics.is_empty(),
        "{:?}",
        result.parsed.diagnostics
    );
    let prepared = result.preparation.unwrap();
    assert!(prepared.execution_eligible);
    assert!(!prepared.page_veto);
    assert!(!prepared.defaults.eval.value);
    let OptionOrigin::Document { span } = prepared.defaults.eval.origin else {
        panic!("document origin")
    };
    assert_eq!(text(source, span), "eval: false");
    let cell = &prepared.cells[0];
    assert_eq!(cell.ordinal, 0);
    assert_eq!(cell.cell.source, "print('unchanged')\n");
    assert!(cell.cell.outputs.is_empty());
    let options = &cell.options;
    assert!(options.execution.eval.value);
    assert!(!options.execution.echo.value);
    assert_eq!(options.execution.output.value, OutputVisibility::AsIs);
    assert!(options.execution.include.value);
    assert!(!options.execution.error.value);
    assert_eq!(options.execution.error.origin, OptionOrigin::Default);
    let OptionOrigin::Hashpipe { span } = options.execution.echo.origin else {
        panic!("hashpipe origin")
    };
    assert_eq!(
        span,
        cell.cell
            .options
            .iter()
            .find(|option| {
                option.canonical_key.as_deref() == Some("echo")
                    && option.source == diplodocus::ir::CellOptionSource::HashpipeYaml
            })
            .unwrap()
            .span
    );
    assert!(text(source, span).starts_with("echo: false"));
    let OptionOrigin::Inline { span } = options.execution.output.origin else {
        panic!("inline origin")
    };
    assert_eq!(text(source, span), "output=asis");
    assert_eq!(options.label.value.as_deref(), Some("setup"));
    assert!(matches!(
        options.label.origin,
        OptionOrigin::FenceIdentifier { .. }
    ));
    assert_eq!(
        options.fig_alt.value.as_deref(),
        Some("A **literal** figure")
    );
    assert_eq!(options.fig_cap.value.as_deref(), Some("Caption"));
    assert_eq!(options.fig_subcap.value, ["Second", "First"]);
}

#[test]
fn invalid_values_are_errors_even_when_overridden_or_disabled() {
    for value in [
        "'true'",
        "\"false\"",
        "TRUE",
        "FALSE",
        "yes",
        "no",
        "1",
        "null",
        "",
        "[true]",
        "{a: true}",
    ] {
        for execute in [false, true] {
            for source in [
                format!("```{{python, echo={value}}}\n#| eval: false\n#| echo: true\npass\n```\n"),
                format!("---\nexecute: false\n---\n```{{python}}\n#| echo: {value}\npass\n```\n"),
            ] {
                let result = prepare(&source, execute);
                assert!(result.preparation.is_none(), "{source}");
                assert!(
                    result
                        .parsed
                        .diagnostics
                        .iter()
                        .any(|d| d.severity == Severity::Error),
                    "{source}"
                );
            }
        }
    }
}

#[test]
fn unsupported_options_and_classes_keep_declaration_ranges() {
    for declaration in [
        "message: false",
        "results: asis",
        "cache: true",
        "timeout: 1",
        "fig-format: jpg",
        "tags: [hide]",
        "classes: [hidden]",
    ] {
        let source = format!("```{{python}}\n#| eval: false\n#| {declaration}\npass\n```\n");
        let result = prepare(&source, false);
        assert!(result.preparation.is_none());
        assert_eq!(
            result.parsed.diagnostics.len(),
            1,
            "{source}: {:?}",
            result.parsed.diagnostics
        );
        let diagnostic = &result.parsed.diagnostics[0];
        assert_eq!(diagnostic.code, DiagnosticCode::UnsupportedCellOption);
        assert_eq!(text(&source, diagnostic.span.unwrap()), declaration);
    }
    let result = prepare("```{python .hidden}\npass\n```\n", true);
    assert!(result.preparation.is_none());
    assert_eq!(
        result.parsed.diagnostics[0].code,
        DiagnosticCode::UnsupportedCellOption
    );
}

#[test]
fn duplicate_options_are_errors_in_every_tier_without_duplicate_warnings() {
    for source in [
        "```{python, echo=true, echo=false}\npass\n```\n",
        "```{python, echo=true, echo=false}\n#| echo: true\npass\n```\n",
    ] {
        let result = prepare(source, false);
        assert!(result.preparation.is_none());
        assert_eq!(result.parsed.diagnostics.len(), 1);
        let diagnostic = &result.parsed.diagnostics[0];
        assert_eq!(diagnostic.code, DiagnosticCode::AmbiguousCellOption);
        assert_eq!(diagnostic.severity, Severity::Error);
        assert_eq!(text(source, diagnostic.span.unwrap()), "echo=true");
        assert_eq!(diagnostic.related_spans.len(), 1);
        assert_eq!(text(source, diagnostic.related_spans[0]), "echo=false");
    }
    for source in [
        "---\ntitle: First\ntitle: Second\n---\n",
        "---\nexecute: {echo: true, echo: false}\n---\n",
        "```{python}\n#| echo: true\n#| echo: false\npass\n```\n",
    ] {
        let result = prepare(source, true);
        assert!(result.preparation.is_none());
        assert!(
            result
                .parsed
                .diagnostics
                .iter()
                .any(|d| d.code == DiagnosticCode::InvalidEmbeddedYaml)
        );
    }
}

#[test]
fn metadata_policy_rejects_unknown_keys_and_bad_types() {
    for metadata in [
        "format: html",
        "unknown: {}",
        "Title: Example",
        "execute: {fig-alt: text}",
    ] {
        let result = prepare(&format!("---\n{metadata}\n---\n"), true);
        assert!(result.preparation.is_none());
        assert_eq!(
            result.parsed.diagnostics[0].code,
            DiagnosticCode::UnsupportedQmdMetadata
        );
    }
    for metadata in [
        "title: \"\"",
        "title: []",
        "title:",
        "audience: {}",
        "audience: [okay, []]",
        "subtitle: []",
        "description: false",
        "author: {email: example@example.org}",
        "date: []",
        "toc: \"false\"",
        "toc-depth: 0",
        "code-overflow: clip",
        "code-tools: 'true'",
        "callout-icon: yes",
        "callout-appearance: unknown",
        "bread-crumbs: 'false'",
        "page-navigation: yes",
        "number-sections: yes",
        "number-depth: 7",
        "execute: {eval: \"true\"}",
        "execute: {output: other}",
    ] {
        let result = prepare(&format!("---\n{metadata}\n---\n"), true);
        assert!(result.preparation.is_none(), "{metadata}");
        assert_eq!(
            result.parsed.diagnostics[0].code,
            DiagnosticCode::InvalidQmdMetadata,
            "{metadata}"
        );
    }
    for metadata in [
        "title: Example",
        "audience: Python",
        "audience: []",
        "execute: true",
        "execute: {output: \"asis\"}",
    ] {
        let result = prepare(&format!("---\n{metadata}\n---\n"), true);
        assert!(
            result.parsed.diagnostics.is_empty(),
            "{metadata}: {:?}",
            result.parsed.diagnostics
        );
        assert!(result.preparation.is_some());
    }
}

#[test]
fn yaml_tags_aliases_anchors_and_merges_are_not_interpreted() {
    for metadata in [
        "title: !custom text",
        "title: &title text",
        "title: *title",
        "audience: [!custom text]",
        "execute: !!map {eval: true}",
        "execute: {<<: {eval: true}}",
    ] {
        let result = prepare(&format!("---\n{metadata}\n---\n"), true);
        assert!(
            result.preparation.is_none(),
            "{metadata}: {:?}",
            result.parsed
        );
    }
    for option in [
        "fig-alt: !custom text",
        "fig-alt: &alt text",
        "fig-alt: *alt",
        "fig-subcap: [!custom text]",
        "<<: {echo: false}",
    ] {
        let result = prepare(&format!("```{{python}}\n#| {option}\npass\n```\n"), true);
        assert!(
            result.preparation.is_none(),
            "{option}: {:?}",
            result.parsed
        );
    }
}

#[test]
fn labels_validate_fallback_agreement_and_page_anchor_collisions() {
    let result = prepare("```{python #setup}\n#| label: setup\npass\n```\n", true);
    assert!(result.parsed.diagnostics.is_empty());
    assert!(matches!(
        result.preparation.unwrap().cells[0].options.label.origin,
        OptionOrigin::Hashpipe { .. }
    ));
    for source in [
        "```{python #setup}\n#| label: other\npass\n```\n",
        "```{python}\n#| label: '9invalid'\npass\n```\n",
        "```{python #café}\npass\n```\n",
        "```{python}\n#| label: ''\npass\n```\n",
        "```{python #same}\npass\n```\n\n```{r #same}\n#| eval: false\n1\n```\n",
        "# Heading {#same}\n\n```{python #same}\npass\n```\n",
        "```{python #same}\npass\n```\n\n::: {.callout-note #same}\nNote.\n:::\n",
        "[Link](https://example.com){#same}\n\n```{python #same}\npass\n```\n",
    ] {
        let result = prepare(source, true);
        assert!(result.preparation.is_none(), "{source}");
        assert!(
            result
                .parsed
                .diagnostics
                .iter()
                .any(|d| d.code == DiagnosticCode::InvalidCellOption),
            "{source}: {:?}",
            result.parsed.diagnostics
        );
    }
}

#[test]
fn figure_options_validate_types_without_counting_nonexistent_outputs() {
    for option in [
        "fig-alt: []",
        "fig-cap: {}",
        "fig-subcap: caption",
        "fig-subcap: [one, {}]",
    ] {
        let result = prepare(&format!("```{{python}}\n#| {option}\npass\n```\n"), true);
        assert!(result.preparation.is_none(), "{option}");
        assert_eq!(
            result.parsed.diagnostics[0].code,
            DiagnosticCode::InvalidCellOption
        );
    }
    let result = prepare(
        "```{python}\n#| fig-alt: ''\n#| fig-subcap: [First, Second]\npass\n```\n",
        true,
    );
    assert!(result.parsed.diagnostics.is_empty());
    assert_eq!(
        result.preparation.unwrap().cells[0]
            .options
            .fig_subcap
            .value
            .len(),
        2
    );
}

#[test]
fn nested_cells_keep_source_order_unicode_ranges_and_exact_bytes() {
    let source = "Résumé 🦕\r\n\r\n```{Python3}\r\nx = 1\r\n```\r\n\r\n> ```{r}\r\n> #| eval: false\r\n> x <- 'é'\r\n> ```\r\n\r\n- Item\r\n\r\n  ```{julia}\r\n  x = 3\r\n  ```\r\n\r\n::: {.callout-note}\r\n```{python}\r\nx += 1\r\n```\r\n:::\r\n";
    let result = prepare(source, true);
    assert!(
        result.parsed.diagnostics.is_empty(),
        "{:?}",
        result.parsed.diagnostics
    );
    let cells = result.preparation.unwrap().cells;
    assert_eq!(cells.len(), 4);
    for (ordinal, cell) in cells.iter().enumerate() {
        assert_eq!(cell.ordinal, ordinal);
        assert_eq!(
            cell.cell.source,
            cell.cell
                .source_segments
                .iter()
                .map(|s| s.text.as_str())
                .collect::<String>()
        );
        for segment in &cell.cell.source_segments {
            assert_eq!(&source[segment.span.start..segment.span.end], segment.text);
        }
        if ordinal > 0 {
            assert!(cells[ordinal - 1].cell.span.end < cell.cell.span.start);
        }
    }
    assert!(!cells[1].options.execution.eval.value);
}

#[test]
fn eligibility_distinguishes_vetoes_defaults_and_collection_authority() {
    for (metadata, cell_option, expected) in [
        ("", "", true),
        ("execute: false", "#| eval: true\n", false),
        ("execute: {eval: false}", "", false),
        ("execute: {eval: false}", "#| eval: true\n", true),
        ("", "#| eval: false\n", false),
    ] {
        let source = format!(
            "---\n{metadata}\n---\n```{{python}}\n{cell_option}raise RuntimeError('must not run')\n```\n"
        );
        for authorized in [false, true] {
            let result = prepare(&source, authorized);
            assert!(
                result.parsed.diagnostics.is_empty(),
                "{source}: {:?}",
                result.parsed.diagnostics
            );
            let prepared = result.preparation.unwrap();
            assert_eq!(prepared.execution_eligible, authorized && expected);
            assert_eq!(prepared.page_veto, metadata == "execute: false");
            assert_eq!(prepared.cells.len(), 1);
        }
    }
    for source in [
        "# Empty\n",
        "```python\nraise RuntimeError('must not run')\n```\n",
    ] {
        let prepared = prepare(source, true).preparation.unwrap();
        assert!(!prepared.execution_eligible);
        assert!(prepared.cells.is_empty());
    }
    let result = prepare(
        "```{python}\n#| echo: false\n#| output: false\n#| include: false\n#| error: true\nraise RuntimeError('must not run')\n```\n",
        false,
    );
    let cell = &result.preparation.unwrap().cells[0];
    assert!(!cell.options.execution.include.value);
    assert!(cell.options.execution.error.value);
    assert!(cell.cell.source.contains("must not run"));
}

#[test]
fn gfm_and_invalid_collection_configuration_cannot_prepare_execution() {
    let mut config = collection(false);
    config.format = AuthoredFormat::Gfm;
    let result =
        prepare_collection_document("```{python}\n#| unsupported: true\npass\n```\n", &config)
            .unwrap();
    assert!(result.preparation.is_none());
    assert!(result.parsed.diagnostics.is_empty());
    config.execution = collection(true).execution;
    assert_eq!(
        prepare_collection_document("", &config),
        Err(ExecutionConfigurationError::GfmExecution)
    );
    let mut config = collection(true);
    config.execution.kernel = None;
    assert_eq!(
        prepare_collection_document("", &config),
        Err(ExecutionConfigurationError::MissingKernel)
    );
}

#[test]
fn acceptance_pages_have_reviewable_preparation_records() {
    for language in ["python", "r"] {
        let source = support::load_fixture(format!("acceptance/{language}/execution/stateful.qmd"));
        let result = prepare(&source, true);
        assert!(result.parsed.diagnostics.is_empty());
        let preparation = result.preparation.unwrap();
        assert!(preparation.execution_eligible);
        assert_eq!(preparation.cells.len(), 5);
        let cells = preparation
            .cells
            .iter()
            .map(|cell| {
                json!({
                    "ordinal": cell.ordinal,
                    "language": cell.cell.language,
                    "span": cell.cell.span,
                    "options": cell.options,
                })
            })
            .collect::<Vec<_>>();
        support::assert_json_golden(
            &json!({
                "defaults": preparation.defaults,
                "page_veto": preparation.page_veto,
                "execution_eligible": preparation.execution_eligible,
                "cells": cells,
            }),
            format!("execution/prepared-{language}.json"),
        );
    }
}

#[test]
fn strings_are_literals_and_boolean_strings_are_not_booleans() {
    for (inline, expected) in [
        ("fig.cap=\"A nice plot\"", "A nice plot"),
        ("fig-cap='true'", "true"),
        ("fig-cap=\"Line\\nbreak\"", "Line\nbreak"),
        ("fig-cap=\"It's literal\"", "It's literal"),
        ("fig-cap=''", ""),
        ("fig-cap=inf", "inf"),
    ] {
        let source = format!("```{{python, {inline}}}\npass\n```\n");
        let result = prepare(&source, true);
        assert!(
            result.parsed.diagnostics.is_empty(),
            "{source}: {:?}",
            result.parsed.diagnostics
        );
        assert_eq!(
            result.preparation.unwrap().cells[0]
                .options
                .fig_cap
                .value
                .as_deref(),
            Some(expected)
        );
    }
    for value in ["true", "null", "12", "1.2", "0xFF", ".inf"] {
        let source = format!("```{{python}}\n#| fig-cap: {value}\npass\n```\n");
        assert!(prepare(&source, true).preparation.is_none(), "{value}");
    }
    for key in ["eval", "echo", "include", "error", "output"] {
        for value in ["'true'", "\"false\""] {
            let source = format!("```{{python, {key}={value}}}\npass\n```\n");
            let result = prepare(&source, true);
            assert!(result.preparation.is_none());
            assert_eq!(
                result.parsed.diagnostics[0].code,
                DiagnosticCode::InvalidCellOption
            );
        }
    }
}

#[test]
fn block_scalar_captions_are_cooked_without_hashpipe_or_container_prefixes() {
    for (header, body, expected) in [
        ("|", "#|   First\n#|   Second\n", "First\nSecond\n"),
        (">-", "#|   First\n#|   Second\n", "First Second"),
        ("|+", "#|   First\n#| \n", "First\n\n"),
        ("|2-", "#|     indented\n", "  indented"),
        (">", "#|   First\n#| \n#|   Second\n", "First\nSecond\n"),
    ] {
        let source =
            format!("```{{python}}\n#| fig-cap: {header}\n{body}#| echo: true\npass\n```\n");
        for source in [
            source.clone(),
            source.lines().map(|line| format!("> {line}\n")).collect(),
        ] {
            let result = prepare(&source, true);
            assert!(
                result.parsed.diagnostics.is_empty(),
                "{source}: {:?}",
                result.parsed.diagnostics
            );
            assert_eq!(
                result.preparation.unwrap().cells[0]
                    .options
                    .fig_cap
                    .value
                    .as_deref(),
                Some(expected),
                "{source}: {:?}",
                result.parsed.document
            );
        }
    }
}

#[test]
fn preparation_neither_reads_missing_inputs_nor_creates_execution_artifacts() {
    let root = tempfile::TempDir::new().unwrap();
    let marker = root.path().join("executed");
    let source = format!(
        "```{{python}}\nopen({:?}, 'w').write('executed')\n```\n",
        marker
    );
    let mut config = collection(true);
    config.path = root.path().join("missing-pages");
    config.execution.declared_environment_inputs = vec!["missing.lock".into()];
    let result = prepare_collection_document(&source, &config).unwrap();
    assert!(result.preparation.unwrap().execution_eligible);
    assert!(result.parsed.diagnostics.is_empty());
    assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 0);
}

#[test]
fn authority_errors_suppress_redundant_selector_type_diagnostics() {
    let source = "---\nexecute: true\njupyter: !custom python3\n---\n";
    let result = prepare(source, false);
    assert!(result.preparation.is_none());
    assert_eq!(result.parsed.diagnostics.len(), 1);
    assert_eq!(
        result.parsed.diagnostics[0].code,
        DiagnosticCode::DocumentExecutionNotAuthorized
    );
    assert_eq!(result.parsed.diagnostics[0].related_spans.len(), 1);
}

#[test]
fn canonical_cell_keys_and_repeated_fence_identifiers_cannot_hide_declarations() {
    let result = prepare(
        "```{python, FIG.ALT='Literal', ECHO=false}\n#| echo: true\npass\n```\n",
        true,
    );
    assert!(result.parsed.diagnostics.is_empty());
    let cell = &result.preparation.unwrap().cells[0];
    assert_eq!(cell.options.fig_alt.value.as_deref(), Some("Literal"));
    assert!(cell.options.execution.echo.value);
    for source in [
        "```{python, ECHO=false, echo=true}\n#| echo: true\npass\n```\n",
        "```{python}\n#| ECHO: false\n#| echo: true\npass\n```\n",
        "```{python #first #second}\npass\n```\n",
        "```{python #same #same}\npass\n```\n",
        "```{r bare-label}\n1\n```\n",
    ] {
        let result = prepare(source, true);
        assert!(
            result.preparation.is_none(),
            "{source}: {:?}",
            result.parsed
        );
        assert!(
            result
                .parsed
                .diagnostics
                .iter()
                .all(|d| d.severity == Severity::Error)
        );
    }
}

#[test]
fn complex_metadata_keys_are_rejected_even_without_an_execution_request() {
    for source in [
        "---\n? [title, execute]\n: true\n---\n",
        "---\n{[title, execute]: true}\n---\n",
    ] {
        let result = prepare(source, false);
        assert!(
            result.preparation.is_none(),
            "{source}: {:?}",
            result.parsed
        );
        assert!(
            result
                .parsed
                .diagnostics
                .iter()
                .any(|d| d.severity == Severity::Error)
        );
    }
}

#[test]
fn presentation_options_leave_executable_source_intact() {
    let source = "```{python}\n#| code-fold: show\n#| code-summary: Read this\n#| filename: test.py\n#| code-line-numbers: true\n#| code-highlight-lines: 1\n#| code-annotations: hover\nprint(1)  # <1>\n```\n\n1. Print one.\n";
    let page = prepare(source, true).preparation.unwrap();
    assert_eq!(page.cells[0].cell.source, "print(1)  # <1>\n");
    for invalid in [
        "code-fold: always",
        "code-overflow: true",
        "code-overflow: truncate",
        "code-tools: true",
        "code-summary: []",
        "code-line-numbers: 1",
        "code-annotations: popup",
        "code-highlight-lines: 5-2",
        "start-from: -2",
    ] {
        let input = format!("```{{python}}\n#| {invalid}\npass\n```\n");
        assert!(prepare(&input, true).preparation.is_none(), "{invalid}");
    }
}

#[test]
fn diagrams_never_enter_a_kernel_session() {
    let source = include_str!("fixtures/diagrams.qmd");
    let page = prepare(source, true).preparation.unwrap();
    assert!(page.cells.is_empty());
    assert!(!page.execution_eligible);

    let mixed = format!("{source}\n```{{python}}\nprint(1)\n```\n");
    let page = prepare(&mixed, true).preparation.unwrap();
    assert_eq!(page.cells.len(), 1);
    assert_eq!(page.cells[0].ordinal, 0);
    assert_eq!(page.cells[0].cell.source, "print(1)\n");
}

#[test]
fn diagrams_diagnose_malformed_or_unsupported_options_without_execution() {
    for (options, expected) in [
        ("%%| echo: sometimes", DiagnosticCode::InvalidCellOption),
        ("%%| echo: 'true'", DiagnosticCode::InvalidCellOption),
        ("%%| label: not a label", DiagnosticCode::InvalidCellOption),
        (
            "%%| file: external.mmd",
            DiagnosticCode::UnsupportedCellOption,
        ),
        (
            "%%| fig-cap: one\n%%| fig-cap: two",
            DiagnosticCode::InvalidEmbeddedYaml,
        ),
    ] {
        let source = format!("```{{mermaid}}\n{options}\nflowchart LR\n A --> B\n```\n");
        let page = prepare(&source, true);
        assert!(page.preparation.is_none(), "{options}");
        assert!(
            page.parsed
                .diagnostics
                .iter()
                .any(|d| d.code == expected && d.span.is_some()),
            "{options}: {:?}",
            page.parsed.diagnostics
        );
    }
}

#[test]
fn inline_only_pages_obey_execution_authority() {
    for (header, authorized, eligible) in [
        ("", true, true),
        ("", false, false),
        ("execute: false", true, false),
        ("execute: {eval: false}", true, false),
    ] {
        let source =
            format!("---\nparams: {{count: 5}}\n{header}\n---\n\nValue `{{python}} count + 1`.\n");
        let page = prepare(&source, authorized);
        let prepared = page
            .preparation
            .unwrap_or_else(|| panic!("{:?}", page.parsed.diagnostics));
        assert_eq!(prepared.execution_eligible, eligible);
        let cell = &prepared.cells.last().unwrap().cell;
        assert_eq!(text(&source, cell.span), "`{python} count + 1`");
    }
}

#[test]
fn invalid_document_parameters_have_source_diagnostics() {
    for declaration in [
        "params: true",
        "params: [n]",
        "params: {x: 1, x: 2}",
        "params: {bad-key: 1}",
        "params: {x: .nan}",
        "params: {params: 1}",
    ] {
        let source = format!("---\n{declaration}\n---\n\n# Test\n");
        let page = prepare(&source, false);
        assert!(page.preparation.is_none(), "{declaration}");
        assert!(
            page.parsed
                .diagnostics
                .iter()
                .any(|d| d.span.is_some() && d.severity == Severity::Error)
        );
    }
}

#[test]
fn literal_examples_and_parameter_only_pages_cannot_start_execution() {
    let source = "---\nparams: {count: 1}\n---\n\nExample: ``{python} count`` and `{{python}} count`.\n\n```markdown\n`{python} count`\n```\n";
    let page = prepare(source, true).preparation.unwrap();
    assert!(page.cells.is_empty());
    assert!(!page.execution_eligible);

    let tagged = "```{python}\n#| tags: [parameters]\ncount = 1\n```\n";
    let duplicate = prepare(&format!("{tagged}\n{tagged}"), true);
    assert!(duplicate.preparation.is_none());
}

#[test]
fn julia_parameter_strings_are_literal_and_keep_their_types() {
    let source = r#"---
params:
  count: 21
  active: true
  caption: 'Price $(error("interpolation"))'
---

Result `{julia} count * 2`.
"#;
    let page = prepare(source, true).preparation.unwrap();
    let setup = &page.cells[0];
    assert!(!setup.options.execution.include.value);
    assert!(
        setup
            .cell
            .source
            .contains(r#""caption" => "Price \$(error(\"interpolation\"))""#)
    );
    assert!(setup.cell.source.contains(r#""active" => true"#));
    assert!(
        setup
            .cell
            .source
            .contains(r#"var"count" = params["count"]"#)
    );
    assert_eq!(page.cells[1].cell.source, "print((count * 2))");
}

#[test]
fn output_options_validate_each_tier_and_preserve_cell_source() {
    use diplodocus::execution::OutputLayout;
    let source = "---\nfig-width: 6\nfig-height: 3.5\n---\n\n```{python fig-width=5}\n#| fig-width: 4\n#| out-width: 80%\n#| layout: [[2, -1, 1], [1]]\n#| tbl-cap: 'A < B'\nprint(42)\n```\n";
    let prepared = prepare(source, true).preparation.unwrap();
    let cell = &prepared.cells[0];
    assert_eq!(cell.cell.source, "print(42)\n");
    let display = cell.options.presentation.as_ref().unwrap();
    assert_eq!((display.width, display.height), (Some(384), Some(336)));
    assert_eq!(display.out_width.as_deref(), Some("80%"));
    assert_eq!(display.table_caption.as_deref(), Some("A < B"));
    assert_eq!(
        display.layout,
        Some(OutputLayout::Weighted(vec![vec![2, -1, 1], vec![1]]))
    );
    for option in [
        "out-width: '40%; color:red'",
        "out-height: -2",
        "fig-height: .inf",
        "fig-width: 0",
        "fig-align: middle",
        "layout-nrow: 0",
        "layout-ncol: 2.5",
        "layout: []",
        "layout: [[-1, -2]]",
        "layout: [0, 1]",
        "layout-nrow: 2\n#| layout-ncol: 3",
        "tbl-cap: [one]",
        "tbl-subcap: false",
        "tbl-subcap: []",
        "tbl-subcap: [one, 2]",
        "tbl-subcap: one",
    ] {
        let source = format!("```{{python}}\n#| eval: false\n#| {option}\npass\n```\n");
        assert!(prepare(&source, false).preparation.is_none(), "{option}");
    }
    assert!(
        prepare("---\nfig-width: -1\n---\n\n# Test\n", false)
            .preparation
            .is_none()
    );
}

#[test]
fn freeze_is_a_page_policy_and_never_grants_execution() {
    use diplodocus::documents::FreezeMode;
    for (value, expected) in [
        ("true", FreezeMode::Manual),
        ("false", FreezeMode::Off),
        ("auto", FreezeMode::Auto),
        ("'auto'", FreezeMode::Auto),
    ] {
        let source = format!("---\nexecute:\n  freeze: {value}\n---\n\n```{{python}}\npass\n```\n");
        for execute in [false, true] {
            let page = prepare(&source, execute).preparation.unwrap();
            assert_eq!(page.freeze, expected);
            let wire = serde_json::to_value(&page).unwrap();
            assert_eq!(
                wire.get("freeze").cloned().unwrap_or(json!(false)),
                match expected {
                    FreezeMode::Off => json!(false),
                    FreezeMode::Manual => json!(true),
                    FreezeMode::Auto => json!("auto"),
                }
            );
            assert_eq!(
                serde_json::from_value::<diplodocus::documents::QmdPreparation>(wire).unwrap(),
                page
            );
            assert_eq!(page.execution_eligible, execute);
        }
    }
    for source in [
        "---\nexecute:\n  freeze: always\n---\n",
        "---\nexecute:\n  freeze: 'true'\n---\n",
        "```{python}\n#| freeze: auto\npass\n```\n",
        "```{python}\n#| freeze: true\npass\n```\n",
    ] {
        assert!(prepare(source, true).preparation.is_none());
    }
}

#[test]
fn condition_controls_validate_types_and_retain_precedence() {
    let source = "---\nexecute: {warning: false, message: false}\n---\n\n```{r warning=true}\n#| message: true\n1\n```\n";
    let prepared = prepare(source, false).preparation.unwrap();
    assert!(!prepared.defaults.warning.value && !prepared.defaults.message.value);
    let options = &prepared.cells[0].options.execution;
    assert!(options.warning.value && options.message.value);
    assert!(matches!(
        options.message.origin,
        OptionOrigin::Hashpipe { .. }
    ));
    assert!(prepare(source, true).preparation.is_none());
    for name in ["warning", "message"] {
        let invalid = format!("```{{r}}\n#| {name}: 'false'\n1\n```\n");
        assert_eq!(
            prepare(&invalid, false).parsed.diagnostics[0].code,
            DiagnosticCode::InvalidCellOption
        );
    }
}

#[test]
fn executable_listing_options_validate_labels_and_share_the_page_anchor_namespace() {
    for execute in [false, true] {
        let source = "```{python lst-label=lst-early}\n#| label: fig-data\n#| lst-label: lst-data\n#| lst-cap: Show the data\npass\n```\n";
        let result = prepare(source, execute);
        assert!(
            result.parsed.diagnostics.is_empty(),
            "{:?}",
            result.parsed.diagnostics
        );
        let prepared = result.preparation.unwrap();
        assert_eq!(
            prepared.authored_anchors,
            ["fig-data".into(), "lst-data".into()].into()
        );
        for options in [
            "lst-label: fig-data",
            "lst-label: lst-",
            "lst-label: lst-two words",
            "lst-label: [lst-x]",
            "lst-cap: false",
            "lst-cap: ''",
            "lst-label: lst-x\n#| label: lst-x",
            "lst-label: lst-x\n#| lst-label: lst-other",
        ] {
            let source = format!("```{{python}}\n#| {options}\npass\n```\n");
            assert!(prepare(&source, execute).preparation.is_none(), "{options}");
        }
        let conflict = prepare(&format!("## Setup {{#lst-data}}\n\n{source}"), execute);
        assert!(conflict.preparation.is_none());
        assert_eq!(conflict.parsed.diagnostics[0].related_spans.len(), 1);
    }
}

#[test]
fn automatic_subcaptions_preserve_precedence_and_do_not_set_a_count() {
    for (inline, hashpipe, automatic, expected) in [
        ("", "true", true, vec![]),
        (
            "fig-subcap=true",
            "[first, second]",
            false,
            vec!["first", "second"],
        ),
        ("", "[]", false, vec![]),
    ] {
        let source = format!(
            "```{{python {inline}}}\n#| label: fig-example\n#| fig-subcap: {hashpipe}\npass\n```\n"
        );
        let prepared = prepare(&source, true).preparation.unwrap();
        let options = &prepared.cells[0].options;
        assert_eq!(
            options
                .presentation
                .as_ref()
                .is_some_and(|p| p.auto_subcaptions),
            automatic
        );
        assert_eq!(options.fig_subcap.value, expected);
        assert!(matches!(
            options.fig_subcap.origin,
            OptionOrigin::Hashpipe { .. }
        ));
    }
    let invalid = "```{python}\n#| fig-subcap: 'true'\npass\n```\n";
    assert!(prepare(invalid, true).preparation.is_none());
}

#[test]
fn theorem_names_do_not_create_sections_or_hide_duplicate_ids() {
    let source = "::: {#lem-bound}\n\n## Upper bound\n\nFirst statement.\n:::\n";
    let result = prepare(source, false);
    assert_eq!(
        result.preparation.unwrap().authored_anchors,
        ["lem-bound".into()].into()
    );
    let duplicate = prepare(
        &format!("{source}\n## Another bound {{#lem-bound}}\n"),
        false,
    );
    assert!(duplicate.preparation.is_none());
    let diagnostic = &duplicate.parsed.diagnostics[0];
    assert_eq!(diagnostic.code, DiagnosticCode::UnresolvedDocumentReference);
    assert_eq!(diagnostic.related_spans.len(), 1);
}

#[test]
fn caption_locations_validate_types_and_respect_precedence() {
    use diplodocus::ir::CaptionLocation::{Bottom, Margin, Top};
    let source = r#"---
fig-cap-location: top
cap-location: margin
---

```{python}
pass
```

```{python fig-cap-location=bottom}
#| cap-location: top
#| tbl-cap-location: bottom
pass
```
"#;
    let page = prepare(source, true).preparation.unwrap();
    let settings = page.cells[0].options.presentation.as_ref().unwrap();
    assert_eq!(settings.figure_location, Some(Top));
    assert_eq!(settings.table_location, Some(Margin));
    let settings = page.cells[1].options.presentation.as_ref().unwrap();
    assert_eq!(settings.figure_location, Some(Top));
    assert_eq!(settings.table_location, Some(Bottom));
    for option in [
        "cap-location: left",
        "fig-cap-location: true",
        "tbl-cap-location: [bottom]",
    ] {
        let doc = prepare(&format!("---\n{option}\n---\n\nText.\n"), false);
        assert!(
            doc.parsed
                .diagnostics
                .iter()
                .any(|d| d.code == DiagnosticCode::InvalidQmdMetadata),
            "{option}"
        );
        let cell = prepare(&format!("```{{python}}\n#| {option}\npass\n```\n"), true);
        assert!(cell.preparation.is_none(), "{option}");
    }
}

#[test]
fn crossref_reports_bad_schemes_keys_and_types_at_the_declaration() {
    for option in [
        "labels: decimal",
        "fig-labels: alpha xyz",
        "tbl-title: true",
        "eq-prefix: [Equation]",
        "ref-hyperlink: no",
        "wrong-prefix: Plot",
        "subref-labels: 42",
    ] {
        let source = format!("---\ncrossref:\n  {option}\n---\n\n# Page\n");
        let doc = prepare(&source, false);
        assert!(
            doc.parsed
                .diagnostics
                .iter()
                .any(|d| d.code == DiagnosticCode::InvalidQmdMetadata
                    && d.span.is_some()
                    && d.message.contains(option.split_once(':').unwrap().0)),
            "{option}"
        );
    }
}
