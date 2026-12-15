//! Confirmed Git releases and the isolated inputs to a release site build.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::configuration::{
    PackageBundleConfiguration, PackageConfiguration, RepositoryConfiguration,
    SidebarConfiguration, SidebarItem, WorkspaceConfiguration, load_configuration,
};
use crate::ir::PackageRelease;
use crate::snapshots::Snapshot;

const INDEX: &str = "diplodocus.releases.json";

tokio::task_local! {
    static IMPORTS: BTreeMap<String, ReleaseImport>;
    static CAPTURE: ();
}

#[derive(Debug, Clone)]
pub(crate) struct ReleaseImport {
    pub release: PackageRelease,
    pub path: PathBuf,
    pub fingerprint: String,
    capture: CapturePaths,
    unit: Unit,
    project_root: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct CapturePaths {
    repositories: BTreeMap<String, PathBuf>,
    inputs: BTreeSet<PathBuf>,
}

impl CapturePaths {
    pub(crate) fn observe(
        sources: &crate::assembly::WorkspaceSources,
        resolved: &crate::validation::ResolvedWorkspace,
    ) -> io::Result<Option<Self>> {
        if !capturing() {
            return Ok(None);
        }
        let repositories = &sources.paths().repositories;
        let root = git_root(&repositories[0].path)?;
        let repositories = repositories
            .iter()
            .map(|repo| {
                let offset = repo.path.strip_prefix(&root).map_err(io::Error::other)?;
                Ok((repo.id.clone(), offset.to_owned()))
            })
            .collect::<io::Result<_>>()?;
        let inputs = sources
            .input_paths()
            .chain(resolved.shared_file_targets().map(Path::to_owned))
            .filter(|path| path.starts_with(&root))
            .flat_map(|path| fs::canonicalize(&path).ok().into_iter().chain([path]))
            .filter_map(|path| path.strip_prefix(&root).ok().map(Path::to_owned))
            .filter(|path| Self::relative(path))
            .collect();
        Ok(Some(Self {
            repositories,
            inputs,
        }))
    }

    pub(crate) fn set_source_prefixes(
        &self,
        workspace: &mut crate::ir::Workspace,
    ) -> io::Result<()> {
        for (id, offset) in &self.repositories {
            if !offset.as_os_str().is_empty() {
                let path =
                    crate::paths::portable_relative_path(offset, "release repository", offset)
                        .map_err(io::Error::other)?;
                workspace
                    .repositories
                    .get_mut(id)
                    .expect("captured repository")
                    .source_path_prefix = Some(path);
            }
        }
        Ok(())
    }

    fn relative(path: &Path) -> bool {
        path.components().all(|part| {
            matches!(
                part,
                std::path::Component::Normal(_) | std::path::Component::CurDir
            )
        })
    }

