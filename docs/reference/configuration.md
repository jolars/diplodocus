# Configuration reference

This page lists every option in `diplodocus.yaml`. For a smaller example and an
explanation of the main choices, use the [configuration
guide](../guide/configuration.md). Command-line flags and output paths are in
the [CLI Reference](cli.md).

Field names use kebab-case. **Required** means that a field must appear when
its containing mapping or list entry is declared. Omitted optional lists are
empty. Unknown fields, duplicate keys, multiple YAML documents, and incorrect
field types are errors. Use YAML booleans such as `true`, rather than quoted
strings, for boolean options.

## Root fields

| Option | Type | Default | Purpose |
| --- | --- | --- | --- |
| `project` | mapping | Inferred for a root R package | Project identity. |
| `presentation` | mapping | Built-in presentation | Site metadata, navigation, branding, and footer. |
| `repositories` | list | `[]` | Named source checkouts, typically for packages outside the configuration checkout. |
| `packages` | list | `[]` | Packages or components to document. |
| `package-bundles` | list | `[]` | API bundles, each with a producer `package` ID and either a config-relative `path` or a pinned `github-release`. |
| `content` | path or list | `[]` | Project documentation directory or authored collections. |
| `components` | list | `[]` | Prebuilt browser bundles used by authored pages. |
| `concepts` | list | `[]` | Groups of corresponding API items. |
| `relationships` | list | `[]` | Implementation and dependency relationships between packages. |

## `project`

| Option | Type | Default | Purpose |
| --- | --- | --- | --- |
| `name` | string | Required | Project display name and default site title. |
| `repository-url` | string | Unset | Upstream URL for the configuration checkout. GitHub URLs support automatic source links. |

When `packages` is omitted, Diplodocus checks the workspace root for an R
package. Use `packages: []` to publish authored pages without an API.

Set `presentation.primary-package` to the ID of a public R package to use its
overview as the default site homepage. Diplodocus sets this automatically
when it discovers the root R package.

## `repositories`

Each entry names a local source checkout. Repository IDs must be unique.
Sources beside the configuration can omit the repository field.

| Option | Type | Default | Purpose |
| --- | --- | --- | --- |
| `id` | string | Required | Identifier used by packages, collections, and images. |
| `path` | path | Required | Checkout root, resolved from the configuration directory. May name a sibling checkout. |
| `url` | string | Unset | Canonical repository URL. GitHub URLs support automatic source links. |
| `source-link-template` | string | Unset | Custom URL template for source files and directories. |
| `revision` | string | Observed Git commit, when available | Explicit branch, tag, or commit for source links and provenance. |

### Repository links {#repository-links}

For GitHub, use `https://github.com/OWNER/REPO` as `url`. An optional `.git`
suffix and trailing slash are accepted. Source links use `blob` for files and
`tree` for directories, with the declared revision or observed commit.
Diplodocus does not guess a default branch.

For other hosts, set `source-link-template`. It requires `{revision}` and
`{path}` placeholders. The optional `{kind}` expands to `blob` or `tree` and
is required for directory links. The revision is encoded as one URL segment,
and each path component is encoded separately. In a release archive, `{path}`
starts at the Git checkout root of the tagged revision. Unknown placeholders
cause an error when the template is used. `{line}` uses `1`. The authored
fragment replaces the template fragment, and whole-file links omit the
fragment. The resulting URL must use HTTP or HTTPS without credentials.

```yaml
repositories:
  - id: core
    path: ..
    revision: v1.2.0
    source-link-template: "https://forge.example/team/core/{kind}/{revision}/{path}"
```

