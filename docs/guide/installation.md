# Installation

## PyPI

Install the CLI with:

```sh
uv tool install diplodocus
```

You can also run `pipx install diplodocus`. Prebuilt wheels install the CLI
without a Rust toolchain. Install the language runtimes and package dependencies
your documentation needs separately.

## npm

With Node.js 22 or later, install the CLI with:

```sh
npm install --global diplodocus
```

npm installs a prebuilt binary for Linux, macOS, or Windows on x64 and ARM64.
Keep optional dependencies enabled so npm can install the binary that matches
your Node.js architecture. On Windows, PyPI also provides x64 and ARM64 wheels
that match your Python architecture.

## Standalone installers

Install the latest prebuilt CLI on Linux or macOS with:

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://diplodocus.cc/install | sh
```

This script downloads and runs the latest release's cargo-dist installer. It
installs the executable in Cargo's binary directory, normally `~/.cargo/bin`.
Language runtimes and package dependencies must be installed separately.

On Windows, run this in PowerShell:

```powershell
irm https://diplodocus.cc/install.ps1 | iex
```

You can also build the CLI from a source checkout with the pinned Rust toolchain
and dependencies:

```sh
git clone https://github.com/jolars/diplodocus.git
cd diplodocus
devenv shell
cargo build --locked --bin diplodocus
cargo run --locked -- --help
```

The `devenv` shell also provides Python, R, Julia, Jupyter kernels, browser
tools, and a separate pinned nightly Rust documentation toolchain used by the
project examples and tests. A workspace that only contains Markdown does not
need these language runtimes. Rust extraction requires the prepared
documentation toolchain, Cargo.lock, and cached dependencies; see [Rust
extraction](extraction.md). R API extraction requires R on `PATH` and installed
dependencies for package-wide imports. Rd examples additionally require
`pkgload`, `evaluate`, a loadable checkout with prebuilt extensions, and the
dependencies used by those examples. Extraction loads that checkout and executes
its examples. Generating a site from an exported snapshot needs none of these
runtimes. Executable QMD pages need the selected Jupyter kernel already
installed and discoverable. Diplodocus never installs a workspace's dependencies
or kernels.

After the crate is published, `cargo install diplodocus --locked` will install
the CLI from crates.io. Until then, run it with `cargo run --locked --` from
this checkout, or invoke the compiled binary at `target/debug/diplodocus`.

## Man pages and shell completions

A source build writes section 1 man pages to `target/man/`. Run
`man -l target/man/diplodocus.1` to open the main page or
`man -l target/man/diplodocus-bundle-export.1` for the `bundle export` command.
Completion scripts for Bash, Fish, Zsh, PowerShell, and Elvish are available
in `target/completions/`. Prebuilt release archives include the same files in
their `man/` and `completions/` directories.

The Nix package installs the man pages and the Bash, Fish, and Zsh completion
scripts. With the package on your profile, use `man diplodocus` or
`man diplodocus-bundle-export`.

## GitHub Actions

Use [setup-diplodocus](https://github.com/jolars/setup-diplodocus) to install
and cache the prebuilt CLI in CI. After checking out your project and preparing
its language runtimes and dependencies, run:

```yaml
- uses: jolars/setup-diplodocus@v0
  with:
    version: "0.4.0"
- run: diplodocus build
```

The action accepts an exact CLI version with or without `v`, or `latest`. Pin an
exact version for reproducible builds. The action version is independent of the
CLI version, and your workflow controls the build commands and output.

Continue with the [quick start](quick-start.md).
