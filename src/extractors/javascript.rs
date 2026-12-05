//! Static extraction from explicitly selected ECMAScript module entry points.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use tree_sitter::Parser;

use crate::diagnostics::{Diagnostic, DiagnosticCode, DiagnosticSource, Severity};
use crate::extractors::adapter::{AdapterEvidence, AdapterOutput};
use crate::ir::*;
use crate::paths::{
    ResolvedPackagePaths, ResolvedRepositoryPaths, ResolvedTargetPath, resolve_input_file,
};
use crate::provenance::{BuiltinExtractor, ExtractionObservation, fingerprint_bytes};

mod documentation;
mod module;

use module::{Export, Exposure, Module};

pub(crate) fn is_source(path: &Path) -> bool {
    Dialect::of(path).is_some()
}

pub(crate) fn extract(
    repository: &ResolvedRepositoryPaths,
    package: &ResolvedPackagePaths,
    target: &ResolvedTargetPath,
) -> AdapterOutput {
    let mut context = Context {
        repository,
        package,
        diagnostics: Vec::new(),
        modules: BTreeMap::new(),
        observation: ExtractionObservation {
            target: TargetReference {
                package: package.id.clone(),
                target: target.id.clone(),
            },
            extractor: BuiltinExtractor::JavaScript,
            capabilities: ["esm-exports", "declared-signatures", "jsdoc"]
                .into_iter()
                .map(str::to_owned)
                .collect(),
            parsers: BTreeMap::new(),
            inputs: BTreeMap::new(),
        },
    };
    let metadata = context.metadata();
    let mut names = BTreeMap::new();
    context.export_names(&target.path, true, &mut BTreeSet::new(), &mut names);
    let mut items = BTreeMap::new();
    let mut document_sources = Vec::new();
    let mut public_names = BTreeMap::new();
    for (name, source) in names {
        let mut bindings = BTreeMap::new();
        context.resolve(
            &target.path,
            &name,
            Exposure::default(),
            &mut BTreeSet::new(),
            &mut bindings,
        );
        if bindings.len() == 1 {
            let ((path, local), exposure) = bindings.into_iter().next().expect("one binding");
            let binding = &context.modules[&path].bindings[&local];
            if binding.is_visible() && !exposure.internal {
                let qualified_name = format!("{}.{name}", target.id);
                let id = format!("javascript:{}:{name}", target.id);
                public_names.insert(name.clone(), id.clone());
                public_names.insert(qualified_name.clone(), id.clone());
                items.insert(
                    id.clone(),
                    binding.item(&name, qualified_name, exposure.type_only),
                );
                document_sources.push((id, path, local));
            }
        } else {
            context.warning(
                &source,
                if bindings.is_empty() {
                    format!("Could not resolve export `{name}` to a supported declaration.")
                } else {
                    format!("Export `{name}` is ambiguous across star re-exports.")
                },
            );
        }
    }
    for (id, path, local) in document_sources {
        let (document, diagnostics) = context.modules[&path].bindings[&local]
            .documentation
            .parse(&package.id, &public_names);
        items.get_mut(&id).expect("documented export").documentation = document;
        for diagnostic in diagnostics {
            context.diagnostic(diagnostic, None);
        }
    }
    AdapterOutput {
        version: metadata.as_ref().and_then(|value| value.version.clone()),
        metadata: metadata.map(PackageMetadata::JavaScript),
        items,
        diagnostics: context.diagnostics,
        evidence: AdapterEvidence::new(context.observation.into_provenance(None, None)),
    }
}

struct Context<'a> {
    repository: &'a ResolvedRepositoryPaths,
    package: &'a ResolvedPackagePaths,
    observation: ExtractionObservation,
    diagnostics: Vec<Diagnostic>,
    modules: BTreeMap<PathBuf, Module>,
}

