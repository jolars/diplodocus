//! Shared presentation of generated figures, tables, and result groups.

use std::borrow::Cow;
use std::fmt::Write;

use super::html::escape;
use crate::execution::{
    EffectiveCellOptions, OutputLayout, OutputVerticalAlignment, output_safety::HtmlNode,
};
use crate::ir::{Block, FigureAlignment, Inline};

pub(super) struct Listing<'a> {
    pub id: Option<&'a str>,
    pub title: String,
}

// Embeds may repeat a source, but only its original page owns the anchor.
pub(super) fn listing<'a>(
    site: &crate::site::Site<'_>,
    document: Option<&crate::validation::ResolvedDocument>,
    cell: &'a crate::ir::CodeCell,
    embedded: bool,
) -> Option<Listing<'a>> {
    let id = cell
        .scalar_option("lst-label")
        .filter(|_| !embedded)
        .map(String::as_str);
    let caption = cell.scalar_option("lst-cap");
    let title = match (site.local_cross_reference_label(document, id), caption) {
        (Some(number), Some(caption)) => format!("{number}: {caption}"),
        (Some(number), None) => number,
        (None, Some(caption)) => caption.clone(),
        (None, None) => return None,
    };
    Some(Listing { id, title })
}

pub(super) fn subcaption(options: &EffectiveCellOptions, index: usize) -> Option<String> {
    let caption = options.fig_subcap.value.get(index);
    let automatic = options
        .presentation
        .as_ref()
        .is_some_and(|p| p.auto_subcaptions);
    if !automatic && crate::documents::cross_references::panel_parent(options).is_none() {
        return caption.cloned();
    }
    let letter = crate::documents::cross_references::panel_letter(index);
    Some(match caption.filter(|s| !s.is_empty()) {
        Some(text) => format!("({letter}) {text}"),
        None => format!("({letter})"),
    })
}

