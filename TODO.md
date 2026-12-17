# TODO

## Gaps found in downstream sites

- [x] Let Rust source discovery skip unrelated generated files before resolving
  symlinks. Keep repository-boundary checks for declared inputs and files
  reported by rustdoc. Shrinkage patches the inventory and LazyMatrix
  exports a separate source tree to avoid Nix-generated links.
- [x] Support site-wide stylesheets and scripts backed by declared public
  assets. Include them in preview, snapshots, and generated sites so Eunoia,
  Datamonger, Shrinkage, and the Diplodocus docs can drop their head
  rewrites.
- [x] Publish public asset directories with a declared destination prefix. Check
  collisions and track membership changes so Datamonger can publish its
  generated catalog JSON through the regular build and preview.
- [x] Let browser components declare a loading state and reserve layout space
  before their bundle mounts. Preserve the authored fallback without
  JavaScript. Shrinkage currently inserts its explorer loading indicator
  after rendering.
- [x] Expose the document and asset inventory for fragment generation before
  rendering. External frontends could build a URL map without generating the
  fragments twice.
- [x] Resolve relative `srcset` candidates against their source page before
  client-side navigation updates the base URL. Cover retained header images
  and navigation between nested routes so Eunoia can drop its rewrite.
- [x] Allow per-page indexing directives in presentation metadata. Eunoia keeps
  some API routes available for compatibility and currently injects
  `noindex` into their generated HTML.
- [x] Make the Nix package link SQLite with the nixpkgs revision used by
  consumers. Eunoia still supplies SQLite through a local package override
  because its build fails to resolve `-lsqlite3`.
- [x] Identify which check raises `InputsChanged` and report the input path and
  expected and observed fingerprints when available. In Qualpal's
  cache-enabled build, Doxygen's package cache inventory sees two files the
  build itself changes. R discovery updates `qualpalr/DESCRIPTION` through
  roxygen2, and a Python API example writes `qualpal-py/palette.png`.
- [ ] Preserve conditional Markdown requests in the generated Cloudflare Worker.
  Metewand found that the Worker drops `If-None-Match` from both the HTML probe
  and the Markdown asset request. Check that a matching Markdown ETag returns
  `304 Not Modified` and that an HTML ETag still returns the Markdown body.

## Preview performance

- [x] Update edited Markdown pages in place in `diplodocus serve`. Use
  filesystem events to detect saves. Start with edits that preserve the page
  URL, title, and heading anchors. Validate and render the changed page,
  update its search entry, and swap its HTML into the open tab. Use the full
  rebuild for changes to shared inputs, routes, titles, or anchors. Keep the
  last good preview on failure and measure save-to-visible latency with
  `npm run site-bench`.

## Executable examples in authored guides

- [ ] Support explicitly runnable blocks in Markdown and QMD. Default to the
  owning package in package guides. In shared guides, infer the package when
  the language identifies it uniquely, and allow a package ID per page or
  block when needed.
- [ ] Reuse the documented checkout and its prepared runtime or build settings
  when executing guide blocks. Start with a shared guide that runs Python
  and R blocks against two local packages and retains text and figures in
  the snapshot.
- [ ] Run Julia guide blocks in the selected package's project environment.
- [ ] Compile and run Rust guide blocks with the Cargo features selected for
  extraction, and capture their output for display.
- [ ] Compile and link C++ guide blocks against a declared package build target,
  and capture their output for display.
- [ ] Reuse completed output in preview when the code, package, and other
  execution inputs still match. Verify that a prose edit reuses output and
  that a code or package change reruns the affected examples.

## Quarto guide authoring gaps

The [Diplodocus authoring guide](docs/guide/authoring.md) covers the current QMD
subset, including heading links, math, pipe tables, callouts, tabsets,
whole-file includes, code includes, local BibTeX and CSL, and executable cells.
The gaps below concern writing and rendering guides for the web.

### References and explanatory content