impl Context<'_> {
    fn diagnostic(&mut self, mut diagnostic: Diagnostic, location: Option<&SourceLocation>) {
        if let Some(location) = location {
            diagnostic.source = Some(DiagnosticSource::Repository {
                repository: location.repository.clone(),
                path: location.path.clone(),
            });
            diagnostic.span = location.span;
        }
        let target = &self.observation.target;
        diagnostic.related_entity = Some(crate::diagnostics::DiagnosticEntity::Target {
            package: target.package.clone(),
            id: target.target.clone(),
        });
        self.diagnostics.push(diagnostic);
    }

    fn warning(&mut self, location: &SourceLocation, message: String) {
        self.diagnostic(
            Diagnostic::new(DiagnosticCode::JavaScriptExport, Severity::Warning, message),
            Some(location),
        );
    }

    fn input_error(&mut self, location: Option<&SourceLocation>, message: String) {
        self.diagnostic(
            Diagnostic::new(DiagnosticCode::JavaScriptInput, Severity::Error, message),
            location,
        );
    }

    fn parser(&mut self, name: &str, version: &str, role: &str) {
        self.observation.parsers.insert(
            name.into(),
            ParserProvenance {
                version: version.into(),
                role: role.into(),
                settings: BTreeMap::new(),
            },
        );
    }

    fn read(
        &mut self,
        path: &Path,
        kind: &str,
        parsers: &[&str],
    ) -> Option<(SourceLocation, String)> {
        let result = path
            .strip_prefix(&self.package.path)
            .ok()
            .and_then(|declared| {
                resolve_input_file(
                    &self.repository.path,
                    "javascript.input",
                    declared,
                    &self.package.path,
                )
                .ok()
            })
            .filter(|resolved| {
                resolved == path && !crate::generated_storage::is_generated_file(resolved)
            });
        let Some(resolved) = result else {
            self.input_error(
                None,
                "The JavaScript input must be a regular file inside the package.".into(),
            );
            return None;
        };
        let Ok(location) = self.repository.source_location(&resolved, None) else {
            self.input_error(
                None,
                "Could not attribute the JavaScript input to a portable repository path.".into(),
            );
            return None;
        };
        let bytes = match fs::read(&resolved) {
            Ok(bytes) => bytes,
            Err(error) => {
                self.input_error(
                    Some(&location),
                    format!("Could not read input: {}.", error.kind()),
                );
                return None;
            }
        };
        self.observation
            .inputs
            .entry(location.repository.clone())
            .or_default()
            .insert(
                location.path.clone(),
                ExtractionInput {
                    kind: kind.into(),
                    fingerprint: fingerprint_bytes(&bytes),
                    parsers: parsers.iter().map(|name| (*name).into()).collect(),
                },
            );
        match String::from_utf8(bytes) {
            Ok(text) => Some((location, text)),
            Err(_) => {
                self.input_error(Some(&location), "Expected UTF-8 input.".into());
                None
            }
        }
    }

    fn metadata(&mut self) -> Option<JavaScriptMetadata> {
        #[derive(Deserialize)]
        struct Manifest {
            name: String,
            version: Option<String>,
            description: Option<String>,
            license: Option<String>,
            homepage: Option<String>,
        }
        self.parser(
            "serde_json",
            env!("DIPLODOCUS_SERDE_JSON_VERSION"),
            "package-metadata",
        );
        let (source, text) = self.read(
            &self.package.metadata_path,
            "package-metadata",
            &["serde_json"],
        )?;
        match serde_json::from_str::<Manifest>(&text) {
            Ok(manifest) if !manifest.name.trim().is_empty() => Some(JavaScriptMetadata {
                name: manifest.name,
                version: manifest.version,
                description: manifest.description,
                license: manifest.license,
                homepage: manifest.homepage,
                source,
            }),
            Ok(_) => {
                self.input_error(
                    Some(&source),
                    "The package manifest needs a nonempty name.".into(),
                );
                None
            }
            Err(error) => {
                self.input_error(Some(&source), format!("Invalid package manifest: {error}."));
                None
            }
        }
    }

    fn load(&mut self, path: &Path) {
        if !self.modules.contains_key(path) {
            let module = self.parse(path).unwrap_or_default();
            self.modules.insert(path.to_owned(), module);
        }
    }

    fn parse(&mut self, path: &Path) -> Option<Module> {
        let Some(dialect) = Dialect::of(path) else {
            self.input_error(
                None,
                "Select a .js, .mjs, .jsx, .ts, .mts, .cts, or .tsx entry file.".into(),
            );
            return None;
        };
        self.parser(
            "tree-sitter",
            env!("DIPLODOCUS_TREE_SITTER_VERSION"),
            "source-parser",
        );
        self.parser(dialect.grammar(), dialect.version(), "source-grammar");
        self.parser(
            "panache-parser",
            env!("DIPLODOCUS_PANACHE_VERSION"),
            "jsdoc-markdown",
        );
        let (source, text) = self.read(
            path,
            "javascript-source",
            &["tree-sitter", dialect.grammar(), "panache-parser"],
        )?;
        let mut parser = Parser::new();
        parser
            .set_language(&dialect.language())
            .expect("compatible bundled grammar");
        let tree = parser
            .parse(&text, None)
            .expect("parsing without cancellation");
        let root = tree.root_node();
        if let Some(first) = syntax_error(root, &text, !matches!(dialect, Dialect::JavaScript)) {
            self.input_error(
                Some(&location(&source, first)),
                format!("Invalid {} syntax.", dialect.name()),
            );
            return None;
        }
        let (module, diagnostics) = Module::parse(root, &text, source, dialect);
        for diagnostic in diagnostics {
            self.diagnostic(diagnostic, None);
        }
        Some(module)
    }

    fn export_names(
        &mut self,
        path: &Path,
        include_default: bool,
        seen: &mut BTreeSet<PathBuf>,
        names: &mut BTreeMap<String, SourceLocation>,
    ) {
        if !seen.insert(path.to_owned()) {
            return;
        }
        self.load(path);
        let module = &self.modules[path];
        for (name, (_, _, source)) in &module.exports {
            if name != "default" || include_default {
                names.entry(name.clone()).or_insert_with(|| source.clone());
            }
        }
        for (specifier, _, source) in module.stars.clone() {
            if let Some(next) = self.resolve_path(path, &specifier) {
                self.export_names(&next, false, seen, names);
            } else {
                self.warning(
                    &source,
                    format!("Could not resolve star re-export from `{specifier}`."),
                );
            }
        }
    }

    fn resolve(
        &mut self,
        path: &Path,
        name: &str,
        exposure: Exposure,
        seen: &mut BTreeSet<(PathBuf, String, Exposure)>,
        bindings: &mut BTreeMap<(PathBuf, String), Exposure>,
    ) {
        // Visit each combination of module, name and restrictions once.
        if !seen.insert((path.to_owned(), name.to_owned(), exposure)) {
            return;
        }
        self.load(path);
        let module = &self.modules[path];
        let mut forwards = Vec::new();
        match module.exports.get(name) {
            Some((Export::Local(local), edge, _)) => {
                let exposure = exposure.through(*edge);
                if module.bindings.contains_key(local) {
                    bindings
                        .entry((path.to_owned(), local.clone()))
                        .and_modify(|previous| *previous = previous.union(exposure))
                        .or_insert(exposure);
                } else if let Some((specifier, remote, import)) = module.imports.get(local) {
                    forwards.push((specifier.clone(), remote.clone(), exposure.through(*import)));
                }
            }
            Some((Export::Remote { specifier, name }, edge, _)) => {
                forwards.push((specifier.clone(), name.clone(), exposure.through(*edge)));
            }
            None if name != "default" => {
                forwards.extend(module.stars.iter().map(|(specifier, edge, _)| {
                    (specifier.clone(), name.to_owned(), exposure.through(*edge))
                }));
            }
            None => {}
        }
        for (specifier, name, exposure) in forwards {
            if let Some(next) = self.resolve_path(path, &specifier) {
                self.resolve(&next, &name, exposure, seen, bindings);
            }
        }
    }

    fn resolve_path(&self, from: &Path, specifier: &str) -> Option<PathBuf> {
        if !(specifier.starts_with("./") || specifier.starts_with("../"))
            || specifier.contains('\\')
        {
            return None;
        }
        let path = from.parent()?.join(specifier);
        let declared = path.strip_prefix(&self.package.path).ok()?;
        let mut candidates = Vec::new();
        match declared
            .extension()
            .and_then(|extension| extension.to_str())
        {
            Some("js") if Dialect::of(from)?.name() == "typescript" => {
                candidates.extend(
                    ["ts", "tsx", "d.ts"].map(|extension| declared.with_extension(extension)),
                );
            }
            Some("jsx") if Dialect::of(from)?.name() == "typescript" => {
                candidates.extend(
                    ["tsx", "ts", "d.ts"].map(|extension| declared.with_extension(extension)),
                );
            }
            Some("mjs") if Dialect::of(from)?.name() == "typescript" => {
                candidates
                    .extend(["mts", "d.mts"].map(|extension| declared.with_extension(extension)));
            }
            Some("cjs") if Dialect::of(from)?.name() == "typescript" => {
                candidates
                    .extend(["cts", "d.cts"].map(|extension| declared.with_extension(extension)));
            }
            None => {
                let extensions = if Dialect::of(from)?.name() == "typescript" {
                    &["ts", "tsx", "d.ts", "js", "jsx", "mjs"][..]
                } else {
                    &["js", "jsx", "mjs"][..]
                };
                candidates.extend(
                    extensions
                        .iter()
                        .map(|extension| declared.with_extension(extension)),
                );
                candidates.extend(
                    extensions
                        .iter()
                        .map(|extension| declared.join(format!("index.{extension}"))),
                );
            }
            _ => {}
        }
        candidates.push(declared.into());
        candidates
            .into_iter()
            .filter(|path| is_source(path))
            .find_map(|candidate| {
                resolve_input_file(
                    &self.repository.path,
                    "javascript.reexport",
                    &candidate,
                    &self.package.path,
                )
                .ok()
                .filter(|path| is_source(path))
            })
    }
}

