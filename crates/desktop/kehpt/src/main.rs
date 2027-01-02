//! Native Kehpt executable.
mod bounded;
mod brackets;
mod browse;
mod cloud;
mod cull;
mod curves;
mod edit;
mod enhance;
mod faces;
mod film;
mod handoff;
mod install;
mod landmarks;
mod learning;
mod library;
mod lut;
mod matte;
mod models;
mod oml;
mod orders;
mod panorama;
mod people;
mod photo;
mod places;
mod preset;
mod preview_time;
mod project;
mod recovery;
mod registration_check;
mod reports;
mod retouch;
mod stack;
mod storage;
mod studio;
mod style;
mod transfer;
mod ui_theme;
mod variation;
mod video;
mod web;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use serde_json::{json, Value};
use std::io::{self, Write};
use std::path::PathBuf;
use storage::*;

#[derive(Parser)]
#[command(version, about = "Kehpt — native offline photography workflow")]
struct Cli {
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Option<Command>,
}
#[derive(Subcommand)]
enum Command {
    /// Open a portable photo folder or copy a Lightroom Classic catalog.
    Project(project::Options),
    /// Install into a dedicated folder, update it or restore the previous build.
    Install {
        directory: PathBuf,
        #[arg(long, conflicts_with = "rollback")]
        sha256: Option<String>,
        #[arg(long)]
        rollback: bool,
    },
    /// Index and search drives, organize media and gather verified copies.
    Library(library::Library),
    /// Export, inspect, verify and restore Open Media Lists offline.
    Oml(oml::Options),
    /// Develop linear RGB, enhance detail or combine frames into a new TIFF.
    Studio(studio::Options),
    /// Inspect a Studio merge TIFF, match selected originals or render a new copy.
    MergeRecipe(studio::recipe::Options),

    #[command(hide = true)]
    MaskWorker {
        #[arg(long)]
        refine: bool,
    },

    /// Install and verify selected optional offline models.
    Setup {
        #[arg(long)]
        search: bool,
        #[arg(long)]
        speech: bool,
        /// Download BiRefNet Lite for automatic subject selection
        #[arg(long, conflicts_with = "library_only")]
        subject: bool,
        /// Download ViTMatte for optional mask refinement
        #[arg(long, conflicts_with = "library_only")]
        matting: bool,
        /// Download SwinIR and Real-ESRGAN for Studio (60 MB).
        #[arg(long, conflicts_with = "library_only")]
        enhance: bool,
        /// Download only the requested library models, skipping face landmarks
        #[arg(long)]
        library_only: bool,
    },

    Config,
    Stats {
        directory: PathBuf,
    },
    Insights {
        directory: PathBuf,
        #[arg(long, conflicts_with = "reset")]
        apply: bool,
        #[arg(long)]
        reset: bool,
    },
    Eval {
        directory: PathBuf,
        truth: PathBuf,
        /// Require unique names, all reference picks present, complete selections and no manual overrides
        #[arg(long)]
        strict: bool,
        #[arg(long,default_value_t=0,value_parser=clap::value_parser!(u8).range(..=5))]
        min_stars: u8,
    },
    Taste {
        #[command(subcommand)]
        action: learning::Taste,
    },

