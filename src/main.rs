use std::process::ExitCode;

use clap::{CommandFactory, FromArgMatches};
use diplodocus::commands::{
    BuildOptions, BundleExportOptions, CheckOptions, CommandError, CommandRunner, ExtractOptions,
    GenerateOptions, ServeOptions,
};
use std::sync::Arc;

mod cli;
mod terminal;

use cli::{BundleCommand, Cli, Command, GenerateFormat, ReleaseCommand};

fn main() -> ExitCode {
    let arguments: Vec<_> = std::env::args_os().collect();
    let color = terminal::early_color(&arguments);
    let matches = Cli::command().color(color).get_matches_from(arguments);
    let cli = Cli::from_arg_matches(&matches).unwrap_or_else(|error| error.exit());
    let reporter = Arc::new(terminal::ConsoleReporter::new(
        cli.color,
        cli.no_progress,
        cli.quiet,
    ));
    let runner = CommandRunner::with_reporter(reporter);
    match dispatch(cli, &runner) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            runner.report_error(&error);
            ExitCode::FAILURE
        }
    }
}

fn dispatch(cli: Cli, runner: &CommandRunner) -> Result<(), CommandError> {
    let no_cache = match &cli.command {
        Command::Build(args) => args.no_cache,
        Command::Check(args) => args.no_cache,
        Command::Extract(args) => args.no_cache,
        Command::Serve(args) => args.no_cache,
        Command::Generate(_) => false,
        Command::Freeze { .. } => true,
        Command::Bundle {
            command: BundleCommand::Export { no_cache, .. },
        } => *no_cache,
        Command::Release {
            command: ReleaseCommand::Capture { no_cache, .. },
        } => *no_cache,
        Command::Release {
            command: ReleaseCommand::Record { .. },
        } => false,
    };
    let runner = runner.clone().with_cache_policy(if no_cache {
        diplodocus::incremental::CachePolicy::Bypass
    } else {
        diplodocus::incremental::CachePolicy::Auto
    });
    match cli.command {
        Command::Freeze { config, guide, .. } => runner.freeze(workspace_config(config)?, guide),
        Command::Build(args) => {
            let options = BuildOptions {
                config: workspace_config(args.config)?,
                output: args.output,
            };
            if args.releases {
                runner.build_releases(options, args.release_index)
            } else {
                runner.build(options)
            }
        }
        Command::Check(args) => runner
            .check(CheckOptions {
                config: workspace_config(args.config)?,
            })
            .map(|_| ()),
        Command::Extract(args) => {
            let options = ExtractOptions {
                config: workspace_config(args.config)?,
                output: args.output,
            };
            if args.releases {
                runner.extract_releases(options, args.release_index)
            } else if args.watch {
                runner.watch_extract(options)
            } else {
                runner.extract(options)
            }
        }
        Command::Bundle {
            command: BundleCommand::Export { config, output, .. },
        } => runner.export_bundle(BundleExportOptions { config, output }),
        Command::Release {
            command:
                ReleaseCommand::Record {
                    config,
                    release_index,
                    package,
                    tag,
                    revision,
                },
        } => runner.record_release(
            &workspace_config(config)?,
            release_index,
            &package,
            &tag,
            revision.as_deref(),
        ),
        Command::Release {
            command: ReleaseCommand::Capture { config, output, .. },
        } => runner.capture_release(ExtractOptions {
            config,
            output: Some(output),
        }),
        Command::Generate(args) => {
            if matches!(args.format, GenerateFormat::Inventory) {
                if args.output.is_some()
                    || args.url_map.is_some()
                    || args.allow_components
                    || args.allow_site_scripts
                {
                    return Err(diplodocus::site::SiteError::Route(
                        "--format inventory writes to stdout and does not accept --output, --url-map, --allow-components, or --allow-site-scripts".into(),
                    ).into());
                }
                return runner.write_fragment_inventory(&args.input, std::io::stdout().lock());
            }
            let options = GenerateOptions {
                input: args.input,
                output: args.output.unwrap_or_else(|| "./site".into()),
            };
            match args.format {
                GenerateFormat::Inventory => unreachable!(),
                GenerateFormat::Site if args.url_map.is_some() => {
                    Err(CommandError::Site(diplodocus::site::SiteError::Route(
                        "--url-map requires --format fragments".into(),
                    )))
                }
                GenerateFormat::Site => runner.generate_with_trust(
                    options,
                    diplodocus::commands::GenerateTrust {
                        allow_components: args.allow_components,
                        allow_site_scripts: args.allow_site_scripts,
                    },
                ),
                GenerateFormat::Fragments if args.allow_site_scripts => Err(CommandError::Site(
                    diplodocus::site::SiteError::Presentation(
                        "--allow-site-scripts requires --format site".into(),
                    ),
                )),
                GenerateFormat::Fragments => runner.generate_fragments(options, args.url_map),
            }
        }
        Command::Serve(args) => {
            let options = ServeOptions {
                config: workspace_config(args.config)?,
                output: args.output,
                host: args.host,
                port: args.port,
                live_reload: args.live_reload && !args.no_live_reload,
                open: args.open,
            };
            runner.serve_preview(options, !args.no_watch)
        }
    }
}

fn workspace_config(path: Option<std::path::PathBuf>) -> std::io::Result<std::path::PathBuf> {
    match path {
        Some(path) => std::path::absolute(path),
        None => Ok("./diplodocus.yaml".into()),
    }
}
