# Navigation

Choose the order and groups readers see in the sidebar, and use navbar sections
for distinct parts of your site. You can arrange pages without renaming their
source files or changing their URLs.

## Start with an ordered sidebar

Add `presentation.sidebar` to your configuration. This example keeps the first
pages in a fixed order and places troubleshooting in a group that starts closed:

```yaml
presentation:
  sidebar:
    - text: Introduction
      items:
        - text: Project overview
          link: docs/guide/index.md
        - text: Getting started
          link: docs/guide/quick-start.md
        - link: docs/guide/installation.md
    - text: Advanced
      collapsed: true
      items:
        - text: Troubleshooting
          link: docs/guide/diagnostics.md
```

Use repository-relative `.md` or `.qmd` paths for source files, such as
`docs/guide/index.md`. You can also link to a generated HTML route, such as
`guide/index.html`. The Installation link uses the page title.
Set `text` to give a link a custom label, as with **Project overview**. The
current page's group opens automatically.

## Breadcrumbs and previous and next links

Nested guide pages show their sidebar path above the title. For example,
the sidebar above gives the second page the path **Introduction** ›
**Getting started**. A group with a landing page links to it. A group
without a link appears as plain text.

To add **Previous** and **Next** links below each article, enable
`page-navigation` in `diplodocus.yaml`. To hide breadcrumbs across the site,
set `bread-crumbs` to `false`.

```yaml
presentation:
  page-navigation: true
  bread-crumbs: false
```

Links follow sidebar order, including pages inside collapsed groups. The
last page in one group links to the first page in the next group within
the same sidebar. API entries and pages missing from the sidebar are skipped.

For a single QMD page, set either option in its front matter. Use
`_metadata.yml` to apply the same settings to a directory. For example,
a landing page can hide its own links while remaining in the reading order.

```yaml
---
page-navigation: false
bread-crumbs: false
---
```

## Control automatic navigation

Collections include every page in the sidebar by default. For a generated catalog
whose index already links to its entries, show only the collection's root index:

```yaml
content:
  - id: datasets
    path: generated/datasets
    mount: datasets
    format: gfm
    navigation: index
```

`navigation` accepts `all` (the default), `index` (only `index.md`, `index.qmd`,
or `index.Rmd` at the collection root), and `none` (no sidebar links). The setting
applies to project and package collections. It does not change page routes,
rendered content, links, search entries, or sitemap inclusion. If the collection
has no root index, `index` adds no sidebar links. The setting is stored in the
snapshot, so `generate` retains it without the source checkout.

To give a project collection its own navbar tab and sidebar, declare a section:

```yaml
presentation:
  sections:
    - label: "Reference"
      path: "reference/index.html"
```

The path names a generated, visible project `index.html` page. All project pages
under that directory belong to the section and leave the Guide sidebar.
Section directories must be distinct and cannot contain the Guide landing page.
Tabs appear after Guide in declaration order, before API navigation.

## Group API links in a dropdown {#group-api-links-in-a-dropdown}

Sites with several visible API packages group their navbar links under **API**
by default. To show separate package tabs instead, set:

```yaml
presentation:
  header:
    api: links
```

The dropdown keeps the existing package destinations and sidebars. It uses
language names such as **R**, **Julia**, and **Rust** when each language has one
visible package, and package names when several packages share a language.
Hidden packages stay out of the menu. Guide and project sections remain separate
navbar links.

The **API** button highlights while readers visit a package. Readers can open it
with Enter, tab through its links, and dismiss it with Escape. On phones, the
navigation menu lists the links directly under **API**. The links also work
without JavaScript.

One visible package keeps a direct navbar link. With no visible packages, the
API menu is omitted. Omit `header.api` or set it to `dropdown` to use the default
grouping. The setting is retained in snapshots for detached generation.

Package sidebars start with an **Overview** group that links to the package
landing page. Package guides, tutorials, and vignettes are grouped by their
published directories. An **API reference** group lists the package's public API
when it has reference pages.

## Sidebar groups and nesting

Without an explicit sidebar, Diplodocus groups authored pages by their generated
URL directories. The first directory level creates headings, and deeper pages
appear in the same group. A directory's index page supplies the heading and
appears first as **Overview**; otherwise, the directory name supplies the
heading. Other pages follow in route order.

For explicit ordering, nested groups, and collapsible headings, set
`presentation.sidebar`. Its item structure follows [VitePress's sidebar
configuration](https://vitepress.dev/reference/default-theme-sidebar):

```yaml
presentation:
  sidebar:
    - text: Introduction
      collapsed: false
      items:
        - text: Overview
          link: guide/index.html
        - text: Getting started
          link: guide/quick-start.html
    - text: Reference
      items:
        - text: Configuration
          link: reference/configuration.html
        - text: Authoring
          items:
            - text: Overview
              link: guide/authoring.html
            - text: Navigation
              link: guide/navigation.html
```

For an authored item, supply a `link`, nonempty `items`, or both. If you omit
`text`, the label uses the linked page title. For Markdown pages, Diplodocus uses
the front matter `title` or falls back to the first heading. Set `text` for groups
without a link and links to pages without a title. A group with a link has a
clickable heading. Links must identify visible pages by repository-relative
Markdown source path or site-relative HTML route. Diplodocus uses your
published URL style when it renders the link.

Top-level groups appear beneath headings. Nested groups indent their children
and add a vertical guide line. Items retain declaration order and may nest up to
six levels, including the top level. Deeper trees fail validation.

Omitting `collapsed` creates an always-expanded group. Set `collapsed: false` to
add a toggle that starts open, or `collapsed: true` to start closed. The current
page's ancestor groups open automatically. Toggles work without JavaScript.
During client-side navigation, Diplodocus remembers expanded and collapsed
groups within each sidebar until the page is reloaded.

## Different sidebars by directory

A sidebar list applies to Guide pages. Other navbar sections and packages keep
their automatic sidebars. To configure sidebars by URL directory, use a map:

```yaml
presentation:
  sidebar:
    /guide/:
      - text: Introduction
        collapsed: false
        items:
          - text: Overview
            link: guide/index.html
          - text: Getting started
            link: guide/quick-start.html
    /reference/:
      - text: Reference
        items:
          - text: Overview
            link: reference/index.html
```

Map keys start and end with `/` and refer to generated URL directories,
independent of any hosting prefix. The longest matching directory wins. `/`
provides a site-wide fallback; pages without a matching key keep automatic
navigation. An empty list explicitly removes authored navigation for that
sidebar. Package directories such as `/packages/python/` also work.

To share an existing sidebar list across the site, put the list under the `/`
key.

An explicit sidebar replaces automatic authored groups and the automatic shared
concepts group for matching pages. Package API trees still appear below it
unless the sidebar already places them with `api-package`.
Explicit links may include pages omitted by a collection's `navigation` setting;
that setting controls automatic inclusion. Pages left out of the sidebar still
render and remain searchable. Sidebar settings are stored in the snapshot, so
`generate` can reproduce them without source checkouts.

## Place a generated API tree

Use `api-package` with a package ID to include its landing page and generated API
tree at a specific position. A Guide sidebar can include an API group, or you
can share one sidebar across the site:

```yaml
presentation:
  sidebar:
    /:
      - text: Getting started
        link: guide/index.html
      - api-package: python-client
        text: Python API
```

An API group starts collapsed and opens on pages it links to. Set
`collapsed: false` to start it open. It can sit inside another group. Use
`text` to distinguish API groups when you include multiple packages.

See [site appearance](presentation.md) for the homepage and branding, or the
[configuration reference](../reference/configuration.md#sidebar) for every
sidebar field.
