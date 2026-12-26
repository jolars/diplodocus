use crate::diagnostics::{Diagnostic, DiagnosticCode, Severity};
use crate::ir::MetadataValue;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PageLayout {
    Docs,
    Wide,
    Full,
}

impl PageLayout {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Docs => "docs",
            Self::Wide => "wide",
            Self::Full => "full",
        }
    }

    pub(crate) fn from_metadata(metadata: Option<&MetadataValue>) -> Result<Self, Box<Diagnostic>> {
        let Some(MetadataValue::Mapping { entries, .. }) = metadata else {
            return Ok(Self::Docs);
        };
        let mut declarations = entries.iter().filter(|entry| entry.key.value == "layout");
        let Some(entry) = declarations.next() else {
            return Ok(Self::Docs);
        };
        let duplicates: Vec<_> = declarations.map(|entry| entry.span).collect();
        let layout = match &entry.value {
            MetadataValue::Scalar { value, .. } if value == "docs" => Some(Self::Docs),
            MetadataValue::Scalar { value, .. } if value == "wide" => Some(Self::Wide),
            MetadataValue::Scalar { value, .. } if value == "full" => Some(Self::Full),
            _ => None,
        };
        if duplicates.is_empty()
            && let Some(layout) = layout
        {
            return Ok(layout);
        }
        Err(Box::new(Diagnostic {
            code: DiagnosticCode::InvalidPageLayout,
            severity: Severity::Error,
            message: if duplicates.is_empty() {
                "Page layout must be `docs`, `wide`, or `full`."
            } else {
                "Page layout must be declared only once."
            }
            .into(),
            span: Some(entry.span),
            related_spans: duplicates,
            related_entity: None,
            source: None,
        }))
    }
}

impl super::AdapterContext<'_> {
    pub(super) fn panel_child(&mut self, block: super::BlockNode) -> Option<crate::ir::Block> {
        use super::{AstNode, BlockNode, attributes, span};
        if let BlockNode::FencedDiv(div) = &block {
            let attrs = div.attributes().map(attributes).unwrap_or_default();
            if attrs.key_values.is_empty()
                && (attrs.classes.is_empty() && attrs.identifier.is_none()
                    || matches!(attrs.classes.as_slice(), [class] if class.value == "column"))
            {
                return Some(crate::ir::Block::Container {
                    kind: crate::ir::DocumentContainerKind::LayoutCell,
                    identifier: attrs.identifier.map(|id| id.value),
                    blocks: div
                        .block_nodes()
                        .filter_map(|child| self.block(child))
                        .collect(),
                    span: span(div.syntax().text_range()),
                });
            }
        }
        self.block(block)
    }

    pub(super) fn column_kind(
        &mut self,
        attributes: &crate::ir::Attributes,
        span: crate::ir::SourceSpan,
    ) -> Option<crate::ir::DocumentContainerKind> {
        use crate::ir::DocumentContainerKind;
        let kind = attributes
            .classes
            .iter()
            .find_map(|class| match class.value.as_str() {
                "column-page" => Some(DocumentContainerKind::PageColumn),
                "column-margin" | "aside" => Some(DocumentContainerKind::MarginNote),
                "column-screen" => Some(DocumentContainerKind::ScreenColumn),
                _ => None,
            })?;
        if attributes.classes.len() != 1 || !attributes.key_values.is_empty() {
            let mut diagnostic = Diagnostic::new(
                DiagnosticCode::InvalidPageLayout,
                Severity::Error,
                "Use one column class per div. Nest other layouts inside it.",
            );
            diagnostic.span = Some(span);
            self.diagnostics.push(diagnostic);
        }
        Some(kind)
    }
}
