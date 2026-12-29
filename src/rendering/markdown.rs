//! Markdown serialization of the same snapshot-backed API presentation as HTML.

use std::collections::BTreeSet;
use std::fmt::Write;

use crate::execution::{
    ValidatedRepresentationRef,
    output_safety::{HtmlAttribute, HtmlNode},
};
use crate::ir::*;
use crate::site::{PageModel, Site, SiteError};
use crate::validation::{DocumentIdentity, ReferenceKind, ReferenceTarget, ResolvedDocument};

pub(super) fn page(
    site: &Site<'_>,
    route: &str,
    page: &PageModel<'_>,
) -> Result<String, SiteError> {
    let mut renderer = Markdown {
        site,
        route,
        document_route: route,
        page,
        resolved: page.resolved,
        identifiers: page.resolved.map(|d| d.anchors.clone()).unwrap_or_default(),
        headings: true,
        heading_offset: usize::from(page.item.is_some_and(|item| {
            super::rust::data(item).is_some() || super::cpp::data(item).is_some()
        })),
    };
    renderer
        .identifiers
        .extend(["main", "search", "search-results"].map(str::to_owned));
    if let Some(class) = &page.python_class {
        renderer.identifiers.extend(
            class
                .members
                .iter()
                .filter(|member| !member.inherited)
                .map(|member| member.anchor.clone()),
        );
        if !class.constructors.is_empty() {
            renderer.identifiers.insert("constructor".into());
        }
    }
    if let Some(rust) = &page.api_page {
        renderer
            .identifiers
            .extend(rust.sections.iter().map(|section| section.anchor.clone()));
        renderer
            .identifiers
            .extend(rust.members().map(|member| member.anchor.clone()));
    }
    let mut output = String::new();
    let package_overview = super::package_metadata::is_overview(site, route, page.owner.as_deref());
    let authored_title = page.item.is_none()
        && page.concept.is_none()
        && page.document.is_some_and(|d| {
            matches!(d.document.blocks.first(),
            Some(Block::Heading {level:1,inlines,..}) if super::html::plain(inlines)==page.title)
        });
    let guide_heading_offset = page.guide_heading_offset();
    let wrote_authored_title = authored_title
        && (package_overview
            || guide_heading_offset > 0
            || page.guide.as_ref().is_some_and(|guide| guide.has_details()));
    if !authored_title || site.home(route).is_some() {
        output.push_str(&site.title_aliases(route, true));
    }
    if !authored_title {
        writeln!(output, "# {}\n", escape(&page.title)).unwrap();
    } else if wrote_authored_title {
        output.push_str(
            &renderer.blocks(&page.document.expect("authored title").document.blocks[..1])?,
        );
    }
    if let Some(guide) = &page.guide {
        let byline = guide.byline();
        for value in [
            guide.subtitle.as_deref(),
            Some(byline.as_str()),
            guide.description.as_deref(),
        ]
        .into_iter()
        .flatten()
        .filter(|value| !value.is_empty())
        {
            writeln!(output, "{}\n", escape(value)).unwrap();
        }
    }
    let articles_index = site.generated_articles_index(route);
    if articles_index {
        for (destination, title) in
            site.articles_for(page.owner.as_deref().expect("article index has an owner"))
        {
            writeln!(
                output,
                "- [{}]({})",
                escape(title),
                link_url(&site.url(route, destination))
            )
            .unwrap();
        }
        output.push('\n');
    }
    if let Some(home) = site.home(route) {
        writeln!(
            output,
            "{}\n\n{}\n",
            escape(&home.tagline),
            escape(&home.description),
        )
        .unwrap();
        for action in &home.actions {
            writeln!(
                output,
                "- [{}]({})",
                escape(&action.label),
                link_url(&super::home::action_url(site, route, &action.target)),
            )
            .unwrap();
        }
        output.push('\n');
        for feature in &home.features {
            output.push_str(&site.heading_aliases(route, None, &feature.title, true));
            writeln!(
                output,
                "## {}\n\n{}\n\n",
                escape(&feature.title),
                escape(&feature.description),
            )
            .unwrap();
            if let Some(path) = &feature.path {
                writeln!(
                    output,
                    "[Read more]({})\n",
                    link_url(&site.url(route, path.as_str()))
                )
                .unwrap();
            }
        }
    }
    if let Some(owner) = &page.owner
        && package_overview
    {
        output.push_str(&super::package_metadata::markdown(site, route, owner));
    } else if let Some(owner) = &page.owner {
        let package = &site.workspace.packages[owner];
        writeln!(
            output,
            "{}{}\n",
            escape(&package.name),
            site.workspace
                .package_version(owner)
                .map(|v| format!(" · {}", escape(v)))
                .unwrap_or_default()
        )
        .unwrap();
    }
    if let Some(item) = page.item {
        output.push_str(&sources(site, item));
        if super::signatures::type_only_export(item) {
            output.push_str("Type-only export.\n\n");
        }
        let ecosystem = page
            .owner
            .as_ref()
            .map(|owner| site.workspace.packages[owner].ecosystem.as_str())
            .unwrap_or("");
        let name = if ecosystem == "python" {
            page.title.rsplit('.').next().unwrap_or(&item.name)
        } else {
            &item.name
        };
        let overloads = match &item.language_data {
            Some(ItemLanguageData::Python(data)) => match &data.declaration {
                PythonDeclaration::Callable {
                    role: PythonCallableRole::Family { overloads },
                    ..
                } => overloads.as_slice(),
                _ => &[],
            },
            _ => &[],
        };
        for (index, signature) in item.signatures.iter().enumerate() {
            if let Some(member) = overloads.get(index) {
                output.push_str(&site.heading_aliases(
                    route,
                    Some(&crate::site::python_overload_anchor(&member.item)),
                    "",
                    true,
                ));
                anchor(
                    &mut output,
                    &crate::site::python_overload_anchor(&member.item),
                );
            }
            output.push_str(&fence(
                &super::signatures::signature_for_site(site, name, &signature.signature, ecosystem),
                super::signatures::signature_language(&signature.signature, ecosystem),
            ));
        }
    }
    if let Some(class) = &page.python_class {
        if !class.bases.is_empty() {
            writeln!(
                output,
                "Bases: {}\n",
                class
                    .bases
                    .iter()
                    .map(|base| code(&super::signatures::expression_for_site(
                        site, base, "python"
                    )))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
            .unwrap();
        }
        if !class.constructors.is_empty() {
            output.push_str(&site.heading_aliases(route, Some("constructor"), "", true));
            anchor(&mut output, "constructor");
        }
        for signature in &class.constructors {
            let name = page.title.rsplit('.').next().unwrap_or(&page.title);
            output.push_str(&fence(
                &super::signatures::signature_for_site(site, name, signature, "python"),
                "python",
            ));
        }
        if let Some(owner) = &class.constructor_owner
            && page.item.is_some_and(|item| {
                site.workspace.packages[&owner.package].items[&owner.item].qualified_name
                    != item.qualified_name
            })
        {
            let target = site.target(
                route,
                &ReferenceTarget::Item {
                    item: owner.clone(),
                },
            )?;
            writeln!(
                output,
                "Constructor inherited from [{}]({}).\n",
                code(&site.workspace.packages[&owner.package].items[&owner.item].name),
                link_url(&target)
            )
            .unwrap();
        }
    }
    if let Some(document) = page.document {
        let start = usize::from(wrote_authored_title);
        let heading_offset = renderer.heading_offset;
        renderer.heading_offset += guide_heading_offset;
        output.push_str(&renderer.blocks(&document.document.blocks[start..])?);
        renderer.heading_offset = heading_offset;
    }
    for section in &page.julia_sections {
        output.push_str(&site.heading_aliases(route, Some(section.anchor), section.title, true));
        anchor(&mut output, section.anchor);
        writeln!(output, "## {}\n", section.title).unwrap();
        for member in &section.members {
            let member_page = &site.embedded_pages[member];
            let item = member_page.item.expect("embedded Julia member");
            output.push_str(&site.heading_aliases(
                route,
                Some(&site.overload_anchors[member]),
                &super::julia::member_title(item),
                true,
            ));
            anchor(&mut output, &site.overload_anchors[member]);
            writeln!(output, "### {}\n", code(&super::julia::member_title(item))).unwrap();
            output.push_str(&sources(site, item));
            if let Some(document) = member_page.document {
                let mut member_renderer = Markdown {
                    site,
                    route,
                    document_route: route,
                    page: member_page,
                    resolved: member_page.resolved,
                    identifiers: BTreeSet::new(),
                    headings: true,
                    heading_offset: 2,
                };
                output.push_str(&member_renderer.blocks(&document.document.blocks)?);
            }
        }
    }
    if let Some(class) = &page.python_class {
        for member in &class.members {
            if member.inherited {
                let destination = site.target(
                    route,
                    &ReferenceTarget::Item {
                        item: member.reference.clone(),
                    },
                )?;
                writeln!(
                    output,
                    "- [{}]({}) (inherited)\n",
                    code(&member.item.name),
                    link_url(&destination)
                )
                .unwrap();
                continue;
            }
            output.push_str(&site.heading_aliases(
                route,
                Some(&member.anchor),
                &member.item.name,
                true,
            ));
            anchor(&mut output, &member.anchor);
            writeln!(output, "## {}\n", code(&member.item.name)).unwrap();
            let overloads = match &member.item.language_data {
                Some(ItemLanguageData::Python(data)) => match &data.declaration {
                    PythonDeclaration::Callable {
                        role: PythonCallableRole::Family { overloads },
                        ..
                    } => overloads.as_slice(),
                    _ => &[],
                },
                _ => &[],
            };
            for (index, signature) in super::python::member_signatures(member.item)
                .iter()
                .enumerate()
            {
                if let Some(overload) = overloads.get(index) {
                    output.push_str(&site.heading_aliases(
                        route,
                        Some(&crate::site::python_overload_anchor(&overload.item)),
                        "",
                        true,
                    ));
                    anchor(
                        &mut output,
                        &crate::site::python_overload_anchor(&overload.item),
                    );
                }
                output.push_str(&fence(
                    &super::signatures::signature_for_site(
                        site,
                        &member.item.name,
                        signature,
                        "python",
                    ),
                    "python",
                ));
            }
            output.push_str(&sources(site, member.item));
            if let Some(document) = &member.item.documentation {
                let mut member_renderer = Markdown {
                    site,
                    route,
                    document_route: route,
                    page,
                    resolved: member.resolved,
                    identifiers: BTreeSet::new(),
                    headings: false,
                    heading_offset: 1,
                };
                output.push_str(&member_renderer.blocks(&document.document.blocks)?);
            }
        }
    }
    if let Some(rust) = &page.api_page {
        for section in &rust.sections {
            output.push_str(&site.heading_aliases(
                route,
                Some(&section.anchor),
                &section.title,
                true,
            ));
            anchor(&mut output, &section.anchor);
            let title = if let Some(target) = section
                .implementation
                .and_then(|implementation| implementation.trait_target.as_ref())
            {
                format!(
                    "[{}]({})",
                    escape(&section.title),
                    link_url(&site.target(
                        route,
                        &ReferenceTarget::Item {
                            item: target.clone()
                        }
                    )?)
                )
            } else {
                escape(&section.title)
            };
            writeln!(output, "## {title}\n").unwrap();
            if let Some(implementation) = section.implementation {
                output.push_str(&source_location(
                    site,
                    implementation.source_location.as_ref(),
                ));
                output.push_str(&fence(
                    &super::signatures::expression_for_site(
                        site,
                        &implementation.signature,
                        "rust",
                    ),
                    "rust",
                ));
            }
            if let Some(documentation) = &section.documentation {
                output.push_str(&api_document(site, route, documentation, 2)?);
            }
            for member in &section.members {
                output.push_str(&api_member(site, route, member, 3)?);
            }
        }
    }
    if let Some(concept) = page.concept {
        output.push_str(&concept_links(site, route, concept)?);
    }
    if let Some(identity) = site.routes.iter().find_map(|(identity, path)| {
        let overload = matches!(identity, DocumentIdentity::Item { item }
            if site.overload_anchors.contains_key(item));
        (path == route && !overload).then_some(identity)
    }) && let DocumentIdentity::Item { item } = identity
    {
        for concept in site
            .workspace
            .concepts
            .values()
            .filter(|concept| concept.members.contains(item))
        {
            output.push_str(&concept_links(site, route, concept)?);
        }
    }
    if page.document.is_none()
        && page.item.is_none()
        && page.concept.is_none()
        && !articles_index
        && site.home(route).is_none()
    {
        for (path, candidate) in &site.pages {
            if candidate.visible
                && path != site.canonical_route(route)
                && !site.release_aliases.contains_key(path)
                && if page.owner.is_none() && route == "index.html" {
                    candidate
                        .owner
                        .as_deref()
                        .is_none_or(|id| site.current_package(id))
                } else {
                    page.owner.is_none() || candidate.owner == page.owner
                }
            {
                writeln!(
                    output,
                    "- [{}]({})",
                    escape(&candidate.title),
                    link_url(&site.url(route, path))
                )
                .unwrap();
            }
        }
    }
    Ok(format!("{}\n", output.trim_end()))
}

fn api_member(
    site: &Site<'_>,
    route: &str,
    member: &super::members::ApiMember<'_>,
    level: usize,
) -> Result<String, SiteError> {
    let mut output = String::new();
    output.push_str(&site.heading_aliases(route, Some(&member.anchor), &member.item.name, true));
    anchor(&mut output, &member.anchor);
    writeln!(
        output,
        "{} {}\n",
        "#".repeat(level),
        code(&member.item.name)
    )
    .unwrap();
    for signature in &member.item.signatures {
        output.push_str(&fence(
            &super::signatures::signature_for_site(
                site,
                &member.item.name,
                &signature.signature,
                &site.workspace.packages[&member.reference.package].ecosystem,
            ),
            &site.workspace.packages[&member.reference.package].ecosystem,
        ));
    }
    output.push_str(&sources(site, member.item));
    output.push_str(&api_document(site, route, member, level)?);
    for child in &member.children {
        output.push_str(&api_member(site, route, child, level + 1)?);
    }
    Ok(output)
}

fn api_document(
    site: &Site<'_>,
    route: &str,
    member: &super::members::ApiMember<'_>,
    level: usize,
) -> Result<String, SiteError> {
    let mut output = String::new();
    if let Some(document) = &member.item.documentation {
        let page = &site.embedded_pages[&member.reference];
        let mut renderer = Markdown {
            site,
            route,
            document_route: route,
            page,
            resolved: member.resolved,
            identifiers: BTreeSet::new(),
            headings: true,
            heading_offset: level,
        };
        output.push_str(&renderer.blocks(&document.document.blocks)?);
    }
    Ok(output)
}

fn concept_links(site: &Site<'_>, route: &str, concept: &Concept) -> Result<String, SiteError> {
    let label = if concept.kind == ConceptKind::Equivalent {
        "Same API in"
    } else {
        "Related API"
    };
    let mut output = format!(
        "{}## {label}\n\n",
        site.heading_aliases(route, None, label, true)
    );
    for item in &concept.members {
        let target = site
            .routes
            .get(&DocumentIdentity::Item { item: item.clone() })
            .ok_or(SiteError::Evidence)?;
        if target == route {
            continue;
        }
        let package = &site.workspace.packages[&item.package];
        let name = if package.ecosystem == "python" {
            &site.pages[target].title
        } else {
            &package.items[&item.item].qualified_name
        };
        writeln!(
            output,
            "- [{}: {}]({})",
            escape(&package.name),
            code(name),
            link_url(&site.url(route, target))
        )
        .unwrap();
    }
    output.push('\n');
    Ok(output)
}

struct Markdown<'a, 'b> {
    site: &'a Site<'b>,
    route: &'a str,
    document_route: &'a str,
    page: &'a PageModel<'b>,
    resolved: Option<&'a ResolvedDocument>,
    identifiers: BTreeSet<String>,
    headings: bool,
    heading_offset: usize,
}

impl Markdown<'_, '_> {
    fn heading(
        &mut self,
        level: usize,
        attributes: &Attributes,
        inlines: &[Inline],
        span: Option<SourceSpan>,
    ) -> Result<String, SiteError> {
        let mut output = String::new();
        let panel = span.is_none();
        if self.headings || panel {
            let label = super::html::plain(inlines);
            let identifier = if panel || level + self.heading_offset > 1 {
                Some(super::anchors::heading_id(
                    &mut self.identifiers,
                    self.page.anchor_prefix.as_deref(),
                    attributes,
                    &label,
                ))
            } else {
                attributes.identifier.as_ref().map(|id| id.value.clone())
            };
            output.push_str(&self.site.heading_aliases(
                self.route,
                identifier.as_deref(),
                &label,
                true,
            ));
            if let Some(identifier) = &identifier {
                anchor(&mut output, identifier);
            }
        }
        let section_number = span
            .filter(|_| self.headings)
            .and_then(|span| self.page.section_number(span));
        let prefix = match section_number {
            Some(Some(number)) => format!("{number} "),
            Some(None) => String::new(),
            None => self
                .site
                .local_cross_reference_label(
                    self.resolved,
                    attributes.identifier.as_ref().map(|id| id.value.as_str()),
                )
                .map_or_else(String::new, |label| format!("{}: ", escape(&label))),
        };
        writeln!(
            output,
            "{} {prefix}{}\n",
            "#".repeat((level + self.heading_offset).clamp(1, 6)),
            self.inlines(inlines)?
        )
        .unwrap();
        Ok(output)
    }

    fn tabset(&mut self, attributes: &Attributes, blocks: &[Block]) -> Result<String, SiteError> {
        let mut output = String::new();
        if let Some(id) = &attributes.identifier {
            anchor(&mut output, &id.value);
        }
        let level = blocks
            .iter()
            .filter_map(|block| match block {
                Block::Heading { level, .. } => Some(*level),
                _ => None,
            })
            .min();
        let mut start = 0;
        for (index, block) in blocks.iter().enumerate() {
            if let Block::Heading {
                level: heading_level,
                attributes,
                inlines,
                ..
            } = block
                && Some(*heading_level) == level
            {
                output.push_str(&self.blocks(&blocks[start..index])?);
                output.push_str(&self.heading(*heading_level, attributes, inlines, None)?);
                start = index + 1;
            }
        }
        output.push_str(&self.blocks(&blocks[start..])?);
        Ok(output)
    }

    fn api_documentation(
        &self,
        reference: &ItemReference,
        selection: &[ItemReference],
        identifier: &str,
        level: usize,
    ) -> Result<String, SiteError> {
        let item = &self.site.workspace.packages[&reference.package].items[&reference.item];
        let target = self.site.target(
            self.route,
            &ReferenceTarget::Item {
                item: reference.clone(),
            },
        )?;
        let mut output = String::new();
        output.push_str(&self.site.heading_aliases(
            self.route,
            Some(identifier),
            &item.qualified_name,
            true,
        ));
        anchor(&mut output, identifier);
        writeln!(
            output,
            "{} [{}]({})\n",
            "#".repeat(level),
            code(&item.qualified_name),
            link_url(&target)
        )
        .unwrap();
        for reference in selection {
            let (document_route, page) = self.site.api_page(reference)?;
            let item = page.item.ok_or(SiteError::Evidence)?;
            for signature in super::html::julia_documentation_signatures(item) {
                output.push_str(&fence(
                    &super::signatures::signature_for_site(
                        self.site,
                        &item.name,
                        &signature.signature,
                        "julia",
                    ),
                    "julia",
                ));
            }
            output.push_str(&sources(self.site, item));
            if let Some(document) = page.document {
                let mut renderer = Markdown {
                    site: self.site,
                    route: self.route,
                    document_route,
                    page,
                    resolved: page.resolved,
                    identifiers: BTreeSet::new(),
                    headings: false,
                    heading_offset: level,
                };
                output.push_str(&renderer.blocks(&document.document.blocks)?);
            }
        }
        Ok(output)
    }

    fn reference(&self, kind: ReferenceKind, spelling: &str) -> Result<String, SiteError> {
        let target = &self
            .resolved
            .and_then(|d| {
                d.references
                    .iter()
                    .find(|r| r.kind == kind && r.spelling == spelling)
            })
            .ok_or(SiteError::Evidence)?
            .target;
        if self.document_route != self.route
            && let ReferenceTarget::Anchor { fragment } = target
        {
            let fragment = self
                .page
                .anchor_prefix
                .as_ref()
                .map_or_else(|| fragment.clone(), |prefix| format!("{prefix}-{fragment}"));
            return Ok(format!(
                "{}#{}",
                self.site.url(self.route, self.document_route),
                crate::site::encode(&fragment)
            ));
        }
        if let ReferenceTarget::Anchor { fragment } = target
            && let Some(prefix) = &self.page.anchor_prefix
        {
            return Ok(format!(
                "#{}",
                crate::site::encode(&format!("{prefix}-{fragment}"))
            ));
        }
        self.site.target(self.route, target)
    }

    fn inlines(&self, nodes: &[Inline]) -> Result<String, SiteError> {
        let mut output = String::new();
        for node in nodes {
            match node {
                Inline::Text { value, .. } => output.push_str(&escape(value)),
                Inline::Space { .. } | Inline::SoftBreak { .. } => output.push(' '),
                Inline::HardBreak { .. } => output.push_str("  \n"),
                Inline::NonbreakingSpace { .. } => output.push('\u{a0}'),
                Inline::Computed {
                    language,
                    expression,
                    span,
                } => {
                    if let Some(value) = super::computed(self.page, *span)? {
                        output.push_str(&escape(&value));
                    } else {
                        output.push_str(&code(&format!("{{{language}}} {expression}")));
                    }
                }
                Inline::Code { value, .. } => output.push_str(&code(value)),
                Inline::Math { latex, .. } => write!(output, "${latex}$").unwrap(),
                Inline::Emphasis { inlines, .. } => {
                    write!(output, "*{}*", self.inlines(inlines)?).unwrap()
                }
                Inline::Strong { inlines, .. } => {
                    write!(output, "**{}**", self.inlines(inlines)?).unwrap()
                }
                Inline::Strikeout { inlines, .. } => {
                    write!(output, "~~{}~~", self.inlines(inlines)?).unwrap()
                }
                Inline::Styled {
                    style: crate::ir::InlineStyle::Keyboard,
                    inlines,
                    ..
                } => {
                    output.push_str(&code(&crate::documents::inline_text(inlines)));
                }
                Inline::Styled {
                    style: InlineStyle::Aside,
                    inlines,
                    ..
                } => {
                    write!(output, "({})", self.inlines(inlines)?).unwrap();
                }
                Inline::Styled {
                    style:
                        InlineStyle::Conditional(ContentVisibility {
                            markdown: false, ..
                        }),
                    ..
                } => {}
                Inline::Styled { inlines, .. } => output.push_str(&self.inlines(inlines)?),
                Inline::Citation { raw, inlines, .. } => {
                    if inlines.is_empty() {
                        output.push_str(&escape(raw));
                    } else {
                        output.push_str(&self.inlines(inlines)?);
                    }
                }
                Inline::Link {
                    inlines,
                    target,
                    attributes,
                    ..
                } => {
                    if crate::documents::footnotes::reference_role(attributes)
                        == Some("doc-noteref")
                        && let Some(id) = &attributes.identifier
                    {
                        write!(output, "<a id=\"{}\"></a>", super::html::escape(&id.value))
                            .unwrap();
                    }
                    write!(
                        output,
                        "[{}]({})",
                        self.inlines(inlines)?,
                        link_url(&self.reference(ReferenceKind::Link, target)?)
                    )
                    .unwrap();
                }
                Inline::Image { alt, target, .. } => write!(
                    output,
                    "![{}]({})",
                    self.inlines(alt)?,
                    link_url(&self.reference(ReferenceKind::Image, target)?)
                )
                .unwrap(),
                Inline::AutoLink { target, .. } => write!(
                    output,
                    "[{}]({})",
                    escape(target),
                    link_url(&self.reference(ReferenceKind::Link, target)?)
                )
                .unwrap(),
                Inline::SemanticReference { target, .. } => write!(
                    output,
                    "[{}]({})",
                    code(target),
                    link_url(&self.reference(ReferenceKind::Semantic, target)?)
                )
                .unwrap(),
                Inline::CrossReference {
                    key, number_only, ..
                } => {
                    let text = escape(&self.site.cross_reference_label(
                        self.resolved,
                        key,
                        *number_only,
                    )?);
                    if self.page.crossref().hyperlink == Some(false) {
                        output.push_str(&text);
                    } else {
                        let href = self.reference(ReferenceKind::CrossReference, key)?;
                        write!(output, "[{text}]({})", link_url(&href)).unwrap();
                    }
                }
                Inline::Unsupported { raw, .. } => output.push_str(&code(raw)),
            }
        }
        Ok(output)
    }

    fn blocks(&mut self, nodes: &[Block]) -> Result<String, SiteError> {
        let mut output = String::new();
        let mut authored_heading = 1;
        let mut iter = nodes.iter().peekable();
        while let Some(node) = iter.next() {
            // Retain comments alongside the numbered explanations in plain Markdown.
            let annotations =
                super::annotations::pair(self.page.document, node, iter.peek().copied());
            if super::annotations::visibility(node).is_some_and(|v| !v.markdown) {
                if annotations.is_some() {
                    iter.next();
                }
                continue;
            }
            let removed = annotations.filter(|notes| notes.mode == "none");
            let display_source = removed.as_ref().map(|notes| notes.source.as_str());
            match node {
                Block::Embed { target, kind, .. } => output.push_str(&self.embed(target, kind)?),
                Block::ApiDocumentation {
                    item,
                    selection,
                    identifier,
                    ..
                } => {
                    output.push_str(&self.api_documentation(
                        item,
                        selection,
                        identifier,
                        (authored_heading + self.heading_offset + 1).min(6),
                    )?);
                }
                Block::Component {
                    attributes, blocks, ..
                } => {
                    if let Some(identifier) = &attributes.identifier {
                        anchor(&mut output, &identifier.value);
                    }
                    output.push_str(&self.blocks(blocks)?);
                }
                Block::Tabset {
                    attributes, blocks, ..
                } => output.push_str(&self.tabset(attributes, blocks)?),
                Block::Container {
                    kind: DocumentContainerKind::Theorem { proof, named },
                    identifier,
                    blocks,
                    ..
                } => {
                    let (name, body) = super::theorem_parts(*named, blocks)?;
                    let label = if *proof {
                        "Proof".to_owned()
                    } else {
                        self.site
                            .local_cross_reference_label(self.resolved, identifier.as_deref())
                            .ok_or(SiteError::Evidence)?
                    };
                    if let Some(id) = identifier {
                        anchor(&mut output, id);
                    }
                    write!(output, "**{}**", escape(&label)).unwrap();
                    if !name.is_empty() {
                        write!(output, " ({})", self.inlines(name)?).unwrap();
                    }
                    output.push_str("\n\n");
                    output.push_str(&self.blocks(body)?);
                    if *proof {
                        output.push_str("□\n\n");
                    }
                }
                Block::Container {
                    kind:
                        kind @ (DocumentContainerKind::CaptionedTable { location }
                        | DocumentContainerKind::AuthoredFigure {
                            caption: true,
                            location,
                            ..
                        }),
                    identifier,
                    blocks,
                    ..
                } => {
                    let is_table = matches!(kind, DocumentContainerKind::CaptionedTable { .. });
                    let location = if is_table {
                        location
                            .or_else(|| self.page.guide.as_ref()?.table_location)
                            .or(Some(CaptionLocation::Top))
                    } else {
                        location.or_else(|| self.page.guide.as_ref()?.figure_location)
                    };
                    if let Some(id) = identifier {
                        anchor(&mut output, id);
                    }
                    let (body, caption) = crate::documents::tables::split_panel(blocks);
                    let start = output.len();
                    output.push_str(&self.blocks(body)?);
                    let text = self.numbered_caption(identifier.as_deref(), caption)?;
                    super::outputs::place(&mut output, start, &text, location);
                }
                Block::Container {
                    kind: DocumentContainerKind::TablePanel { location, .. },
                    identifier,
                    blocks,
                    ..
                } => {
                    let id = identifier.as_deref().ok_or(SiteError::Evidence)?;
                    anchor(&mut output, id);
                    let start = output.len();
                    let (tables, caption) = crate::documents::tables::split_panel(blocks);
                    for (index, block) in tables.iter().enumerate() {
                        let (child, table) =
                            crate::documents::tables::subtable(block).ok_or(SiteError::Evidence)?;
                        if let Some(child) = child {
                            anchor(&mut output, child);
                        }
                        let letter = self.page.crossref().panel(index);
                        self.table(&mut output, table, Some(format!("**({letter})**")))?;
                    }
                    let text = self.numbered_caption(Some(id), caption)?;
                    super::outputs::place(
                        &mut output,
                        start,
                        &text,
                        location.or_else(|| self.page.guide.as_ref()?.table_location),
                    );
                }
                Block::Container {
                    kind: DocumentContainerKind::CrossReference,
                    identifier: Some(id),
                    blocks,
                    ..
                } if matches!(blocks.as_slice(), [Block::Table { .. }]) => {
                    anchor(&mut output, id);
                    let prefix = self
                        .site
                        .local_cross_reference_label(self.resolved, Some(id))
                        .map(|label| {
                            let delim = self.page.crossref().delimiter.as_deref().unwrap_or("");
                            format!("**{}**{}", escape(&label), escape(delim))
                        });
                    self.table(&mut output, &blocks[0], prefix)?;
                }
                Block::Container {
                    kind: DocumentContainerKind::DefinitionList,
                    identifier,
                    blocks,
                    ..
                } => {
                    if let Some(identifier) = identifier {
                        anchor(&mut output, identifier);
                    }
                    for block in blocks {
                        let content = self.blocks(std::slice::from_ref(block))?;
                        match block {
                            Block::Container {
                                kind: DocumentContainerKind::DefinitionTerm,
                                ..
                            } => writeln!(output, "{}", content.trim_end()).unwrap(),
                            Block::Container {
                                kind: DocumentContainerKind::Definition,
                                ..
                            } => {
                                let mut lines = content.trim_end().lines();
                                writeln!(output, ":   {}", lines.next().unwrap_or("")).unwrap();
                                for line in lines {
                                    if line.is_empty() {
                                        output.push('\n');
                                    } else {
                                        writeln!(output, "    {line}").unwrap();
                                    }
                                }
                                output.push('\n');
                            }
                            _ => output.push_str(&content),
                        }
                    }
                }
                Block::Container {
                    kind: DocumentContainerKind::GeneratedOutput,
                    identifier,
                    blocks,
                    span,
                } => {
                    if let Some(id) = identifier {
                        anchor(&mut output, id);
                    }
                    let options = self.page.prepared_cell(*span).map(|p| &p.options);
                    let start = output.len();
                    let location = options.and_then(|o| o.presentation.as_ref()?.figure_location);
                    let mut figures = 0;
                    for block in blocks {
                        if let Block::CodeBlock { source, .. } = block {
                            output.push_str(&fence(source, "text"));
                        } else {
                            if let Block::Paragraph { inlines, .. } = block
                                && let [Inline::Image { attributes, .. }] = inlines.as_slice()
                            {
                                if let Some(id) = &attributes.identifier {
                                    anchor(&mut output, &id.value);
                                }
                                let panel_start = output.len();
                                output.push_str(&self.blocks(std::slice::from_ref(block))?);
                                if let Some(caption) = options.and_then(|o| {
                                    super::outputs::subcaption(self.page.crossref(), o, figures)
                                }) {
                                    super::outputs::place(
                                        &mut output,
                                        panel_start,
                                        &format!("{}\n\n", escape(&caption)),
                                        location,
                                    );
                                }
                                figures += 1;
                            } else {
                                output.push_str(&self.blocks(std::slice::from_ref(block))?);
                            }
                        }
                    }
                    if figures > 0
                        && let Some(caption) = options.and_then(|o| o.fig_cap.value.as_ref())
                    {
                        super::outputs::place(
                            &mut output,
                            start,
                            &format!("{}\n\n", escape(caption)),
                            location,
                        );
                    }
                }
                Block::Container {
                    kind,
                    identifier,
                    blocks,
                    ..
                } => {
                    if matches!(
                        kind,
                        DocumentContainerKind::Conditional {
                            markdown: false,
                            ..
                        }
                    ) {
                        continue;
                    }
                    if *kind == DocumentContainerKind::QmdFootnotes && blocks.is_empty() {
                        continue;
                    }
                    if let Some(identifier) = identifier {
                        anchor(&mut output, identifier);
                    }
                    if *kind == DocumentContainerKind::CrossReference && blocks.is_empty() {
                        continue;
                    }
                    if let Some(label) = self
                        .site
                        .local_cross_reference_label(self.resolved, identifier.as_deref())
                    {
                        writeln!(output, "**{}**\n", escape(&label)).unwrap();
                    }
                    if *kind == DocumentContainerKind::QmdFootnotes {
                        output.push_str("## Notes\n\n");
                    }
                    if let DocumentContainerKind::QmdFootnote { number } = kind {
                        writeln!(output, "**{number}.**\n").unwrap();
                    }
                    if *kind == DocumentContainerKind::MarginNote {
                        for line in self.blocks(blocks)?.trim_end().lines() {
                            writeln!(output, "> {line}").unwrap();
                        }
                        output.push('\n');
                    } else {
                        output.push_str(&self.blocks(blocks)?);
                    }
                }
                Block::DisplayMath { latex, .. } => write!(output, "$$\n{latex}\n$$\n\n").unwrap(),
                Block::Paragraph { inlines, .. } => {
                    write!(output, "{}\n\n", self.inlines(inlines)?).unwrap()
                }
                Block::Heading {
                    level,
                    attributes,
                    inlines,
                    span,
                } => {
                    authored_heading = *level;
                    output.push_str(&self.heading(*level, attributes, inlines, Some(*span))?);
                }
                Block::BlockQuote { blocks, .. } | Block::Callout { blocks, .. } => {
                    let mut body = blocks.as_slice();
                    if let Block::Callout { attributes, .. } = node {
                        use super::callout::{Title, split};
                        let (title, rest) = split(attributes, blocks);
                        body = rest;
                        let mut text = String::new();
                        if let Some(id) = &attributes.identifier {
                            anchor(&mut output, &id.value);
                            if let Some(label) = self
                                .site
                                .local_cross_reference_label(self.resolved, Some(&id.value))
                            {
                                text = escape(&label);
                            }
                        }
                        if let Some(title) = title {
                            if !text.is_empty() {
                                text.push_str(&escape(self.page.crossref().delimiter()));
                                text.push(' ');
                            }
                            text.push_str(&match title {
                                Title::Text(value) => escape(value),
                                Title::Heading(attrs, inlines) => {
                                    let identifier = super::anchors::heading_id(
                                        &mut self.identifiers,
                                        self.page.anchor_prefix.as_deref(),
                                        attrs,
                                        &super::html::plain(inlines),
                                    );
                                    anchor(&mut output, &identifier);
                                    self.inlines(inlines)?
                                }
                            });
                        }
                        if !text.is_empty() {
                            writeln!(output, "> **{text}**\n>").unwrap();
                        }
                    }
                    for line in self.blocks(body)?.trim_end().lines() {
                        writeln!(output, "> {line}").unwrap();
                    }
                    output.push('\n');
                }
                Block::List { ordered, items, .. } => {
                    for (index, item) in items.iter().enumerate() {
                        let marker = if *ordered {
                            format!("{}. ", index + 1)
                        } else {
                            "- ".into()
                        };
                        let checked = item
                            .checked
                            .map(|checked| if checked { "[x] " } else { "[ ] " })
                            .unwrap_or("");
                        let content = self.blocks(&item.blocks)?;
                        let mut lines = content.trim_end().lines();
                        writeln!(output, "{marker}{checked}{}", lines.next().unwrap_or(""))
                            .unwrap();
                        let indent = " ".repeat(marker.len());
                        for line in lines {
                            writeln!(output, "{indent}{line}").unwrap();
                        }
                    }
                    output.push('\n');
                }
                Block::ThematicBreak { .. } => output.push_str("---\n\n"),
                Block::CodeBlock {
                    source,
                    language,
                    presentation,
                    ..
                } => output.push_str(&named_fence(
                    display_source.unwrap_or(source),
                    language.as_deref().unwrap_or(""),
                    presentation.as_deref().and_then(|p| p.filename.as_deref()),
                )),
                Block::CodeCell(cell) => output.push_str(&self.cell(cell, display_source, None)?),
                table @ Block::Table { .. } => self.table(&mut output, table, None)?,
                Block::Unsupported { raw, .. } => output.push_str(&fence(raw, "text")),
            }
            if removed.is_some() {
                let list = iter.next().expect("paired annotation list");
                self.blocks(std::slice::from_ref(list))?;
            }
        }
        Ok(output)
    }

    fn table(
        &mut self,
        output: &mut String,
        table: &Block,
        prefix: Option<String>,
    ) -> Result<(), SiteError> {
        let Block::Table {
            caption,
            rows,
            alignments,
            layout,
            span,
        } = table
        else {
            return Err(SiteError::Evidence);
        };
        let location = layout
            .as_ref()
            .and_then(|l| l.location)
            .or_else(|| self.page.guide.as_ref()?.table_location);
        let mut text = prefix.unwrap_or_default();
        if !caption.is_empty() {
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(self.inlines(caption)?.trim_end());
        }
        let start = output.len();
        if layout.is_some()
            && (rows.iter().filter(|row| row.header).count() > 1
                || rows.iter().flat_map(|row| &row.cells).any(|cell| {
                    !matches!(cell.blocks.as_slice(), [] | [Block::Paragraph { .. }])
                        || cell.layout.as_ref().is_some_and(|layout| {
                            layout.row_span.get() > 1 || layout.column_span.get() > 1
                        })
                }))
        {
            // Pipe tables cannot represent block content or merged
            // cells. Keep row and cell boundaries as nested lists.
            let list = Block::List {
                ordered: false,
                span: *span,
                items: rows
                    .iter()
                    .map(|row| crate::ir::ListItem {
                        checked: None,
                        span: row.span,
                        blocks: vec![Block::List {
                            ordered: false,
                            span: row.span,
                            items: row
                                .cells
                                .iter()
                                .map(|cell| crate::ir::ListItem {
                                    checked: None,
                                    span: cell.span,
                                    blocks: cell.blocks.clone(),
                                })
                                .collect(),
                        }],
                    })
                    .collect(),
            };
            output.push_str(&self.blocks(&[list])?);
        } else {
            if layout.is_some()
                && let Some(first) = rows.first().filter(|row| !row.header)
            {
                writeln!(output, "| {} |", vec![""; first.cells.len()].join(" | ")).unwrap();
                self.table_separator(output, first.cells.len(), alignments);
            }
            for (index, row) in rows.iter().enumerate() {
                let mut cells = Vec::new();
                for cell in &row.cells {
                    cells.push(
                        self.blocks(&cell.blocks)?
                            .trim()
                            .replace('\n', "<br>")
                            .replace('|', "\\|"),
                    );
                }
                writeln!(output, "| {} |", cells.join(" | ")).unwrap();
                if index == 0 && (layout.is_none() || row.header) {
                    if layout.is_some() {
                        self.table_separator(output, row.cells.len(), alignments);
                    } else {
                        writeln!(output, "| {} |", vec!["---"; row.cells.len()].join(" | "))
                            .unwrap();
                    }
                }
            }
            output.push('\n');
        }
        if !text.is_empty() {
            text.push_str("\n\n");
            super::outputs::place(
                output,
                start,
                &text,
                location.or(Some(CaptionLocation::Top)),
            );
        }
        Ok(())
    }

    fn numbered_caption(&self, id: Option<&str>, caption: &[Inline]) -> Result<String, SiteError> {
        let mut text = String::new();
        if let Some(label) = self.site.local_cross_reference_label(self.resolved, id) {
            write!(text, "**{}**", escape(&label)).unwrap();
            if !caption.is_empty() {
                text.push_str(&escape(self.page.crossref().delimiter()));
                text.push(' ');
            }
        }
        writeln!(text, "{}\n", self.inlines(caption)?.trim_end()).unwrap();
        Ok(text)
    }

    fn table_separator(
        &self,
        output: &mut String,
        columns: usize,
        alignments: &[crate::ir::TableAlignment],
    ) {
        use crate::ir::TableAlignment;
        let markers: Vec<_> = (0..columns)
            .map(|column| match alignments.get(column) {
                Some(TableAlignment::Left) => ":---",
                Some(TableAlignment::Center) => ":---:",
                Some(TableAlignment::Right) => "---:",
                _ => "---",
            })
            .collect();
        writeln!(output, "| {} |", markers.join(" | ")).unwrap();
    }

    fn embed(&mut self, target: &str, kind: &EmbedKind) -> Result<String, SiteError> {
        use super::embeds::{self, Selection};
        if let EmbedKind::Video { title, .. } = kind {
            let url = self.reference(ReferenceKind::Link, target)?;
            return Ok(format!("[{}]({})\n\n", escape(title), link_url(&url)));
        }
        match embeds::select(self.site, self.resolved, target)? {
            Selection::Notebook(cells) => {
                let mut md = String::new();
                for cell in cells {
                    let (source, output) = embeds::visibility(kind, &cell.outputs);
                    if source {
                        md.push_str(&fence(&cell.source, &cell.language));
                    }
                    if output {
                        for value in &cell.outputs {
                            match value {
                                NotebookOutput::Text { text } => md.push_str(&fence(text, "text")),
                                NotebookOutput::Image { media_type, data } => writeln!(
                                    md,
                                    "![Notebook output](data:{media_type};base64,{data})\n"
                                )
                                .unwrap(),
                            }
                        }
                    }
                }
                Ok(md)
            }
            Selection::Page {
                route,
                page,
                ordinal,
            } => {
                let mut renderer = Markdown {
                    page,
                    resolved: page.resolved,
                    document_route: route,
                    identifiers: BTreeSet::new(),
                    headings: false,
                    ..*self
                };
                renderer.cell(&page.cells[ordinal].cell, None, Some(kind))
            }
        }
    }

    fn cell(
        &mut self,
        cell: &CodeCell,
        display_source: Option<&str>,
        embed: Option<&EmbedKind>,
    ) -> Result<String, SiteError> {
        let (mut view, options) = if let Some(executed) = self.page.executed {
            let record = executed
                .record()
                .cell_at(cell.span)
                .ok_or(SiteError::Evidence)?;
            (
                super::present_cell(&executed.record().page, record)
                    .map_err(|_| SiteError::Evidence)?,
                Some(&record.options),
            )
        } else if let Some(prepared) = self.page.prepared_cell(cell.span) {
            (
                super::present_prepared_cell(self.page.mode, prepared),
                Some(&prepared.options),
            )
        } else {
            return Ok(named_fence(
                display_source.unwrap_or(&cell.source),
                cell.language.as_deref().unwrap_or(""),
                cell.presentation().filename.as_deref(),
            ));
        };
        let mut output = String::new();
        if let Some(kind) = embed {
            super::embeds::restrict(&mut view, kind);
        }
        let label = options
            .and_then(|options| options.label.value.as_ref())
            .or_else(|| cell.identifier.as_ref().map(|s| &s.value))
            .filter(|_| embed.is_none());
        let mut source = view.source.map(|source| {
            named_fence(
                &display_source
                    .map(str::to_owned)
                    .unwrap_or_else(|| source.iter().map(|s| s.text.as_str()).collect()),
                cell.language.as_deref().unwrap_or(""),
                cell.presentation().filename.as_deref(),
            )
        });
        if let Some(listing) = super::outputs::listing(
            self.page.crossref(),
            self.site,
            self.resolved,
            cell,
            embed.is_some(),
        ) {
            if let Some(id) = listing.id {
                anchor(&mut output, id);
            }
            if let Some(code) = source.take() {
                write!(output, "**{}**\n\n{code}", escape(&listing.title)).unwrap();
            }
        }
        let number = self
            .site
            .local_cross_reference_label(self.resolved, label.map(String::as_str));
        if let (Some(label), Some(number)) = (label, number.as_deref()) {
            anchor(&mut output, label);
            if cell.subtables.is_empty() {
                writeln!(output, "**{}**\n", escape(number)).unwrap();
            }
        }
        if let Some(code) = source {
            output.push_str(&code);
        }
        let mut tables = super::outputs::TableCaptions::new(
            self.page.crossref(),
            options,
            cell,
            embed.is_some(),
        );
        let start = output.len();
        let settings = options.and_then(|o| o.presentation.as_deref());
        let location = settings.and_then(|s| s.figure_location);
        let mut figures = 0;
        for record in view.outputs {
            let executed = self.page.executed.ok_or(SiteError::Evidence)?;
            if let Some(representation) =
                executed.representation(record.owning_cell, record.slot, 0)
            {
                match representation {
                    ValidatedRepresentationRef::Text(text) => output.push_str(&fence(text, "text")),
                    ValidatedRepresentationRef::Markdown(value) => {
                        output.push_str(&self.blocks(&tables.markdown(value.blocks()))?)
                    }
                    ValidatedRepresentationRef::Html(value) => {
                        output.push_str(&self.html_nodes(&tables.html(value.nodes()))?);
                        output.push_str("\n\n");
                    }
                    ValidatedRepresentationRef::Asset(asset) => {
                        let url = self.site.url(
                            self.route,
                            &self.site.asset_route(&asset.reference.fingerprint.value)?,
                        );
                        let alt = options
                            .and_then(|o| o.fig_alt.value.as_deref())
                            .unwrap_or("");
                        if let Some(id) = cell.subfigures.get(figures).filter(|_| embed.is_none()) {
                            anchor(&mut output, id);
                        }
                        let panel_start = output.len();
                        writeln!(output, "![{}]({})\n", escape(alt), link_url(&url)).unwrap();
                        if let Some(caption) = options.and_then(|o| {
                            super::outputs::subcaption(self.page.crossref(), o, figures)
                        }) {
                            super::outputs::place(
                                &mut output,
                                panel_start,
                                &format!("{}\n\n", escape(&caption)),
                                location,
                            );
                        }
                        figures += 1;
                    }
                }
            } else if let CellOutputKind::Error {
                name,
                message,
                traceback,
            } = &record.output.kind
            {
                output.push_str(&fence(
                    &format!("{name}: {message}\n{}", traceback.join("\n")),
                    "text",
                ));
            } else {
                output.push_str("Unsupported cell output\n\n");
            }
        }
        if let Some(caption) = tables.group_caption(number) {
            super::outputs::place(
                &mut output,
                start,
                &format!("{}\n\n", escape(&caption)),
                settings.and_then(|s| s.table_location),
            );
        }
        if figures > 0
            && let Some(caption) = options.and_then(|o| o.fig_cap.value.as_ref())
        {
            super::outputs::place(
                &mut output,
                start,
                &format!("{}\n\n", escape(caption)),
                location,
            );
        }
        Ok(output)
    }

    fn html_nodes(&self, nodes: &[HtmlNode]) -> Result<String, SiteError> {
        let mut output = String::new();
        for node in nodes {
            match node {
                HtmlNode::Text(value) => output.push_str(&super::html::escape(value)),
                HtmlNode::Element {
                    name,
                    attributes,
                    children,
                } => {
                    write!(output, "<{name}").unwrap();
                    for (key, value) in attributes {
                        let value = match value {
                            HtmlAttribute::Text(value) => value.clone(),
                            HtmlAttribute::Asset(asset) => self.site.url(
                                self.route,
                                &self.site.asset_route(&asset.reference.fingerprint.value)?,
                            ),
                        };
                        write!(output, " {key}=\"{}\"", super::html::escape(&value)).unwrap();
                    }
                    output.push('>');
                    output.push_str(&self.html_nodes(children)?);
                    if !matches!(name.as_str(), "br" | "hr" | "img") {
                        write!(output, "</{name}>").unwrap();
                    }
                }
            }
        }
        Ok(output)
    }
}

fn sources(site: &Site<'_>, item: &Item) -> String {
    source_location(site, item.source_location.as_ref())
}

fn source_location(site: &Site<'_>, source: Option<&SourceLocation>) -> String {
    let mut output = String::new();
    if let Some(source) = source {
        let target = ReferenceTarget::Repository {
            repository: source.repository.clone(),
            path: source.path.clone(),
            directory: false,
            deferred: false,
            fragment: None,
        };
        if let Some(url) = crate::validation::repository_target_url(site.workspace, &target) {
            writeln!(output, "[Source]({})\n", link_url(&url)).unwrap();
        }
    }
    output
}

fn anchor(output: &mut String, id: &str) {
    writeln!(output, "<a id=\"{}\"></a>\n", super::html::escape(id)).unwrap();
}
pub(super) fn escape(value: &str) -> String {
    value
        .chars()
        .flat_map(|ch| {
            if matches!(
                ch,
                '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '#' | '|'
            ) {
                vec!['\\', ch]
            } else {
                vec![ch]
            }
        })
        .collect()
}
pub(super) fn link_url(value: &str) -> String {
    format!("<{}>", value.replace('<', "%3C").replace('>', "%3E"))
}
fn code(value: &str) -> String {
    let ticks = "`".repeat(value.split(|ch| ch != '`').map(str::len).max().unwrap_or(0) + 1);
    let pad = if value.starts_with('`')
        || value.ends_with('`')
        || value.starts_with(' ')
        || value.ends_with(' ')
    {
        " "
    } else {
        ""
    };
    format!("{ticks}{pad}{value}{pad}{ticks}")
}
fn named_fence(source: &str, language: &str, filename: Option<&str>) -> String {
    let block = fence(source, language);
    match filename {
        Some(name) => format!("**{}**\n\n{block}", escape(name)),
        None => block,
    }
}

fn fence(source: &str, language: &str) -> String {
    let ticks = "`".repeat(
        (source
            .split(|ch| ch != '`')
            .map(str::len)
            .max()
            .unwrap_or(0)
            + 1)
        .max(3),
    );
    format!(
        "{ticks}{language}\n{}{ticks}\n\n",
        if source.ends_with('\n') {
            source.to_owned()
        } else {
            format!("{source}\n")
        }
    )
}
