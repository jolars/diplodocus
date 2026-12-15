# Document package releases

A release build uses the confirmed version of each package. Packages in a
monorepo can have independent tags and release schedules. The site gives each
release a permanent URL and shows the latest confirmed version at the package's
usual address. Project guides still come from the checkout with
`diplodocus.yaml`.

## Declare the release tag

Add `releases` to each package that should use released sources. Keep its usual
repository, metadata, extraction targets, and authored content declarations.

```yaml
packages:
  - id: python
    name: My Python package
    slug: python
    ecosystem: python
    path: packages/python
    metadata-path: pyproject.toml
    targets:
      - {id: api, extractor: python, path: src/mypackage, role: public-api}
    releases:
      tag: mypackage-python-v{version}
      runner: [./docs/run-release-extraction.sh]
```

The version comes from the tag's `{version}` placeholder. A package's newest
confirmed stable version supplies its unversioned routes. If it only has
prereleases, the newest confirmed prerelease supplies them.

## Confirm a release and build the site

From the current documentation checkout with the release tags available, run
this step after the package publishes. Replace the tag and commit with the ones
used to publish the package.

```sh
diplodocus release record --package python --tag mypackage-python-v1.2.0 \
  --revision "$RELEASE_COMMIT"
diplodocus build --releases
```

`release record` adds the version and resolved commit to
`diplodocus.releases.json` beside the configuration file. Preserve this file
between CI runs. Pass `--release-index PATH` to use a different file.
Confirm older tags the same way to add to the archive. Every package marked
with `releases` needs at least one entry. Routine `build`, `check`, and `serve`
use your development sources.

The newest Python reference remains available at `packages/python/`. Version
`1.2.0` also has a permanent address under
`packages/python/versions/1.2.0/`. The version switcher opens the same page in
another release when that page exists. Global search includes the current
release of each package. A link with the target `python@1.2.0::mypackage.fit` in
your own documentation selects a specific release.

## Prepare a tagged checkout

Diplodocus uses the current site configuration and the package's sources
and owned pages from its confirmed tag. A release runner receives the
Diplodocus extraction command and arguments. Put the runner beside your
current configuration, or on `PATH`. It runs from the tagged worktree.
Use it to install the checkout's dependencies or select its runtime before
executing the command it receives. Keep tracked files intact and write any
build artifacts to untracked paths.

A package guide's examples use the guide's release by default. An example
that selects a sibling package uses the version selected for that package by
the site. For an example against a released package, its runner receives the
interpreter command in the tagged checkout.

```sh
#!/bin/sh
set -eu
uv sync --locked --project packages/python
uv pip install --python packages/python/.venv/bin/python sphinx
exec uv run --no-sync --project packages/python "$@"
```

The runner can read `DIPLODOCUS_RELEASE_PACKAGE`, `DIPLODOCUS_RELEASE_VERSION`,
`DIPLODOCUS_RELEASE_TAG`, `DIPLODOCUS_RELEASE_REVISION`, and
`DIPLODOCUS_PROJECT_ROOT`. List project files that the runner reads under
`runner-inputs` so edits invalidate cached release extractions.

Diplodocus caches completed release extractions in `.diplodocus/cache/releases/`.
CI can preserve this directory to reuse other packages' results. After changing
the build environment, use `build --releases --no-cache` to extract everything
again. A failed release build leaves the previous site available.

To extract and render on separate machines, use `diplodocus extract --releases
--output releases.sqlite`, then `diplodocus generate --input releases.sqlite`.
