//! Shared presentation of generated figures, tables, and result groups.

use std::borrow::Cow;
use std::fmt::Write;

use super::html::escape;
use crate::documents::cross_references::{self, Kind};
use crate::documents::crossref_options::Crossref;
use crate::execution::{
    EffectiveCellOptions, OutputLayout, OutputVerticalAlignment, output_safety::HtmlNode,
};
use crate::ir::{Block, CaptionLocation, FigureAlignment, Inline};

/// Insert a caption after rendering the body so references and inline
/// computations are always consumed in their original source order.
pub(super) fn place(
    output: &mut String,
    start: usize,
    caption: &str,
    location: Option<CaptionLocation>,
) {
    if location == Some(CaptionLocation::Top) {
        output.insert_str(start, caption);
    } else {
        output.push_str(caption);
    }
}

pub(super) fn figcaption(
    output: &mut String,
    start: usize,
    text: &str,
    location: Option<CaptionLocation>,
) {
    if location == Some(CaptionLocation::Margin) {
        output.insert_str(start, "<div class=\"caption-body\">");
        write!(
            output,
            "</div><figcaption class=\"caption-margin\">{text}</figcaption>"
        )
        .unwrap();
    } else {
        place(
            output,
            start,
            &format!("<figcaption>{text}</figcaption>"),
            location,
        );
    }
}

pub(super) struct Listing<'a> {
    pub id: Option<&'a str>,
    pub title: String,
}

// Embeds may repeat a source, but only its original page owns the anchor.
pub(super) fn listing<'a>(
    style: &Crossref,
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
        (Some(number), Some(caption)) => format!("{number}{} {caption}", style.delimiter()),
        (Some(number), None) => number,
        (None, Some(caption)) => caption.clone(),
        (None, None) => return None,
    };
    Some(Listing { id, title })
}

pub(super) fn subcaption(
    style: &Crossref,
    options: &EffectiveCellOptions,
    index: usize,
) -> Option<String> {
    let caption = options.fig_subcap.value.get(index);
    let automatic = options
        .presentation
        .as_ref()
        .is_some_and(|p| p.auto_subcaptions);
    if !automatic
        && cross_references::panel_parent(options).and_then(Kind::of) != Some(Kind::Figure)
    {
        return caption.cloned();
    }
    Some(lettered_caption(style, index, caption))
}

fn lettered_caption(style: &Crossref, index: usize, caption: Option<&String>) -> String {
    let letter = style.panel(index);
    match caption.filter(|s| !s.is_empty()) {
        Some(text) => format!("({letter}) {text}"),
        None => format!("({letter})"),
    }
}

pub(super) fn figure(
    style_options: &Crossref,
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
        r#"<figure class="output-figure figure-{align}"{} style="{}">"#,
        id.map(|id| format!(r#" id="{}""#, escape(id)))
            .unwrap_or_default(),
        escape(&style)
    );
    let start = html.len();
    html.push_str(image);
    if let Some(caption) = subcaption(style_options, options, index) {
        figcaption(
            &mut html,
            start,
            &escape(&caption),
            presentation.and_then(|p| p.figure_location),
        );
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
        let location = settings.and_then(|s| s.figure_location);
        if location == Some(CaptionLocation::Margin) {
            let mut group = String::from("<figure>");
            let start = group.len();
            group.push_str(&html);
            figcaption(&mut group, start, &escape(caption), location);
            group.push_str("</figure>");
            return group;
        }
        place(
            &mut html,
            0,
            &format!("<p class=\"caption\">{}</p>", escape(caption)),
            location,
        );
    }
    html
}

// Work on a presentation copy only. Cache and snapshot validation must still
// see the exact output from the kernel.
pub(super) struct TableCaptions<'a> {
    style: &'a Crossref,
    caption: Option<&'a str>,
    parts: Option<&'a [String]>,
    location: Option<CaptionLocation>,
    ids: &'a [String],
    index: usize,
}

impl<'a> TableCaptions<'a> {
    pub(super) fn new(
        style: &'a Crossref,
        options: Option<&'a EffectiveCellOptions>,
        cell: &'a crate::ir::CodeCell,
        embedded: bool,
    ) -> Self {
        let settings = options.and_then(|o| o.presentation.as_deref());
        Self {
            style,
            caption: settings.and_then(|s| s.table_caption.as_deref()),
            parts: settings.and_then(|s| s.table_subcaptions.as_deref()),
            location: settings.and_then(|s| s.table_location),
            ids: if embedded { &[] } else { &cell.subtables },
            index: 0,
        }
    }

