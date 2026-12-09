use std::collections::{BTreeMap, BTreeSet};

use tree_sitter::Node;

use crate::diagnostics::{Diagnostic, DiagnosticCode, DiagnosticSource, Severity};
use crate::ir::*;

use super::{Dialect, documentation, location};

#[derive(Default)]
pub(super) struct Module {
    pub(super) bindings: BTreeMap<String, Binding>,
    pub(super) exports: BTreeMap<String, (Export, Exposure, SourceLocation)>,
    pub(super) imports: BTreeMap<String, (String, String, Exposure)>,
    pub(super) stars: Vec<(String, Exposure, SourceLocation)>,
}

#[derive(Clone)]
pub(super) enum Export {
    Local(String),
    Remote { specifier: String, name: String },
}

/// Restrictions contributed by one step along an export path.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Exposure {
    pub(super) type_only: bool,
    pub(super) internal: bool,
}

impl Exposure {
    pub(super) fn through(self, other: Self) -> Self {
        Self {
            type_only: self.type_only || other.type_only,
            internal: self.internal || other.internal,
        }
    }

    pub(super) fn union(self, other: Self) -> Self {
        // Only public paths contribute to the availability of documented names.
        match (self.internal, other.internal) {
            (true, false) => other,
            (false, true) => self,
            _ => Self {
                type_only: self.type_only && other.type_only,
                internal: self.internal,
            },
        }
    }
}

pub(super) struct Binding {
    kind: ItemKind,
    source: SourceLocation,
    signatures: Vec<SourcedSignature>,
    pub(super) documentation: documentation::Documentation,
    overloads: bool,
    declaration: String,
}

impl Binding {
    pub(super) fn is_visible(&self) -> bool {
        !self.signatures.is_empty()
    }

    pub(super) fn item(&self, name: &str, qualified_name: String, type_only: bool) -> Item {
        let type_only = type_only
            || matches!(
                self.declaration.as_str(),
                "interface_declaration" | "type_alias_declaration"
            );
        Item {
            name: name.into(),
            qualified_name,
            kind: if type_only { ItemKind::Type } else { self.kind },
            language_data: Some(ItemLanguageData::JavaScript(JavaScriptItemData {
                type_only,
            })),
            aliases: Vec::new(),
            signatures: self.signatures.clone(),
            documentation: None,
            source_location: Some(self.source.clone()),
            children: Vec::new(),
            provenance: Vec::new(),
        }
    }
}

struct Source<'a> {
    text: &'a str,
    file: SourceLocation,
    dialect: Dialect,
    diagnostics: Vec<Diagnostic>,
}

impl Module {
    pub(super) fn parse(
        root: Node<'_>,
        text: &str,
        file: SourceLocation,
        dialect: Dialect,
    ) -> (Self, Vec<Diagnostic>) {
        let mut module = Self::default();
        let mut source = Source {
            text,
            file,
            dialect,
            diagnostics: Vec::new(),
        };
        for node in named_children(root) {
            match node.kind() {
                "export_statement" => module.export(node, &mut source),
                "import_statement" => module.import(node, &source),
                _ => {
                    module.declare(node, node, false, &mut source);
                }
            }
        }
        (module, source.diagnostics)
    }

