use std::fs;
use std::path::Path;
use std::process::Command;

use diplodocus::ir::{ItemKind, PackageMetadata, ProvenanceActivity};
use diplodocus::snapshots::Snapshot;
use diplodocus::validation::resolve_item;

fn run(root: &Path, operation: &str) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_diplodocus"))
        .current_dir(root)
        .arg(operation)
        .output()
        .unwrap()
}

#[test]
fn builds_javascript_and_typescript_references_from_esm_entry_points() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    for (name, text) in [
        (
            "diplodocus.yaml",
            "
project: {name: Example}
repositories:
  - {id: repo, path: .}
packages:
  - id: demo
    slug: javascript
    name: Example JS
    ecosystem: javascript
    repository: repo
    path: .
    metadata-path: package.json
    targets:
      - {id: main, extractor: javascript, path: main.ts, role: public-api}
      - {id: browser, extractor: javascript, path: browser.mjs, role: public-api}
",
        ),
        (
            "package.json",
            r#"{"name":"@example/demo","version":"1.0.0","license":"MIT"}"#,
        ),
        (
            "main.ts",
            r#"
export { compute as fit } from "./api.js";
export * from "./api.js";
export interface Options {
  /** Stop when the residual is below this value. */
  tolerance?: number;
}
"#,
        ),
        (
            "api.ts",
            r#"
export * from "./main.js";

/**
 * Compute a result using [`Options.tolerance`].
 * @example
 * ```ts
 * compute({tolerance: 1e-3});
 * ```
 */
export function compute(options: {tolerance?: number}): string {
  return String(options.tolerance);
}

/** @internal */
export const hidden = 1;

export default function internalDefault() {}
function privateHelper() {}
"#,
        ),
        (
            "browser.mjs",
            r#"
import { run } from "./runner.mjs";
export { run };
/** Return a greeting. */
export const greet = (name = "world") => `Hello ${name}`;
"#,
        ),
        (
            "runner.mjs",
            r#"
/** Run without an npm install. */
export function run() {}
"#,
        ),
    ] {
        fs::write(root.join(name), text).unwrap();
    }

    let output = run(root, "build");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let snapshot = Snapshot::load(root.join(".diplodocus/documentation.sqlite")).unwrap();
    let workspace = snapshot.workspace();
    let package = &workspace.packages["demo"];
    let Some(PackageMetadata::JavaScript(metadata)) = &package.metadata else {
        panic!("npm metadata");
    };
    assert_eq!(metadata.name, "@example/demo");
    assert_eq!(package.version.as_deref(), Some("1.0.0"));
    let item = |name| {
        let reference = resolve_item(workspace, Some("demo"), name).unwrap();
        &package.items[&reference.item]
    };
    let fit = item("main.fit");
    assert_eq!(fit.kind, ItemKind::Function);
    assert_eq!(
        fit.source_location.as_ref().unwrap().path.as_str(),
        "api.ts"
    );
    assert!(
        fit.documentation
            .as_ref()
            .unwrap()
            .raw_source
            .as_ref()
            .unwrap()
            .contains("compute({tolerance: 1e-3})")
    );
    assert!(
        item("main.Options")
            .documentation
            .as_ref()
            .unwrap()
            .raw_source
            .as_ref()
            .unwrap()
            .contains("Stop when the residual")
    );
    assert_eq!(item("browser.greet").kind, ItemKind::Function);
    assert_eq!(
        item("browser.run")
            .source_location
            .as_ref()
            .unwrap()
            .path
            .as_str(),
        "runner.mjs"
    );
    for name in ["main.hidden", "main.privateHelper", "main.default"] {
        assert!(resolve_item(workspace, Some("demo"), name).is_err());
    }
    assert!(workspace.provenance.iter().any(|record| {
        matches!(&record.activity, ProvenanceActivity::Extraction { target, inputs, .. }
            if target.target == "main" && inputs["repo"].keys().any(|path| path.as_str() == "api.ts"))
    }));

    fs::write(root.join("api.ts"), "export function compute( {").unwrap();
    let output = run(root, "check");
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("javascript-input"));
}