- [ ] Resolve typed references such as `@fig-example`, `@tbl-results`,
  `@eq-loss`, `@lst-setup`, and `@sec-install`. Generate numbered labels for
  figures, tables, equations, listings, sections, and callouts, and check
  targets across guides. Quarto references currently produce unsupported
  syntax diagnostics. [Quarto
  cross-references](https://quarto.org/docs/authoring/cross-references.html)
- [ ] Render standalone QMD images as figures with a visible caption and
  separate alternative text. Honor authored sizing and alignment, and
  support subfigures, panel layouts such as `layout-ncol`, and opt-in
  lightboxes. Standalone authored images currently render as ordinary image
  paragraphs. [Quarto
  figures](https://quarto.org/docs/authoring/figures.html)
- [ ] Support grid and list tables in QMD and retain authored column widths via
  `tbl-colwidths`. Pipe tables already retain captions and alignment.
  [Quarto tables](https://quarto.org/docs/authoring/tables.html)
- [ ] Render QMD footnotes with stable anchors and backlinks. The R Markdown
  article path already supports named notes. [Quarto Markdown
  basics](https://quarto.org/docs/authoring/markdown-basics.html)
- [ ] Honor callout titles, including a leading heading, and support `collapse`,
  `appearance`, and `icon`. QMD callouts currently render with a fixed title
  based on the callout type. [Quarto
  callouts](https://quarto.org/docs/authoring/callouts.html)
- [ ] Extend citation support with `nocite`, explicit bibliography placement via
  `#refs`, and locators for chapters and sections. The current resolver
  handles local BibTeX, a local CSL style, and page locators. [Quarto
  citations](https://quarto.org/docs/authoring/citations.html)

### Tutorials and worked examples

- [ ] Support code annotations that tie numbered explanations to source lines.
  Add filenames, line numbers and highlighting, and foldable cell source so
  readers can reveal a worked example's code. [Quarto code
  annotations](https://quarto.org/docs/authoring/code-annotation.html)
  [Quarto HTML code
  blocks](https://quarto.org/docs/output-formats/html-code.html)
- [ ] Render Mermaid and Graphviz fences as diagrams, with a text fallback for
  Markdown exports. Authors can currently include a prerendered image.
  [Quarto diagrams](https://quarto.org/docs/authoring/diagrams.html)
- [ ] Support authored video embeds and selected cells or outputs from another
  QMD page or notebook. Authors currently need to link to a video or arrange
  the embed through a custom browser component. [Quarto
  videos](https://quarto.org/docs/authoring/videos.html) [Quarto notebook
  embeds](https://quarto.org/docs/authoring/notebook-embed.html)
- [ ] Support inline computed values and document parameters so prose and
  examples can use the same inputs. Current QMD execution is based on fenced
  cells. [Quarto inline
  code](https://quarto.org/docs/computations/inline-code.html) [Quarto
  parameters](https://quarto.org/docs/computations/parameters.html)
- [ ] Add figure sizing and output layout options for executable cells,
  `tbl-cap` for generated tables, and caption and alt-text options for
  native plots. Jupyter already accepts `fig-alt`, `fig-cap`, and
  `fig-subcap`. [Quarto execution
  options](https://quarto.org/docs/computations/execution-options.html)
  [Quarto tables](https://quarto.org/docs/authoring/tables.html)
- [ ] Let authors opt into frozen execution results for selected guides so
  routine site builds can use saved output without their kernels. Diplodocus
  can generate a site offline from a snapshot. Quarto also exposes this
  choice during a regular project render. [Quarto execution
  freeze](https://quarto.org/docs/projects/code-execution.html#freeze)

### Page structure and reuse

- [ ] Support common QMD front matter for guide titles and navigation, including
  subtitle, description, author and date, and per-page `toc-depth` and
  section numbering. Diplodocus has a page title and built-in table of
  contents today. [Quarto title
  blocks](https://quarto.org/docs/authoring/title-blocks.html) [Quarto HTML
  options](https://quarto.org/docs/output-formats/html-basics.html)
- [ ] Support within-page layout controls such as wide blocks, side-by-side
  content, and margin notes. The `docs`, `wide`, and `full` layouts apply to
  the whole page. [Quarto article
  layout](https://quarto.org/docs/authoring/article-layout.html)
- [ ] Share authoring defaults across collections or directories, such as a
  bibliography or table-of-contents depth, with per-page overrides. Quarto
  uses project and directory metadata for this workflow. [Quarto project
  metadata](https://quarto.org/docs/projects/quarto-projects.html#metadata-merging)
- [ ] Add built-in shortcodes for repeated values and keyboard shortcuts (`var`,
  `meta`, and `kbd`), and support conditional blocks for output formats or
  build profiles. [Quarto
  shortcodes](https://quarto.org/docs/authoring/shortcodes.html) [Quarto
  conditional content](https://quarto.org/docs/authoring/conditional.html)