    fn valid(&self) -> bool {
        self.repositories
            .values()
            .chain(&self.inputs)
            .all(|path| Self::relative(path))
    }
}

pub(crate) async fn with_imports<T>(
    imports: BTreeMap<String, ReleaseImport>,
    operation: impl Future<Output = T>,
) -> T {
    IMPORTS.scope(imports, operation).await
}

pub(crate) async fn capture<T>(operation: impl Future<Output = T>) -> T {
    CAPTURE.scope((), operation).await
}

pub(crate) fn capturing() -> bool {
    CAPTURE.try_with(|_| ()).is_ok()
}

pub(crate) fn with_import<T>(id: &str, operation: impl FnOnce(&ReleaseImport) -> T) -> Option<T> {
    IMPORTS
        .try_with(|imports| imports.get(id).map(operation))
        .ok()
        .flatten()
}

pub(crate) fn checkout_roots() -> BTreeSet<PathBuf> {
    IMPORTS
        .try_with(|imports| {
            imports
                .values()
                .map(|import| import.unit.git_root.clone())
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn header_repository(
    id: &str,
    repositories: &BTreeMap<String, crate::ir::Repository>,
) -> Option<crate::ir::Repository> {
    IMPORTS
        .try_with(|imports| {
            imports
                .values()
                .filter(|import| import.release.latest)
                .find_map(|import| {
                    let capture_id = if import.release.repository == id {
                        format!("release:{}", import.unit.id)
                    } else {
                        format!("release:{}:{id}", import.unit.id)
                    };
                    repositories.get(&capture_id).cloned()
                })
        })
        .ok()
        .flatten()
}

pub(crate) fn expand(configuration: &mut WorkspaceConfiguration) {
    let _ = IMPORTS.try_with(|imports| {
        let latest: BTreeMap<_, _> = imports
            .iter()
            .filter(|(_, entry)| entry.release.latest)
            .map(|(id, entry)| (entry.release.package.as_str(), id.as_str()))
            .collect();
        let release_repositories: BTreeMap<_, _> =
            imports
                .values()
                .flat_map(|import| {
                    let prefix = format!("release:{}:", import.unit.id);
                    std::iter::once((import.release.repository.as_str(), &import.project_root))
                        .chain(import.unit.configuration.repositories.iter().filter_map(
                            move |repository| {
                                let id = repository.id.strip_prefix(&prefix)?;
                                Some((id, &import.project_root))
                            },
                        ))
                })
                .collect();
        let rename = |id: &mut String| {
            if let Some(instance) = latest.get(id.as_str()) {
                *id = (*instance).into();
            }
        };
        configuration
            .packages
            .retain(|package| !latest.contains_key(package.id.as_str()));
        configuration
            .content
            .retain(|entry| entry.owner == "project" || !latest.contains_key(entry.owner.as_str()));
        // A release-only root can be absent from a sparse current checkout.
        let presentation = &configuration.presentation;
        let live_repositories: BTreeSet<_> = configuration
            .packages
            .iter()
            .map(|package| &package.repository)
            .chain(
                configuration
                    .content
                    .iter()
                    .map(|content| &content.repository),
            )
            .chain(presentation.assets.iter().map(|asset| &asset.repository))
            .chain(
                presentation
                    .asset_directories
                    .iter()
                    .map(|asset| &asset.repository),
            )
            .chain(
                presentation
                    .logo_images()
                    .into_iter()
                    .filter_map(|(_, image)| image.map(|(repo, _)| repo)),
            )
            .chain(
                presentation
                    .open_graph
                    .iter()
                    .map(|image| &image.repository),
            )
            .collect();
        configuration.repositories.retain(|repository| {
            live_repositories.contains(&repository.id)
                || release_repositories
                    .get(repository.id.as_str())
                    .is_none_or(|root| {
                        !fs::metadata(root.join(&repository.path))
                            .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
                    })
        });
        let mounts: BTreeMap<_, _> = configuration
            .package_bundles
            .iter()
            .filter_map(|bundle| Some((bundle.package.clone(), bundle.mount.clone()?)))
            .collect();
        configuration
            .package_bundles
            .retain(|bundle| !latest.contains_key(bundle.package.as_str()));
        for (id, import) in imports {
            configuration
                .package_bundles
                .push(PackageBundleConfiguration {
                    package: id.clone(),
                    // This declaration supplies an identity to configuration validation.
                    // The assembler reads the corresponding scoped release artifact.
                    path: Some(import.path.clone()),
                    mount: mounts.get(&import.release.package).cloned(),
                    local_override: false,
                    github_release: None,
                });
        }
        for members in &mut configuration.concepts {
            for member in &mut members.members {
                rename(&mut member.package);
            }
        }
        for edge in &mut configuration.relationships {
            rename(&mut edge.from);
            rename(&mut edge.to);
        }
        for dependencies in configuration
            .packages
            .iter_mut()
            .map(|p| &mut p.incremental)
            .chain(configuration.content.iter_mut().map(|c| &mut c.incremental))
        {
            for id in &mut dependencies.depends_on {
                rename(id);
            }
        }
        if let Some(package) = &mut configuration.presentation.primary_package {
            rename(package);
        }
        fn sidebar(items: &mut [SidebarItem], rename: &impl Fn(&mut String)) {
            for item in items {
                if let Some(package) = &mut item.api_package {
                    rename(package);
                }
                sidebar(&mut item.items, rename);
            }
        }
        if let Some(sidebars) = &mut configuration.presentation.sidebar {
            match sidebars {
                SidebarConfiguration::Single(items) => sidebar(items, &rename),
                SidebarConfiguration::Multiple(groups) => {
                    for items in groups.values_mut() {
                        sidebar(items, &rename);
                    }
                }
            }
        }
    });
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Confirmation {
    package: String,
    version: String,
    tag: String,
    revision: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReleaseIndex {
    format_version: u32,
    releases: Vec<Confirmation>,
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

pub(crate) fn index_path(config: &Path, index: Option<PathBuf>) -> PathBuf {
    index.unwrap_or_else(|| config.with_file_name(INDEX))
}

fn read_index(contents: &[u8]) -> io::Result<ReleaseIndex> {
    let index: ReleaseIndex = serde_json::from_slice(contents).map_err(io::Error::other)?;
    if index.format_version != 1 {
        return Err(invalid("unsupported release index format version"));
    }
    let mut keys = BTreeSet::new();
    if index
        .releases
        .iter()
        .any(|entry| !keys.insert((&entry.package, &entry.version)))
    {
        return Err(invalid("duplicate package version in the release index"));
    }
    Ok(index)
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Version {
    Semver(semver::Version),
    Python(pep440_rs::Version),
    R(Vec<u64>),
}

impl Version {
    fn parse(ecosystem: &str, version: &str) -> Option<Self> {
        if version.is_empty()
            || !version.as_bytes()[0].is_ascii_digit()
            || !version
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-+_!".contains(&b))
        {
            return None;
        }
        match ecosystem {
            "python" => version.parse().ok().map(Self::Python),
            "r" => {
                let mut parts = version
                    .split(['.', '-'])
                    .map(str::parse)
                    .collect::<Result<Vec<u64>, _>>()
                    .ok()?;
                while parts.last() == Some(&0) {
                    parts.pop();
                }
                Some(Self::R(parts))
            }
            _ => semver::Version::parse(version).ok().map(Self::Semver),
        }
    }

    fn stable(&self) -> bool {
        match self {
            Self::Semver(version) => version.pre.is_empty(),
            Self::Python(version) => !version.any_prerelease(),
            Self::R(_) => true,
        }
    }

    fn release_cmp(&self, other: &Self) -> Ordering {
        self.stable()
            .cmp(&other.stable())
            .then_with(|| self.cmp(other))
    }
}

pub(crate) fn compare_versions(ecosystem: &str, a: &str, b: &str) -> Ordering {
    match (Version::parse(ecosystem, a), Version::parse(ecosystem, b)) {
        (Some(a), Some(b)) => a.release_cmp(&b),
        _ => a.cmp(b),
    }
}

pub(crate) fn valid_release(
    workspace: &crate::ir::Workspace,
    id: &str,
    release: &PackageRelease,
) -> bool {
    let Some(package) = workspace.packages.get(id) else {
        return false;
    };
    let version = Version::parse(&package.ecosystem, &release.version);
    id == format!("{}@{}", release.package, release.version)
        && !workspace.packages.contains_key(&release.package)
        && !release.slug.is_empty()
        && release
            .slug
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        && !release.tag.is_empty()
        && matches!(release.revision.len(), 40 | 64)
        && release.revision.bytes().all(|b| b.is_ascii_hexdigit())
        && version.is_some()
        && package
            .version
            .as_deref()
            .is_none_or(|actual| Version::parse(&package.ecosystem, actual) == version)
        && workspace
            .repositories
            .get(&package.repository)
            .and_then(|repo| repo.revision.as_deref())
            == Some(&release.revision)
}

fn tag_version<'a>(package: &PackageConfiguration, tag: &'a str) -> io::Result<(&'a str, Version)> {
    let release = package.releases.as_ref().ok_or_else(|| {
        invalid(format!(
            "package `{}` has no releases declaration",
            package.id
        ))
    })?;
    let (prefix, suffix) = release
        .tag
        .split_once("{version}")
        .filter(|(_, suffix)| !suffix.contains("{version}"))
        .ok_or_else(|| {
            invalid(format!(
                "package `{}` needs one {{version}} in releases.tag",
                package.id
            ))
        })?;
    let version = tag
        .strip_prefix(prefix)
        .and_then(|tag| tag.strip_suffix(suffix))
        .ok_or_else(|| {
            invalid(format!(
                "tag `{tag}` does not match `{}` for `{}`",
                release.tag, package.id
            ))
        })?;
    let parsed = Version::parse(&package.ecosystem, version).ok_or_else(|| {
        invalid(format!(
            "tag `{tag}` has an invalid {} version: `{version}`",
            package.ecosystem
        ))
    })?;
    Ok((version, parsed))
}

fn directory(path: &Path) -> &Path {
    path.parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}

fn repository(
    config: &WorkspaceConfiguration,
    package: &PackageConfiguration,
) -> io::Result<RepositoryConfiguration> {
    config
        .repositories
        .iter()
        .find(|repo| repo.id == package.repository)
        .cloned()
        .or_else(|| {
            config
                .implicit_repository()
                .filter(|repo| repo.id == package.repository)
        })
        .ok_or_else(|| invalid(format!("unknown repository `{}`", package.repository)))
}

fn git(repo: &Path, args: &[&std::ffi::OsStr]) -> io::Result<String> {
    git_with_promisor_fetch(repo, args, false)
}

fn git_with_promisor_fetch(
    repo: &Path,
    args: &[&std::ffi::OsStr],
    fetch: bool,
) -> io::Result<String> {
    let mut command = Command::new("git");
    for name in crate::provenance::GIT_REPOSITORY_ENV {
        command.env_remove(name);
    }
    let result = command
        .current_dir(repo)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_NO_LAZY_FETCH", if fetch { "0" } else { "1" })
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .args(args)
        .output()?;
    if result.status.success() {
        String::from_utf8(result.stdout)
            .map(|value| value.trim_end_matches(['\r', '\n']).to_owned())
            .map_err(io::Error::other)
    } else {
        Err(invalid(
            String::from_utf8_lossy(&result.stderr).trim().to_owned(),
        ))
    }
}

fn commit(repo: &Path, tag: &str) -> io::Result<String> {
    let reference = format!("refs/tags/{tag}");
    git(repo, &["check-ref-format".as_ref(), reference.as_ref()])
        .map_err(|_| invalid(format!("invalid Git tag `{tag}`")))?;
    let selector = format!("{reference}^{{commit}}");
    git(
        repo,
        &[
            "rev-parse".as_ref(),
            "--verify".as_ref(),
            "--end-of-options".as_ref(),
            selector.as_ref(),
        ],
    )
    .map_err(|error| {
        invalid(format!(
            "cannot resolve tag `{tag}` in {}: {error}. Fetch the release tags before building.",
            repo.display()
        ))
    })
}

fn ensure_revision(actual: &str, expected: &str, tag: &str) -> io::Result<()> {
    if actual.eq_ignore_ascii_case(expected) {
        Ok(())
    } else {
        Err(invalid(format!(
            "tag `{tag}` points to {actual}; expected {expected}"
        )))
    }
}

pub(crate) fn record(
    config_path: &Path,
    index_path: &Path,
    id: &str,
    tag: &str,
    revision: Option<&str>,
) -> io::Result<()> {
    let config = load_configuration(config_path).map_err(io::Error::other)?;
    let package = config
        .packages
        .iter()
        .find(|package| package.id == id)
        .ok_or_else(|| invalid(format!("unknown package `{id}`")))?;
    let (version, parsed) = tag_version(package, tag)?;
    let repo = repository(&config, package)?;
    let project = fs::canonicalize(directory(config_path))?;
    let path = checkout_location(&declared_repository_path(&project, &repo.path))?;
    let actual = commit(&enclosing_git_root(&path)?, tag)?;
    if let Some(revision) = revision {
        ensure_revision(&actual, revision, tag)?;
    }
    let _lock = lock_index(index_path)?;
    let mut index = match fs::read(index_path) {
        Ok(bytes) => read_index(&bytes)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => ReleaseIndex {
            format_version: 1,
            releases: Vec::new(),
        },
        Err(error) => return Err(error),
    };
    let entry = Confirmation {
        package: id.into(),
        version: version.into(),
        tag: tag.into(),
        revision: actual,
    };
    for existing in index
        .releases
        .iter()
        .filter(|existing| existing.package == id)
    {
        if existing == &entry {
            return Ok(());
        }
        if Version::parse(&package.ecosystem, &existing.version).as_ref() == Some(&parsed) {
            return Err(invalid(format!(
                "conflicting confirmation for `{id}@{version}`"
            )));
        }
    }
    index.releases.push(entry);
    index
        .releases
        .sort_by(|a, b| (&a.package, &a.version).cmp(&(&b.package, &b.version)));
    let mut output = tempfile::NamedTempFile::new_in(directory(index_path))?;
    serde_json::to_writer_pretty(&mut output, &index)?;
    writeln!(output)?;
    output.as_file().sync_all()?;
    output.persist(index_path).map_err(|error| error.error)?;
    Ok(())
}

pub(crate) fn tempdir() -> io::Result<tempfile::TempDir> {
    tempfile::tempdir_in(fs::canonicalize(std::env::temp_dir())?)
}

pub(crate) fn index_lock_path(index: &Path) -> PathBuf {
    let mut path = index.as_os_str().to_owned();
    path.push(".lock");
    path.into()
}

fn lock_index(index: &Path) -> io::Result<fs::File> {
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(index_lock_path(index))?;
    lock.lock()?;
    Ok(lock)
}

pub(crate) struct Plan {
    configuration: PathBuf,
    configuration_source: Vec<u8>,
    pub index: PathBuf,
    index_source: Vec<u8>,
    units: Vec<Unit>,
}

#[derive(Debug, Clone)]
struct Unit {
    id: String,
    release: PackageRelease,
    repository: PathBuf,
    git_root: PathBuf,
    configuration: WorkspaceConfiguration,
    runner: Vec<String>,
    runner_program: Option<PathBuf>,
    inputs: Vec<(PathBuf, String)>,
    environment: Vec<(String, Option<std::ffi::OsString>)>,
}

impl Plan {
    pub(crate) fn read(config_path: &Path, index: PathBuf) -> io::Result<Self> {
        let configuration = fs::read(config_path)?;
        let config = crate::configuration::parse_configuration(
            std::str::from_utf8(&configuration).map_err(io::Error::other)?,
        )
        .map_err(io::Error::other)?;
        if let Some(diagnostic) = crate::configuration_validation::validate_configuration(&config)
            .into_iter()
            .find(|d| d.severity == crate::diagnostics::Severity::Error)
        {
            return Err(invalid(crate::commands::format_diagnostic(&diagnostic)));
        }
        let index_source = fs::read(&index).map_err(|error| {
            io::Error::new(
                error.kind(),
                format!("cannot read release index {}: {error}", index.display()),
            )
        })?;
        let confirmations = read_index(&index_source)?;
        let root = fs::canonicalize(directory(config_path))?;
        let mut units = Vec::new();
        let mut ids: BTreeSet<_> = config
            .packages
            .iter()
            .map(|p| p.id.clone())
            .chain(config.package_bundles.iter().map(|b| b.package.clone()))
            .collect();
        for package in config.packages.iter().filter(|p| p.releases.is_some()) {
            let repo = repository(&config, package)?;
            let path = checkout_location(&declared_repository_path(&root, &repo.path))?;
            let git_root = enclosing_git_root(&path)?;
            let release = package.releases.as_ref().unwrap();
            let mut rows = Vec::new();
            for entry in confirmations
                .releases
                .iter()
                .filter(|entry| entry.package == package.id)
            {
                let (version, parsed) = tag_version(package, &entry.tag)?;
                if entry.version != version {
                    return Err(invalid(format!(
                        "tag version does not match the recorded version for `{}@{}`",
                        package.id, entry.version
                    )));
                }
                ensure_revision(&commit(&git_root, &entry.tag)?, &entry.revision, &entry.tag)?;
                if rows.iter().any(|(_, existing)| existing == &parsed) {
                    return Err(invalid(format!(
                        "equivalent versions recorded for `{}`",
                        package.id
                    )));
                }
                rows.push((entry, parsed));
            }
            rows.sort_by(|(_, a), (_, b)| b.release_cmp(a));
            if rows.is_empty() {
                return Err(invalid(format!(
                    "no confirmed releases for `{}`; use diplodocus release record",
                    package.id
                )));
            }
            let runner = release.runner.clone();
            let runner_program = runner.first().map(|program| {
                let path = Path::new(program);
                if bare_runner(path) {
                    path_runner(path).unwrap_or_else(|| path.to_owned())
                } else {
                    root.join(path)
                }
            });
            let mut inputs = release.runner_inputs.clone();
            if let Some(script) = runner_program.as_ref().filter(|path| path.is_absolute()) {
                inputs.push(script.clone());
            }
            let inputs = inputs
                .into_iter()
                .map(|path| {
                    let path = root.join(path);
                    Ok((path.clone(), digest(&path)?))
                })
                .collect::<io::Result<Vec<_>>>()?;
            for (position, (entry, _)) in rows.into_iter().enumerate() {
                let id = format!("{}@{}", package.id, entry.version);
                if !ids.insert(id.clone()) {
                    return Err(invalid(format!(
                        "release instance `{id}` conflicts with another package"
                    )));
                }
                let unit_config = unit_configuration(
                    &config,
                    package,
                    &repo,
                    &root,
                    (&git_root, &path),
                    &id,
                    &entry.revision,
                )?;
                let variables: BTreeSet<_> = unit_config
                    .packages
                    .iter()
                    .flat_map(|package| &package.incremental.environment_variables)
                    .chain(
                        unit_config
                            .content
                            .iter()
                            .flat_map(|entry| &entry.incremental.environment_variables),
                    )
                    .collect();
                let environment = variables
                    .into_iter()
                    .map(|name| (name.clone(), std::env::var_os(name)))
                    .collect();
                units.push(Unit {
                    id,
                    repository: path.clone(),
                    git_root: git_root.clone(),
                    configuration: unit_config,
                    runner: runner.clone(),
                    runner_program: runner_program.clone(),
                    inputs: inputs.clone(),
                    environment,
                    release: PackageRelease {
                        package: package.id.clone(),
                        slug: package.slug.clone(),
                        repository: repo.id.clone(),
                        version: entry.version.clone(),
                        tag: entry.tag.clone(),
                        revision: entry.revision.clone(),
                        latest: position == 0,
                    },
                });
            }
        }
        if let Some(entry) = confirmations.releases.iter().find(|entry| {
            !units
                .iter()
                .any(|unit| unit.release.package == entry.package)
        }) {
            return Err(invalid(format!(
                "release index references undeclared release package `{}`",
                entry.package
            )));
        }
        if units.is_empty() {
            return Err(invalid("no packages declare releases"));
        }
        Ok(Self {
            configuration: config_path.into(),
            configuration_source: configuration,
            index,
            index_source,
            units,
        })
    }

    pub(crate) fn lock_publication(&self) -> io::Result<fs::File> {
        let lock = lock_index(&self.index)?;
        self.verify()?;
        Ok(lock)
    }

    pub(crate) fn verify(&self) -> io::Result<()> {
        if fs::read(&self.configuration)? != self.configuration_source
            || fs::read(&self.index)? != self.index_source
        {
            return Err(invalid(
                "release configuration or index changed during the build; retry",
            ));
        }
        for unit in &self.units {
            ensure_revision(
                &commit(&unit.git_root, &unit.release.tag)?,
                &unit.release.revision,
                &unit.release.tag,
            )?;
            for (path, expected) in &unit.inputs {
                if digest(path)? != *expected {
                    return Err(invalid(format!(
                        "release runner input changed during the build: {}",
                        path.display()
                    )));
                }
            }
        }
        Ok(())
    }

    pub(crate) fn protects_checkout_input(
        &self,
        destination: &Path,
        site_output: bool,
    ) -> io::Result<bool> {
        let generated_site = site_output && crate::rendering::is_generated_site(destination);
        let mut checked = BTreeSet::new();
        for unit in &self.units {
            let package = &unit.configuration.packages[0];
            let root = unit.repository.join(&package.path);
            let Ok(path) = destination.strip_prefix(&unit.git_root) else {
                continue;
            };
            if (package.ecosystem == "r"
                && crate::assembly::r_native::native_source_path(&root, destination))
                || path.components().any(|part| part.as_os_str() == ".git")
            {
                return Ok(true);
            }
            if !generated_site
                && checked.insert(&unit.git_root)
                && !git(
                    &unit.git_root,
                    &[
                        "--literal-pathspecs".as_ref(),
                        "ls-files".as_ref(),
                        "--".as_ref(),
                        destination.as_os_str(),
                    ],
                )?
                .is_empty()
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(crate) fn protected_inputs<'a>(
        &'a self,
        destination: &'a Path,
    ) -> impl Iterator<Item = (PathBuf, bool)> + 'a {
        self.units.iter().flat_map(move |unit| {
            let package = &unit.configuration.packages[0];
            let root = unit.repository.join(&package.path);
            let metadata = root.join(&package.metadata_path);
            let overview = package
                .overview
                .as_deref()
                .unwrap_or(Path::new("README.md"));
            let documents = std::iter::once(overview)
                .chain(
                    crate::assembly::PACKAGE_LICENSE_FILENAMES
                        .iter()
                        .map(Path::new),
                )
                .map(|path| (root.join(path), true))
                .collect::<Vec<_>>();
            let targets = package.targets.iter().map(move |target| {
                // Root targets can coexist with documentation output. Tracked
                // descendants and explicitly declared inputs are checked separately.
                let entire_tree = !matches!(target.extractor.as_str(), "r" | "python")
                    || target.path != Path::new(".");
                (root.join(&target.path), entire_tree)
            });
            let content = unit.configuration.content.iter().map(move |entry| {
                let repository = unit
                    .configuration
                    .repositories
                    .iter()
                    .find(|repo| repo.id == entry.repository)
                    .expect("release collection repository");
                // Discovery skips reserved storage anywhere within a collection.
                // Exact inputs and tracked files are protected separately.
                let entire_tree = entry.generate.is_some()
                    || !destination
                        .strip_prefix(&unit.git_root)
                        .is_ok_and(crate::generated_storage::is_reserved);
                (
                    unit.git_root.join(&repository.path).join(&entry.path),
                    entire_tree,
                )
            });
            std::iter::once((metadata, true))
                .chain(documents)
                .chain(targets)
                .chain(content)
                .chain(unit.inputs.iter().map(|(path, _)| (path.clone(), true)))
        })
    }

    pub(crate) async fn prepare(
        &self,
        staging: &Path,
        cancellation: &mut crate::execution::ExecutionCancellation<'_>,
        reporting: &crate::reporting::Reporting,
    ) -> io::Result<BTreeMap<String, ReleaseImport>> {
        // Keep the worker bound to the binary used to compute the cache key.
        #[cfg(target_os = "linux")]
        let executable = PathBuf::from(format!("/proc/{}/exe", std::process::id()));
        #[cfg(not(target_os = "linux"))]
        let executable = {
            let path = staging.join(format!("diplodocus{}", std::env::consts::EXE_SUFFIX));
            fs::copy(std::env::current_exe()?, &path)?;
            path
        };
        let builder = digest(&executable)?;
        let root = fs::canonicalize(directory(&self.configuration))?;
        let cache = root.join(".diplodocus/cache/releases");
        let mut imports = BTreeMap::new();
        let mut progress = reporting.stage("Preparing package releases", Some(self.units.len()));
        for unit in &self.units {
            progress.item(&unit.id);
            let bypass = !crate::incremental::enabled()
                || unit
                    .runner_program
                    .as_ref()
                    .is_some_and(|path| path.is_relative())
                || unit.configuration.packages[0].incremental.cache
                    == crate::configuration::IncrementalCache::Off
                || unit.configuration.content.iter().any(|entry| {
                    entry.incremental.cache == crate::configuration::IncrementalCache::Off
                });
            let environment: Vec<_> = unit
                .environment
                .iter()
                .map(|(key, value)| (key, value.as_ref().map(|value| value.as_encoded_bytes())))
                .collect();
            // Python discovery can use the checkout directory as a module name.
            let checkout_name = unit
                .git_root
                .file_name()
                .filter(|_| {
                    unit.configuration.packages[0]
                        .targets
                        .iter()
                        .any(|target| target.extractor == "python")
                })
                .map(std::ffi::OsStr::as_encoded_bytes);
            let key = crate::incremental::key(&(
                "release-unit-v4",
                &builder,
                &unit.id,
                &unit.release.tag,
                &unit.release.revision,
                checkout_name,
                &unit.configuration,
                &unit.runner,
                unit.runner
                    .first()
                    .filter(|program| bare_runner(Path::new(program)))
                    .and(unit.runner_program.as_ref())
                    .map(|path| path.as_os_str().as_encoded_bytes()),
                unit.inputs
                    .iter()
                    .map(|(_, fingerprint)| fingerprint)
                    .collect::<Vec<_>>(),
                environment,
            ));
            let path = if bypass { staging } else { &cache }.join(format!("{}.sqlite", key.value));
            let cached = (!bypass).then(|| unit.check_capture(&path).ok()).flatten();
            reporting.cache("package-release", &unit.id, cached.is_some(), None);
            let capture = if let Some(capture) = cached {
                capture
            } else {
                let mut options = vec!["--no-progress"];
                if reporting.quiet() {
                    options.push("--quiet");
                }
                if bypass {
                    options.push("--no-cache");
                }
                unit.extract(&root, &executable, &path, staging, &options, cancellation)
                    .await
                    .map_err(|error| {
                        invalid(format!(
                            "release `{}` (`{}`): {error}",
                            unit.id, unit.release.tag
                        ))
                    })?
            };
            imports.insert(
                unit.id.clone(),
                ReleaseImport {
                    release: unit.release.clone(),
                    fingerprint: key.value,
                    path,
                    capture,
                    unit: unit.clone(),
                    project_root: root.clone(),
                },
            );
            progress.advance();
        }
        progress.finish();
        self.verify()?;
        Ok(imports)
    }
}

pub(crate) struct GuideRuntime {
    checkout: Worktree,
    pub root: PathBuf,
    pub targets: Vec<PathBuf>,
    import: ReleaseImport,
}

impl GuideRuntime {
    pub(crate) fn prepare(id: &str, staging: &Path) -> io::Result<Option<Self>> {
        with_import(id, |import| {
            let unit = &import.unit;
            let checkout = Worktree::new(
                &unit.git_root,
                &unit.configuration.repositories[0].path,
                &unit.release.revision,
                staging,
            )?;
            let package = &unit.configuration.packages[0];
            let root = checkout.source.join(&package.path);
            let targets = package
                .targets
                .iter()
                .filter(|target| target.extractor == "python")
                .map(|target| root.join(&target.path))
                .collect();
            Ok(Self {
                checkout,
                root,
                targets,
                import: import.clone(),
            })
        })
        .transpose()
    }

    pub(crate) fn command(
        &self,
        native: &tokio::process::Command,
    ) -> io::Result<tokio::process::Command> {
        let native = native.as_std();
        let mut command = self.import.unit.command(
            &self.import.project_root,
            &self.checkout.source,
            native.get_program(),
        )?;
        command.args(native.get_args());
        Ok(command)
    }

    pub(crate) async fn prepare_working_directory(
        &self,
        deadlines: crate::execution::ExecutionDeadlines,
        cancellation: &mut crate::execution::ExecutionCancellation<'_>,
    ) -> io::Result<()> {
        if self.import.unit.runner_program.is_none() {
            return Ok(());
        }
        // Run the owner's setup with a command that needs no package runtime.
        let mut command = self.import.unit.command(
            &self.import.project_root,
            &self.checkout.source,
            "git".as_ref(),
        )?;
        command
            .args(["rev-parse", "--show-toplevel"])
            .stdout(std::process::Stdio::null())
            .kill_on_drop(true);
        #[cfg(target_os = "linux")]
        command.process_group(0);
        let mut child = command.spawn()?;
        let limit = tokio::time::sleep(std::time::Duration::from_millis(deadlines.startup));
        tokio::select! {
            status = child.wait() => {
                let status = status?;
                if !status.success() {
                    return Err(invalid(format!("guide owner runner exited with {status}")));
                }
            }
            () = &mut *cancellation => {
                stop_worker(&mut child).await?;
                return Err(io::Error::new(io::ErrorKind::Interrupted, "guide owner preparation cancelled"));
            }
            () = limit => {
                stop_worker(&mut child).await?;
                return Err(io::Error::new(io::ErrorKind::TimedOut, "guide owner preparation timed out"));
            }
        }
        self.checkout.verify(&self.import.release)
    }

    pub(crate) fn guide_directory(&self, location: &crate::ir::SourceLocation) -> PathBuf {
        let repository = self
            .import
            .unit
            .configuration
            .repositories
            .iter()
            .find(|repo| repo.id == location.repository)
            .expect("release guide repository");
        let root = self.checkout.path.join(&repository.path);
        let source = root.join(location.path.as_str());
        source
            .parent()
            .and_then(|path| path.ancestors().find(|ancestor| ancestor.is_dir()))
            .unwrap_or(&root)
            .to_owned()
    }

    pub(crate) fn finish(self) -> io::Result<()> {
        self.checkout.verify(&self.import.release)?;
        self.checkout.remove()
    }
}

fn unit_configuration(
    config: &WorkspaceConfiguration,
    package: &PackageConfiguration,
    repo: &RepositoryConfiguration,
    project: &Path,
    (top, primary): (&Path, &Path),
    id: &str,
    revision: &str,
) -> io::Result<WorkspaceConfiguration> {
    let mut unit = config.clone();
    unit.presentation = Default::default();
    unit.project.repository_url = None;
    unit.package_bundles.clear();
    unit.relationships.clear();
    unit.concepts.clear();
    unit.components.clear();
    let mut repo = repo.clone();
    repo.id = format!("release:{id}");
    repo.path = tagged_repository_path(project, &repo.path, top, primary)?;
    repo.revision = Some(revision.into());
    unit.repositories = vec![repo.clone()];
    unit.content
        .retain(|entry| entry.owner != "project" && entry.owner == package.id);
    for entry in &mut unit.content {
        let source_id = if entry.repository == package.repository {
            repo.id.clone()
        } else {
            let source_id = format!("release:{id}:{}", entry.repository);
            if !unit
                .repositories
                .iter()
                .any(|source| source.id == source_id)
            {
                let mut source = config
                    .repositories
                    .iter()
                    .find(|source| source.id == entry.repository)
                    .cloned()
                    .or_else(|| {
                        config
                            .implicit_repository()
                            .filter(|source| source.id == entry.repository)
                    })
                    .ok_or_else(|| invalid(format!("unknown repository `{}`", entry.repository)))?;
                let path = checkout_location(&declared_repository_path(project, &source.path))?;
                let ancestor = path
                    .ancestors()
                    .find(|ancestor| ancestor.is_dir())
                    .ok_or_else(|| invalid("release collection has no existing ancestor"))?;
                if git_root(ancestor)? != top {
                    return Err(invalid(format!(
                        "release collection `{}` must use the package's Git checkout",
                        entry.id
                    )));
                }
                source.id = source_id.clone();
                source.path = tagged_repository_path(project, &source.path, top, &path)?;
                source.revision = Some(revision.into());
                unit.repositories.push(source);
            }
            source_id
        };
        entry.owner = id.into();
        entry.repository = source_id;
        entry.id = format!("{id}:{}", entry.id);
        entry.incremental.depends_on.clear();
    }
    if !unit
        .repositories
        .iter()
        .any(|repo| repo.path.as_os_str().is_empty())
    {
        unit.repositories.push(RepositoryConfiguration {
            id: format!("release-root:{id}"),
            path: PathBuf::new(),
            url: None,
            source_link_template: None,
            revision: Some(revision.into()),
        });
    }
    let mut package = package.clone();
    package.id = id.into();
    package.slug = format!(
        "release-{}",
        crate::provenance::fingerprint_bytes(id.as_bytes()).value
    );
    package.repository = repo.id;
    package.releases = None;
    package.incremental.depends_on.clear();
    unit.packages = vec![package];
    Ok(unit)
}

// Keep a declared symlink inside the checkout so each tag selects its own
// target. A repository linked from outside its Git root uses its physical path.
fn tagged_repository_path(
    project: &Path,
    declared: &Path,
    top: &Path,
    physical: &Path,
) -> io::Result<PathBuf> {
    let declared = declared_repository_path(project, declared);
    if let Ok(offset) = declared.strip_prefix(top) {
        return Ok(offset.to_owned());
    }
    // A sibling declaration can enter the Git root through a working-tree alias.
    for ancestor in declared.ancestors().skip(1) {
        if fs::canonicalize(ancestor).is_ok_and(|path| path == top) {
            return Ok(declared
                .strip_prefix(ancestor)
                .expect("ancestor")
                .to_owned());
        }
    }
    physical
        .strip_prefix(top)
        .map(Path::to_owned)
        .map_err(io::Error::other)
}

fn declared_repository_path(project: &Path, declared: &Path) -> PathBuf {
    use std::path::Component::{CurDir, ParentDir};
    let mut base = project.to_owned();
    let mut components = declared.components();
    // The configuration directory is already canonical. Apply its leading
    // parents now, since that directory may not exist at a historical tag.
    // Preserve traversal after the first named component for the tagged tree.
    loop {
        let remaining = components.as_path();
        match components.next() {
            Some(CurDir) => {}
            Some(ParentDir) => {
                base.pop();
            }
            _ => return base.join(remaining),
        }
    }
}

// Resolve existing ancestors while allowing a path omitted by sparse checkout.
fn checkout_location(path: &Path) -> io::Result<PathBuf> {
    match fs::canonicalize(path) {
        Ok(resolved) => Ok(resolved),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            // A tracked symlink may be present while its target is absent.
            for ancestor in path.ancestors().skip(1) {
                match fs::canonicalize(ancestor) {
                    Ok(resolved) => {
                        return Ok(resolved.join(path.strip_prefix(ancestor).expect("ancestor")));
                    }
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                    Err(error) => return Err(error),
                }
            }
            Err(error)
        }
        Err(error) => Err(error),
    }
}

fn bare_runner(program: &Path) -> bool {
    program.parent() == Some(Path::new(""))
}

fn path_runner(program: &Path) -> Option<PathBuf> {
    let search = std::env::var_os("PATH")?;
    for directory in std::env::split_paths(&search) {
        if !directory.is_absolute() {
            // Process lookup may select a runner relative to the tagged cwd.
            // Keep the OS lookup and bypass cache reuse for this runner.
            return None;
        }
        let path = directory.join(program);
        if let Ok(metadata) = fs::metadata(&path)
            && metadata.is_file()
        {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if metadata.permissions().mode() & 0o111 == 0 {
                    continue;
                }
            }
            return Some(path);
        }
    }
    None
}
fn enclosing_git_root(path: &Path) -> io::Result<PathBuf> {
    let ancestor = path
        .ancestors()
        .find(|ancestor| ancestor.is_dir())
        .ok_or_else(|| invalid("source repository has no existing ancestor"))?;
    git_root(ancestor)
}

impl ReleaseImport {
    pub(crate) fn original_path(
        &self,
        repository: &str,
        path: &crate::diagnostics::DiagnosticPath,
    ) -> Option<PathBuf> {
        let offset = self.capture.repositories.get(repository)?;
        Some(self.unit.git_root.join(offset).join(path.as_str()))
    }

    pub(crate) fn protected_inputs(&self) -> impl Iterator<Item = PathBuf> + '_ {
        self.capture
            .inputs
            .iter()
            .map(|path| self.unit.git_root.join(path))
    }
}

fn digest(path: &Path) -> io::Result<String> {
    let mut hasher = Sha256::new();
    let mut file = fs::File::open(path)?;
    let mut buffer = [0; 64 * 1024];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
    }
    let mut hex = String::with_capacity(64);
    for byte in hasher.finalize() {
        use std::fmt::Write as _;
        write!(&mut hex, "{byte:02x}").expect("writing to a string");
    }
    Ok(hex)
}

impl Unit {
    fn check_capture(&self, path: &Path) -> io::Result<CapturePaths> {
        let captured = Snapshot::load_release(path).map_err(io::Error::other)?;
        let workspace = captured.workspace();
        let package = workspace
            .packages
            .get(&self.id)
            .ok_or_else(|| invalid("wrong release package in capture"))?;
        let repository = &workspace.repositories[&package.repository];
        if repository.revision.as_deref() != Some(&self.release.revision) {
            return Err(invalid("wrong source revision in release capture"));
        }
        if let Some(actual) = &package.version
            && Version::parse(&package.ecosystem, actual)
                != Version::parse(&package.ecosystem, &self.release.version)
        {
            return Err(invalid(format!(
                "package metadata reports version `{actual}`; expected `{}`",
                self.release.version
            )));
        }
        captured
            .capture_paths
            .filter(CapturePaths::valid)
            .ok_or_else(|| invalid("missing or invalid release capture paths"))
    }

    fn command(
        &self,
        root: &Path,
        source: &Path,
        program: &std::ffi::OsStr,
    ) -> io::Result<tokio::process::Command> {
        let mut command = if let Some(runner) = &self.runner_program {
            let mut command = tokio::process::Command::new(runner);
            command.args(&self.runner[1..]).arg(program);
            command
        } else {
            tokio::process::Command::new(program)
        };
        for name in crate::provenance::GIT_REPOSITORY_ENV {
            command.env_remove(name);
        }
        if let Some(directory) = std::env::var_os("TMPDIR")
            && Path::new(&directory).is_relative()
        {
            command.env("TMPDIR", std::env::current_dir()?.join(directory));
        }
        command
            .current_dir(source)
            .env("GIT_NO_REPLACE_OBJECTS", "1")
            .env("DIPLODOCUS_PROJECT_ROOT", root)
            .env("DIPLODOCUS_RELEASE_PACKAGE", &self.release.package)
            .env("DIPLODOCUS_RELEASE_VERSION", &self.release.version)
            .env("DIPLODOCUS_RELEASE_TAG", &self.release.tag)
            .env("DIPLODOCUS_RELEASE_REVISION", &self.release.revision);
        Ok(command)
    }

    async fn extract(
        &self,
        root: &Path,
        executable: &Path,
        destination: &Path,
        staging: &Path,
        options: &[&str],
        cancellation: &mut crate::execution::ExecutionCancellation<'_>,
    ) -> io::Result<CapturePaths> {
        let checkout = Worktree::new(
            &self.git_root,
            &self.configuration.repositories[0].path,
            &self.release.revision,
            staging,
        )?;
        let config = tempfile::Builder::new()
            .prefix(".diplodocus-release-")
            .suffix(".yaml")
            .tempfile_in(checkout.directory.path())?;
        let mut configuration = self.configuration.clone();
        for repository in &mut configuration.repositories {
            repository.path = checkout.path.join(&repository.path);
        }
        configuration.repositories[0].path = checkout.source.clone();
        serde_json::to_writer(config.as_file(), &configuration)?;
        let output = checkout.directory.path().join("release.sqlite");
        let mut command = self.command(root, &checkout.source, executable.as_os_str())?;
        command
            .kill_on_drop(true)
            .args(["release", "capture", "--config"])
            .arg(config.path())
            .arg("--output")
            .arg(&output)
            .args(options);
        #[cfg(target_os = "linux")]
        command.process_group(0);
        let mut child = command.spawn()?;
        let status = tokio::select! {
            status = child.wait() => status?,
            () = cancellation.as_mut() => {
                stop_worker(&mut child).await?;
                return Err(io::Error::new(io::ErrorKind::Interrupted, "release extraction cancelled"));
            }
        };
        if !status.success() {
            return Err(invalid(format!("extraction worker exited with {status}")));
        }
        let capture = self.check_capture(&output)?;
        checkout.verify(&self.release)?;
        for (path, expected) in &self.inputs {
            if digest(path)? != *expected {
                return Err(invalid(format!(
                    "release runner input changed during extraction: {}",
                    path.display()
                )));
            }
        }
        fs::create_dir_all(directory(destination))?;
        let mut temporary = tempfile::NamedTempFile::new_in(directory(destination))?;
        io::copy(&mut fs::File::open(output)?, &mut temporary)?;
        temporary.as_file().sync_all()?;
        checkout.remove()?;
        temporary
            .persist(destination)
            .map_err(|error| error.error)?;
        Ok(capture)
    }
}

async fn stop_worker(child: &mut tokio::process::Child) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    if let Some(group) = child
        .id()
        .and_then(|pid| rustix::process::Pid::from_raw(pid as i32))
    {
        use rustix::process::{Signal, kill_process_group};
        let _ = kill_process_group(group, Signal::TERM);
        if let Ok(status) =
            tokio::time::timeout(std::time::Duration::from_secs(5), child.wait()).await
        {
            status?;
            let _ = kill_process_group(group, Signal::KILL);
            return Ok(());
        }
        let _ = kill_process_group(group, Signal::KILL);
    }
    child.kill().await
}

struct Worktree {
    repository: PathBuf,
    directory: tempfile::TempDir,
    path: PathBuf,
    source: PathBuf,
    active: bool,
}

impl Worktree {
    fn new(root: &Path, offset: &Path, revision: &str, staging: &Path) -> io::Result<Self> {
        let directory = tempfile::tempdir_in(staging)?;
        let parent = directory.path().join("checkout");
        fs::create_dir(&parent)?;
        let path = parent.join(root.file_name().unwrap_or("source".as_ref()));
        git_with_promisor_fetch(
            root,
            &[
                "-c".as_ref(),
                "core.sparseCheckout=false".as_ref(),
                "-c".as_ref(),
                "index.sparse=false".as_ref(),
                "worktree".as_ref(),
                "add".as_ref(),
                "--detach".as_ref(),
                path.as_os_str(),
                revision.as_ref(),
            ],
            true,
        )?;
        let mut checkout = Self {
            repository: root.to_owned(),
            directory,
            source: path.clone(),
            path,
            active: true,
        };
        checkout.source = checkout.repository_path(offset)?;
        Ok(checkout)
    }

    fn repository_path(&self, offset: &Path) -> io::Result<PathBuf> {
        if offset.as_os_str().is_empty() {
            return Ok(self.path.clone());
        }
        let path = crate::paths::resolve_repository_target(offset, &self.path)
            .map_err(io::Error::other)?;
        if path.is_dir() {
            Ok(path)
        } else {
            Err(invalid(format!(
                "release repository is not a directory: {}",
                offset.display()
            )))
        }
    }

    fn verify(&self, release: &PackageRelease) -> io::Result<()> {
        verify_checkout(&self.path, &release.revision, &release.tag)
    }

    fn remove(mut self) -> io::Result<()> {
        self.clean()?;
        self.active = false;
        Ok(())
    }

    fn clean(&self) -> io::Result<()> {
        git(
            &self.repository,
            &[
                "worktree".as_ref(),
                "remove".as_ref(),
                "--force".as_ref(),
                self.path.as_os_str(),
            ],
        )
        .map(drop)
    }
}

pub(crate) fn verify_capture_start(config: &Path) -> io::Result<()> {
    if !capturing() {
        return Ok(());
    }
    let config: WorkspaceConfiguration = serde_json::from_slice(&fs::read(config)?)?;
    let repository = config
        .repositories
        .first()
        .ok_or_else(|| invalid("release capture requires a source repository"))?;
    let root = git_root(&repository.path)?;
    // The runner may create collection roots. Validate their confinement after
    // preparation and before assembly reads the tagged source tree.
    for source in &config.repositories {
        let offset = source
            .path
            .strip_prefix(&root)
            .map_err(|_| invalid("release repository is outside its checkout"))?;
        if !offset.as_os_str().is_empty() {
            crate::paths::resolve_repository_target(offset, &root).map_err(io::Error::other)?;
        }
    }
    verify_checkout(
        &repository.path,
        repository
            .revision
            .as_deref()
            .ok_or_else(|| invalid("release capture requires a confirmed source revision"))?,
        "release capture",
    )
}

pub(crate) fn finish_capture(
    sources: &crate::assembly::WorkspaceSources,
    writes: &crate::assembly::r_native::GeneratedWrites,
) -> io::Result<()> {
    if !capturing() {
        return Ok(());
    }
    let repository = &sources.paths().repositories[0];
    let path = &repository.path;
    let revision = sources.workspace().repositories[&repository.id]
        .revision
        .as_deref()
        .ok_or_else(|| invalid("release capture requires a confirmed source revision"))?;
    let head = git(path, &["rev-parse".as_ref(), "HEAD".as_ref()])?;
    ensure_revision(&head, revision, "release capture")?;
    let root = git_root(path)?;
    let tracked = git(
        &root,
        &[
            "diff".as_ref(),
            "--no-ext-diff".as_ref(),
            "--no-relative".as_ref(),
            "--name-only".as_ref(),
            "-z".as_ref(),
            revision.as_ref(),
            "--".as_ref(),
        ],
    )?;
    let changed = tracked
        .split_terminator('\0')
        .map(Path::new)
        .collect::<Vec<_>>();
    for relative in &changed {
        let file = root.join(relative);
        let observed = match fs::read(&file) {
            Ok(bytes) => Some(crate::provenance::fingerprint_bytes(&bytes)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        if writes.get(&file) != Some(&observed) {
            return Err(invalid("release preparation modified tracked source files"));
        }
    }
    if !changed.is_empty() {
        // The snapshot already contains the validated generated documentation.
        // Restore the private checkout so the parent can independently verify it.
        let mut args = vec![
            "--literal-pathspecs".as_ref(),
            "restore".as_ref(),
            "--source".as_ref(),
            revision.as_ref(),
            "--staged".as_ref(),
            "--worktree".as_ref(),
            "--ignore-skip-worktree-bits".as_ref(),
            "--".as_ref(),
        ];
        args.extend(changed.iter().map(|path| path.as_os_str()));
        git(&root, &args)?;
    }
    verify_checkout(path, revision, "release capture")
}

fn git_root(path: &Path) -> io::Result<PathBuf> {
    fs::canonicalize(PathBuf::from(git(
        path,
        &["rev-parse".as_ref(), "--show-toplevel".as_ref()],
    )?))
}

fn verify_checkout(path: &Path, revision: &str, tag: &str) -> io::Result<()> {
    let head = git(path, &["rev-parse".as_ref(), "HEAD".as_ref()])?;
    ensure_revision(&head, revision, tag)?;
    // Native tools may create ignored or untracked outputs. Tracked inputs must
    // still describe the confirmed source, including staged changes.
    git(
        path,
        &[
            "diff".as_ref(),
            "--no-ext-diff".as_ref(),
            "--no-relative".as_ref(),
            "--quiet".as_ref(),
            revision.as_ref(),
            "--".as_ref(),
        ],
    )
    .map_err(|_| invalid("release preparation modified tracked source files"))
    .map(drop)
}

impl Drop for Worktree {
    fn drop(&mut self) {
        if self.active {
            let _ = self.clean();
        }
    }
}