#[test]
fn preserves_typescript_exports_and_jsdoc_through_snapshot_and_rendering() {
    use diplodocus::ir::{ItemLanguageData, Signature, SignatureExpression};
    use diplodocus::validation::{DocumentIdentity, ReferenceTarget};

    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    fs::create_dir(root.join("bench")).unwrap();
    for (name, text) in [
        (
            "diplodocus.yaml",
            "
project: {name: Example}
repositories: [{id: repo, path: .}]
packages:
  - id: demo
    slug: javascript
    name: Example JS
    ecosystem: javascript
    repository: repo
    path: .
    metadata-path: package.json
    targets:
      - {id: main, extractor: javascript, path: index.ts, role: public-api}
      - {id: types, extractor: javascript, path: declarations.d.ts, role: public-api}
",
        ),
        ("package.json", r#"{"name":"example"}"#),
        (
            "index.ts",
            r#"
export type { Session, run as Run } from "./impl.js";
export { type Session as SessionType, run } from "./impl.js";
import type { Session as ImportedSession } from "./impl.js";
export { ImportedSession };
export { Component } from "./Component.jsx";
export { benchmark } from "./bench";
export * as tools from "./impl.js";
export const { ignored } = { ignored: 1 };

function impl() {}
/** @internal */
export { impl as internal };
export { impl as publicAlias };

/** @internal */
export function choose(value: boolean): boolean;
/** Choose a number. */
export function choose(value: number): number;
export function choose(value: boolean | number) { return value; }

export interface Options {
  /** First field. */
  first: number;
  /** Call this option object. */
  (event: string): void;
}
export interface Options {
  /** Second field. */
  second: number;
  /** Construct an option object. */
  new (reason: string): Options;
}

/**
 * See {@link Component} and {@link publicAlias | public alias}.
 * Leave `{@link literal}` as code.
 *
 * ## Usage
 *
 * Jump to [Usage](#usage).
 *
 * @example
 * @memoize
 * class Example {}
 * @returns A widget.
 */
export const Widget = class {
  /** Hidden member. @internal in prose is retained. */
  visible() {}

  /** @internal */
  @memoize
  secret() {}

  /** A documented decorated member. */
  @memoize
  decorated() {}

  value(input: number): number;
  value(input: string): string;
  /** Return the supplied value. */
  value(input: number | string) { return input; }
};
"#,
        ),
        (
            "declarations.d.ts",
            "export type /* erased */ * from \"./impl.js\";\nexport declare const runtime: boolean;",
        ),
        (
            "impl.ts",
            "export class Session {}\nexport function run(): void {}",
        ),
        (
            "Component.tsx",
            "export function Component() { return <div/>; }",
        ),
        ("bench/index.ts", "export function benchmark() {}"),
    ] {
        fs::write(root.join(name), text).unwrap();
    }

    let output = run(root, "build");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert!(stderr.contains("Unsupported ECMAScript export form"));
    assert!(stderr.contains("Unsupported destructured export"));
    let snapshot = Snapshot::load(root.join(".diplodocus/documentation.sqlite")).unwrap();
    let workspace = snapshot.workspace();
    let package = &workspace.packages["demo"];
    let reference = |name| resolve_item(workspace, Some("demo"), name).unwrap();
    let item = |name| &package.items[&reference(name).item];
    for name in [
        "main.Session",
        "main.Run",
        "main.SessionType",
        "main.ImportedSession",
        "types.Session",
        "types.run",
    ] {
        let item = item(name);
        assert_eq!(item.kind, ItemKind::Type, "{name}");
        assert!(
            matches!(&item.language_data, Some(ItemLanguageData::JavaScript(data)) if data.type_only),
            "{name}"
        );
    }
    assert_eq!(item("main.run").kind, ItemKind::Function);
    assert_eq!(item("types.runtime").kind, ItemKind::Constant);
    assert_eq!(
        item("main.Component")
            .source_location
            .as_ref()
            .unwrap()
            .path
            .as_str(),
        "Component.tsx"
    );
    assert_eq!(
        item("main.benchmark")
            .source_location
            .as_ref()
            .unwrap()
            .path
            .as_str(),
        "bench/index.ts"
    );
    assert!(resolve_item(workspace, Some("demo"), "main.internal").is_err());
    assert_eq!(item("main.publicAlias").kind, ItemKind::Function);

    let signature = |item: &diplodocus::ir::Item, index: usize| {
        let Signature::LanguageSpecific {
            syntax:
                SignatureExpression::LanguageSpecific {
                    source: Some(source),
                    ..
                },
            ..
        } = &item.signatures[index].signature
        else {
            panic!("expected source signature")
        };
        source.clone()
    };
    let choose = item("main.choose");
    assert_eq!(choose.signatures.len(), 1);
    assert!(signature(choose, 0).contains("value: number"));
    let options = item("main.Options");
    assert_eq!(options.signatures.len(), 2);
    assert!(signature(options, 0).contains("first: number"));
    assert!(signature(options, 1).contains("second: number"));
    let options_doc = options
        .documentation
        .as_ref()
        .unwrap()
        .raw_source
        .as_ref()
        .unwrap();
    for text in [
        "First field.",
        "Second field.",
        "Call this option object.",
        "Construct an option object.",
    ] {
        assert!(options_doc.contains(text), "{text}");
    }

    let widget = item("main.Widget");
    let spelling = signature(widget, 0);
    assert!(spelling.contains("const Widget = class"));
    assert!(spelling.contains("value(input: number): number"));
    assert!(spelling.contains("value(input: string): string"));
    assert!(!spelling.contains("input: number | string"));
    assert!(!spelling.contains("secret"));
    let widget_doc = widget
        .documentation
        .as_ref()
        .unwrap()
        .raw_source
        .as_ref()
        .unwrap();
    assert!(widget_doc.contains("A documented decorated member."));
    assert!(widget_doc.contains("Return the supplied value."));
    assert!(widget_doc.contains("```typescript\n@memoize\nclass Example {}"));
    assert!(widget_doc.contains("`{@link literal}`"));
    let document_id = DocumentIdentity::Item {
        item: reference("main.Widget"),
    };
    let document = snapshot
        .documents()
        .iter()
        .find(|doc| doc.document == document_id)
        .unwrap();
    assert!(document.anchors.contains("usage"));
    assert!(document.references.iter().any(|entry| {
        entry.target
            == ReferenceTarget::Anchor {
                fragment: "usage".into(),
            }
    }));
    for name in ["main.Component", "main.publicAlias"] {
        assert!(
            document.references.iter().any(|entry| {
                entry.target
                    == ReferenceTarget::Item {
                        item: reference(name),
                    }
            }),
            "{name}"
        );
    }
}