    /// Review, rate and edit photos in the local browser.
    Review {
        directory: PathBuf,
        #[command(flatten)]
        server: web::ServerArgs,
        #[arg(long)]
        editor: Option<PathBuf>,
        /// Send a full-resolution JPEG with saved edits to an existing folder outside the shoot
        #[arg(long, requires = "editor")]
        editor_copies: Option<PathBuf>,
    },
    /// Hash-verify a card into a dated library and optional backup.
    Import(transfer::Import),
    /// Re-read a library or backup against a completed import summary.
    VerifyImport(transfer::VerifyImport),
    /// Score photos, group bursts and select keepers.
    Cull {
        directory: PathBuf,
        #[command(flatten)]
        options: cull::Options,
    },
    /// Check project originals and record SHA-256 for legacy files before a move.
    Verify {
        directory: PathBuf,
        #[arg(long)]
        dry_run: bool,
    },
    /// Reconnect a moved shoot using the original relative paths and checksums.
    Relink {
        directory: PathBuf,
        #[arg(long)]
        dry_run: bool,
        /// Require the same locations and verified files as a previous dry run.
        #[arg(long, conflicts_with = "dry_run")]
        expect: Option<String>,
    },
    /// Recover missing originals by unique checksum inside the current shoot.
    RelinkRenamed {
        directory: PathBuf,
        #[arg(long)]
        dry_run: bool,
        /// Require the same matches as a previous dry run.
        #[arg(long, conflicts_with = "dry_run")]
        expect: Option<String>,
    },
    /// Cached filmstrip for the desktop workspace. Never open originals or migrate a project.
    #[command(hide = true)]
    Previews {
        directory: PathBuf,
    },
    /// Read-only desktop summary followed by in-memory previews, one JSON record at a time.
    #[command(hide = true)]
    Overview {
        directory: PathBuf,
        /// Never access project databases on import media.
        #[arg(long)]
        source: bool,
    },
    /// A single in-memory poster for the desktop video panel.
    #[command(hide = true)]
    ClipOverview {
        source: PathBuf,
    },
    /// Inspect selections in a project.
    Status {
        directory: PathBuf,
    },
    /// Export XMP and selection CSV, protecting other editors' sidecars.
    Export {
        directory: PathBuf,
        #[arg(long)]
        overwrite_sidecars: bool,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        output_dir: Option<PathBuf>,
        #[arg(long)]
        no_csv: bool,
    },
    /// Deliver selected files with SHA-256 checks.
    CopyPicks(transfer::Picks),
    /// Develop full-resolution keepers to a new directory.
    Develop(edit::Batch),
    /// Export a local SDR MP4 review copy with optional motion correction and 3D LUT
    Video(video::Video),
    /// Create, inspect and render editable Bloodshot film projects.
    Film(film::Options),
    /// Build a private proof index and static client gallery.
    Gallery {
        #[command(flatten)]
        batch: edit::Batch,
        #[arg(long, default_value = "Proofs")]
        title: String,
        /// Include keywords explicitly entered in Review in the shared proof gallery
        #[arg(long)]
        share_keywords: bool,
        /// Share unnamed face filters using confirmed Library groups on deep-scanned photos
        #[arg(long)]
        face_search: bool,
        /// Offer print and digital order requests using a JSON price list
        #[arg(long)]
        price_list: Option<PathBuf>,
    },
    /// Validate a returned order and save an unpaid quote outside the shoot
    Quote {
        project: PathBuf,
        request: PathBuf,
        output: PathBuf,
    },
    /// Preview a completed proof gallery in the local browser.
    Proof {
        folder: PathBuf,
        #[command(flatten)]
        server: web::ServerArgs,
    },
    /// Inspect supported Camera Raw XMP adjustments and skipped fields
    InspectPreset {
        path: PathBuf,
    },
    /// Learn an RGB style from paired samples.
    LearnStyle {
        output: PathBuf,
        #[arg(long, num_args = 2, required = true)]
        pair: Vec<PathBuf>,
        /// Weight 2–64 examples by the input photo’s brightness and colour distribution
        #[arg(long)]
        adaptive: bool,
    },
    /// Measure CIEDE2000 error on held-out, aligned original/reference pairs.
    EvaluateStyle {
        profile: PathBuf,
        #[arg(long, num_args = 2, required = true, value_names=["ORIGINAL","REFERENCE"])]
        pair: Vec<PathBuf>,
    },
    /// Show bundled notices.
    Licenses,
}
fn prompt(label: &str) -> Result<String> {
    write!(io::stdout(), "{label} ")?;
    io::stdout().flush()?;
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    Ok(line.trim().to_string())
}
fn guided() -> Result<Value> {
    let input = prompt("Kehpt • Shoot directory (blank to quit)")?;
    if input.is_empty() {
        return Ok(Value::Null);
    }
    let dir = root(std::path::Path::new(&input))?;
    let review = || {
        web::review(
            &dir,
            &web::ServerArgs {
                port: 7842,
                no_browser: false,
                host: "127.0.0.1".into(),
            },
            None,
            None,
        )
    };
    match prompt("1 Cull   2 Status   3 Export XMP   4 Review   5 Verify originals   6 Reconnect shoot   q Quit\nChoice")?.as_str() {
        "1" => {
            let total = walk(&dir)?.iter().filter(|p| photo::photo(p)).count();
            anyhow::ensure!(total > 0, "No supported photos found");
            writeln!(io::stdout(),
                "{total} photos found. Genres include {}",
                cull::GENRES.join(", ")
            )?;
            let genre = prompt("Genre (default general)")?;
            let quota = prompt("Target (e.g. 20% or 150 frames, blank for the genre default)")?;
            let mut args = vec!["kehpt".to_string(), "cull".into(), utf(&dir)?.into()];
            if !genre.is_empty() {
                args.extend(["--genre".into(), genre])
            }
            if let Some(pct) = quota.strip_suffix('%') {
                args.extend(["--target".into(), pct.into()])
            } else if !quota.is_empty() {
                args.extend(["--count".into(), quota])
            }
            let command = Cli::try_parse_from(args)?
                .command
                .context("Invalid cull settings")?;
            if !matches!(
                prompt("Cull this shoot and write protected XMP sidecars? [y/N]")?
                    .to_lowercase()
                    .as_str(),
                "y" | "yes"
            ) {
                return Ok(Value::Null);
            }
            let report = run(command)?;
            writeln!(io::stdout(),
                "Kept {} of {} photos in {} groups. {} marked maybe.",
                report["kept"], report["total_images"], report["total_groups"], report["maybe"]
            )?;
            if matches!(
                prompt("Open the review screen? [y/N]")?
                    .to_lowercase()
                    .as_str(),
                "y" | "yes"
            ) {
                review()
            } else {
                Ok(report)
            }
        }
        "2" => run(Command::Status { directory: dir }),
        "3" => run(Command::Export {
            directory: dir,
            overwrite_sidecars: false,
            dry_run: false,
            output_dir: None,
            no_csv: false,
        }),
        "4" => review(),
        action @ ("5"|"6") => {
            let moved=action=="6";
            let result=recovery::project(&dir,moved,true,None)?;
            writeln!(io::stdout(),"Checked {} files in {}.",result["files"],dir.display())?;
            let label=if moved {"Reconnect this shoot and save a database backup? [y/N]"}else{"Record original checksums for future moves? [y/N]"};
            if matches!(prompt(label)?.to_lowercase().as_str(),"y"|"yes"){
                recovery::project(&dir,moved,false,result["planToken"].as_str())
            }else{Ok(result)}
        }
        _ => Ok(Value::Null),
    }
}
fn run(command: Command) -> Result<Value> {
    match command {
        Command::Project(request) => project::run(request),
        Command::Install {
            directory,
            sha256,
            rollback,
        } => install::run(&directory, sha256.as_deref(), rollback),
        Command::Studio(args) => studio::run(args),
        Command::MergeRecipe(args) => studio::recipe::run(args),
        Command::Oml(args) => oml::run(args),
        Command::Library(args) => library::run(args),

        Command::MaskWorker { refine } => {
            matte::worker(refine)?;
            Ok(Value::Null)
        }
        Command::Setup {
            search,
            speech,
            library_only,
            subject,
            matting,
            enhance,
        } => models::setup(search, speech, library_only, subject, matting, enhance),

        Command::Config => reports::config(),
        Command::Stats { directory } => reports::stats(&directory),
        Command::Insights {
            directory,
            apply,
            reset,
        } => reports::insights(&directory, apply, reset),
        Command::Eval {
            directory,
            truth,
            min_stars,
            strict,
        } => reports::evaluate(&directory, &truth, min_stars, strict),
        Command::Taste { action } => learning::run(action),

        Command::Review {
            directory,
            server,
            editor,
            editor_copies,
        } => web::review(&directory, &server, editor, editor_copies),
        Command::Import(args) => transfer::ingest(&args),
        Command::VerifyImport(args) => transfer::verify_import(&args),
        Command::CopyPicks(args) => transfer::picks(&args),
        Command::Cull { directory, options } => cull::run(&directory, &options),
        Command::Verify { directory, dry_run } => {
            recovery::project(&directory, false, dry_run, None)
        }
        Command::RelinkRenamed {
            directory,
            dry_run,
            expect,
        } => recovery::renamed::reconnect(&directory, dry_run, expect.as_deref()),
        Command::Relink {
            directory,
            dry_run,
            expect,
        } => recovery::project(&directory, true, dry_run, expect.as_deref()),
        Command::Previews { directory } => cull::previews(&root(&directory)?),
        Command::Overview { directory, source } => {
            cull::overview(&root(&directory)?, source, &mut std::io::stdout().lock())?;
            Ok(Value::Null)
        }
        Command::Status { directory } => {
            let dir = root(&directory)?;
            cull::status(&db(&dir, false, false)?, &dir)
        }
        Command::Export {
            directory,
            overwrite_sidecars,
            dry_run,
            output_dir,
            no_csv,
        } => {
            let dir = root(&directory)?;
            transfer::export(
                &dir,
                &db(&dir, false, false)?,
                overwrite_sidecars,
                dry_run,
                output_dir.as_deref(),
                !no_csv,
            )
        }
        Command::ClipOverview { source } => video::overview(&source),
        Command::Video(args) => video::export(&args),
        Command::Film(args) => film::run(args),
        Command::Develop(batch) => edit::batch(&batch, None, false, false, None),
        Command::Quote {
            project,
            request,
            output,
        } => orders::quote(&project, &request, &output),
        Command::Proof { folder, server } => web::proof(&folder, &server),
        Command::Gallery {
            batch,
            title,
            share_keywords,
            face_search,
            price_list,
        } => edit::batch(
            &batch,
            Some(&title),
            share_keywords,
            face_search,
            price_list.as_deref(),
        ),
        Command::InspectPreset { path } => preset::load(&path),
        Command::LearnStyle {
            output,
            pair,
            adaptive,
        } => style::learn(&output, &pair, adaptive),
        Command::EvaluateStyle { profile, pair } => style::evaluate(&profile, &pair),
        Command::Licenses => {
            completed_output(writeln!(
                io::stdout().lock(),
                "{}\n{}\n{}",
                include_str!("../../../../LICENSE"),
                include_str!("../../../../LICENSES-THIRD-PARTY.md"),
                include_str!("../assets/OPENCV-LICENSES.txt")
            ))?;
            Ok(json!(null))
        }
    }
}