pub(super) fn figure(
    image: &str,
    options: &EffectiveCellOptions,
    index: usize,
    id: Option<&str>,
) -> String {
    let presentation = options.presentation.as_deref();
    let align = match presentation.and_then(|s| s.alignment.or(s.layout_align)) {
        Some(FigureAlignment::Left) => "left",
        Some(FigureAlignment::Right) => "right",
        _ => "center",
    };
    let mut style = String::new();
    if let Some(settings) = presentation {
        let width = settings
            .out_width
            .clone()
            .or_else(|| settings.width.map(|v| format!("{v}px")));
        let height = settings.out_height.clone().or_else(|| {
            settings
                .out_width
                .is_none()
                .then_some(settings.height)
                .flatten()
                .map(|v| format!("{v}px"))
        });
        if let Some(width) = width {
            write!(style, "--plot-width:{width};").unwrap();
        }
        if let Some(height) = height {
            write!(style, "--plot-height:{height};").unwrap();
        }
    }
    let mut html = format!(
        r#"<figure class="output-figure figure-{align}"{} style="{}">{image}"#,
        id.map(|id| format!(r#" id="{}""#, escape(id)))
            .unwrap_or_default(),
        escape(&style)
    );
    if let Some(caption) = subcaption(options, index) {
        write!(html, "<figcaption>{}</figcaption>", escape(&caption)).unwrap();
    }
    html.push_str("</figure>");
    html
}

pub(super) fn group(
    slots: Vec<String>,
    options: Option<&EffectiveCellOptions>,
    figures: usize,
) -> String {
    let settings = options.and_then(|o| o.presentation.as_deref());
    let layout = settings.and_then(|s| s.layout.as_ref());
    let vertical = match settings.and_then(|s| s.layout_valign) {
        Some(OutputVerticalAlignment::Bottom) => "end",
        Some(OutputVerticalAlignment::Center) => "center",
        _ => "start",
    };
    let horizontal = match settings.and_then(|s| s.layout_align) {
        Some(FigureAlignment::Left) => "start",
        Some(FigureAlignment::Right) => "end",
        Some(FigureAlignment::Center) => "center",
        None => "stretch",
    };
    let grid = |columns: &str| {
        format!(
            r#"<div class="output-grid" style="--output-columns:{columns};align-items:{vertical};justify-items:{horizontal}">"#
        )
    };
    let mut html = String::new();
    match layout {
        None => html = slots.concat(),
        Some(OutputLayout::Weighted(rows)) => {
            let mut slots = slots.into_iter().peekable();
            for row in rows.iter().cycle() {
                if slots.peek().is_none() || !row.iter().any(|&v| v > 0) {
                    break;
                }
                let columns = row
                    .iter()
                    .map(|weight| format!("minmax(0, {}fr)", weight.unsigned_abs()))
                    .collect::<Vec<_>>()
                    .join(" ");
                html.push_str(&grid(&columns));
                for &weight in row {
                    if weight < 0 {
                        html.push_str(r#"<div class="output-spacer" aria-hidden="true"></div>"#);
                    } else if let Some(slot) = slots.next() {
                        write!(html, "<div>{slot}</div>").unwrap();
                    }
                }
                html.push_str("</div>");
            }
        }
        Some(layout) if !slots.is_empty() => {
            let (columns, rows) = match layout {
                OutputLayout::Columns(n) => (usize::from(n.get()), None),
                OutputLayout::Rows(n) => {
                    let rows = slots.len().min(usize::from(n.get()));
                    (slots.len().div_ceil(rows), Some(rows))
                }
                OutputLayout::Weighted(_) => unreachable!(),
            };
            html.push_str(&grid(&format!("repeat({columns}, minmax(0, 1fr))")));
            // With four results over three rows, start rows of 2, 1, 1.
            // Automatic grid placement alone would produce two rows of 2.
            let mut slots = slots.into_iter();
            for remaining in (1..=rows.unwrap_or(1)).rev() {
                let count = slots.len().div_ceil(remaining);
                for (index, slot) in slots.by_ref().take(count).enumerate() {
                    let start = if index == 0 && rows.is_some() {
                        " style=\"grid-column-start:1\""
                    } else {
                        ""
                    };
                    write!(html, "<div{start}>{slot}</div>").unwrap();
                }
            }
            html.push_str("</div>");
        }
        _ => {}
    }
    if figures > 0
        && let Some(caption) = options.and_then(|o| o.fig_cap.value.as_ref())
    {
        write!(html, "<p class=\"caption\">{}</p>", escape(caption)).unwrap();
    }
    html
}

// Work on a presentation copy only. Cache and snapshot validation must still
// see the exact output from the kernel.
pub(super) fn tables<'a>(blocks: &'a [Block], caption: Option<&str>) -> Cow<'a, [Block]> {
    let Some(text) = caption else {
        return Cow::Borrowed(blocks);
    };
    let mut blocks = blocks.to_vec();
    crate::documents::documenter::rewrite(&mut blocks, &mut |block| {
        if let Block::Table { caption, span, .. } = block {
            *caption = vec![Inline::Text {
                value: text.into(),
                span: *span,
            }];
        }
    });
    Cow::Owned(blocks)
}

pub(super) fn html_tables<'a>(nodes: &'a [HtmlNode], caption: Option<&str>) -> Cow<'a, [HtmlNode]> {
    fn insert(nodes: &mut [HtmlNode], text: &str) {
        for node in nodes {
            let HtmlNode::Element { name, children, .. } = node else {
                continue;
            };
            if name == "table" {
                children.retain(|n| !matches!(n, HtmlNode::Element {name,..} if name == "caption"));
                children.insert(
                    0,
                    HtmlNode::Element {
                        name: "caption".into(),
                        attributes: Default::default(),
                        children: vec![HtmlNode::Text(text.into())],
                    },
                );
            } else {
                insert(children, text);
            }
        }
    }
    let Some(text) = caption else {
        return Cow::Borrowed(nodes);
    };
    let mut nodes = nodes.to_vec();
    insert(&mut nodes, text);
    Cow::Owned(nodes)
}
