use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;

pub(crate) fn is_generated_site(path: &Path) -> bool {
    let marker = path.join(".diplodocus-site");
    fs::symlink_metadata(&marker).is_ok_and(|metadata| metadata.is_file())
        && fs::read(marker).is_ok_and(|bytes| bytes == b"diplodocus-site-v1\n")
}

/// A generated response, with a content type independent of the source filename.
#[derive(Debug, Clone)]
pub struct RenderedFile {
    /// Exact response and publication bytes.
    pub bytes: Vec<u8>,
    /// Fixed media type selected by generation.
    pub media_type: String,
}
/// One complete output tree. A server can retain it while the next build runs.
#[derive(Debug)]
pub struct RenderedSite {
    pub(super) page_count: usize,
    pub(super) preview_icons: BTreeMap<String, std::collections::BTreeSet<String>>,
    pub(super) files: BTreeMap<String, RenderedFile>,
    pub(super) redirects: BTreeMap<String, String>,
    pub(crate) local_not_found: Option<RenderedFile>,
}
impl RenderedSite {
    pub(crate) fn take_files(&mut self) -> BTreeMap<String, RenderedFile> {
        std::mem::take(&mut self.files)
    }

    /// Number of rendered documentation pages, excluding assets, redirects, and the built-in error page.
    pub fn page_count(&self) -> usize {
        self.page_count
    }

    /// Files keyed by validated relative output path.
    pub fn files(&self) -> &BTreeMap<String, RenderedFile> {
        &self.files
    }
    /// Permanent (HTTP 301) redirects keyed by encoded site-root URL path.
    /// Destinations omit the hosting prefix so local servers can use them directly.
    /// Fragment output leaves redirect handling to its frontend and returns no rules.
    pub fn redirects(&self) -> &BTreeMap<String, String> {
        &self.redirects
    }
    /// Stage a sibling tree and publish it only after every file is written.
    /// Existing sites are replaced in one filesystem operation on Linux.
    pub fn publish(&self, output: &Path) -> Result<(), crate::site::SiteError> {
        self.publish_reported(output, &crate::reporting::Reporting::default())
    }

    pub(crate) fn publish_reported(
        &self,
        output: &Path,
        reporting: &crate::reporting::Reporting,
    ) -> Result<(), crate::site::SiteError> {
        self.publish_with(output, reporting, &BTreeMap::new())
    }

    pub(crate) fn publish_with(
        &self,
        output: &Path,
        reporting: &crate::reporting::Reporting,
        overrides: &BTreeMap<String, Arc<RenderedFile>>,
    ) -> Result<(), crate::site::SiteError> {
        self.publish_checked(output, reporting, overrides, || Ok(()))
    }

    pub(crate) fn publish_checked<T>(
        &self,
        output: &Path,
        reporting: &crate::reporting::Reporting,
        overrides: &BTreeMap<String, Arc<RenderedFile>>,
        before_replace: impl FnOnce() -> std::io::Result<T>,
    ) -> Result<(), crate::site::SiteError> {
        use crate::site::SiteError;
        let paths: std::collections::BTreeSet<_> =
            self.files.keys().chain(overrides.keys()).collect();
        let mut progress = reporting.stage("Publishing site", Some(paths.len()));
        let parent = output
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        fs::create_dir_all(parent)?;
        if let Ok(metadata) = fs::symlink_metadata(output) {
            if !metadata.is_dir() || metadata.file_type().is_symlink() {
                return Err(SiteError::UnownedOutput);
            }
            if fs::read_dir(output)?.next().is_some() && !output.join(".diplodocus-site").is_file()
            {
                return Err(SiteError::UnownedOutput);
            }
        }
        let stage = tempfile::Builder::new()
            .prefix(".diplodocus-site-")
            .tempdir_in(parent)?;
        for path in paths {
            progress.item(path);
            let file = overrides
                .get(path)
                .map(Arc::as_ref)
                .unwrap_or_else(|| &self.files[path]);
            let path = stage.path().join(path);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(path, &file.bytes)?;
            progress.advance();
        }
        fs::write(
            stage.path().join(".diplodocus-site"),
            b"diplodocus-site-v1\n",
        )?;
        let guard = before_replace()?;
        if output.exists() {
            #[cfg(target_os = "linux")]
            rustix::fs::renameat_with(
                rustix::fs::CWD,
                stage.path(),
                rustix::fs::CWD,
                output,
                rustix::fs::RenameFlags::EXCHANGE,
            )
            .map_err(std::io::Error::from)?;
            #[cfg(not(target_os = "linux"))]
            {
                let backup = tempfile::Builder::new()
                    .prefix(".diplodocus-old-")
                    .tempdir_in(parent)?;
                let old = backup.path().join("site");
                fs::rename(output, &old)?;
                if let Err(error) = fs::rename(stage.path(), output) {
                    fs::rename(old, output)?;
                    return Err(error.into());
                }
            }
        } else {
            fs::rename(stage.path(), output)?;
        }
        drop(guard);
        progress.finish();
        Ok(())
    }
}
