//! Lower authored QMD footnotes without reparsing their contents or losing source ranges.

use std::{collections::HashMap, fmt::Write};

use panache_parser::syntax::{
    AstNode, BlockNode, FootnoteDefinition, FootnoteReference, InlineFootnote, InlineNode,
    SyntaxKind, SyntaxNode,
};

use crate::diagnostics::{Diagnostic, DiagnosticCode, Severity};
use crate::ir::{
    Attributes, Block, DocumentContainerKind, Inline, InlineStyle, SourceSpan, SpannedString,
};

use super::{AdapterContext, span};

const REFERENCE_CLASS: &str = "footnote-ref";
const BACKLINK_CLASS: &str = "footnote-backref";

pub(super) struct Footnotes {
    definitions: HashMap<String, SyntaxNode>,
    indexes: HashMap<String, usize>,
    notes: Vec<Note>,
}

struct Note {
    id: String,
    body: Body,
    references: Vec<(String, SourceSpan)>,
}

#[derive(Clone)]
enum Body {
    Named(SyntaxNode),
    Inline(SyntaxNode),
}

impl Footnotes {
    pub(super) fn new(root: &SyntaxNode, diagnostics: &mut Vec<Diagnostic>) -> Self {
        let mut definitions: HashMap<String, SyntaxNode> = HashMap::new();
        for definition in root.descendants().filter_map(FootnoteDefinition::cast) {
            let id = definition.id();
            let syntax = definition.syntax().clone();
            if let Some(first) = definitions.get(&id) {
                let mut diagnostic = error(
                    format!("Footnote `{id}` has more than one definition."),
                    span(syntax.text_range()),
                );
                diagnostic.related_spans.push(span(first.text_range()));
                diagnostics.push(diagnostic);
            } else {
                definitions.insert(id, syntax);
            }
        }
        Self {
            definitions,
            indexes: HashMap::new(),
            notes: Vec::new(),
        }
    }

