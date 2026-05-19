//! `reflara` — command-line interface to the Reflara OSS toolkit.
//!
//! The binary is a thin clap wrapper around `reflara-cli-core`. The
//! split lets the bindings and tests reuse the same command
//! implementations without going through `std::process::Command`.

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::Result;
use clap::{Parser, Subcommand, ValueEnum};

use reflara_cli_core::commands;
use reflara_replay::TraversalOrder;

#[derive(Parser, Debug)]
#[command(
    name = "reflara",
    version = env!("CARGO_PKG_VERSION"),
    about = "Local execution tracing + replay for autonomous AI developers",
    long_about = "reflara is the command-line surface of the Reflara open-source toolkit. \
                  It inspects, validates, exports, and diffs replay artifacts produced by the \
                  Reflara SDKs."
)]
struct Cli {
    /// Emit machine-readable JSON instead of human-friendly text.
    #[arg(long, global = true)]
    json: bool,

    /// Verbose logging.
    #[arg(short, long, global = true)]
    verbose: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Scaffold an example project in `dir`.
    Init {
        /// Target directory. Defaults to the current directory.
        #[arg(default_value = ".")]
        dir: PathBuf,
    },
    /// Validate a replay artifact.
    Validate {
        /// Path to a `.nrt` file.
        path: PathBuf,
        /// Treat warnings as errors (non-zero exit).
        #[arg(long)]
        strict: bool,
    },
    /// Run built-in analyzers (slow LLMs, retry hotspots, cost outliers, …).
    Analyze {
        /// Path to a `.nrt` file.
        path: PathBuf,
    },
    /// Apply a declarative rule pack to a replay artifact.
    Check {
        /// Path to a `.nrt` file.
        path: PathBuf,
        /// Path to a JSON rule pack.
        #[arg(long)]
        rules: PathBuf,
    },
    /// Operations on replay artifacts.
    #[command(subcommand)]
    Replay(ReplayCmd),
    /// Import external logs into a `.nrt` artifact.
    #[command(subcommand)]
    Import(ImportCmd),
    /// Structural diff between two replay artifacts.
    Diff {
        /// Left artifact.
        a: PathBuf,
        /// Right artifact.
        b: PathBuf,
    },
    /// Long-form description of a finding code.
    Explain {
        /// Finding code (`SLOW_LLM`, `INTEGRITY_HASH_MISMATCH`, …).
        code: String,
    },
    /// Run built-in micro-benchmarks against the local build.
    Benchmark,
    /// Environment sanity check.
    Doctor,
}

#[derive(Subcommand, Debug)]
enum ReplayCmd {
    /// Show metadata and the first N events of an artifact.
    Inspect {
        /// Path to a `.nrt` file.
        path: PathBuf,
        /// Number of events to show.
        #[arg(long, default_value_t = 10)]
        preview: usize,
    },
    /// Export events as JSON or JSONL.
    Export {
        /// Path to a `.nrt` file.
        path: PathBuf,
        /// Export format.
        #[arg(long, value_enum, default_value_t = ExportArg::Json)]
        format: ExportArg,
    },
    /// Per-kind latency table + totals.
    Stats {
        /// Path to a `.nrt` file.
        path: PathBuf,
    },
    /// Walk the timeline in a chosen order.
    Walk {
        /// Path to a `.nrt` file.
        path: PathBuf,
        /// Traversal order.
        #[arg(long, value_enum, default_value_t = WalkOrder::Chronological)]
        order: WalkOrder,
        /// Maximum events to print.
        #[arg(long, default_value_t = 50)]
        limit: usize,
    },
    /// Filter events by kind, span, or substring match.
    Grep {
        /// Path to a `.nrt` file.
        path: PathBuf,
        /// Filter by event kind (e.g. `llm.end`).
        #[arg(long)]
        kind: Option<String>,
        /// Filter by 32-char hex span ID.
        #[arg(long)]
        span: Option<String>,
        /// Substring match (case-insensitive) across the JSON form.
        #[arg(long)]
        contains: Option<String>,
        /// Maximum matches to print.
        #[arg(long, default_value_t = 100)]
        limit: usize,
    },
    /// First N events.
    Head {
        /// Path to a `.nrt` file.
        path: PathBuf,
        /// How many events to show.
        #[arg(short = 'n', long, default_value_t = 10)]
        n: usize,
    },
    /// Last N events.
    Tail {
        /// Path to a `.nrt` file.
        path: PathBuf,
        /// How many events to show.
        #[arg(short = 'n', long, default_value_t = 10)]
        n: usize,
    },
}

