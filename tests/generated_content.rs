#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

const CONFIG: &str = r#"
project: {name: Example}
presentation:
  sidebar:
    - text: Reference
      items: [{text: CLI, link: reference/cli.html}]
content:
  - {path: docs, mount: "", format: gfm}
  - id: cli
    path: docs/cli.md
    mount: reference
    generate:
      command: [./render-reference, 'literal $value']
    incremental:
      extra-inputs: [input, render-reference]
"#;

const MARKDOWN: &str = "# CLI Reference\n\n## Fetch\n\nSee the [guide](index.md).\n\n`--offline`\n:   Use cached data.\n";

fn fixture(root: &Path) {
    fs::create_dir_all(root.join("docs")).unwrap();
    fs::create_dir_all(root.join("input")).unwrap();
    fs::write(root.join("diplodocus.yaml"), CONFIG).unwrap();
    fs::write(
        root.join("docs/index.md"),
        "# Guide\n\nSee [fetch](cli.md#fetch).\n",
    )
    .unwrap();
    fs::write(root.join("input/reference.txt"), MARKDOWN).unwrap();
    let producer = root.join("render-reference");
    fs::write(
        &producer,
        r#"#!/bin/sh
test "$1" = 'literal $value' || exit 91
if test -f input/fail; then
    echo 'producer fixture failed' >&2
    exit 7
fi
exec cat input/reference.txt
"#,
    )
    .unwrap();
    fs::set_permissions(producer, fs::Permissions::from_mode(0o755)).unwrap();
}

fn cli(root: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_diplodocus"));
    command.current_dir(root).arg("--no-progress");
    command
}

fn success(output: Output) {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn failure(output: Output, diagnostic: &str) {
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains(diagnostic), "{stderr}");
}

#[test]
fn generated_page_is_linked_and_retained_in_a_detached_snapshot() {
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path().join("checkout");
    fixture(&root);

    success(cli(&root).arg("check").output().unwrap());
    success(
        cli(&root)
            .args(["build", "--output", "site"])
            .output()
            .unwrap(),
    );
    let site = root.join("site");
    let html = fs::read_to_string(site.join("reference/cli.html")).unwrap();
    assert!(html.contains("CLI Reference") && html.contains("id=\"fetch\""));
    assert!(html.contains("href=\"../index.html\""));
    assert!(html.contains("<dl class=\"definition-list\">"));
    let guide = fs::read_to_string(site.join("index.html")).unwrap();
    assert!(guide.contains("href=\"reference/cli.html#fetch\""));
    assert!(guide.contains("href=\"reference/cli.html\">CLI</a>"));
    let markdown = fs::read_to_string(site.join("reference/cli.md")).unwrap();
    assert!(markdown.contains("## Fetch"));
    let search = fs::read_to_string(site.join("assets/search.json")).unwrap();
    assert!(search.contains("CLI Reference") && search.contains("reference/cli.html"));
    assert!(!root.join("docs/cli.md").exists());

    let snapshot = scratch.path().join("documentation.sqlite");
    fs::rename(root.join(".diplodocus/documentation.sqlite"), &snapshot).unwrap();
    fs::remove_dir_all(&root).unwrap();
    success(
        cli(scratch.path())
            .env("PATH", "")
            .args([
                "generate",
                "--input",
                "documentation.sqlite",
                "--output",
                "site",
            ])
            .output()
            .unwrap(),
    );
    assert_eq!(
        fs::read_to_string(scratch.path().join("site/reference/cli.html")).unwrap(),
        html
    );
}

#[test]
fn generated_page_rejects_bad_inputs_and_reports_producer_errors() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    fixture(root);
    let check = || cli(root).arg("check").output().unwrap();
    for (config, error) in [
        (
            CONFIG.replace("[./render-reference, 'literal $value']", "[]"),
            "nonempty executable",
        ),
        (
            CONFIG.replace("id: cli\n", "id: cli\n    format: documenter\n"),
            "requires QMD or GFM",
        ),
        (
            CONFIG.replace("path: docs/cli.md", "path: missing/cli.md"),
            "missing",
        ),
        (
            CONFIG.replace("path: docs/cli.md", "path: docs/index.md"),
            "must be unoccupied",
        ),
    ] {
        fs::write(root.join("diplodocus.yaml"), config).unwrap();
        failure(check(), error);
    }

    let duplicate = format!(
        "{CONFIG}  - id: duplicate\n    path: docs/cli.md\n    mount: other\n    generate: {{command: [echo]}}\n"
    );
    fs::write(root.join("diplodocus.yaml"), duplicate).unwrap();
    failure(check(), "duplicate generated page path");
    let duplicate_route = format!(
        "{CONFIG}  - id: duplicate\n    path: input/cli.md\n    mount: reference\n    generate: {{command: [echo, Other]}}\n"
    );
    fs::write(root.join("diplodocus.yaml"), duplicate_route).unwrap();
    failure(check(), "conflicts with another page");
    fs::write(root.join("diplodocus.yaml"), CONFIG).unwrap();
    fs::write(root.join("input/fail"), "").unwrap();
    failure(check(), "producer fixture failed");
    fs::remove_file(root.join("input/fail")).unwrap();
    fs::write(root.join("input/reference.txt"), [0xff]).unwrap();
    failure(check(), "UTF-8 Markdown");
    fs::write(root.join("input/reference.txt"), " \n").unwrap();
    failure(check(), "no Markdown");

    fs::write(root.join("input/reference.txt"), MARKDOWN).unwrap();
    let producer = root.join("render-reference");
    fs::write(
        &producer,
        "#!/bin/sh\ncat input/reference.txt\nprintf 'Changed during generation\\n' >> input/reference.txt\n",
    )
    .unwrap();
    failure(check(), "workspace inputs changed");
}

struct Preview(Child);

impl Drop for Preview {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn wait_for(path: &Path, text: &str, description: &str) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        if fs::read_to_string(path).is_ok_and(|contents| contents.contains(text)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("{description}: missing {text:?} in {}", path.display());
}

#[test]
fn preview_rebuilds_on_producer_input_changes_and_keeps_the_last_success() {
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    fixture(root);
    let config = CONFIG.replace("id: cli\n", "id: cli\n    format: gfm\n");
    fs::write(root.join("diplodocus.yaml"), config).unwrap();
    let log = root.join("preview.log");
    let _preview = Preview(
        cli(root)
            .args(["serve", "--port", "0", "--output", "site"])
            .stdout(Stdio::null())
            .stderr(fs::File::create(&log).unwrap())
            .spawn()
            .unwrap(),
    );
    let html = root.join("site/reference/cli.html");
    wait_for(&html, "CLI Reference", "initial preview");
    fs::write(root.join("input/fail"), "").unwrap();
    wait_for(&log, "producer fixture failed", "failed rebuild");
    let current = fs::read_to_string(&html).unwrap();
    assert!(current.contains("CLI Reference"));

    fs::write(
        root.join("input/reference.txt"),
        MARKDOWN.replace("CLI Reference", "Updated Reference"),
    )
    .unwrap();
    fs::remove_file(root.join("input/fail")).unwrap();
    wait_for(&html, "Updated Reference", "recovered preview");
}