    pub(super) fn reference(
        &mut self,
        syntax: &SyntaxNode,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Option<Inline> {
        let range = span(syntax.text_range());
        let named = FootnoteReference::cast(syntax.clone());
        if named.is_none() {
            InlineFootnote::cast(syntax.clone())?;
        }
        // Link labels and inline image descriptions cannot host a clickable
        // reference. A standalone figure's description also becomes a caption.
        if syntax.ancestors().any(|ancestor| {
            ancestor.kind() == SyntaxKind::LINK
                || ancestor.kind() == SyntaxKind::IMAGE_LINK
                    && ancestor
                        .parent()
                        .is_none_or(|parent| parent.kind() != SyntaxKind::FIGURE)
        }) {
            return Some(Inline::Text {
                value: syntax.text().to_string(),
                span: range,
            });
        }
        let index = if let Some(reference) = named {
            let id = reference.id();
            if let Some(index) = self.indexes.get(&id) {
                *index
            } else {
                let Some(definition) = self.definitions.get(&id) else {
                    diagnostics.push(error(format!("Footnote `{id}` has no definition."), range));
                    return Some(Inline::Text {
                        value: syntax.text().to_string(),
                        span: range,
                    });
                };
                let index = self.notes.len();
                self.notes.push(Note {
                    id: format!("fn-{}", anchor_label(&id)),
                    body: Body::Named(definition.clone()),
                    references: Vec::new(),
                });
                self.indexes.insert(id, index);
                index
            }
        } else {
            let index = self.notes.len();
            self.notes.push(Note {
                id: format!("fni-{}", index + 1),
                body: Body::Inline(syntax.clone()),
                references: Vec::new(),
            });
            index
        };
        let note = &mut self.notes[index];
        let occurrence = note.references.len() + 1;
        let anchor = format!("{}-{occurrence}", note.id.replacen("fn", "fnref", 1));
        note.references.push((anchor.clone(), range));
        Some(Inline::Styled {
            style: InlineStyle::Superscript,
            inlines: vec![link(
                &note.id,
                Some(anchor),
                (index + 1).to_string(),
                format!("Footnote {}", index + 1),
                REFERENCE_CLASS,
                range,
            )],
            span: range,
        })
    }
}

impl AdapterContext<'_> {
    pub(super) fn finish_qmd_footnotes(&mut self, document_span: SourceSpan) -> Option<Block> {
        let notes = self.qmd_footnotes.as_ref()?;
        if notes.notes.is_empty() && notes.definitions.is_empty() {
            return None;
        }
        self.in_footnote = true;
        let mut bodies = Vec::new();
        while let Some(note) = self.qmd_footnotes.as_ref()?.notes.get(bodies.len()) {
            let (blocks, range) = match note.body.clone() {
                Body::Named(node) => (
                    node.children()
                        .map(|child| BlockNode::cast(child.into()))
                        .filter_map(|block| self.block(block))
                        .collect::<Vec<_>>(),
                    span(node.text_range()),
                ),
                Body::Inline(node) => {
                    let range = span(node.text_range());
                    let inlines = self.inlines(
                        node.children_with_tokens()
                            .filter(|child| {
                                !matches!(
                                    child.kind(),
                                    SyntaxKind::INLINE_FOOTNOTE_START
                                        | SyntaxKind::INLINE_FOOTNOTE_END
                                )
                            })
                            .map(InlineNode::cast),
                    );
                    (
                        vec![Block::Paragraph {
                            inlines,
                            span: range,
                        }],
                        range,
                    )
                }
            };
            // Backlinks are attached only after parsing all note bodies. A
            // reference elsewhere in the notes can add another backlink.
            bodies.push((blocks, range));
        }
        self.in_footnote = false;
        let notes = self.qmd_footnotes.take()?;
        let blocks: Vec<_> = bodies
            .into_iter()
            .zip(notes.notes)
            .enumerate()
            .map(|(index, ((mut blocks, range), note))| {
                let mut backlinks = Vec::new();
                for (i, (anchor, reference)) in note.references.into_iter().enumerate() {
                    if i != 0 {
                        backlinks.push(Inline::Space { span: reference });
                    }
                    backlinks.push(link(
                        &anchor,
                        None,
                        "↩".into(),
                        format!("Back to reference {} for footnote {}", i + 1, index + 1),
                        BACKLINK_CLASS,
                        reference,
                    ));
                }
                if let Some(Block::Paragraph { inlines, .. }) = blocks.last_mut() {
                    if !inlines.is_empty() {
                        inlines.push(Inline::Space { span: range });
                    }
                    inlines.extend(backlinks);
                } else {
                    blocks.push(Block::Paragraph {
                        inlines: backlinks,
                        span: range,
                    });
                }
                Block::Container {
                    kind: DocumentContainerKind::QmdFootnote { number: index + 1 },
                    identifier: Some(note.id),
                    blocks,
                    span: range,
                }
            })
            .collect();
        Some(Block::Container {
            kind: DocumentContainerKind::QmdFootnotes,
            identifier: (!blocks.is_empty()).then(|| "footnotes".into()),
            blocks,
            span: document_span,
        })
    }
}

fn link(
    target: &str,
    identifier: Option<String>,
    label: String,
    title: String,
    class: &str,
    span: SourceSpan,
) -> Inline {
    Inline::Link {
        target: format!("#{target}"),
        inlines: vec![Inline::Text { value: label, span }],
        title: Some(title),
        attributes: Attributes {
            identifier: identifier.map(|value| SpannedString { value, span }),
            classes: vec![SpannedString {
                value: class.into(),
                span,
            }],
            ..Attributes::default()
        },
        span,
    }
}

fn anchor_label(label: &str) -> String {
    let mut anchor = String::new();
    for byte in label.bytes() {
        if byte.is_ascii_alphanumeric() || byte == b'-' {
            anchor.push(char::from(byte));
        } else {
            write!(anchor, "_{byte:02x}").unwrap();
        }
    }
    anchor
}

fn error(message: String, span: SourceSpan) -> Diagnostic {
    let mut diagnostic = Diagnostic::new(
        DiagnosticCode::UnresolvedDocumentReference,
        Severity::Error,
        message,
    );
    diagnostic.span = Some(span);
    diagnostic
}

pub(crate) fn reference_role(attributes: &Attributes) -> Option<&'static str> {
    attributes
        .classes
        .iter()
        .find_map(|class| match class.value.as_str() {
            REFERENCE_CLASS if attributes.identifier.is_some() => Some("doc-noteref"),
            BACKLINK_CLASS => Some("doc-backlink"),
            _ => None,
        })
}