    fn import(&mut self, node: Node<'_>, source: &Source<'_>) {
        let Some(specifier) = source.specifier(node) else {
            return;
        };
        let Some(clause) = child(node, "import_clause") else {
            return;
        };
        let type_only = has_token(node, "type");
        for form in named_children(clause) {
            match form.kind() {
                "identifier" => {
                    self.imports.insert(
                        source.text(form).into(),
                        (
                            specifier.clone(),
                            "default".into(),
                            Exposure {
                                type_only,
                                internal: false,
                            },
                        ),
                    );
                }
                "named_imports" => {
                    for entry in named_children(form) {
                        if let Some((name, alias)) = source.names(entry) {
                            let exposure = Exposure {
                                type_only: type_only || has_token(entry, "type"),
                                internal: false,
                            };
                            self.imports
                                .insert(alias, (specifier.clone(), name, exposure));
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn export(&mut self, node: Node<'_>, source: &mut Source<'_>) {
        let export_location = location(&source.file, node);
        let specifier = source.specifier(node);
        if specifier.is_none() && node.child_by_field_name("source").is_some() {
            source.warn(node, "Unsupported path spelling in re-export.");
            return;
        }
        let default = has_token(node, "default");
        let exposure = Exposure {
            type_only: has_token(node, "type") || type_star_marker(node, source.text).is_some(),
            internal: source
                .jsdoc(node)
                .is_some_and(|(_, doc)| documentation::internal(&doc)),
        };
        if let Some(declaration) = node.child_by_field_name("declaration") {
            let names = self.declare(declaration, node, default, source);
            if names.is_empty() {
                source.warn(node, "Unsupported exported declaration.");
            }
            for name in names {
                let exported = if default {
                    "default".into()
                } else {
                    name.clone()
                };
                self.exports.insert(
                    exported,
                    (
                        Export::Local(name),
                        Exposure::default(),
                        export_location.clone(),
                    ),
                );
            }
        } else if let Some(clause) = child(node, "export_clause") {
            for entry in named_children(clause).filter(|node| node.kind() == "export_specifier") {
                if let Some((name, alias)) = source.names(entry) {
                    let export = match &specifier {
                        Some(specifier) => Export::Remote {
                            specifier: specifier.clone(),
                            name,
                        },
                        None => Export::Local(name),
                    };
                    let exposure = Exposure {
                        type_only: exposure.type_only || has_token(entry, "type"),
                        internal: exposure.internal
                            || source
                                .jsdoc(entry)
                                .is_some_and(|(_, doc)| documentation::internal(&doc)),
                    };
                    self.exports
                        .insert(alias, (export, exposure, location(&source.file, entry)));
                } else {
                    source.warn(entry, "Unsupported export specifier.");
                }
            }
        } else if let Some(specifier) =
            specifier.filter(|_| has_token(node, "*") && child(node, "namespace_export").is_none())
        {
            self.stars.push((specifier, exposure, export_location));
        } else if default && let Some(value) = node.child_by_field_name("value") {
            let local = if value.kind() == "identifier" {
                source.text(value).into()
            } else {
                let name = "default";
                let kind = expression_kind(value);
                self.add(name, kind, value, node, source);
                name.into()
            };
            self.exports.insert(
                "default".into(),
                (Export::Local(local), exposure, export_location),
            );
        } else {
            source.warn(node, "Unsupported ECMAScript export form.");
        }
    }

    fn declare(
        &mut self,
        node: Node<'_>,
        statement: Node<'_>,
        default: bool,
        source: &mut Source<'_>,
    ) -> Vec<String> {
        if node.kind() == "ambient_declaration" {
            return named_children(node)
                .find(|child| declaration_kind(child.kind()).is_some() || is_variable(child.kind()))
                .map(|child| self.declare(child, statement, default, source))
                .unwrap_or_default();
        }
        if is_variable(node.kind()) {
            return named_children(node)
                .filter(|node| node.kind() == "variable_declarator")
                .filter_map(|value| {
                    let binding = value.child_by_field_name("name")?;
                    if binding.kind() != "identifier" {
                        if statement.kind() == "export_statement" {
                            source.warn(binding, "Unsupported destructured export.");
                        }
                        return None;
                    }
                    let name = source.text(binding);
                    let kind = value
                        .child_by_field_name("value")
                        .map_or(ItemKind::Constant, expression_kind);
                    self.add(name, kind, value, statement, source);
                    Some(name.into())
                })
                .collect();
        }
        let Some(kind) = declaration_kind(node.kind()) else {
            return Vec::new();
        };
        let name = node
            .child_by_field_name("name")
            .map(|name| source.text(name))
            .or(default.then_some("default"));
        if let Some(name) = name {
            self.add(name, kind, node, statement, source);
        }
        name.into_iter().map(str::to_owned).collect()
    }

    fn add(
        &mut self,
        name: &str,
        kind: ItemKind,
        node: Node<'_>,
        statement: Node<'_>,
        source: &mut Source<'_>,
    ) {
        let definition = location(&source.file, node);
        let (signature, end) = source.signature(node);
        let mut signature_location = definition.clone();
        signature_location
            .span
            .as_mut()
            .expect("definition range")
            .end = end;
        let signature = SourcedSignature {
            signature: Signature::LanguageSpecific {
                language: source.dialect.name().into(),
                syntax: SignatureExpression::LanguageSpecific {
                    language: source.dialect.name().into(),
                    name: node.kind().into(),
                    children: Vec::new(),
                    source: Some(signature),
                },
            },
            sources: vec![SourceEvidence {
                source: signature_location,
                role: SourceRole::Signature,
                parsers: BTreeSet::from(["tree-sitter".into(), source.dialect.grammar().into()]),
            }],
        };
        let doc = source.jsdoc(statement);
        let internal = doc
            .as_ref()
            .is_some_and(|(_, doc)| documentation::internal(doc));
        let documentation = if internal {
            documentation::Documentation::default()
        } else {
            source.documentation(node, doc)
        };
        let overload = node.kind() == "function_signature";
        let interface = node.kind() == "interface_declaration";
        let public_signature = (!internal).then_some(signature);
        if let Some(previous) = self.bindings.get_mut(name)
            && previous.kind == kind
            && kind == ItemKind::Function
            && (previous.overloads || overload)
        {
            if overload {
                if !previous.overloads {
                    previous.signatures.clear();
                    previous.overloads = true;
                }
                if previous.signatures.is_empty() && public_signature.is_some() {
                    previous.source = definition;
                }
                previous.signatures.extend(public_signature);
            } else if !internal && !previous.signatures.is_empty() {
                previous.source = definition;
            }
            if previous.documentation.is_empty() {
                previous.documentation = documentation;
            }
        } else if let Some(previous) = self.bindings.get_mut(name)
            && previous.declaration == "interface_declaration"
            && interface
        {
            if previous.signatures.is_empty() && public_signature.is_some() {
                previous.source = definition;
            }
            previous.signatures.extend(public_signature);
            previous.documentation.append(documentation);
        } else {
            self.bindings.insert(
                name.into(),
                Binding {
                    kind,
                    source: definition,
                    signatures: public_signature.into_iter().collect(),
                    documentation,
                    overloads: overload,
                    declaration: node.kind().into(),
                },
            );
        }
    }
}

impl<'a> Source<'a> {
    fn text(&self, node: Node<'_>) -> &'a str {
        &self.text[node.byte_range()]
    }

    fn specifier(&self, node: Node<'_>) -> Option<String> {
        let string = node.child_by_field_name("source")?;
        self.string(string).map(str::to_owned)
    }

    fn string(&self, node: Node<'_>) -> Option<&'a str> {
        if node.kind() != "string" {
            return None;
        }
        let raw = self.text(node);
        let content = raw.get(1..raw.len().saturating_sub(1))?;
        (!content.contains('\\')).then_some(content)
    }

    fn names(&self, node: Node<'_>) -> Option<(String, String)> {
        let read = |node: Node<'_>| {
            if node.kind() == "string" {
                self.string(node)
            } else {
                Some(self.text(node))
            }
        };
        let name = read(node.child_by_field_name("name")?)?;
        let alias = match node.child_by_field_name("alias") {
            Some(alias) => read(alias)?,
            None => name,
        };
        Some((name.into(), alias.into()))
    }

    fn warn(&mut self, node: Node<'_>, message: &str) {
        let mut diagnostic =
            Diagnostic::new(DiagnosticCode::JavaScriptExport, Severity::Warning, message)
                .with_source(DiagnosticSource::Repository {
                    repository: self.file.repository.clone(),
                    path: self.file.path.clone(),
                });
        diagnostic.span = location(&self.file, node).span;
        self.diagnostics.push(diagnostic);
    }

    fn signature(&self, node: Node<'_>) -> (String, usize) {
        if node.kind() == "variable_declarator" {
            let keyword = node
                .parent()
                .and_then(|parent| parent.child(0))
                .map_or("const", |keyword| self.text(keyword));
            if let Some(value) = node.child_by_field_name("value")
                && expression_kind(value) == ItemKind::Function
            {
                let end = function_end(value);
                let header = self.text[node.start_byte()..end].trim_end();
                let suffix = if value.kind() == "arrow_function" {
                    " …"
                } else {
                    ""
                };
                return (format!("{keyword} {header}{suffix}"), end);
            }
            if let Some(class) = node
                .child_by_field_name("value")
                .filter(|value| value.kind() == "class")
            {
                let (signature, end) = self.signature(class);
                let prefix = &self.text[node.start_byte()..class.start_byte()];
                return (format!("{keyword} {prefix}{signature}"), end);
            }
            let end = node
                .child_by_field_name("type")
                .or_else(|| node.child_by_field_name("name"))
                .map_or(node.end_byte(), |field| field.end_byte());
            return (
                format!("{keyword} {}", &self.text[node.start_byte()..end]),
                end,
            );
        }
        if matches!(
            node.kind(),
            "class"
                | "class_declaration"
                | "abstract_class_declaration"
                | "interface_declaration"
                | "enum_declaration"
        ) && let Some(body) = node.child_by_field_name("body")
        {
            let header = self.text[node.start_byte()..body.start_byte()].trim_end();
            let members = self
                .members(body)
                .filter(|member| !member.overload_implementation)
                .map(|member| self.member_signature(member.node))
                .collect::<Vec<_>>();
            let signature = if members.is_empty() {
                format!("{header} {{}}")
            } else {
                format!("{header} {{\n  {}\n}}", members.join("\n  "))
            };
            return (signature, node.end_byte());
        }
        let end = if declaration_kind(node.kind()) == Some(ItemKind::Function)
            || expression_kind(node) == ItemKind::Function
        {
            function_end(node)
        } else {
            node.end_byte()
        };
        let header = self.text[node.start_byte()..end].trim_end();
        let signature = if node.kind() == "arrow_function" {
            format!("{header} …")
        } else {
            header.into()
        };
        (signature, end)
    }

    fn members<'tree>(&self, body: Node<'tree>) -> impl Iterator<Item = Member<'tree>> {
        let mut overloads = BTreeMap::new();
        for signature in named_children(body).filter(|node| node.kind() == "method_signature") {
            if let Some(key) = self.method_key(signature) {
                let public = self.is_public_member(signature);
                overloads
                    .entry(key)
                    .and_modify(|previous| *previous |= public)
                    .or_insert(public);
            }
        }
        named_children(body).filter_map(move |node| {
            if !self.is_public_member(node) {
                return None;
            }
            let overload = (node.kind() == "method_definition")
                .then(|| self.method_key(node))
                .flatten()
                .and_then(|key| overloads.get(&key));
            // An implementation can supply prose for its public overloads.
            if overload == Some(&false) {
                return None;
            }
            Some(Member {
                node,
                overload_implementation: overload.is_some(),
            })
        })
    }

    fn is_public_member(&self, node: Node<'_>) -> bool {
        if matches!(node.kind(), "comment" | "class_static_block" | "decorator") {
            return false;
        }
        let private = member_name(node).unwrap_or(node).kind() == "private_property_identifier";
        let restricted = child(node, "accessibility_modifier")
            .is_some_and(|modifier| matches!(self.text(modifier), "private" | "protected"));
        !private
            && !restricted
            && !self
                .jsdoc(node)
                .is_some_and(|(_, doc)| documentation::internal(&doc))
    }

    fn method_key(&self, node: Node<'_>) -> Option<(&'a str, bool)> {
        let name = member_name(node)?;
        let name = self.string(name).unwrap_or_else(|| self.text(name));
        Some((name, has_token(node, "static")))
    }

    fn member_signature(&self, member: Node<'_>) -> String {
        let end = if member.kind() == "method_definition" {
            function_end(member)
        } else if let Some(value) = member.child_by_field_name("value")
            && matches!(
                member.kind(),
                "field_definition" | "public_field_definition"
            )
        {
            self.text[member.start_byte()..value.start_byte()]
                .trim_end()
                .trim_end_matches('=')
                .trim_end()
                .len()
                + member.start_byte()
        } else {
            member.end_byte()
        };
        let spelling = self.text[member.start_byte()..end].trim_end();
        if member
            .parent()
            .is_some_and(|parent| parent.kind() == "enum_body")
        {
            format!("{spelling},")
        } else {
            format!("{};", spelling.trim_end_matches(';'))
        }
    }

    fn jsdoc<'tree>(&self, mut node: Node<'tree>) -> Option<(Node<'tree>, String)> {
        while let Some(previous) = node.prev_named_sibling() {
            let gap = &self.text[previous.end_byte()..node.start_byte()];
            if !gap
                .chars()
                .all(|c| c.is_whitespace() || c == ';' || c == ',')
            {
                return None;
            }
            match previous.kind() {
                "decorator" => node = previous,
                "comment" => {
                    return documentation::decode(self.text(previous)).map(|doc| (previous, doc));
                }
                _ => return None,
            }
        }
        None
    }

    fn documentation(
        &self,
        node: Node<'_>,
        doc: Option<(Node<'_>, String)>,
    ) -> documentation::Documentation {
        let mut documentation = documentation::Documentation::default();
        if let Some((comment, doc)) = doc {
            documentation.push(
                &documentation::markdown(&doc, self.dialect.name()),
                location(&self.file, comment),
            );
        }
        let container = if node.kind() == "variable_declarator" {
            node.child_by_field_name("value")
                .filter(|value| value.kind() == "class")
                .unwrap_or(node)
        } else {
            node
        };
        if let Some(body) = container.child_by_field_name("body")
            && matches!(body.kind(), "class_body" | "interface_body" | "enum_body")
        {
            for Member { node: member, .. } in self.members(body) {
                if let Some((comment, doc)) = self.jsdoc(member) {
                    let name = member_name(member).map_or_else(
                        || {
                            self.member_signature(member)
                                .split_whitespace()
                                .collect::<Vec<_>>()
                                .join(" ")
                        },
                        |name| self.text(name).to_owned(),
                    );
                    let markdown = documentation::markdown(&doc, self.dialect.name());
                    if !markdown.is_empty() {
                        let heading = documentation::inline_code(&name);
                        documentation.push(
                            &format!("### {heading}\n\n{markdown}"),
                            location(&self.file, comment),
                        );
                    }
                }
            }
        }
        documentation
    }
}

struct Member<'tree> {
    node: Node<'tree>,
    overload_implementation: bool,
}

fn member_name(node: Node<'_>) -> Option<Node<'_>> {
    node.child_by_field_name("name")
        .or_else(|| node.child_by_field_name("property"))
        .or_else(|| (node.kind() == "property_identifier").then_some(node))
}

/// The TypeScript grammar recognizes the star export but wraps its `type`
/// marker in ERROR. Accept only this token, leaving other errors visible.
pub(super) fn type_star_marker<'tree>(node: Node<'tree>, text: &str) -> Option<Node<'tree>> {
    if node.kind() != "export_statement" || node.child_by_field_name("source").is_none() {
        return None;
    }
    let marker = child(node, "ERROR")?;
    if &text[marker.byte_range()] != "type" {
        return None;
    }
    let mut next = marker.next_sibling()?;
    while next.kind() == "comment" {
        next = next.next_sibling()?;
    }
    matches!(next.kind(), "*" | "namespace_export").then_some(marker)
}

fn function_end(node: Node<'_>) -> usize {
    node.child_by_field_name("body")
        .map_or(node.end_byte(), |body| body.start_byte())
}

fn is_variable(kind: &str) -> bool {
    matches!(kind, "lexical_declaration" | "variable_declaration")
}

fn declaration_kind(kind: &str) -> Option<ItemKind> {
    match kind {
        "function_declaration" | "generator_function_declaration" | "function_signature" => {
            Some(ItemKind::Function)
        }
        "class_declaration" | "abstract_class_declaration" => Some(ItemKind::Class),
        "interface_declaration" | "type_alias_declaration" | "enum_declaration" => {
            Some(ItemKind::Type)
        }
        _ => None,
    }
}

fn expression_kind(node: Node<'_>) -> ItemKind {
    match node.kind() {
        "arrow_function" | "function_expression" | "generator_function" => ItemKind::Function,
        "class" => ItemKind::Class,
        _ => ItemKind::Constant,
    }
}

fn has_token(node: Node<'_>, kind: &str) -> bool {
    let mut cursor = node.walk();
    node.children(&mut cursor).any(|child| child.kind() == kind)
}

fn child<'tree>(node: Node<'tree>, kind: &str) -> Option<Node<'tree>> {
    named_children(node).find(|node| node.kind() == kind)
}

fn named_children(node: Node<'_>) -> impl Iterator<Item = Node<'_>> {
    (0..node.named_child_count() as u32).filter_map(move |index| node.named_child(index))
}