#[derive(Clone, Copy)]
enum Dialect {
    JavaScript,
    TypeScript,
    Tsx,
}

impl Dialect {
    fn of(path: &Path) -> Option<Self> {
        match path.extension()?.to_str()? {
            "js" | "jsx" | "mjs" => Some(Self::JavaScript),
            "ts" | "mts" | "cts" => Some(Self::TypeScript),
            "tsx" => Some(Self::Tsx),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::JavaScript => "javascript",
            Self::TypeScript | Self::Tsx => "typescript",
        }
    }

    fn grammar(self) -> &'static str {
        match self {
            Self::JavaScript => "tree-sitter-javascript",
            Self::TypeScript | Self::Tsx => "tree-sitter-typescript",
        }
    }

    fn version(self) -> &'static str {
        match self {
            Self::JavaScript => env!("DIPLODOCUS_JAVASCRIPT_GRAMMAR_VERSION"),
            Self::TypeScript | Self::Tsx => env!("DIPLODOCUS_TYPESCRIPT_GRAMMAR_VERSION"),
        }
    }

    fn language(self) -> tree_sitter::Language {
        match self {
            Self::JavaScript => tree_sitter_javascript::LANGUAGE,
            Self::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT,
            Self::Tsx => tree_sitter_typescript::LANGUAGE_TSX,
        }
        .into()
    }
}

fn syntax_error<'tree>(
    node: tree_sitter::Node<'tree>,
    text: &str,
    typescript: bool,
) -> Option<tree_sitter::Node<'tree>> {
    if node.is_error() || node.is_missing() {
        return Some(node);
    }
    if !node.has_error() {
        return None;
    }
    let marker = typescript
        .then(|| module::type_star_marker(node, text))
        .flatten();
    let mut cursor = node.walk();
    node.children(&mut cursor)
        .filter(|child| Some(*child) != marker)
        .find_map(|child| syntax_error(child, text, typescript))
}

fn location(file: &SourceLocation, node: tree_sitter::Node<'_>) -> SourceLocation {
    SourceLocation {
        span: Some(SourceSpan {
            start: node.start_byte(),
            end: node.end_byte(),
        }),
        ..file.clone()
    }
}