Automatically discovered package pages can use these links for existing local
files and directories outside the published pages. See
[R package pages](../guide/extraction/r.md#package-landing-pages) for the
resolution rules.

## `packages`

Each entry declares a package or internal component. Package IDs and site-wide
slugs must be unique. Paths stay inside the declared repository and package
boundaries.

| Option | Type | Default | Purpose |
| --- | --- | --- | --- |
| `id` | string | Required | Stable package identifier used by references and owners. |
| `name` | string | Required | Package display name. |
| `slug` | string | Required | URL segment beneath `packages/`. |
| `ecosystem` | string | Required | Package language: `python`, `r`, `julia`, `rust`, or `cpp`. |
| `repository` | string | Configuration checkout | Checkout containing the package. |
| `path` | path | Required | Package root, relative to its repository. |
| `metadata-path` | path | Required | Metadata file, relative to the package root. |
| `content` | list | `[]` | [Authored collections](#content) relative to this package root. |
| `overview` | path | `README.md`, then package description | Optional `.md` file relative to the package root. An authored package index takes precedence. |
| `kind` | string | `package` | `package` for a distribution or `component` for an internal component. |
| `visibility` | string | `public` | Navigation and search visibility, described below. |
| `r` | mapping | Automatic documentation selection | R generation settings; valid only for an R package. |
| `incremental` | mapping | Automatic reuse | Tracked dependencies and extra inputs, described below. |
| `targets` | list | Required | Explicit extraction targets. Use `[]` for no API extraction. |
| `releases` | mapping | Unset | Confirmed tags to use in [release builds](../guide/releases.md). |

`visibility` accepts:

- `public`: included in navigation and search.
- `internal`: addressable and searchable, but omitted from project navigation.
- `hidden`: available as a semantic target without navigation or search entries.

The conventional metadata files are `pyproject.toml`, `DESCRIPTION`,
`Project.toml`, `Cargo.toml`, and `Doxyfile`. See [API
extraction](../guide/extraction.md) for language-specific setup and [package landing
pages](../guide/authoring.md#package-landing-pages) for overview precedence.

### Release builds

`releases.tag` is a Git tag template with one `{version}` placeholder.
`releases.runner` is an optional command prefix. Diplodocus appends the
extraction command and its arguments, then starts the runner in the tagged
checkout. Resolve explicit runner paths from the configuration directory.
`releases.runner-inputs` lists additional files, relative to the configuration
directory, whose contents affect the release extraction cache.

### Incremental preparation {#incremental-preparation}

Both `packages[]` and `content[]` accept an `incremental` mapping:

| Option | Type | Default | Purpose |
| --- | --- | --- | --- |
| `cache` | string | `auto` | Reuse completed results when inputs match, or use `off` to prepare this unit afresh. |
| `depends-on` | list of package IDs | `[]` | Additional workspace packages whose inputs affect this unit. |
| `extra-inputs` | list of paths | `[]` | Additional files or directories, relative to this unit's repository root. |
| `environment-variables` | list of strings | `[]` | Environment variable names whose values affect this unit. |

Declare dependencies used by documentation inheritance, generated declarations,
or other reads that the adapter cannot discover. Extra input directories include
contained files, additions, and deletions. Paths must stay inside the declared
repository. These paths differ from `r.extra-inputs`, which resolves from the
package root and feeds native R generation.

```yaml
incremental:
  cache: auto
  depends-on: [core]
  extra-inputs: [shared/documentation, environment.lock]
  environment-variables: [DOCS_VARIANT]
```

`--no-cache` bypasses incremental caches for the whole command. Neither setting
changes whether a command may execute examples. Generation and execution retain
separate reuse policies; an edit to a source comment does not prove that inherited
or evaluated documentation is unchanged.

### R package settings

Fields in `packages[].r`:

| Option | Type | Default | Purpose |
| --- | --- | --- | --- |
| `documentation` | string | `auto` | `auto`, `roxygen2`, or `rd`. Automatic selection uses roxygen DESCRIPTION fields or `man/roxygen/meta.R`. |
| `extra-inputs` | list of paths | `[]` | Supplemental inputs for generation and native discovery, relative to the package root. |
| `generated-outputs` | list of paths | `[]` | Exclusively generated files or directories written by custom roclets, relative to the package root. |

Generation writes standard Rd, NAMESPACE, and roxygen DESCRIPTION metadata in
the checkout. Custom output paths must not overlap maintained inputs or another
package's declared paths. Missing optional generated outputs are allowed; failed
generation prevents extraction from using stale output. See the
[R workflow](../guide/extraction/r.md#roxygen2-or-maintained-rd) for prerequisites,
package options, supported loaders, and the roxygen2 version range.

### Extraction targets

Each `packages[].targets` entry selects one extractor and its source. Target
IDs must be unique within their package.

| Option | Type | Default | Purpose |
| --- | --- | --- | --- |
| `id` | string | Required | Target identifier within the package. |
| `extractor` | string | Required | `python`, `r`, `julia`, `rust`, `doxygen`, or `javascript`. |
| `path` | path | Required | Source path relative to the package root. |
| `role` | string | Required | Target role, such as `public-api` or `internal-api`. |
| `rust` | mapping | Default Cargo features | Optional Rust feature selection; valid only for a Rust target in a Rust package. |
| `julia` | mapping | No extension sources | Optional Julia source selection; valid only for a Julia target in a Julia package. |

Python targets select maintained source files or directories. Normal R commands
require every R target to select the package root (`.`), and the native checkout
must contain DESCRIPTION even when `metadata-path` selects another metadata
file. The two files must agree on package identity and version.
Julia and Rust targets must name an
explicit entry file, such as `src/MyPackage.jl` or `src/lib.rs`.

C++ packages use `ecosystem: cpp` and `extractor: doxygen`. Both
`metadata-path` and the extraction target `path` identify Doxyfiles, with paths
inside each Doxyfile resolved from the package root. See
[C++ extraction](../guide/extraction/cpp.md) for setup.

JavaScript and TypeScript packages use `ecosystem: javascript` and
`extractor: javascript`. Set `metadata-path` to the npm package manifest and
select an ECMAScript module source or declaration file for each target. See
[JavaScript and TypeScript extraction](../guide/extraction/javascript.md).

### Julia target settings

Fields in `packages[].targets[].julia`:

| Option | Type | Default | Purpose |
| --- | --- | --- | --- |
| `extensions` | list of paths | `[]` | Explicit extension `.jl` entry files relative to the package root. |

For example, `julia: { extensions: [ext/MyPackageMakieExt.jl] }` adds that
extension's authored declarations to the loaded package's API. Extension
files and their literal includes must remain inside the package. They retain
their own module scope and can join methods to the loaded generics. This
source selection works even when optional dependencies are unavailable.
See the [Julia extraction
contract](https://github.com/jolars/diplodocus/blob/main/docs/ir/julia-extraction.md#explicit-extension-sources).

### Rust target settings

Fields in `packages[].targets[].rust`:

| Option | Type | Default | Purpose |
| --- | --- | --- | --- |
| `features` | list of strings | `[]` | Additional Cargo features for both extraction and doctests. |
| `default-features` | boolean | `true` | Enable the crate's default features. |

Features must be individual, nonempty Cargo feature names, without commas,
whitespace, control characters, or a leading `-`. All features are never
enabled implicitly. See [Rust extraction](../guide/extraction/rust.md).

## `content` {#content}

Set `content: docs` to publish the GFM pages in `docs` at the site root.
Use a list to select specific files or directories, set mounts, or choose a
different format. Project pages must stay within the configuration checkout.
Package pages belong under `packages[].content`, where source and execution
paths are relative to the package and mounts are relative to its site URL.

| Option | Type | Default | Purpose |
| --- | --- | --- | --- |
| `id` | string | Derived from owner, path, and mount | Workspace-wide collection identifier. Set an explicit ID to retain page identities when moving or remounting the collection. |
| `path` | path | Required | Source directory or file, relative to the config directory for project pages or the package root for package pages. |
| `mount` | string | Required | URL directory beneath the owner's documentation root. `""` uses that root. |
| `format` | string | `qmd` | `qmd`, `gfm`, `rmd`, or `documenter`. |
| `navigation` | string | `all` | `all`, `index`, or `none` for automatic sidebar inclusion. |
| `incremental` | mapping | Automatic reuse | Tracked dependencies and extra inputs; see [incremental preparation](#incremental-preparation). |
| `execution` | mapping | Depends on format | Collection execution settings, described below. |
| `generate` | mapping | Unset | [Run a producer](#generated-pages) to supply one Markdown page. |

Existing top-level collections can still declare `owner` and `repository`.
Their paths start at the selected checkout. A project collection's selected
root must stay within the configuration checkout.

Formats select `.md` and `.qmd` files for `qmd`, `.md` for `gfm` and
`documenter`, and `.Rmd` or `.rmd` for `rmd`. A single-file collection retains
its basename and case beneath the mount, so `CHANGELOG.md` with
`mount: reference` produces `reference/CHANGELOG.html`.

`navigation: index` includes only the collection's root index page.
`navigation: none` omits all its automatic sidebar links. These settings do not
change routes, content, search, or sitemap inclusion. Explicit sidebars can
still link to those pages. See [navigation](../guide/navigation.md).

### Generated pages {#generated-pages}

Use `generate.command` to publish a CLI reference from a documentation
generator. The command writes one complete UTF-8 Markdown document to standard
output. Give the page a Markdown path whose parent directory exists and whose
filename is available. Diplodocus uses that path for relative links and assets
and publishes the page under the collection's mount.

```yaml
content:
  - id: cli-reference
    path: docs/cli-reference.md
    mount: reference
    generate:
      command: [cargo, run, --locked, --quiet, --example, generate_cli_docs]
    incremental:
      extra-inputs: [Cargo.toml, Cargo.lock, src/cli.rs, examples/generate_cli_docs.rs]
```

`check`, `extract`, `build`, and `serve` run producers from the selected
repository root. Provide an executable name on `PATH` or a path relative to
that root, followed by its arguments. The command runs directly with the
caller's privileges, so use a trusted workspace configuration. Prepare its
toolchain and dependencies before building.

List the files and directories that affect the page under
`incremental.extra-inputs` so preview rebuilds when they change. Producers
run again on each full rebuild. Generated pages use the Quarto/Pandoc profile
by default. Set `format: gfm` to use GitHub Flavored Markdown. Both profiles
keep code examples illustrative. Once extracted, the page renders from the
snapshot alone.

### Collection execution {#collection-execution}

Fields in a collection’s `execution` mapping:

| Option | Type | Default | Purpose |
| --- | --- | --- | --- |
| `mode` | string | `execute` for `rmd`; `never` otherwise | `never` keeps code illustrative; `execute` requests evaluation. |
| `engine` | string | `knitr` for `rmd`; unset otherwise | `native`, `jupyter`, `knitr`, or `julia`, as allowed by the format. |
| `kernel` | string | Unset | Required kernelspec name for the Jupyter engine. |
| `julia-project` | path | Unset | Required prepared project file for executable Documenter pages, relative to the collection’s path base. |
| `declared-environment-inputs` | list of paths | `[]` | Additional files recorded as execution inputs, relative to the collection’s path base. |

The supported combinations are:

| Format | Mode | Engine | Additional requirements |
| --- | --- | --- | --- |
| `gfm` | `never` | Unset | No engine or environment inputs. |
| `gfm` | `execute` | `native` | A local Python or R package with a native extraction target. |
| `qmd` | `never` | Unset | No kernel or environment inputs. |
| `qmd` | `execute` | `native` | A local Python or R package with a native extraction target. |
| `qmd` | `execute` | `jupyter` | An explicit `kernel`. |
| `documenter` | `never` | Unset | No project, kernel, or environment inputs. |
| `documenter` | `execute` | `julia` | A `julia-project`, with no kernel. |
| `rmd` | `execute` | `knitr` | No kernel or Julia project; native knitr is required. |

A kernel selector uses ASCII letters, digits, `-`, `.`, or `_`. Empty names,
`.` and `..`, and filesystem paths are invalid. The kernel must already be
installed and discoverable.

If a collection sets `engine: native` and omits `format`, it uses `gfm`.

`julia-project` must name `Project.toml` or `JuliaProject.toml` within the
repository. The project file and available manifests beside it are observed
automatically.

`declared-environment-inputs` names individual existing files, not directories
or globs. Use forward slashes. Paths must stay in the repository and must be
distinct after normalization. Diplodocus records these inputs rather than
installing or interpreting them. Jupyter inputs also contribute to execution cache
keys. These fields are invalid with `mode: never`.

Document metadata can disable QMD execution but cannot enable it for a
collection. API doctests and R help-topic examples have their own native
execution rules and do not use these settings. See
[Writing pages](../guide/authoring.md#choose-a-format) for setup by format.

During extraction, enabled cells and native examples run with the builder's
permissions. They can read and change files and use the network. The
`diplodocus check` command validates sources and links without running
documentation examples.

## `presentation` {#presentation}

All fields are optional. Text is rendered as plain text rather than Markdown
or HTML.

| Option | Type | Default | Purpose |
| --- | --- | --- | --- |
| `title` | string | `project.name` | Site title and branding. |
| `description` | string | Unset | Site-wide HTML description and social preview description. |
| `pages` | mapping | `{}` | Head metadata overrides keyed by generated site-relative HTML path. |
| `site-url` | URL | Unset | Public site root, including any hosting prefix. Enables canonical links, `sitemap.xml`, and `robots.txt`. |
| `canonical-url-style` | string | `file` | `file` preserves HTML filenames; `clean` uses directory URLs for indexes and removes other `.html` suffixes from links. |
| `home` | mapping | Unset | Wide, centered homepage content. |
| `sections` | list | `[]` | Additional project navbar sections after Guide. |
| `header` | mapping | `{}` | API navigation and repository links in the navbar. |
| `sidebar` | list or mapping | Automatic directory grouping | Authored navigation order and groups. |
| `bread-crumbs` | boolean | `true` | Show the sidebar path above nested guide titles. |
| `page-navigation` | boolean | `false` | Link to the previous and next guide pages in sidebar order. |
| `assets` | list | `[]` | Public files retained at explicit publication paths. |
| `icons` | list | `[]` | Icon and manifest links on every complete HTML page. |
| `logo` | mapping | Unset | Homepage hero image and fallback navbar logo. |
| `open-graph` | mapping | Unset | Shared social preview image. Requires `site-url`. |
| `ask-ai` | mapping | Unset | Enables the Ask AI widget on complete HTML pages. |
| `analytics` | mapping | Unset | Optional analytics for complete HTML pages. |
| `redirects` | mapping | `{}` | Permanent redirects from old URL paths to generated pages. |
| `fragment-aliases` | mapping | `{}` | Legacy fragment IDs attached to maintained headings and API targets, keyed by generated HTML path. |
| `footer` | mapping | No footer | Documentation version, notices, and links. |

`site-url` must be an absolute HTTP or HTTPS URL without credentials, query
parameters, fragments, or whitespace. Diplodocus treats it as a directory root.
Clean URLs require hosting support; output filenames keep their `.html`
extensions. Ambiguous clean routes fail generation. See
[site appearance](../guide/presentation.md) for examples and deployment details.

### Ask AI

`presentation.ask-ai.endpoint` is required when you declare `ask-ai`. Supply
an origin-relative path starting with one `/` or an absolute HTTPS URL. The URL
can include query parameters. Credentials, fragments, whitespace, and
backslashes are invalid. Detached generation requires `--allow-site-scripts`.
See [Ask AI](../guide/presentation.md#ask-ai) for the endpoint contract.

### Analytics

Set `presentation.analytics.umami` to enable Umami. Both fields are required
when you declare this mapping.

| Option | Type | Purpose |
| --- | --- | --- |
| `script-url` | URL | Full HTTP or HTTPS tracker URL without credentials or whitespace. |
| `website-id` | string | Umami website ID. Must be nonempty and contain no whitespace or control characters. |

The tracker is included in `build` output and in standalone `generate` output
with `--allow-site-scripts`. Preview and fragment output omit it. See the
[Umami setup example](../guide/presentation.md#umami-analytics).

### Header

  | Option         | Type   | Default                 | Purpose                                                                                     |
  | -------------- | ------ | ----------------------- | ------------------------------------------------------------------------------------------- |
  | `api`          | string | `dropdown`              | `dropdown` groups multiple visible packages under API; `links` shows separate package tabs. |
  | `repositories` | list   | All public repositories | Declared repository IDs to show, in display order. `[]` hides repository links.             |
  | `logo`         | mapping | `presentation.logo`     | Image beside the site title. See [Logo](#logo).                                               |

API links use a dropdown by default. Set `presentation.header.api: links` to
show separate package tabs. Guide and project sections remain separate links.
API entries retain their package destinations and sidebars, language or
package labels, and existing order. The API button highlights on package pages.
One visible package stays a direct link. With no visible packages, the API menu
is omitted. On phones, API links appear directly under an API heading in the
navigation menu. The dropdown works without JavaScript. See [API
navigation](../guide/navigation.md#group-api-links-in-a-dropdown) for an
example.

`presentation.header.repositories` accepts a list of declared repository IDs in
display order. Omit it to include all repositories with public HTTP or HTTPS
URLs, set `[main]` to link only the repository named `main`, or set `[]` to hide
repository links. Repositories without public URLs are omitted, and repeated
URLs appear once.

One repository appears as a direct link, using the GitHub icon for GitHub URLs.
Multiple repositories appear in a **Repositories** dropdown with named links.
On phones, those links appear inside the navigation menu.

### Page metadata

Each entry in `presentation.pages` names a generated HTML path, such as
`packages/python/index.html`, without a leading slash or hosting prefix. The
path includes `.html` with either URL style and must name an existing page.

| Option | Type | Default | Purpose |
| --- | --- | --- | --- |
| `title` | string | Page title with site suffix | Complete HTML and social card title. No suffix is added to overrides. Must not be blank. |
| `description` | string | `presentation.description` | HTML and social card description. An empty string emits empty description tags. |
| `robots` | string | Unset | Comma-separated directives for the HTML robots meta tag. Pages with `noindex` or `none` are omitted from the sitemap. |

Overrides affect head metadata. Headings, navigation, search, and Markdown keep
their existing titles. Without an override, matching page and site titles appear
once. See [page titles and
descriptions](../guide/presentation.md#page-titles-and-descriptions) for
precedence and examples.

### Homepage

Fields in `presentation.home`:

| Option | Type | Default | Purpose |
| --- | --- | --- | --- |
| `tagline` | string | Required | Main heading; newlines separate heading lines. |
| `description` | string | Required | Introduction below the heading. |
| `guide` | HTML route | Required | Visible page opened by the navbar's Guide link. |
| `actions` | list | `[]` | Call-to-action links in display order; the first is emphasized. |
| `features` | list | `[]` | Feature cards in display order. |

Each `presentation.home.actions` entry accepts:

| Option | Type | Default | Purpose |
| --- | --- | --- | --- |
| `label` | string | Required | Visible action text. |
| `path` | HTML route | Unset | Visible generated page; required unless `url` is set. |
| `url` | string | Unset | Absolute HTTP or HTTPS destination; required unless `path` is set. |
| `icon` | string | Unset | `arrow-right`, `book-open`, `code`, `download`, or `terminal`. |

Set exactly one of `path` and `url`. External URLs cannot contain credentials or
whitespace and remain unchanged in HTML and Markdown output.

Each `presentation.home.features` entry accepts:

| Option | Type | Default | Purpose |
| --- | --- | --- | --- |
| `title` | string | Required | Feature heading. |
| `description` | string | Required | Feature explanation. |
| `path` | HTML route | Unset | Visible generated page. Omit for a static card without an arrow. |

HTML routes are site-relative generated paths such as `guide/index.html`,
without a leading slash. Include the extension even with clean URLs.
An authored root page appears below the homepage content.

### Navbar sections

Each `presentation.sections` entry accepts:

| Option | Type | Default | Purpose |
| --- | --- | --- | --- |
| `label` | string | Required | Navbar and automatic sidebar heading. |
| `path` | HTML route | Required | Visible project `index.html` page defining the section. |

All project pages under that directory belong to the section. Section
directories must be distinct and cannot contain the Guide landing page. Entries
appear in declaration order, before API navigation.

### Sidebar {#sidebar}

`presentation.sidebar` accepts a list for Guide pages or a mapping from site-root
directory prefixes to lists. Prefixes begin and end with `/`. The longest
matching prefix wins, and `/` provides a site-wide fallback. An empty list
removes authored navigation, and unmatched pages retain automatic navigation.
Prefixes exclude the hosting prefix from `site-url`.

Each sidebar item, including nested `items`, accepts:

| Option | Type | Default | Purpose |
| --- | --- | --- | --- |
| `text` | string | Linked page title or `API reference` for generated groups | Visible label. Required for authored groups without links. |
| `link` | path | Unset | Repository-relative `.md` or `.qmd` source path, or a generated HTML route. |
| `items` | list | `[]` | Child links or groups, in display order. |
| `api-package` | package ID | Unset | Package landing page and generated API tree. The package must have visible API pages. |
| `collapsed` | boolean | `true` for generated API groups, otherwise unset | `true` starts closed. `false` adds a toggle that starts open. An unset value keeps the group expanded without a toggle. |

An item needs a `link`, nonempty `items`, or `api-package`. A group can link to
its own landing page. Use either `items` or `api-package` for its children.
Configured items can nest up to six levels, including the top level. Links must
point to a visible page. Source paths resolve to the page's published route,
including its mount. If several visible pages share a source path, use the
generated HTML route. Write paths without a leading slash. The current page's
ancestors open automatically. Explicit sidebars replace automatic authored and
shared-concept groups. A package's API tree appears at the end of its sidebar
unless `api-package` places it elsewhere in that sidebar. See
[navigation](../guide/navigation.md) for examples.

### Public assets and icons

Fields in each `presentation.assets` entry:

| Option | Type | Default | Purpose |
| --- | --- | --- | --- |
| `repository` | string | Configuration checkout | Repository containing the file. |
| `path` | path | Required | Normalized repository-relative source file path. |
| `publish` | path | Required | Normalized site-relative publication path, without a hosting prefix. |

Paths cannot contain empty or dot segments, backslashes, percent escapes,
colons, query parameters, or fragments. Files cannot collide with one another,
generated pages and their Markdown companions, clean URLs, redirects, or
reserved outputs: `assets/`, `__diplodocus/`, `.diplodocus-site`, `_redirects`,
`sitemap.xml`, `robots.txt`, and `documents.json`. Publishing an HTML file
at `404.html` replaces the built-in error page.

Fields in each `presentation.asset-directories` entry:

| Option | Type | Default | Purpose |
| --- | --- | --- | --- |
| `repository` | string | Configuration checkout | Repository containing the directory. |
| `path` | path | Required | Normalized repository-relative source directory. |
| `publish` | string | Required | Normalized site-relative destination prefix. Use `""` for the site root. |

Files retain their relative paths within the directory. The same collision rules
apply to files from all declarations. Symbolic links are rejected.

Fields in each `presentation.icons` entry:

| Option | Type | Default | Purpose |
| --- | --- | --- | --- |
| `path` | path | Required | A publication path from a declared public file or directory. |
| `rel` | string | `icon` | `icon`, `apple-touch-icon`, or `manifest`. |
| `type` | string | Unset | MIME type hint matching the publication extension. |
| `sizes` | string | Unset | `any` or space-separated positive dimensions, such as `16x16 32x32`. Not allowed for manifests. |

Icon links require an image extension: `.svg`, `.ico`, `.png`, `.jpg`, `.jpeg`,
`.webp`, `.gif`, or `.avif`. Manifest links require `.webmanifest` or `.json`.
Response MIME types follow publication extensions. Other public files may use
any extension; unknown extensions use `application/octet-stream`. Files retain
their original bytes. See [public assets and icons](../guide/presentation.md#public-assets-and-icons).

### Site-wide stylesheets and scripts

| Option | Type | Default | Purpose |
| --- | --- | --- | --- |
| `presentation.stylesheets` | list of paths | `[]` | Public `.css` publication paths in cascade order, after built-in styles. |
| `presentation.scripts` | list of paths | `[]` | Public `.js` or `.mjs` publication paths in head order. Detached generation requires `--allow-site-scripts` to load them. |
| `presentation.apple-mobile-web-app-title` | string | Unset | Apple home screen title for complete pages. |

Each stylesheet and script must name a distinct publication path from a
declared public file or directory.

### Logo {#logo}

Both `presentation.logo` and `presentation.header.logo` accept these fields:

| Option | Type | Default | Purpose |
| --- | --- | --- | --- |
| `repository` | string | Configuration checkout | Repository containing the logo. |
| `path` | path | Required | Repository-relative SVG, PNG, or JPEG file. |
| `dark` | mapping | Unset | Dark-mode image with its own `repository` and `path`. Omit to use the same image in both themes. |

Image paths use forward slashes without a leading slash or `.` or `..`
components. Symlinks must stay in the repository. Images may live outside
content collections and are retained in snapshots.

### Open Graph image

Fields in `presentation.open-graph`:

| Option | Type | Default | Purpose |
| --- | --- | --- | --- |
| `repository` | string | Configuration checkout | Repository containing the preview image. |
| `path` | path | Required | Repository-relative PNG or JPEG file. |
| `alt` | string | Required | Nonempty accessible description of the image. |

The image follows the logo's path rules and requires `presentation.site-url`.
Generated HTML pages receive Open Graph metadata and a large-image Twitter
card using their own titles and canonical URLs.

### Redirects

`presentation.redirects` maps exact old URL paths to visible generated HTML
routes. Keys start with `/` and omit any hosting prefix. Values include
`.html`, without a leading slash. Each old spelling, including trailing
slashes, needs its own entry.

Sources cannot replace current pages, Markdown exports, or reserved output
paths such as `/404.html`. Wildcards, external destinations, query-specific
rules, fragments, chains, and loops are unsupported. Paths must not contain
encoded separators, control characters, or dot segments. Destinations follow
`canonical-url-style`. The standalone site writes `_redirects`, with at most
2,000 rules and 1,000 characters per rule. `serve` applies the same HTTP 301
redirects locally. Other hosts may need equivalent server configuration. See
[redirect examples](../guide/presentation.md#redirects-after-moving-pages).

### Fragment aliases

`presentation.fragment-aliases` maps generated site-relative HTML paths to
legacy fragment IDs and their maintained targets. Paths include `.html` and omit
the leading slash and hosting prefix, including for clean URLs:

```yaml
presentation:
  fragment-aliases:
    guide/start.html:
      Getting-Started: { heading: Getting started }
      autotoc_md0: { anchor: installation }
```

Each target contains exactly one field: `heading` or `anchor`. `heading` matches
the visible plain text of an authored or generated title, section, or API member
heading. Inline formatting is removed, and whitespace is collapsed before
matching. Matching is case-sensitive. Repeated heading text is ambiguous; use
`anchor` to select its canonical heading or API ID instead. UI labels and
headings in generated execution output are not maintained targets.

IDs are literal strings, without URL encoding. Preserve their case, Unicode,
punctuation, and spaces, including spaces in legacy Julia method signatures.
Empty IDs and control characters are rejected. Encode IDs when constructing
URLs, such as `%20` for a space. Multiple aliases may select one target.

Missing pages or targets, ambiguous headings, duplicate IDs, and collisions with
existing document, API, or site-shell IDs are errors. An alias identical to its
target's canonical ID already works and emits no additional marker. Aliases
never replace canonical IDs or change generated heading slugs, TOCs, search, or
fragment-manifest heading entries.

HTML retains aliases inside their targets, and Markdown exports retain an anchor
before each target. Aliases work with route redirects, native preview, and
fragment generation. Snapshots retain the declarations, so detached generation
needs no source checkout. See the [migration
example](../guide/presentation.md#preserving-old-fragments).

### Footer

Fields in `presentation.footer`:

| Option | Type | Default | Purpose |
| --- | --- | --- | --- |
| `docs-version` | string | Unset | Free-form documentation release or branch label. |
| `copyright` | string | Unset | Complete notice, including symbol, years, and holder. |
| `licenses` | list | `[]` | Alternative content licenses, joined with "or". |
| `links` | list | `[]` | Project links in display order. |
| `built-with` | boolean | `false` | Show a linked "Built with Diplodocus" credit. |

Each entry in `presentation.footer.licenses` or `presentation.footer.links`
accepts:

| Option | Type | Default | Purpose |
| --- | --- | --- | --- |
| `label` | string | Required | Visible link text. |
| `url` | URL | Required | Absolute HTTP or HTTPS destination without credentials or whitespace. |

Diplodocus does not infer a documentation version or copyright from package
metadata or the build date.

## `components` {#components}

Each entry declares a prebuilt browser bundle:

| Option | Type | Default | Purpose |
| --- | --- | --- | --- |
| `id` | string | Required | Name used in authored component blocks. |
| `repository` | string | Configuration checkout | Repository containing the bundle. |
| `path` | path | Required | Repository-relative bundle directory. |
| `module` | path | Required | Bundle-relative ES module exporting `mount`. |
| `stylesheets` | list of paths | `[]` | Bundle-relative stylesheets loaded before mounting. |

Build bundles before checking or extracting documentation. Bundle files must
be regular files within the directory; symlinks are rejected. Configuration
builds enable declared bundles. Generation from a trusted snapshot requires
`--allow-components`. See [browser components](../guide/authoring/components.md)
for authoring and lifecycle details.

## `concepts`

Each entry groups corresponding API items. Concept IDs must be unique.

| Option | Type | Default | Purpose |
| --- | --- | --- | --- |
| `id` | string | Required | Stable concept identifier. |
| `kind` | string | Required | `equivalent`, `analogous`, or `related`. |
| `members` | list | Required | Corresponding API items, in declaration order. |

`equivalent` means the same API, `analogous` means comparable capabilities, and
`related` records an explicit association. Each `concepts[].members` entry
accepts:

| Option | Type | Default | Purpose |
| --- | --- | --- | --- |
| `package` | string | Required | Declared package ID. |
| `item` | string | Required | Semantic item ID or an unambiguous qualified name. |

## `relationships`

Each entry records a package relationship, separate from an API concept:

| Option | Type | Default | Purpose |
| --- | --- | --- | --- |
| `from` | string | Required | Source package ID or external `ecosystem:package` coordinate. |
| `to` | string | Required | Destination package ID or external `ecosystem:package` coordinate. |
| `kind` | string | Required | `depends-on`, `binds`, `wraps`, or `generated-from`. |
| `version-constraint` | string | Unset | Version constraint retained in the ecosystem's syntax. |
| `provenance` | string | Unset | Declaration origin, such as `explicit`. |

`from` is the package that depends on, binds, wraps, or is generated from `to`.
Endpoints first match workspace package IDs. Other endpoints require an
explicit ecosystem prefix, such as `python:numpy` or `r:stats`. The ecosystem
starts with an ASCII letter and then uses letters, digits, `.`, `_`, or `-`.
Colon-separated components must be nonempty, with no whitespace or control
characters. Diplodocus retains external coordinates without resolving packages
or inferring unknown unqualified names.


## Package bundle sources

A `github-release` declares `repository` as `owner/repository`, an explicit
`tag`, the uploaded SQLite `asset` filename, a 40-digit hexadecimal source
`revision`, and a 64-digit hexadecimal `sha256`. A remote entry may set
`local-override: true` when a local package with the same ID is declared.

Either source may specify a site-relative `mount` with slash-separated
segments containing ASCII letters, digits, hyphens, or underscores. The
default root is `packages/<slug>/`. Verified release artifacts are cached
under `.diplodocus/cache/package-bundles/sha256/`. See the
[publishing guide](../guide/snapshots.md#release-bundles).
