#![cfg(target_os = "linux")]
mod support;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use diplodocus::commands::{ServeOptions, serve_with};
use diplodocus::execution::ExecutionDeadlines;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

async fn request(port: u16, path: &str) -> Option<String> {
    request_as(port, path, "*/*").await
}

async fn request_as(port: u16, path: &str, accept: &str) -> Option<String> {
    let mut stream = tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port))
        .await
        .ok()?;
    stream
        .write_all(
            format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nAccept: {accept}\r\nConnection: close\r\n\r\n")
                .as_bytes(),
        )
        .await
        .ok()?;
    let mut bytes = Vec::new();
    tokio::time::timeout(Duration::from_secs(2), stream.read_to_end(&mut bytes))
        .await
        .ok()?
        .ok()?;
    String::from_utf8(bytes).ok()
}
async fn revision(port: u16) -> u64 {
    request(port, "/__diplodocus/revision")
        .await
        .unwrap()
        .split_once("\r\n\r\n")
        .unwrap()
        .1
        .parse()
        .unwrap()
}
async fn until(mut condition: impl AsyncFnMut() -> bool) {
    tokio::time::timeout(Duration::from_secs(45), async {
        loop {
            if condition().await {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("preview condition did not become true");
}
fn files(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    support::files_under(root)
        .into_iter()
        .map(|p| {
            let bytes = std::fs::read(root.join(&p)).unwrap();
            (p, bytes)
        })
        .collect()
}
fn code(label: &str, hanging: bool) -> String {
    let body = if hanging {
        "import time\ntime.sleep(120)".into()
    } else {
        format!(
            "print('{label}')\nfrom IPython.display import SVG, display\ndisplay(SVG(\"<svg xmlns='http://www.w3.org/2000/svg'><circle r='3'/></svg>\"))"
        )
    };
    format!(
        "# Preview\n\n```{{python}}\nimport os, json\nfrom pathlib import Path\nfrom ipykernel.connect import get_connection_file\nPath('../process.json').write_text(json.dumps({{'pid': os.getpid(), 'connection': get_connection_file()}}))\n{body}\n```\n\n```{{python}}\nPath('../next-cell').write_text('ran')\n```\n"
    )
}
fn process(root: &Path) -> Option<(u32, PathBuf)> {
    let value: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root.join("process.json")).ok()?).ok()?;
    Some((
        value["pid"].as_u64()? as u32,
        value["connection"].as_str()?.into(),
    ))
}
fn gone(process: &(u32, PathBuf)) -> bool {
    !PathBuf::from(format!("/proc/{}", process.0)).exists() && !process.1.parent().unwrap().exists()
}

async fn preview_recovers_from_missing_nested_partials(format: &str) {
    for partials in ["guide/parts", "parts"] {
        let root = support::TestWorkspace::new();
        let extension = if format == "gfm" { "md" } else { "qmd" };
        let collection = if format == "gfm" {
            "guide".to_owned()
        } else {
            format!("guide/index.{extension}")
        };
        let include = |target: &str| {
            if format == "gfm" {
                format!("<!--@include: \"{target}\"-->\n")
            } else {
                format!("{{{{< include \"{target}\" >}}}}\n")
            }
        };
        root.write("diplodocus.yaml", format!("project:\n  name: Include preview\nrepositories:\n  - id: docs\n    path: .\ncontent:\n  - id: guide\n    owner: project\n    repository: docs\n    path: {collection}\n    mount: \"\"\n    format: {format}\n"));
        let first_target = if partials.starts_with("guide/") {
            "parts/first.md"
        } else {
            "../parts/first.md"
        };
        root.write(
            format!("guide/index.{extension}"),
            format!("# Includes\n\n{}", include(first_target)),
        );
        root.write(format!("{partials}/first.md"), include("nested.md"));
        root.write(format!("{partials}/nested.md"), "Initial nested partial.\n");
        let port = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let (stop, stopped) = tokio::sync::oneshot::channel();
        let task = tokio::spawn(serve_with(
            ServeOptions {
                config: root.path().join("diplodocus.yaml"),
                output: root.path().join("site"),
                host: std::net::Ipv4Addr::LOCALHOST.into(),
                port,
                live_reload: true,
                open: false,
            },
            ExecutionDeadlines::default(),
            Box::pin(async {
                let _ = stopped.await;
            }),
        ));
        until(async || {
            request(port, "/")
                .await
                .is_some_and(|s| s.contains("Initial nested partial."))
        })
        .await;
        let initial_revision = revision(port).await;
        root.write(format!("{partials}/nested.md"), "Edited nested partial.\n");
        until(async || {
            request(port, "/")
                .await
                .is_some_and(|s| s.contains("Edited nested partial."))
        })
        .await;
        assert_eq!(revision(port).await, initial_revision.wrapping_add(1));
        let previous = files(&root.path().join("site"));
        let previous_revision = revision(port).await;

        root.write(
            format!("{partials}/nested.md"),
            include("new/created partial.md"),
        );
        tokio::time::sleep(Duration::from_millis(700)).await;
        assert!(
            request(port, "/")
                .await
                .unwrap()
                .contains("Edited nested partial.")
        );
        assert_eq!(revision(port).await, previous_revision);
        assert_eq!(files(&root.path().join("site")), previous);
        assert!(
            !root
                .path()
                .join(".diplodocus/documentation.sqlite")
                .exists()
        );

        // Recovery must discover a second missing target without a successful build in between.
        root.write(
            format!("{partials}/new/created partial.md"),
            include("deeper.md"),
        );
        tokio::time::sleep(Duration::from_millis(700)).await;
        assert_eq!(revision(port).await, previous_revision);
        root.write(
            format!("{partials}/new/deeper.md"),
            "Created nested partial.\n",
        );
        until(async || {
            request(port, "/")
                .await
                .is_some_and(|s| s.contains("Created nested partial."))
        })
        .await;
        assert_eq!(revision(port).await, previous_revision.wrapping_add(1));

        let previous = files(&root.path().join("site"));
        let previous_revision = revision(port).await;
        root.remove(format!("{partials}/new/deeper.md"));
        tokio::time::sleep(Duration::from_millis(700)).await;
        assert!(
            request(port, "/")
                .await
                .unwrap()
                .contains("Created nested partial.")
        );
        assert_eq!(revision(port).await, previous_revision);
        assert_eq!(files(&root.path().join("site")), previous);
        assert!(
            !root
                .path()
                .join(".diplodocus/documentation.sqlite")
                .exists()
        );
        root.write(
            format!("{partials}/new/deeper.md"),
            "Restored nested partial.\n",
        );
        until(async || {
            request(port, "/")
                .await
                .is_some_and(|s| s.contains("Restored nested partial."))
        })
        .await;
        assert_eq!(revision(port).await, previous_revision.wrapping_add(1));
        stop.send(()).unwrap();
        tokio::time::timeout(Duration::from_secs(5), task)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn gfm_preview_recovers_from_missing_nested_partials() {
    preview_recovers_from_missing_nested_partials("gfm").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn qmd_preview_recovers_from_missing_nested_partials() {
    preview_recovers_from_missing_nested_partials("qmd").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn watched_timeout_keeps_serving_the_complete_site_and_recovers() {
    let root = support::TestWorkspace::new();
    root.write("diplodocus.yaml", "project:\n  name: \"Preview\"\nrepositories:\n  - id: \"docs\"\n    path: \".\"\ncontent:\n  - id: \"guide\"\n    owner: \"project\"\n    repository: \"docs\"\n    path: \"guide\"\n    mount: \"\"\n    format: \"qmd\"\n    execution:\n      mode: \"execute\"\n      engine: \"jupyter\"\n      kernel: \"python3\"\n      declared-environment-inputs:\n        - \"environment.txt\"\n");
    root.write("environment.txt", "first environment");
    root.write("guide/index.qmd", code("first generation", false));
    let port = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let (stop, stopped) = tokio::sync::oneshot::channel();
    let options = ServeOptions {
        config: root.path().join("diplodocus.yaml"),
        output: root.path().join("site"),
        host: std::net::Ipv4Addr::LOCALHOST.into(),
        port,
        live_reload: false,
        open: false,
    };
    let deadlines = ExecutionDeadlines {
        cell: 1500,
        terminal_sync: 500,
        interrupt: 1000,
        shutdown: 1000,
        termination: 1000,
        forced_exit: 1000,
        ..ExecutionDeadlines::default()
    };
    let preview = tokio::spawn(serve_with(
        options,
        deadlines,
        Box::pin(async {
            let _ = stopped.await;
        }),
    ));
    until(async || {
        request(port, "/")
            .await
            .is_some_and(|s| s.contains("first generation"))
    })
    .await;
    let served = request(port, "/").await.unwrap();
    assert!(!served.contains("/__diplodocus/revision"));
    assert_eq!(
        served.split_once("\r\n\r\n").unwrap().1.as_bytes(),
        std::fs::read(root.path().join("site/index.html")).unwrap()
    );
    assert!(
        request(port, "/__diplodocus/revision")
            .await
            .unwrap()
            .starts_with("HTTP/1.1 404")
    );
    let first_process = process(root.path()).unwrap();
    assert!(gone(&first_process));
    let previous = files(&root.path().join("site"));
    root.remove("next-cell");
    root.write("guide/index.qmd", code("timeout generation", true));
    until(async || process(root.path()).is_some_and(|p| p.0 != first_process.0)).await;
    let failed_process = process(root.path()).unwrap();
    let served = request(port, "/").await.unwrap();
    assert!(served.starts_with("HTTP/1.1 200") && served.contains("first generation"));
    until(async || gone(&failed_process)).await;
    assert!(!root.path().join("next-cell").exists());
    assert_eq!(files(&root.path().join("site")), previous);
    assert!(
        !root
            .path()
            .join(".diplodocus/documentation.sqlite")
            .exists()
    );
    assert!(
        request(port, "/")
            .await
            .unwrap()
            .contains("first generation")
    );
    root.write("guide/index.qmd", code("second generation", false));
    until(async || {
        request(port, "/")
            .await
            .is_some_and(|s| s.contains("second generation"))
    })
    .await;
    let recovered_process = process(root.path()).unwrap();
    assert!(gone(&recovered_process));
    assert!(root.path().join("next-cell").exists());
    root.write("environment.txt", "second environment");
    until(async || process(root.path()).is_some_and(|p| p.0 != recovered_process.0)).await;
    let recovered_process = process(root.path()).unwrap();
    until(async || gone(&recovered_process)).await;
    let svg = previous
        .keys()
        .find(|p| p.extension().is_some_and(|e| e == "svg"))
        .unwrap();
    let asset_response = request(port, &format!("/{}", svg.display())).await.unwrap();
    assert!(asset_response.contains("Content-Type: image/svg+xml"));
    assert!(asset_response.ends_with(std::str::from_utf8(&previous[svg]).unwrap()));
    root.write("unrelated.txt", "ignore");
    root.write("site/ignored.qmd", "# Output is not input\n");
    root.write(".diplodocus/ignored.qmd", "# Storage is not input\n");
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(process(root.path()).unwrap(), recovered_process);
    assert!(
        request(port, "/%2e%2e/diplodocus.yaml")
            .await
            .unwrap()
            .starts_with("HTTP/1.1 404")
    );
    assert!(
        request(port, "/diplodocus.yaml")
            .await
            .unwrap()
            .starts_with("HTTP/1.1 404")
    );
    root.write("guide/index.qmd", code("cancel generation", true));
    until(async || process(root.path()).is_some_and(|p| p.0 != recovered_process.0)).await;
    let canceled_process = process(root.path()).unwrap();
    stop.send(()).unwrap();
    tokio::time::timeout(Duration::from_secs(15), preview)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(gone(&canceled_process));
    assert!(
        std::fs::read_to_string(root.path().join("site/index.html"))
            .unwrap()
            .contains("second generation")
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn preview_tracks_missing_assets_and_configuration_changes() {
    let root = support::TestWorkspace::new();
    let config = "project:\n  name: \"Static preview\"\npresentation:\n  site-url: \"https://example.test/docs\"\n  canonical-url-style: \"clean\"\nrepositories:\n  - id: \"docs\"\n    path: \".\"\ncontent:\n  - id: \"guide\"\n    owner: \"project\"\n    repository: \"docs\"\n    path: \"guide\"\n    mount: \"\"\n    format: \"gfm\"\n";
    root.write("diplodocus.yaml", config);
    root.write("guide/index.md", "# Original\n");
    root.write(".diplodocus/documentation.sqlite", "existing snapshot");
    root.write(
        ".diplodocus/documentation.sqlite-journal",
        "existing journal",
    );
    let port = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let (stop, stopped) = tokio::sync::oneshot::channel();
    let options = ServeOptions {
        config: root.path().join("diplodocus.yaml"),
        output: root.path().join("site"),
        host: std::net::Ipv4Addr::LOCALHOST.into(),
        port,
        live_reload: true,
        open: false,
    };
    let task = tokio::spawn(serve_with(
        options.clone(),
        ExecutionDeadlines::default(),
        Box::pin(async {
            let _ = stopped.await;
        }),
    ));
    until(async || {
        request(port, "/")
            .await
            .is_some_and(|s| s.contains("Original"))
    })
    .await;
    let sitemap = request(port, "/sitemap.xml").await.unwrap();
    assert!(sitemap.starts_with("HTTP/1.1 200"));
    assert!(sitemap.contains("Content-Type: application/xml; charset=utf-8\r\n"));
    assert!(sitemap.contains("<loc>https://example.test/docs/</loc>"));
    assert!(!sitemap.contains("/__diplodocus/revision"));
    let robots = request(port, "/robots.txt").await.unwrap();
    assert!(robots.contains("Content-Type: text/plain; charset=utf-8\r\n"));
    assert!(robots.ends_with("Sitemap: https://example.test/docs/sitemap.xml\n"));
    assert!(
        request(port, "/")
            .await
            .unwrap()
            .contains("<link rel=\"canonical\" href=\"https://example.test/docs/\">")
    );
    assert!(
        request(port, "/")
            .await
            .unwrap()
            .contains("/__diplodocus/revision")
    );
    let initial_revision = revision(port).await;
    assert!(
        request(port, "/")
            .await
            .unwrap()
            .contains(&format!("const served='{initial_revision}'"))
    );
    assert!(
        !root
            .read("site/index.html")
            .contains("/__diplodocus/revision")
    );
    let previous = files(&root.path().join("site"));
    root.write("guide/index.md", "# Added asset\n\n![New](new.svg)\n");
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert!(request(port, "/").await.unwrap().contains("Original"));
    assert_eq!(revision(port).await, initial_revision);
    assert_eq!(files(&root.path().join("site")), previous);
    let notification = tokio::spawn(async move {
        request(
            port,
            &format!("/__diplodocus/revision?since={initial_revision}"),
        )
        .await
    });
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!notification.is_finished());
    root.write(
        "guide/new.svg",
        "<svg xmlns='http://www.w3.org/2000/svg'><circle r='2'/></svg>",
    );
    until(async || {
        request(port, "/")
            .await
            .is_some_and(|s| s.contains("Added asset"))
    })
    .await;
    let notification = notification.await.unwrap().unwrap();
    assert!(notification.ends_with(&format!("\r\n\r\n{}", initial_revision.wrapping_add(1))));
    assert_eq!(revision(port).await, initial_revision.wrapping_add(1));
    assert_eq!(
        root.read(".diplodocus/documentation.sqlite"),
        "existing snapshot"
    );
    assert_eq!(
        root.read(".diplodocus/documentation.sqlite-journal"),
        "existing journal"
    );
    root.write(
        "guide/new.svg",
        "<svg xmlns='http://www.w3.org/2000/svg'><circle r='5'/></svg>",
    );
    let digest =
        diplodocus::provenance::fingerprint_bytes(root.read("guide/new.svg").as_bytes()).value;
    until(async || {
        request(port, "/")
            .await
            .is_some_and(|body| body.contains(&digest))
    })
    .await;
    root.write("other/index.md", "# Configured collection\n");
    root.write(
        "diplodocus.yaml",
        config.replace("path: \"guide\"", "path: \"other\""),
    );
    until(async || {
        request(port, "/")
            .await
            .is_some_and(|s| s.contains("Configured collection"))
    })
    .await;
    root.remove("other/index.md");
    until(async || {
        request(port, "/")
            .await
            .is_some_and(|s| s.contains("Static preview") && !s.contains("Configured collection"))
    })
    .await;
    root.write("other/index.md", "# Restored input\n");
    until(async || {
        request(port, "/")
            .await
            .is_some_and(|s| s.contains("Restored input"))
    })
    .await;
    let previous_revision = revision(port).await;
    stop.send(()).unwrap();
    task.await.unwrap().unwrap();

    let (stop, stopped) = tokio::sync::oneshot::channel();
    let task = tokio::spawn(serve_with(
        options,
        ExecutionDeadlines::default(),
        Box::pin(async {
            let _ = stopped.await;
        }),
    ));
    until(async || {
        request(port, "/")
            .await
            .is_some_and(|s| s.contains("Restored input"))
    })
    .await;
    let restarted_revision = revision(port).await;
    assert_ne!(restarted_revision, previous_revision);
    assert!(
        request(port, "/")
            .await
            .unwrap()
            .contains(&format!("const served='{restarted_revision}'"))
    );
    stop.send(()).unwrap();
    task.await.unwrap().unwrap();
}

#[tokio::test]
async fn preview_rebuilds_quarto_citations_when_their_inputs_change() {
    let root = support::TestWorkspace::new();
    root.write(
        "diplodocus.yaml",
        "project: {name: Preview}\ncontent: [{path: docs, mount: ''}]\n",
    );
    root.write("docs/index.md", "# Home\n\nStart here.\n");
    let bibliography = |title| {
        format!("@book{{smith, title={{{title}}}, author={{Jane Smith}}, year={{2020}}}}\n")
    };
    root.write("docs/references.bib", bibliography("Original Title"));
    let port = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let (stop, stopped) = tokio::sync::oneshot::channel();
    let options = ServeOptions {
        config: root.path().join("diplodocus.yaml"),
        output: root.path().join("site"),
        host: std::net::Ipv4Addr::LOCALHOST.into(),
        port,
        live_reload: true,
        open: false,
    };
    let task = tokio::spawn(serve_with(
        options,
        ExecutionDeadlines::default(),
        Box::pin(async {
            let _ = stopped.await;
        }),
    ));
    until(async || {
        request(port, "/")
            .await
            .is_some_and(|html| html.contains("Start here."))
    })
    .await;

    let guide =
        |prose| format!("---\nbibliography: references.bib\n---\n# Study\n\n{prose} [@smith].\n");
    root.write("docs/study.qmd", guide("First paragraph"));
    until(async || {
        request(port, "/study.html")
            .await
            .is_some_and(|html| html.contains("Original Title"))
    })
    .await;
    root.write("docs/study.qmd", guide("Edited paragraph"));
    until(async || {
        request(port, "/study.html").await.is_some_and(|html| {
            html.contains("Edited paragraph") && html.contains("Original Title")
        })
    })
    .await;
    root.write("docs/references.bib", bibliography("Revised Title"));
    until(async || {
        request(port, "/study.html")
            .await
            .is_some_and(|html| html.contains("Revised Title"))
    })
    .await;
    stop.send(()).unwrap();
    tokio::time::timeout(Duration::from_secs(5), task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
}

#[tokio::test]
async fn page_revision_keeps_http_and_disk_consistent_through_failure_and_recovery() {
    page_revision_through_failure_and_recovery(false).await;
}

#[tokio::test]
async fn package_preview_reuses_api_for_page_edits_and_rebuilds_for_api_edits() {
    page_revision_through_failure_and_recovery(true).await;
}

async fn page_revision_through_failure_and_recovery(with_package: bool) {
    use diplodocus::commands::CommandRunner;
    use diplodocus::reporting::{Event, Reporter};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    #[derive(Default)]
    struct Reports {
        retained: AtomicBool,
        assemblies: AtomicUsize,
    }
    impl Reporter for Reports {
        fn report(&self, event: Event<'_>) {
            if matches!(
                event,
                Event::Watching {
                    retained_previous: true
                }
            ) {
                self.retained.store(true, Ordering::Relaxed);
            }
            if matches!(
                event,
                Event::StageStarted {
                    label: "Loading workspace",
                    ..
                }
            ) {
                self.assemblies.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    let root = support::TestWorkspace::new();
    let config = root.path().join("diplodocus.yaml");
    let output = root.path().join("site");
    let mut declaration = String::from(
        "project:
  name: Preview
repositories: [{id: repo, path: .}]
content:
  - path: docs
    mount: ''
    repository: repo
",
    );
    if with_package {
        declaration.push_str(
            "packages:
  - id: js
    name: Example
    slug: javascript
    ecosystem: javascript
    repository: repo
    path: lib
    metadata-path: package.json
    incremental:
      extra-inputs: [docs/next.md]
    targets:
      - {id: main, extractor: javascript, path: index.ts, role: public-api}
",
        );
        root.write("lib/package.json", r#"{"name":"example"}"#);
        root.write("lib/index.ts", "export function firstApi() {}\n");
    }
    root.write("diplodocus.yaml", declaration);
    root.write(
        "docs/index.md",
        "# First page

Original marker.
",
    );
    root.write(
        "docs/next.md",
        "# Next page

A second page.
",
    );
    let port = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let (stop, stopped) = tokio::sync::oneshot::channel();
    let reports = Arc::new(Reports::default());
    let runner = CommandRunner::with_reporter(reports.clone());
    let options = ServeOptions {
        config,
        output: output.clone(),
        host: std::net::Ipv4Addr::LOCALHOST.into(),
        port,
        live_reload: true,
        open: false,
    };
    let task = tokio::spawn(async move {
        runner
            .serve_with(
                options,
                ExecutionDeadlines::default(),
                Box::pin(async {
                    let _ = stopped.await;
                }),
            )
            .await
    });
    until(async || {
        request(port, "/")
            .await
            .is_some_and(|html| html.contains("Original marker."))
    })
    .await;
    let first = revision(port).await;
    root.write(
        "docs/temporary",
        "# First page

Replacement marker.
",
    );
    std::fs::rename(
        root.path().join("docs/temporary"),
        root.path().join("docs/index.md"),
    )
    .unwrap();
    until(async || revision(port).await != first).await;
    let edited = revision(port).await;
    assert_eq!(edited, first.wrapping_add(1));
    let notice = request_as(
        port,
        &format!("/__diplodocus/revision?since={first}&page=%2Findex.html"),
        "application/json",
    )
    .await
    .unwrap();
    let notice: serde_json::Value =
        serde_json::from_str(notice.split_once("\r\n\r\n").unwrap().1).unwrap();
    assert_eq!(notice["route"], "/index.html");
    assert_eq!(notice["revision"], edited.to_string());
    assert!(
        notice["html"]
            .as_str()
            .unwrap()
            .contains("Replacement marker.")
    );

    let published = files(&output);
    assert!(
        std::str::from_utf8(&published[Path::new("index.html")])
            .unwrap()
            .contains("Replacement marker.")
    );
    for path in ["index.md", "assets/search.json"] {
        let response = request(port, &format!("/{path}")).await.unwrap();
        assert_eq!(
            response.split_once("\r\n\r\n").unwrap().1.as_bytes(),
            published[Path::new(path)]
        );
        assert!(response.contains("Replacement marker."));
    }

    root.write(
        "docs/index.md",
        "# First page

[Broken link](missing.md)
",
    );
    until(async || reports.retained.load(Ordering::Relaxed)).await;
    assert_eq!(revision(port).await, edited);
    assert_eq!(files(&output), published);
    assert!(
        request(port, "/")
            .await
            .unwrap()
            .contains("Replacement marker.")
    );
    assert!(
        request(port, "/assets/search.json")
            .await
            .unwrap()
            .contains("Replacement marker.")
    );

    root.write(
        "docs/index.md",
        "# First page

Recovered marker.
",
    );
    root.write(
        "docs/next.md",
        "# Next page

Another save.
",
    );
    until(async || {
        request(port, "/")
            .await
            .is_some_and(|html| html.contains("Recovered marker."))
            && request(port, "/next")
                .await
                .is_some_and(|html| html.contains("Another save."))
    })
    .await;
    assert!(
        request(port, "/assets/search.json")
            .await
            .unwrap()
            .contains("Another save.")
    );
    if with_package {
        let assemblies = reports.assemblies.load(Ordering::Relaxed);
        root.write("docs/new.md", "# Added page\n\n[First page](index.md).\n");
        until(async || {
            request(port, "/new")
                .await
                .is_some_and(|html| html.starts_with("HTTP/1.1 200") && html.contains("Added page"))
        })
        .await;
        assert_eq!(reports.assemblies.load(Ordering::Relaxed), assemblies);
        let html = request(port, "/new.html").await.unwrap();
        assert!(html.contains("href=\"index.html\">First page</a>"));
        let home = request(port, "/").await.unwrap();
        assert!(home.contains("Recovered marker."));
        assert!(home.contains("Added page"));
        let markdown = request_as(port, "/new", "text/markdown").await.unwrap();
        assert!(markdown.contains("# Added page"));
        assert!(output.join("new.html").is_file());
        assert!(output.join("new.md").is_file());

        root.write(
            "docs/new.md",
            "# Added page\n\n[First page](index.md). Updated addition.\n",
        );
        until(async || {
            request(port, "/new")
                .await
                .is_some_and(|html| html.contains("Updated addition."))
        })
        .await;
        root.write(
            "docs/other.md",
            "# Next addition\n\n[Added page](new.md).\n",
        );
        until(async || {
            request(port, "/other")
                .await
                .is_some_and(|html| html.contains("Next addition"))
        })
        .await;
        assert!(
            request(port, "/new")
                .await
                .unwrap()
                .contains("Updated addition.")
        );
        let search = request(port, "/assets/search.json").await.unwrap();
        assert!(search.contains("Next addition") && search.contains("firstApi"));
        assert_eq!(reports.assemblies.load(Ordering::Relaxed), assemblies);

        let before = revision(port).await;
        // Declared package inputs must invalidate the assembled API generation,
        // even if the same file also renders as a guide page.
        root.write("docs/next.md", "# Next page\n\nPackage input changed.\n");
        until(async || revision(port).await != before).await;
        let notice = request_as(
            port,
            &format!("/__diplodocus/revision?since={before}"),
            "application/json",
        )
        .await
        .unwrap();
        let notice: serde_json::Value =
            serde_json::from_str(notice.split_once("\r\n\r\n").unwrap().1).unwrap();
        assert!(notice["route"].is_null());

        root.write("lib/index.ts", "export function updatedApi() {}\n");
        until(async || {
            request(port, "/assets/search.json")
                .await
                .is_some_and(|json| json.contains("updatedApi") && !json.contains("firstApi"))
        })
        .await;

        let before = revision(port).await;
        reports.retained.store(false, Ordering::Relaxed);
        root.write(
            "docs/broken.md",
            "# Broken addition\n\n[Missing](missing.md).\n",
        );
        until(async || reports.retained.load(Ordering::Relaxed)).await;
        assert_eq!(revision(port).await, before);
        assert!(!output.join("broken.html").exists());
        assert!(
            request(port, "/other")
                .await
                .unwrap()
                .contains("Next addition")
        );
    }
    let _ = stop.send(());
    task.await.unwrap().unwrap();
}
