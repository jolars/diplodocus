//! Shared selection and visibility for HTML and Markdown embeds.

use crate::ir::{EmbedKind, NotebookCell};
use crate::site::{PageModel, Site, SiteError};
use crate::validation::{DocumentIdentity, ReferenceKind, ReferenceTarget, ResolvedDocument};

pub(super) enum Selection<'a, 'b> {
    Notebook(&'a [NotebookCell]),
    Page {
        route: &'a str,
        page: &'a PageModel<'b>,
        ordinal: usize,
    },
}

pub(super) fn select<'a, 'b>(
    site: &'a Site<'b>,
    resolved: Option<&'a ResolvedDocument>,
    spelling: &str,
) -> Result<Selection<'a, 'b>, SiteError> {
    let reference = resolved
        .and_then(|doc| {
            doc.references
                .iter()
                .find(|r| r.kind == ReferenceKind::Embed && r.spelling == spelling)
        })
        .ok_or(SiteError::Evidence)?;
    match &reference.target {
        ReferenceTarget::Notebook { cells } => Ok(Selection::Notebook(cells)),
        ReferenceTarget::Page {
            page,
            fragment: Some(id),
        } => {
            let route = site
                .routes
                .get(&DocumentIdentity::Page { page: page.clone() })
                .ok_or(SiteError::Evidence)?;
            let page = site.pages.get(route).ok_or(SiteError::Evidence)?;
            let ordinal = page
                .cells
                .iter()
                .position(|c| c.options.label.value.as_ref() == Some(id))
                .ok_or(SiteError::Evidence)?;
            Ok(Selection::Page {
                route,
                page,
                ordinal,
            })
        }
        _ => Err(SiteError::Evidence),
    }
}

pub(super) fn visibility<T>(kind: &EmbedKind, outputs: &[T]) -> (bool, bool) {
    let EmbedKind::Cell { echo, output } = kind else {
        unreachable!()
    };
    (echo.unwrap_or(!output || outputs.is_empty()), *output)
}

pub(super) fn restrict(view: &mut super::CellPresentation<'_>, kind: &EmbedKind) {
    let (source, output) = visibility(kind, &view.outputs);
    if !source {
        view.source = None;
    }
    if !output {
        view.outputs.clear();
    }
}