#[derive(Subcommand, Debug)]
enum ImportCmd {
    /// Import a JSONL stream of canonical TraceEvent objects.
    Jsonl {
        /// Source JSONL file.
        input: PathBuf,
        /// Destination `.nrt` path.
        output: PathBuf,
    },
    /// Import an OpenAI chat-completion log (one JSON record per line).
    OpenaiLog {
        /// Source JSONL file.
        input: PathBuf,
        /// Destination `.nrt` path.
        output: PathBuf,
    },
    /// Import an Anthropic Messages log (one JSON record per line).
    AnthropicLog {
        /// Source JSONL file.
        input: PathBuf,
        /// Destination `.nrt` path.
        output: PathBuf,
    },
}

#[derive(Copy, Clone, Debug, ValueEnum)]
enum ExportArg {
    Json,
    Jsonl,
}

#[derive(Copy, Clone, Debug, ValueEnum)]
enum WalkOrder {
    Chronological,
    SpanGrouped,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    init_logging(cli.verbose);
    match run(cli) {
        Ok(code) => ExitCode::from(code as u8),
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::from(2)
        }
    }
}

fn init_logging(verbose: bool) {
    let level = if verbose { "debug" } else { "warn" };
    let env_filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new(level));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(env_filter)
        .with_target(false)
        .try_init();
}

fn run(cli: Cli) -> Result<i32> {
    let outcome = match cli.command {
        Command::Init { dir } => commands::init_project(&dir)?,
        Command::Validate { path, strict } => commands::validate_artifact(&path, strict)?,
        Command::Analyze { path } => commands::analyze(&path)?,
        Command::Check { path, rules } => commands::check_rules(&path, &rules)?,
        Command::Diff { a, b } => commands::diff_artifacts(&a, &b)?,
        Command::Explain { code } => commands::explain(&code)?,
        Command::Benchmark => commands::benchmark()?,
        Command::Doctor => commands::doctor()?,
        Command::Import(sub) => match sub {
            ImportCmd::Jsonl { input, output } => commands::import_jsonl(&input, &output)?,
            ImportCmd::OpenaiLog { input, output } => {
                commands::import_openai_log(&input, &output)?
            }
            ImportCmd::AnthropicLog { input, output } => {
                commands::import_anthropic_log(&input, &output)?
            }
        },
        Command::Replay(sub) => match sub {
            ReplayCmd::Inspect { path, preview } => commands::replay_inspect(&path, preview)?,
            ReplayCmd::Export { path, format } => commands::replay_export(
                &path,
                match format {
                    ExportArg::Json => commands::ExportFormat::Json,
                    ExportArg::Jsonl => commands::ExportFormat::Jsonl,
                },
            )?,
            ReplayCmd::Stats { path } => commands::replay_stats(&path)?,
            ReplayCmd::Walk { path, order, limit } => commands::timeline_walk(
                &path,
                match order {
                    WalkOrder::Chronological => TraversalOrder::Chronological,
                    WalkOrder::SpanGrouped => TraversalOrder::SpanGrouped,
                },
                limit,
            )?,
            ReplayCmd::Grep {
                path,
                kind,
                span,
                contains,
                limit,
            } => commands::replay_grep(
                &path,
                kind.as_deref(),
                span.as_deref(),
                contains.as_deref(),
                limit,
            )?,
            ReplayCmd::Head { path, n } => commands::replay_head(&path, n)?,
            ReplayCmd::Tail { path, n } => commands::replay_tail(&path, n)?,
        },
    };

    if cli.json {
        let s = serde_json::to_string_pretty(&outcome.json)?;
        println!("{s}");
    } else {
        print!("{}", outcome.text);
    }
    Ok(outcome.exit_code)
}