// Only a reader closing the final report is harmless. Propagate errors
// from the command itself, interactive prompts and failed redirections.
fn completed_output(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        other => other,
    }
}

fn write_report(out: impl Write, value: &Value) -> io::Result<()> {
    let mut buffer = io::BufWriter::new(out);
    serde_json::to_writer_pretty(&mut buffer, value)?;
    buffer.write_all(b"\n")?;
    buffer.flush()
}

fn main() -> Result<()> {
    let mut args = std::env::args_os().collect::<Vec<_>>();
    if args.get(1).is_some_and(|s| s == "cull" || s == "import")
        && !args.iter().any(|s| s == "--help" || s == "-h")
    {
        let config = reports::config()?;
        let present = |key: &str| {
            args.iter()
                .any(|s| s == key || s.to_string_lossy().starts_with(&format!("{key}=")))
        };
        let quota = present("--target") || present("--count") || present("-n") || present("-t");
        let mut defaults = vec![];
        for key in [
            "genre",
            "count",
            "target",
            "workers",
            "score_workers",
            "phash_threshold",
            "timestamp_window",
            "maybe_margin",
            "taste_weight",
        ] {
            let option = format!("--{}", key.replace('_', "-"));
            let v = &config["defaults"][key];
            if v.is_null()
                || present(&option)
                || (key == "genre" && present("-g"))
                || (quota && matches!(key, "count" | "target"))
                || key == "target" && !config["defaults"]["count"].is_null()
            {
                continue;
            }
            let val = if let Some(s) = v.as_str() {
                s.into()
            } else {
                v.to_string()
            };
            defaults.push(format!("{option}={val}"))
        }
        args.extend(defaults.into_iter().map(std::ffi::OsString::from));
    }
    let cli = Cli::parse_from(args);
    let checking = matches!(&cli.command, Some(Command::Oml(_)));
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let converting = matches!(&cli.command, Some(Command::Oml(args)) if args.is_converter());
    let value = match cli.command {
        Some(c) => run(c)?,
        None => guided()?,
    };
    if !value.is_null() {
        completed_output(write_report(io::stdout().lock(), &value))
            .context("Could not write the command report")?;
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if converting {
            let status = oml_convert::status(&value);
            if status != 0 {
                std::process::exit(i32::from(status));
            }
        }
        if checking && value["readyForCopy"] == false {
            std::process::exit(2);
        }
    }
    Ok(())
}

#[test]
fn reports_keep_their_format_and_only_ignore_closed_pipes() {
    struct Failed(io::ErrorKind);
    impl Write for Failed {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(self.0.into())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    for value in [json!({"count":1}), json!({"photos":vec!["Café.jpg";4000]})] {
        let mut bytes = Vec::new();
        write_report(&mut bytes, &value).unwrap();
        let mut expected = serde_json::to_vec_pretty(&value).unwrap();
        expected.push(b'\n');
        assert_eq!(bytes, expected);
        completed_output(write_report(Failed(io::ErrorKind::BrokenPipe), &value)).unwrap();
        let full = io::ErrorKind::StorageFull;
        assert_eq!(
            completed_output(write_report(Failed(full), &value))
                .unwrap_err()
                .kind(),
            full
        );
    }
}
