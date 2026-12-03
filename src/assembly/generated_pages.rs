//! Collect a Markdown page from an explicitly configured local producer.

use std::io;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::AsyncReadExt;

use super::{AssemblyError, ExecutionCancellation, ExecutionDeadlines, rd_examples};
use crate::diagnostics::{
    Diagnostic, DiagnosticCode, DiagnosticEntity, DiagnosticPath, DiagnosticSource, Severity,
};

const TIMEOUT: Duration = Duration::from_secs(600);
const MAX_STDOUT: u64 = 32 * 1024 * 1024;
const MAX_STDERR: u64 = 64 * 1024;

pub(super) async fn read(
    collection: &crate::configuration::ContentConfiguration,
    executable: &std::path::Path,
    directory: &std::path::Path,
    config_name: &DiagnosticPath,
    deadlines: ExecutionDeadlines,
    cancellation: &mut ExecutionCancellation<'_>,
) -> Result<String, AssemblyError> {
    let settings = collection.generate.as_ref().expect("resolved generator");
    let mut command = tokio::process::Command::new(executable);
    command
        .args(&settings.command[1..])
        .current_dir(directory)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    match run(&mut command, TIMEOUT, deadlines, cancellation).await {
        Err(AssemblyError::Io(error)) => Err(AssemblyError::Diagnostics(vec![
            Diagnostic::new(
                DiagnosticCode::ContentGenerationFailed,
                Severity::Error,
                format!("Markdown producer for `{}`: {error}", collection.id),
            )
            .with_source(DiagnosticSource::Configuration {
                path: config_name.clone(),
            })
            .with_entity(DiagnosticEntity::Content {
                id: collection.id.clone(),
            }),
        ])),
        result => result,
    }
}

async fn run(
    command: &mut tokio::process::Command,
    timeout: Duration,
    deadlines: ExecutionDeadlines,
    cancellation: &mut ExecutionCancellation<'_>,
) -> Result<String, AssemblyError> {
    tokio::select! {
        biased;
        () = cancellation.as_mut() => return Err(AssemblyError::Cancelled),
        () = std::future::ready(()) => {}
    }
    #[cfg(target_os = "linux")]
    command.process_group(0);
    let mut child = command
        .spawn()
        .map_err(|error| io::Error::other(format!("could not start: {error}")))?;
    let mut stdout = child
        .stdout
        .take()
        .expect("piped stdout")
        .take(MAX_STDOUT + 1);
    let mut stderr = child.stderr.take().expect("piped stderr").take(MAX_STDERR);
    let mut process = rd_examples::Process {
        #[cfg(target_os = "linux")]
        group: child
            .id()
            .and_then(|pid| rustix::process::Pid::from_raw(pid as i32)),
        child,
    };
    let result = tokio::select! {
        biased;
        () = cancellation.as_mut() => Err(AssemblyError::Cancelled),
        result = tokio::time::timeout(timeout, async {
            tokio::try_join!(
                process.child.wait(),
                async {
                    let mut bytes = Vec::new();
                    stdout.read_to_end(&mut bytes).await?;
                    if bytes.len() as u64 > MAX_STDOUT {
                        return Err(io::Error::other("stdout exceeded 32 MiB"));
                    }
                    Ok(bytes)
                },
                async {
                    let mut bytes = Vec::new();
                    stderr.read_to_end(&mut bytes).await?;
                    tokio::io::copy(&mut stderr.into_inner(), &mut tokio::io::sink()).await?;
                    Ok(bytes)
                }
            )
        }) => {
            result
                .map_err(|_| io::Error::other("timed out"))
                .and_then(|result| result)
                .map_err(AssemblyError::from)
        },
    };
    let (status, stdout, stderr) = match result {
        Ok(output) => output,
        Err(error) => {
            rd_examples::terminate(&mut process, deadlines).await?;
            return Err(error);
        }
    };
    if !status.success() {
        let stderr = String::from_utf8_lossy(&stderr);
        let stderr: String = stderr
            .chars()
            .filter(|ch| !ch.is_control() || matches!(ch, '\n' | '\t'))
            .collect();
        let details = if stderr.trim().is_empty() {
            String::new()
        } else {
            format!("\n{}", stderr.trim())
        };
        return Err(io::Error::other(format!("exited with {status}{details}")).into());
    }
    let markdown = String::from_utf8(stdout)
        .map_err(|_| io::Error::other("stdout must contain UTF-8 Markdown"))?;
    if markdown.trim().is_empty() {
        return Err(io::Error::other("stdout contained no Markdown").into());
    }
    Ok(markdown)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[tokio::test]
    async fn producer_timeout_and_cancellation_stop_a_running_command() {
        let mut command = tokio::process::Command::new("sleep");
        command
            .args(["30"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut cancellation: ExecutionCancellation<'_> = Box::pin(std::future::pending());
        let error = run(
            &mut command,
            Duration::from_millis(50),
            ExecutionDeadlines::default(),
            &mut cancellation,
        )
        .await
        .unwrap_err();
        assert!(error.to_string().contains("timed out"));

        let mut cancellation: ExecutionCancellation<'_> =
            Box::pin(tokio::time::sleep(Duration::from_millis(50)));
        assert!(matches!(
            run(
                &mut command,
                TIMEOUT,
                ExecutionDeadlines::default(),
                &mut cancellation
            )
            .await,
            Err(AssemblyError::Cancelled)
        ));
    }
}
