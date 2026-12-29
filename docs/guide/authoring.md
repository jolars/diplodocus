# Writing pages

Declare shared pages under [`content`](configuration.md#add-pages) and
package pages under `packages[].content`. A collection selects a source
directory or file, and its `mount` sets the URL prefix. For
example, a project-owned `CHANGELOG.md` with `mount: project` becomes
`/project/CHANGELOG.html`. Links and images resolve from the source directory.

## Write a page

Start with a heading and ordinary Markdown. For a collection whose path is
`docs` and mount is `guide`, save this as `docs/tutorial.md`:

````markdown
# Tutorial

Explain the task, then show a small example:

```python
values = [1, 2, 3]
print(sum(values))
```

Return to the [overview](index.md).
````

The page appears at `guide/tutorial.html`. Run `diplodocus check` to catch
broken links, then use `diplodocus serve` to preview edits.

## Choose a format {#choose-a-format}

Collections use Quarto Markdown (`format: qmd`) by default. Write new pages as
`.md` or use `.qmd` if you also render them with Quarto.

`qmd`
:   Quarto Markdown (`.md` and `.qmd`) with definition lists, callouts, and
    optional native Python, native R, or Jupyter execution.

`gfm`
:   GitHub Flavored Markdown (`.md`) with optional native Python and R examples.
    Select it for guides that use GFM include directives.

`rmd`
:   [R Markdown articles](extraction/r.md#r-markdown-articles) (`.Rmd` and
    `.rmd`) evaluated with knitr.

`documenter`
:   [Julia Documenter pages](extraction/julia.md#documenter-pages) (`.md`) with
    API links and directives.

### Share defaults across pages {#share-defaults-across-pages}

For a QMD collection rooted at `docs`, put shared frontmatter settings in
`docs/_metadata.yml`. For example, to use one bibliography and show two
levels of headings on each page, write the following YAML.

```yaml
bibliography: references.bib
toc-depth: 2
execute:
  echo: false
```

Save the bibliography as `docs/references.bib`. Diplodocus resolves each
`bibliography` and `csl` path from the file that declares it.

Add `docs/tutorials/_metadata.yml` to change the defaults for tutorials.
Diplodocus reads settings from the collection root down to the page’s
directory, then applies the page’s frontmatter. For a single-file collection,
it checks only the file’s directory. Use either `_metadata.yml` or
`_metadata.yaml` in each directory.

A closer setting replaces a scalar such as `toc-depth`. Mappings merge by
key, so a page can set `execute.output` and keep the shared `execute.echo`.
Lists combine in order, starting at the collection root. To add a second
bibliography, use a list such as `bibliography: [extra.bib]` in the page.

Shared metadata accepts the same options as page frontmatter. The collection
still controls whether code can run and which engine it uses. These defaults
apply only to QMD pages read from files.

### Reuse values and show keyboard shortcuts

Put values that several QMD pages share in `_variables.yml` or
`_variables.yaml` at the collection root. For example, save this mapping
in `docs/_variables.yml` for a collection rooted at `docs`.

```yaml
package:
  name: Evergreen
  version: "2.1"
```

Use `var` to insert a value and `meta` to read the page’s effective
frontmatter, including [shared defaults](#share-defaults-across-pages).

```markdown
---
title: Release notes
---

# {{< meta title >}}

Install {{< var package.name >}} {{< var package.version >}}.
Press {{< kbd Ctrl-F >}} to find a change.
```

Use dots to follow nested keys and count list items from one. For example,
`{{< meta author.1 >}}` selects the first name in a list of authors. A
`variables` mapping in shared defaults or page frontmatter can override
individual values. Values appear as plain text. A missing key or a key
that names an entire mapping or list produces an error.

For platform-specific shortcuts, write
`{{< kbd mac=Command-F win=Ctrl-F linux=Ctrl-F >}}`. Readers see each
shortcut with its platform label. Use triple braces to show a shortcode
literally, as in `{{{< meta title >}}}`.

### Show content conditionally

Use a fenced div to show different instructions on the HTML page and in
its Markdown companion.

```markdown
::: {.content-visible when-format="html"}

Use the search box at the top of the page.

:::

::: {.content-hidden when-format="html"}

Search this file for the function name.

:::
```

Use `when-format` to match a format and `unless-format` to exclude it.
Use `when-meta` or `unless-meta` with a boolean setting such as `toc` or
`variables.show_examples`. A missing setting counts as false. All conditions
must match for `.content-visible` to show the block or `.content-hidden` to
hide it.

Apply the same conditions to a bracketed span to change part of a sentence,
or to a static code fence to select a whole example.

````markdown
Search [this page]{.content-visible when-format="html"}[this file]{.content-hidden when-format="html"}.

```{.python .content-visible when-meta="variables.show_examples"}
print("Example")
```
````

For executable cells, put the condition on a fenced div around the cell.
Visibility only changes the rendered output. Diplodocus still checks links,
runs eligible cells, and stores the content in the snapshot. Use
`eval: false` to skip a cell. Keep secrets out of variables and hidden blocks.

### Executable cells {#qmd-cells}

In the default format, use braces around the language, such as `{python}` on
the opening fence. This works in both `.md` and `.qmd` pages. Cells display
code by default. To run them, configure native package execution or Jupyter
for the collection.

Set cell options in the fence's info string or in `#|` lines inside the fence.
The `#|` lines take precedence. Use `eval: false` to skip a cell or
`echo: false` to hide its source. Set `output: false` to hide results or
`include: false` to hide both. Use `label` to give the cell a link target.
Set `execute: false` in the page frontmatter to skip execution for the page.

Use `warning: false` to hide warnings. Native R also supports `message: false`
to hide messages independently. Native Python hides Python warnings and
keeps other text written to standard error. Jupyter sends warnings and
other standard error text through the same stream, so `warning: false`
hides both. These settings leave exceptions and build diagnostics visible.

Set defaults under `execute` in the page frontmatter or in `_metadata.yml`.
For example, to hide warnings throughout a guide, use

```yaml
execute:
  warning: false
```

Add `#| warning: true` to any cell whose warnings you want to show.

`diplodocus check` validates pages and links without running code cells.
During extraction, enabled cells run with the permissions of the user or CI
job building the site. Review the source before building a workspace that
executes code.

#### Run cells against local packages

Set `format: qmd` and enable native execution in `diplodocus.yaml`:

```yaml
content:
  - path: docs
    mount: guide
    format: qmd
    execution: { mode: execute, engine: native }
```

Use package IDs from your workspace to choose which checkout each cell uses.

````markdown
```{python}
#| package: stats-python
from stats_example import fit
print(fit([1, 2, 3]))
```

```{r}
#| package: stats-r
library(statsexample)
plot(fit(c(1, 2, 3)))
```
````

A package guide defaults to its owning package. A shared guide can omit
`package` when exactly one local package has a matching native extraction
target. Prepare each package as you would for API extraction. Cells for the
same package share a fresh session within each page. Cells run in page order,
even across packages. Relative paths start at the guide's directory. Python and R text output and R plots appear below
their cells.

#### Run cells in a Jupyter kernel

Install the kernel you need and set the collection’s
[`execution`](../reference/configuration.md#collection-execution) to
`mode: execute`, `engine: jupyter`, and a `kernel` such as `python3`.
Cells on a page share one kernel session. Jupyter also supports `error`,
`output: asis`, `tbl-cap`, and `tbl-subcap`. Both Jupyter and native R plots support
`fig-alt`, `fig-cap`, and `fig-subcap`.

#### Freeze guide results

If a guide needs a kernel, a data source, or a long computation that is
unavailable during routine builds, save its results alongside the guide.
Enable Jupyter or native execution in the collection and add this setting
to the guide’s frontmatter.

```yaml
---
execute:
  freeze: true
---
```

Choose how `build`, `extract`, and `serve` handle saved results.

| `execute.freeze` | When results are current | When results are missing or stale |
| --- | --- | --- |
| `true` | Reuse them | Stop and print the refresh command |
| `auto` | Reuse them | Run the guide and save the new results |
| `false` (default) | Follow the collection’s execution and cache settings | Follow the same settings |

Use `true` when the build environment lacks the guide’s dependencies. Use
`auto` when the environment can run the guide and write to the checkout.
Both modes reuse current results even with `--no-cache`. `check` reports
missing or stale results without running cells or updating saved output.

Any edit to the guide, including prose, parameters, or included text, makes
its results stale. Changes to inherited settings, declared environment
inputs, execution settings, or selected native packages can also make results
stale. If execution fails, the previous saved results remain in place.

To refresh either mode explicitly, run the guide in an environment that has
its dependencies. Use a path relative to your current directory.

```sh
diplodocus freeze docs/comparison.qmd
diplodocus check
```

Refresh explicitly if a data source changes without a corresponding file
change or Diplodocus reports damaged results. To recompute every opted-in
guide, run `diplodocus freeze --all`.

Review and commit the guide and the `_freeze/` directory beside
`diplodocus.yaml`. Saved results can include source code, hidden outputs,
diagnostics, and figures. Check for sensitive data before sharing them.
Diplodocus cannot read Quarto’s own frozen results.

Other guides still follow their own execution settings. Extracting package
APIs and running API examples may still require the language runtimes.

#### Use computed values in prose

Put a language marker and an expression inside single backticks. The
expression runs at that point in the page, so it can use values from earlier
cells. For example, changing `groups` in the frontmatter updates both the
calculation and the sentence.

````markdown
---
params:
  groups: 6
  size: 7
---

```{python}
total = groups * size
```

The sample contains **`{python} total`** observations in `{python} groups` groups.
````

The sentence reads “The sample contains **42** observations in 6 groups.”
Diplodocus treats the result as plain text in HTML and Markdown. Use two
backticks on each side to display an expression without running it. When
execution is disabled, expressions appear as code.

Use one Jupyter language per parameterized page. Parameter names start with
a letter and contain only ASCII letters, digits, and underscores. Reserve
`params` for the parameter collection. Values can be strings, numbers, or
booleans.

| Kernel | Inline expression |
| --- | --- |
| Python | `` `{python} params["groups"]` `` |
| R | `` `{r} params$groups` `` |
| Julia | `` `{julia} params["groups"]` `` |

Each kernel also makes the parameters available by name. If a code cell
sets defaults, put `#| tags: [parameters]` at the top of that cell.
Diplodocus applies the frontmatter values immediately after the tagged cell.
Without a tagged cell, it sets the parameters before the first expression
or code cell.

#### Size and arrange generated figures

Set `fig-width` and `fig-height` in inches in the page frontmatter or on an
individual cell. A cell can override either dimension. Native R guides
create PNGs at 96 pixels per inch. For Jupyter, these settings size the
image on the page. Use the plotting library to change its resolution.

Use `out-width` or `out-height` to change the displayed size independently of
the plot device. A number means pixels. You can also use a percentage or a
length such as `24rem`. With only `out-width`, the image keeps its proportions.
Set `fig-align` to `left`, `center`, or `right`.

````markdown
```{r}
#| label: fig-distributions
#| fig-width: 5
#| fig-height: 4
#| out-width: 100%
#| layout-ncol: 2
#| fig-alt: Distribution of recorded temperatures
#| fig-cap: July and August temperatures in New York
#| fig-subcap: [July, August]
hist(airquality$Temp[airquality$Month == 7])
hist(airquality$Temp[airquality$Month == 8])
```
````

Use one subcaption per plot. The plots above have captions `(a) July` and
`(b) August`. The group caption appears below the plots. The alt text
describes the plots for readers who cannot see them.

Reference the group with `@fig-distributions` or link to individual plots with
`@fig-distributions-1` and `@fig-distributions-2`. Diplodocus numbers the
plots in output order, skipping text and tables. Each plot needs an ID of its
own, so leave those numbered IDs free elsewhere on the page.

Set `fig-subcap: true` to show just `(a)`, `(b)`, and so on. This works even
when the number of plots depends on the data. A source check can verify the
parent label without running the code. A build checks that each referenced
plot appears in the final output.

Choose one layout per cell. `layout-ncol` sets the number of columns and
`layout-nrow` sets the number of rows. For unequal widths, use `layout` with
integer weights. For example, `layout: [[2, 1], [1]]` gives the first result
twice the width of the second and puts the third on its own row. A negative
weight reserves empty space. Use `layout-align` for horizontal placement
and `layout-valign` for vertical placement (`top`, `center`, or `bottom`).
On small screens the results stack in reading order. Markdown exports keep
that order and the captions.

#### Caption a generated table

Set `tbl-cap` on a Jupyter cell that returns an HTML or Markdown table.
The caption replaces any existing caption. Give the cell a `tbl-` label
to reference the table from prose.

````markdown
See @tbl-counts for the sample sizes.

```{python}
#| label: tbl-counts
#| tbl-cap: Observations by group
from IPython.display import Markdown
Markdown("| Group | Count |\n| --- | ---: |\n| A | 12 |\n| B | 18 |")
```
````

When a Jupyter cell produces several tables, use `tbl-cap` for the whole
group and `tbl-subcap` for the individual tables. Supply one caption per
table in display order, or set `tbl-subcap: true` to show just the letters
`(a)`, `(b)`, and so on.

````markdown
Compare @tbl-scores-1 and @tbl-scores-2 in @tbl-scores.

```{python}
#| label: tbl-scores
#| tbl-cap: Scores by group
#| tbl-subcap: [Training, Validation]
#| layout-ncol: 2
from IPython.display import Markdown, display
for score in [92, 87]:
    display(Markdown(f"| Model | Score |\n| --- | ---: |\n| Linear | {score} |"))
```
````

Only tables in the final HTML or Markdown results count. Clearing a display
removes its tables from the group.

### Caption placement and computed captions

Figures normally have captions below the image and tables have captions
above the rows. Set `cap-location` in the page front matter to change both.
Use `fig-cap-location` or `tbl-cap-location` to override it for one kind of
output. Each option accepts `top`, `bottom`, or `margin`. Margin captions
appear below the content on narrow screens and in Markdown.

To override the page setting for one cell, use a cell option such as
`#| fig-cap-location: top`. You can also set the location in the attributes
of an image, a table caption, or a figure or table div.

The cell options `fig-cap` and `tbl-cap` take literal text. To compute a
caption, wrap the cell in a div with a `fig-` or `tbl-` identifier and
write the caption as the last paragraph. Inline code runs after the cell
even when the caption appears above the result.

````markdown
::: {#tbl-counts tbl-cap-location=top}

```{python}
#| echo: false
from IPython.display import Markdown, display
count = 12
display(Markdown(f"| Group | Count |\n| --- | ---: |\n| A | {count} |"))
```

The sample has `{python} count` observations.
:::
````

### Runnable GFM blocks

GFM collections use the same native package environments. Enable native
execution on the collection in `diplodocus.yaml`:

```yaml
content:
  - path: docs
    mount: guide
    format: gfm
    execution: { mode: execute, engine: native }
```

Add `run` to a Python or R fence to evaluate it. This shared guide selects
two packages by their configured IDs:

````markdown
```python run package=stats-python
from stats_example import fit
print(fit([1, 2, 3]))
```

```r run package=stats-r
library(statsexample)
plot(fit(c(1, 2, 3)))
```
````

A package guide defaults to its owning package. A shared guide can omit the
package ID when exactly one local package has a matching native extraction
target. Ordinary fences remain display-only.

Prepare each package as you would for API extraction. Blocks for the same
package share a fresh session within each page. Relative paths start at the
guide's directory. Python and R text output and R plots appear below their
blocks. `diplodocus check` validates package selection without running the
blocks.

## Package landing pages {#package-landing-pages}

Every package has a landing page at `/packages/<slug>/`. It shows available
package metadata and links above the content.

When a license page is available, the license value links to it. Diplodocus
renders conventional `LICENSE`, `LICENSE.md`, `LICENCE`, `LICENCE.md`,
`LICENSE-MIT`, `LICENSE-APACHE`, `COPYING`, and `COPYING.md` files at
`license.html` for every package. The snapshot retains their contents, and an
authored package page at `license.html` takes precedence.

To author the page, add a collection under the package with an empty mount and an
`index.md` or `index.qmd` file. The page keeps its authored title
and the collection's normal execution settings. The package-information block
appears above the authored body.

Alternatively, set `overview` on the package declaration to select an existing
Markdown file:

```yaml
packages:
  - id: "python"
    name: "Models for Python"
    slug: "python"
    ecosystem: "python"
    path: "python"
    metadata-path: "pyproject.toml"
    overview: "docs/introduction.md"
    targets: []
```

The path is relative to the package root and must name a `.md` file inside the
package. Its code fences remain display-only. Links and images resolve relative
to that file. Diplodocus replaces an initial README-style heading with the
configured package display name, preserving its anchor and avoiding a second
top-level heading.
If a content collection contains the selected file, Diplodocus mounts that file
only at the package root rather than creating a second page for it.

An authored package index takes precedence over `overview`. Without either,
Diplodocus uses the package-root `README.md`, then the package description when
available. If neither exists, the page contains just the package information.
The selected content, metadata, and assets are retained in the snapshot, so
`generate` needs no checkout or language runtime.

R packages also have [automatically discovered supporting pages](extraction/r.md#package-landing-pages).
Their routes are `news.html`, `authors.html`, `license.html`, and
`community.html`; an authored page at one of these routes takes precedence.

## Navigation

Page headings provide titles, and directories provide automatic sidebar groups.
To choose your own order, labels, and nested groups, set
`presentation.sidebar`. Follow the [navigation guide](navigation.md) for a
complete example.

## Supported writing surface

Use Markdown headings, links, images, lists, quotes, and tables. Write inline
math with `$...$` and display math with `$$...$$`. Escape literal dollar signs
with a backslash or put them in code spans.

To write a definition list in Quarto Markdown, put the term on its own line
and start its definition with a colon:

```markdown
`--no-cache`
:   Recompute results without reading or writing caches.
```

Add a language label such as `python` to a code fence for syntax highlighting.
Use `text` for plain output. Run `diplodocus check` to see diagnostics for
unsupported markup, including raw HTML and unrecognized directives.

## Code blocks

In a Quarto Markdown guide, use a dot before the language to display a
file without running it. Number the lines with `code-line-numbers` and
highlight individual lines or ranges with `code-highlight-lines`.

````markdown
```{.python filename="metrics.py" code-line-numbers="true" code-highlight-lines="2-3"}
def error(actual, predicted):
    difference = actual - predicted
    return abs(difference)
```
````

Set `code-line-numbers: true` in the page front matter to number all blocks.
Use `startFrom="10"` on a display fence to start numbering at 10. Highlight
ranges always count from the first line of the example, starting at 1.
Executable cells accept `filename`, `code-line-numbers`, `start-from`, and
`code-highlight-lines` in their `#|` options.

### Wrap long lines

By default, readers can scroll long lines horizontally. Set
`code-overflow: wrap` in page front matter or `_metadata.yml` to wrap source
lines to the available width. Wrapping preserves the original line numbers
and the text readers copy.

Use `#| code-overflow: scroll` or `#| code-overflow: wrap` to override the
page setting in a cell. On a static fence, use `.code-overflow-scroll` or
`.code-overflow-wrap`.

````markdown
```{.python .code-overflow-wrap}
predictions = model.predict(observations, include_uncertainty=True)
```
````

### Fold cell source

Set `code-fold: true` to hide the source until the reader opens it. Use
`show` to start expanded or `false` to keep the source visible. The output
stays outside the disclosure. Set `code-summary` to replace the default
label, “Code”. Both options work in page front matter and on individual cells.

````markdown
```{python}
#| code-fold: true
#| code-summary: Show the calculation
print(abs(5 - 3))
```
````

Set `code-tools: true` in page front matter to add **Show all code** and
**Hide all code** buttons below the title. These controls open and close
folds and toggle static examples and unfolded cell source. Results stay
visible, and readers cannot reveal source omitted by `echo: false` or
`include: false`. The buttons require JavaScript. Individual folds work
without it.

### Explain lines of code

End a line with a comment such as `# <1>` in Python, R, or Julia, or
`// <1>` in Rust or C++. Follow the block immediately with a numbered list.
Repeat a number to explain several lines together.

````markdown
```python
difference = actual - predicted  # <1>
error = abs(difference)  # <2>
```

1. Subtract the prediction from the observed value.
2. Take the absolute value.
````

The numbers in a display block or executable cell must match the list.
Otherwise the comments and list stay as written. In HTML, select a number
to highlight its explanation and all matching lines. Press Escape to clear
the selection. Copying the code omits the markers.

Set `code-annotations` in page front matter, on a display fence, or in a
cell's options. The default, `below`, keeps the whole list visible.
Use `select` to show one explanation at a time or `hover` to preview it on
hover or keyboard focus. Without JavaScript, readers see the full list.
Choose `false` to leave the comments and list unchanged, or `none` to remove
both the markers and their explanations.

## Figures {#figures}

Put an image on its own line to display it as a figure. The text in brackets
becomes the visible caption. Set `fig-alt` to give the image a separate
description for screen readers. Use `fig-alt=""` when the image is decorative.

```markdown
![Training loss by iteration](plots/loss.png){fig-alt="Loss drops sharply before leveling off" width=65% fig-align=left}
```

Set `width` or `height` in pixels, percentages, or units such as `rem` and `cm`.
A number without a unit is in pixels. Set `fig-align` to `left`, `center`, or
`right`.

Put figures in a fenced div with `layout-ncol` to arrange them in columns, or
set `layout-nrow` to choose the number of rows. Panels stack on narrow screens.
Give the panel and its figures `fig-` IDs to reference them as a group and as
individual subfigures, such as **Figure 1 (a)**. Put the group caption in the
last paragraph of the div.

```markdown
::: {#fig-loss layout-ncol=2}

![Training](plots/training.png){#fig-loss-training}

![Validation](plots/validation.png){#fig-loss-validation}

Loss on the training and validation sets.

:::

See @fig-loss and @fig-loss-validation.
```

Add `.lightbox` to an image's attributes to let readers open it at a larger
size. Set `lightbox: true` in the page front matter to opt in all standalone
figures, and use `.nolightbox` to exempt individual images. Readers can close
the lightbox with Escape. Without JavaScript, the image link opens the image
directly. Images linked to another destination keep that link. Markdown exports
preserve the images and captions in reading order.

## Videos and notebook cells

Put each shortcode in its own paragraph in a QMD page.

```markdown
{{< video media/tour.mp4 title="Project tour" width="640" >}}

{{< video https://youtu.be/VIDEO_ID title="Walkthrough" start="30" >}}
```

Diplodocus copies local MP4, M4V, WebM, and OGV files into the site. You can
also link to an HTTPS video file or a YouTube, Vimeo, or Brightcove player.
Use `aria-label` to give the player a different accessible name. Set `width`
and `height` in pixels or use `aspect-ratio="4x3"`. The default ratio is 16:9.
For video files and YouTube, `start` gives the start time in seconds.
Markdown exports link to the video.

To reuse a calculation, select a labeled code cell in another QMD page in
your site or a code cell in a local Jupyter notebook.

```markdown
{{< embed analysis.qmd#summary >}}

{{< embed results.ipynb#totals echo=true >}}

{{< embed results.ipynb#setup output=false >}}
```

The embed shows the available output by default. If there is no output, it
shows the source. Use `echo=true` to show both or `output=false` to show only
the source. QMD embeds respect the original page's visibility settings and
reuse its execution results.

Diplodocus reads saved notebook results without running the notebook. It
looks for a cell ID first, then a label, then all cells with the matching
tag in notebook order. It displays text, PNG, and JPEG output. It skips
interactive HTML and JavaScript.

## Diagrams

Use `{mermaid}` or `{dot}` in a Quarto Markdown guide to draw a diagram.
The diagram works offline without JavaScript or a running kernel. Markdown
exports keep the diagram source in a code fence.

````markdown
```{mermaid}
%%| label: fig-pipeline
%%| fig-cap: Publishing steps
%%| fig-alt: Extract, validate, then publish
flowchart LR
  A[Extract] --> B[Validate] --> C[Publish]
```

See @fig-pipeline for the order of the steps.

```{dot}
//| fig-cap: Snapshot inputs
digraph G {
  Guides -> Snapshot;
  APIs -> Snapshot;
}
```
````

Place options directly below the opening fence. Start each option with
`%%|` for Mermaid or `//|` for Graphviz. Use `fig-align` to position the
image and `echo: true` to show the source above it. A `fig-` label lets
you [refer to the figure](#numbered-cross-references) by number.

You can also use plain `mermaid`, `dot`, or `graphviz` fences without options.
If a diagram uses syntax the renderer cannot draw, the page shows the source
instead. For exact control over the layout, include a [figure](#figures).

## Callouts

In a Quarto Markdown guide, start a callout with a heading to give it a
title. You can also set `title="Check the input"` on the opening line.
Without a title, the callout displays its type.

```markdown
::: {.callout-tip collapse="true" appearance="simple"}
## Check the input

Run the example with a small dataset first.
:::
```

Set `collapse="true"` to start closed or `collapse="false"` to start open.
Omit `collapse` to keep the content visible.

The default style has a shaded header and an icon. Use `appearance="simple"`
to remove the shading or `appearance="minimal"` for a plain border without
an icon. Set `icon="false"` to hide the icon in any style. To set defaults
for a page, use `callout-appearance` and `callout-icon` in its front matter.

## Numbered cross-references {#numbered-cross-references}

Give a figure, table, display equation, listing, section, or callout a typed ID
in a QMD page. Refer to it with `@fig-loss` or the corresponding ID. For
example, this renders the image with a numbered caption and links to it as
**Figure 1**.

```markdown
The training loss falls steadily in @fig-loss.

![Training loss by iteration](plots/loss.png){#fig-loss}
```

  | Target   | Where to put the ID                                                                   |
  | ------   | -------------------                                                                   |
  | Figure   | On a standalone image, or on a fenced div with a final caption paragraph              |
  | Table    | At the end of a pipe table caption, as in `: Results {#tbl-results}`                  |
  | Equation | After the closing math delimiters, as in `$$ {#eq-loss}`                              |
  | Listing  | On a display fence, as in `{#lst-setup .python lst-cap="Setup"}`                      |
  | Section  | At the end of a heading, as in `## Installation {#sec-install}`                       |
  | Callout  | On the callout div, using `nte-`, `tip-`, `wrn-`, `imp-`, or `cau-` to match its type |

You can also use a fenced div with a `tbl-` or `lst-` ID around a table or
listing. For a fenced executable cell, use its `label` option with a `fig-`,
`tbl-`, or `lst-` prefix to reference the cell.

To reference the source and its output separately, give the source a
`lst-label` starting with `lst-` and a caption with `lst-cap`. Keep `label` and
`fig-cap` or `tbl-cap` for the output.

> ````markdown
> The code in @lst-trend produces @fig-trend.
>
> ```{r}
> #| lst-label: lst-trend
> #| lst-cap: Plot the measurements
> #| label: fig-trend
> #| fig-cap: Measurements over time
> plot(1:3, c(3, 1, 2))
> ```
> ````

The listing shares its numbering with other code listings. Its caption stays
visible when the code is folded. Hiding the source with `echo: false` in an
executable collection also hides the listing caption.

Numbering starts at 1 for each target type on each page and follows the order of
the labeled targets. Use `[-@fig-loss]` to link with just the number, or
`[@fig-loss; @tbl-results]` for a group of links.

References look for a target on the current page first. To link to a target in
another guide, use an ID that identifies one target across the published guides.
`diplodocus check` reports missing and ambiguous targets.

### Cross-reference labels

Use `crossref` in the page front matter to change caption titles, references,
and numbering. These settings label the first figure **Plot I** in its
caption and **Fig. I** in links to it, including links from other pages.

```yaml
crossref:
  fig-title: Plot
  fig-prefix: Fig.
  fig-labels: roman
  tbl-prefix: Tab.
  title-delim: "."
  subref-labels: alpha A
```

Use the ID prefix for each type, such as `tbl` for tables or `thm` for
theorems. Set `labels` for all types or override it with a setting such as
`tbl-labels`. Choose `arabic` (1, 2), `roman` (I, II), `roman i` (i, ii),
or `alpha` followed by a starting letter, such as `alpha c` (c, d).
Subfigures and subtables use `subref-labels`, which defaults to `alpha a`.

Set `ref-hyperlink: false` under `crossref` to show references on the page
as plain text. Diplodocus still checks that each target exists.

### Subtables

Give a fenced div a `tbl-` ID and each table its own `tbl-` ID. The final
paragraph in the div serves as the shared caption.

> ```markdown
> Compare @tbl-sales with the summer results in @tbl-summer.
>
> ::: {#tbl-sales layout-ncol=2}
>
> | Region | Sales |
> |--------|------:|
> | North  |    42 |
>
> : Spring {#tbl-spring}
>
> | Region | Sales |
> |--------|------:|
> | North  |    57 |
>
> : Summer {#tbl-summer}
>
> Sales by season.
> :::
> ```

If this is the first table on the page, `@tbl-sales` links to Table 1 and
`@tbl-summer` links to Table 1 (b). To show only the letter above a subtable,
omit the caption text and keep the ID, as in `: {#tbl-summer}`.

### Theorems and proofs

Give a fenced div a `thm-` ID to number a theorem. The first heading inside
the div names the theorem without adding a section to the table of contents.
You can also supply a name with the `name` attribute. Use the `.proof` class
for an unnumbered proof.

> ```markdown
> By @thm-even, the sum is even.
>
> ::: {#thm-even}
>
> ## Sum of two even integers
>
> The sum of two even integers is even.
> :::
>
> ::: {.proof name="By substitution"}
> Write the integers as $2m$ and $2n$. Their sum is $2(m+n)$.
> :::
> ```

Each type has its own counter on each page. For example, the first theorem
and the first lemma appear as **Theorem 1** and **Lemma 1**. Use
`[-@thm-even]` to link with just the number.

| ID prefix | Type        |
|-----------|-------------|
| `thm-`    | Theorem     |
| `lem-`    | Lemma       |
| `cor-`    | Corollary   |
| `prp-`    | Proposition |
| `cnj-`    | Conjecture  |
| `def-`    | Definition  |
| `exm-`    | Example     |
| `exr-`    | Exercise    |
| `sol-`    | Solution    |
| `rem-`    | Remark      |
| `alg-`    | Algorithm   |

## Grid and list tables

Use a grid table or a list table when cells need multiple paragraphs, lists,
or code blocks. A grid table uses `+`, `-`, and `|` to draw cell boundaries.
Use `=` in the divider after the header.

```markdown
+--------+-------------------+
| Input  | Result            |
+========+===================+
| Empty  | No rows returned. |
+--------+-------------------+

: Results by input {#tbl-results tbl-colwidths="[30,70]"}
```

In a `.list-table` div, use an outer bullet for each row and a nested bullet
for each cell. Put an optional caption before the list.

```markdown
::: {.list-table #tbl-options aligns="l,r" tbl-colwidths="[65,35]"}
Available options.

- - Option
  - Default
- - Retries
  - 3
:::
```

List tables use the first row as the header by default. Set `header-rows=0`
for a table without a header, or set a larger count for multiple header
rows. Use `aligns` with `l`, `c`, `r`, or `d` for left, center, right, or
default alignment.

Set `tbl-colwidths` on a grid or pipe table's caption or on a `.list-table`
div. Give one positive weight per column. A page-level
`tbl-colwidths: [30, 70]` supplies defaults to tables with two columns.
For a grid or pipe table without a caption, you can still put the width
attribute on the caption line. HTML uses the authored widths. Markdown
exports preserve complex cells as nested lists.

## Footnotes

Use `[^label]` for a named footnote and define it elsewhere in the guide.
Use `^[Text goes here.]` for a short note written inline.

```markdown
The benchmark uses a fixed seed.[^seed]
Timings exclude startup.^[Each run starts with a fresh process.]

[^seed]: We use the same seed across all runs.

    Indent a continuation paragraph by four spaces.
```

Diplodocus numbers notes in the order readers first encounter them.
Repeated references to the same named note share a number and each gets a
return link. A named note's anchor stays the same when other notes are added
before it. `diplodocus check` reports missing or duplicate definitions.

## Citations

In a Quarto Markdown page, list a local BibTeX file in the page front matter.
Use `@smith` for a citation in the text. Add a locator for a page, chapter,
or section with `[@smith, p. 12]`, `[@smith, chap. 3]`, or
`[@smith, sec. 2.1]`.

```markdown
---
bibliography: references.bib
nocite: |
  @reading, @background
---

The study reports similar results [@smith, p. 12].

## Further reading

::: {#refs}
:::
```

Use `nocite` to include entries in the bibliography without citing them in the
text. Use `nocite: "@*"` to include every entry from the declared bibliography
files.

Put a `#refs` div where the bibliography should appear. Without a div,
Diplodocus uses an existing **References** heading or adds a **References**
section at the end of the page.

The default style is Chicago author–date. Set `csl` in the front matter to
use a local CSL style. The `bibliography` field also accepts a list of files.
Paths resolve from the page's directory and must stay within that directory
or its subdirectories.

## Guide titles and navigation

Use QMD front matter to set the guide title and introduce the page.

```yaml
---
title: Comparing models
subtitle: A worked example
description: Compare predictions on a shared dataset.
author:
  - Maya Chen
  - name: Rafael Ortiz
date: 2026-03-05
toc-depth: 2
number-sections: true
number-depth: 2
---
```

The guide displays the subtitle, authors, date, and description above the body.
The description also supplies the HTML page description. Use a single name or a
list for `author`. Each name can be a string or a map with a `name` field. Write
the date as you want it to appear.

Use `toc-depth` to limit the **On this page** list, or `toc: false` to hide it.
Use `number-sections: true` to number section headings and `number-depth` to
limit numbering to the first few levels. Depth starts at 1 for the highest
section level below the page title. Add `.unnumbered` to skip numbering for one
heading or `.unlisted` to omit a heading from **On this page**.

## Page layout

Choose a page layout in YAML front matter for GFM, QMD, or R Markdown:

  | Layout | Width and navigation                                                                     |
  | ------ | ---------------------------------------------------------------------------------------- |
  | `docs` | Default documentation layout, with a sidebar and the **On this page** table of contents. |
  | `wide` | The landing page's wide, centered container, without either sidebar.                     |
  | `full` | The navbar's full container and matching outer gutters, without either sidebar.          |

For example, use `wide` for a project overview:

```markdown
---
layout: wide
---

# Project overview

Your page content goes here.
```

Use `layout: full` when tables or plots need the same width as the navbar.
Both wider layouts retain the navbar, search, and footer. At the site root,
`presentation.home` takes precedence over the page layout.

### Widen a block

For a wide table, plot, or code example in a QMD page, use a top-level
fenced div. The `.column-page` class extends halfway into the article’s
gutters. Use `.column-screen` to fill both gutters. The sidebar and table
of contents keep their space. Nested blocks stay within their parent.

```markdown
::: {.column-page}

| Model | Training time | Prediction time | Accuracy |
|-------|--------------:|----------------:|---------:|
| Tree  |           2 s |            3 ms |      91% |

:::
```

### Arrange blocks side by side

Set `layout-ncol` on a QMD div to choose the number of equal-width columns,
or `layout-nrow` to choose the number of rows. Each block occupies one cell.
Wrap several blocks in a `.column` div to keep them together.

```markdown
:::: {layout-ncol=2}

::: {.column}

**Training**

Fit the model on the training set.

:::

::: {.column}

**Evaluation**

Measure prediction error on the test set.

:::

::::
```

Columns stack in reading order on small screens. Markdown exports preserve
that order. Use a separate outer div to widen the entire grid.

### Add margin notes

Use `.aside` for a short note attached to a sentence. For a separate note
with several paragraphs, a list, or a figure, use a `.column-margin` div
before the passage it accompanies.

```markdown
Keep a test set for evaluation. [Use it only after fitting the model.]{.aside}

::: {.column-margin}

Use the same units for both measures.

:::

Compare the mean absolute error and the root mean squared error.
```

On wide screens, notes sit between the text and the table of contents.
On smaller screens and inside other blocks, they appear in reading order.
Markdown exports put short notes in parentheses and block notes in quotes.

## Tabsets

Use a fenced div with the `.panel-tabset` class to present alternatives in tabs.
The highest-level headings directly inside the div become tab labels. Lower-level
headings remain inside their panels. This syntax works in GFM, QMD, and R Markdown:

````markdown
::: {.panel-tabset group="language"}

### Python {icon="python"}

```python
print("Hello")
```

### R {.active icon="r"}

```r
print("Hello")
```

:::
````

The first tab opens by default; add `.active` to another tab heading to select it
instead. The optional `group` attribute synchronizes tabs with matching labels
in other tabsets in the same group on the page. Readers can switch tabs with the
arrow keys, Home, or End. Links into a hidden panel reveal it automatically.
Without JavaScript, all panels appear in document order under their headings.
Markdown exports retain every panel as ordinary sections.

The optional `icon` attribute adds a decorative icon beside a tab label.
Use `cpp`, `julia`, `python`, `r`, or `rust` for languages, and `linux`,
`macos`, or `windows` for platforms. Keep the label in the heading, for
example `### macOS {icon="macos"}`.

## Links and assets

Use ordinary relative links between declared pages, including links across
collections. For example, `[CLI Reference](../reference/cli.md)` targets the CLI
reference in another collection.
Local fragment links must name an existing heading anchor. Keep images and other
local assets inside a declared source boundary and link to them with relative
paths. Diplodocus validates local destinations and copies accepted assets into
the generated site. It creates smaller variants of large PNG and JPEG images
and keeps the originals available. Readers' browsers load remote HTTP and
HTTPS images from their original hosts.

### SVG conversion

Local SVGs must use supported static markup. If Diplodocus reports
`invalid-content-image` for a plotting tool's SVG, export the figure as a PNG
or convert it with the repository's
[`convert-svg.py`](../../scripts/convert-svg.py) helper. With Cairo and `uv`
installed, run this command from a Diplodocus checkout:

```sh
uv run scripts/convert-svg.py /path/to/docs/images/plot.svg
```

The helper writes `plot.png` beside the SVG. Update the Markdown link to the
PNG, keep meaningful alternative text, and run `diplodocus check`.

## Include shared content

GFM and QMD pages can include whole local files, including nested partials.
For GFM, put this directive on its own unindented line, separated from other
content by blank lines:

```markdown
<!--@include: ./parts/basics.md-->
```

QMD uses Quarto's include syntax:

```markdown
{{< include ./parts/basics.qmd >}}
```

By default, relative links, images, reference definitions, and nested includes
resolve from the directory of the file that contains them. To follow
[Quarto's include rules](https://quarto.org/docs/authoring/includes.html),
set this option in the main QMD page's frontmatter or in `_metadata.yml`:

```yaml
include-paths: document
```

For example, if `guides/start.qmd` includes `_parts/setup.qmd`, an image named
`chart.svg` in the partial resolves to `guides/chart.svg` with `document` and
`guides/_parts/chart.svg` with the default, `partial`. The same rule applies
to nested `include` and `include-code` directives. Diplodocus checks only the
selected directory. Set `include-paths: partial` on a page to override a shared
`document` setting. GFM always uses the containing file's directory.

To start an include path at the collection's source root, use `@/` in GFM or
`/` in QMD. Targets must stay inside the declared repository. GFM accepts
`.md` and QMD accepts `.md` and `.qmd`. Double-quote paths containing spaces.

Partials cannot declare frontmatter. The main page owns metadata, execution
settings, and the working directory for included cells. In a QMD collection,
start a file or directory name with an underscore (for example, `_intro.qmd`
or `_parts/setup.md`) to include content without publishing it as a page.
You can still configure such a file as an explicit page. In GFM, keep
partials outside the collection directory to avoid publishing them.

Missing files and include cycles fail validation. Diagnostics point to the
original source and show the include chain.

Whole-file Markdown includes currently have no line, region, or heading
selectors. Includes apply only to GFM and QMD collections.

### Include source code

Place a code include on its own line inside a top-level fence. This GFM
example includes lines 3 through 8 of `demo.py`.

> ````markdown
> ```python
> <!--@include-code: ../examples/demo.py{3-8}-->
> ```
> ````

QMD uses shortcode syntax.

> ````markdown
> ```python
> {{< include-code "../examples/my demo.py"{3-8} >}}
> ```
> ````

Omit `{3-8}` to include the entire file. Ranges are one-based and inclusive.
Code includes accept local UTF-8 files of any extension and use the same path
roots and repository boundary as Markdown includes. Each selected line keeps
its original indentation and receives any leading whitespace from the
directive line. Markdown syntax, fence markers, and nested directives in the
included lines stay inside the fence. In executable QMD cells, put cell options
in the page. A blank line separates options from included code that starts
with an option-like comment.

`include-code` is a Diplodocus extension. Whole-file Markdown directives remain
literal inside fences. Code directives inside indented code, block quotes,
and lists also remain literal.

## Browser components

For custom interactive tools, see [browser components](authoring/components.md)
in the Advanced section. Ordinary guides can use Markdown, code examples, and
images without a browser bundle.