    pub(super) fn grouped(&self) -> bool {
        self.parts.is_some() && self.index > 0
    }

    pub(super) fn group_caption(&self, number: Option<String>) -> Option<String> {
        if !self.grouped() {
            return None;
        }
        match (number.filter(|_| !self.ids.is_empty()), self.caption) {
            (Some(label), Some(text)) if !text.is_empty() => {
                Some(format!("{label}{} {text}", self.style.delimiter()))
            }
            (Some(label), _) => Some(label),
            (_, text) => text.map(str::to_owned),
        }
    }

    fn next(&mut self) -> (Option<&str>, String) {
        let index = self.index;
        self.index += 1;
        let Some(parts) = self.parts else {
            return (None, self.caption.unwrap_or_default().into());
        };
        let caption = lettered_caption(self.style, index, parts.get(index));
        (self.ids.get(index).map(String::as_str), caption)
    }

    pub(super) fn markdown<'b>(&mut self, blocks: &'b [Block]) -> Cow<'b, [Block]> {
        if self.caption.is_none() && self.parts.is_none() && self.location.is_none() {
            return Cow::Borrowed(blocks);
        }
        let mut blocks = blocks.to_vec();
        crate::documents::documenter::rewrite_until(&mut blocks, &mut |block| {
            let Block::Table {
                caption,
                span,
                layout,
                ..
            } = block
            else {
                return false;
            };
            if let Some(location) = self.location {
                layout.get_or_insert_default().location = Some(location);
            }
            if self.caption.is_none() && self.parts.is_none() {
                return true;
            }
            let span = *span;
            let (id, value) = self.next();
            *caption = vec![Inline::Text { value, span }];
            if let Some(id) = id {
                let wrapper = Block::Container {
                    kind: crate::ir::DocumentContainerKind::GeneratedOutput,
                    identifier: Some(id.to_owned()),
                    blocks: vec![],
                    span,
                };
                let table = std::mem::replace(block, wrapper);
                if let Block::Container { blocks, .. } = block {
                    blocks.push(table);
                }
            }
            true
        });
        Cow::Owned(blocks)
    }

    pub(super) fn html<'b>(&mut self, nodes: &'b [HtmlNode]) -> Cow<'b, [HtmlNode]> {
        if self.caption.is_none() && self.parts.is_none() && self.location.is_none() {
            return Cow::Borrowed(nodes);
        }
        let mut nodes = nodes.to_vec();
        self.insert(&mut nodes);
        Cow::Owned(nodes)
    }

    fn insert(&mut self, nodes: &mut [HtmlNode]) {
        for node in nodes {
            let HtmlNode::Element {
                name,
                attributes,
                children,
            } = node
            else {
                continue;
            };
            if name != "table" {
                self.insert(children);
                continue;
            }
            if self.caption.is_some() || self.parts.is_some() {
                let (id, text) = self.next();
                if let Some(id) = id {
                    attributes.insert(
                        "id".into(),
                        crate::execution::output_safety::HtmlAttribute::Text(id.into()),
                    );
                }
                children.retain(|n| !matches!(n, HtmlNode::Element {name,..} if name == "caption"));
                children.insert(
                    0,
                    HtmlNode::Element {
                        name: "caption".into(),
                        attributes: Default::default(),
                        children: vec![HtmlNode::Text(text)],
                    },
                );
            }
            let Some(index) = children
                .iter()
                .position(|node| matches!(node, HtmlNode::Element {name,..} if name == "caption"))
            else {
                continue;
            };
            use crate::execution::output_safety::HtmlAttribute;
            match self.location {
                Some(CaptionLocation::Bottom) => {
                    if let HtmlNode::Element { attributes, .. } = &mut children[index] {
                        attributes.insert(
                            "style".into(),
                            HtmlAttribute::Text("caption-side:bottom".into()),
                        );
                    }
                }
                Some(CaptionLocation::Margin) if self.parts.is_none() => {
                    let mut caption = children.remove(index);
                    if let HtmlNode::Element {
                        name, attributes, ..
                    } = &mut caption
                    {
                        *name = "figcaption".into();
                        attributes
                            .insert("class".into(), HtmlAttribute::Text("caption-margin".into()));
                    }
                    let table = std::mem::replace(node, HtmlNode::Text(String::new()));
                    *node = HtmlNode::Element {
                        name: "figure".into(),
                        attributes: Default::default(),
                        children: vec![table, caption],
                    };
                }
                _ => {}
            }
        }
    }
}
