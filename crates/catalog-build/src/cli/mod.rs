pub mod scaffold;

use anyhow::Result;
use catalog_model::{ObjectKind, RouteType};
use clap::{Args, Parser, Subcommand, ValueEnum};
use serde::Serialize;
use std::{
    fs,
    io::IsTerminal,
    path::{Path, PathBuf},
    process::ExitCode,
};

const EXIT_OK: u8 = 0;
const EXIT_RUNTIME_ERROR: u8 = 1;
const EXIT_VALIDATION_ERROR: u8 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum OutputFormat {
    Text,
    Json,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum BuildEnvironment {
    Development,
    Production,
}

impl BuildEnvironment {
    fn as_str(self) -> &'static str {
        match self {
            Self::Development => "development",
            Self::Production => "production",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum RouteTypeArg {
    Loop,
    Corridor,
}

impl RouteTypeArg {
    fn into_model(self) -> RouteType {
        match self {
            Self::Loop => RouteType::Loop,
            Self::Corridor => RouteType::Corridor,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum PlaceCategoryArg {
    Viewpoint,
    Food,
    Landmark,
    Stop,
    Nature,
    History,
    Film,
    Other,
}

impl PlaceCategoryArg {
    fn as_str(self) -> &'static str {
        match self {
            Self::Viewpoint => "viewpoint",
            Self::Food => "food",
            Self::Landmark => "landmark",
            Self::Stop => "stop",
            Self::Nature => "nature",
            Self::History => "history",
            Self::Film => "film",
            Self::Other => "other",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum PostKindArg {
    Story,
    Announcement,
}

impl PostKindArg {
    fn as_str(self) -> &'static str {
        match self {
            Self::Story => "story",
            Self::Announcement => "announcement",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum AdvisoryKindArg {
    #[value(name = "Z", alias = "z")]
    Z,
    #[value(name = "C", alias = "c")]
    C,
}

impl AdvisoryKindArg {
    fn as_str(self) -> &'static str {
        match self {
            Self::Z => "Z",
            Self::C => "C",
        }
    }
}

#[derive(Args, Clone)]
struct GlobalOpts {
    /// Repository root directory containing config/ and content/ (falls back to RIDE_ATLAS_ROOT or ".")
    #[arg(long, global = true)]
    root: Option<PathBuf>,
    /// Output format (text for humans, json for agents and CI)
    #[arg(long, global = true, value_enum, default_value_t = OutputFormat::Text)]
    format: OutputFormat,
    /// Shorthand for --format json
    #[arg(long, global = true)]
    json: bool,
    /// Suppress non-error text output
    #[arg(short, long, global = true)]
    quiet: bool,
    /// Disable ANSI colors (also respects NO_COLOR and non-TTY stdout/stderr)
    #[arg(long, global = true)]
    no_color: bool,
}

impl GlobalOpts {
    fn is_json(&self) -> bool {
        self.json || self.format == OutputFormat::Json
    }

    fn resolve_root(&self) -> PathBuf {
        self.root
            .clone()
            .or_else(|| std::env::var_os("RIDE_ATLAS_ROOT").map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("."))
    }

    fn use_color_stdout(&self) -> bool {
        !self.no_color && !no_color_env() && std::io::stdout().is_terminal()
    }

    fn use_color_stderr(&self) -> bool {
        !self.no_color && !no_color_env() && std::io::stderr().is_terminal()
    }
}

fn no_color_env() -> bool {
    std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty())
}

fn paint(text: &str, code: &str, color: bool) -> String {
    if color {
        format!("\x1b[{code}m{text}\x1b[0m")
    } else {
        text.to_string()
    }
}

#[derive(Parser)]
#[command(
    name = "catalog-build",
    version,
    about = "Ride Atlas static site generator",
    long_about = "Validate, enrich, scaffold, and build Ride Atlas static sites from authored content/ and config/.",
    after_help = "\
Examples:
  catalog-build info --json
  catalog-build validate --format json
  catalog-build new route my-loop --title \"My Loop\" --dry-run --json
  catalog-build build --out dist --ui-dir ./.build/ui --environment production

Exit codes:
  0  Success
  1  Runtime, I/O, or build failure
  2  Invalid CLI arguments
  3  Catalog validation, ID, or collision error"
)]
struct Cli {
    #[command(flatten)]
    global: GlobalOpts,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum NewKind {
    /// Create a starter route record and placeholder GeoJSON file
    #[command(after_help = "\
Examples:
  catalog-build new route my-loop --title \"My Hill Country Loop\"
  catalog-build new route my-run --title \"My Run\" --route-type corridor --dry-run --json")]
    Route {
        /// Stable lowercase kebab-case route ID
        id: String,
        /// Human-readable route title
        #[arg(long)]
        title: String,
        /// Route category label
        #[arg(long, default_value = "Twisties & Canyons")]
        category: String,
        /// Route topology type
        #[arg(long, value_enum, default_value_t = RouteTypeArg::Loop)]
        route_type: RouteTypeArg,
        /// Override ISO date (YYYY-MM-DD); defaults to today UTC
        #[arg(long)]
        date: Option<String>,
        /// Validate and preview outputs without writing files
        #[arg(long)]
        dry_run: bool,
    },
    /// Create a starter place/stop record
    #[command(after_help = "\
Examples:
  catalog-build new place my-stop --title \"My Stop\" --lat 30.2672 --lon -97.7431")]
    Place {
        /// Stable lowercase kebab-case place ID
        id: String,
        /// Human-readable place title
        #[arg(long)]
        title: String,
        /// Place category
        #[arg(long, value_enum, default_value_t = PlaceCategoryArg::Viewpoint)]
        category: PlaceCategoryArg,
        /// Latitude in decimal degrees (-90..=90)
        #[arg(long, allow_hyphen_values = true)]
        lat: f64,
        /// Longitude in decimal degrees (-180..=180)
        #[arg(long, allow_hyphen_values = true)]
        lon: f64,
        /// Override ISO date (YYYY-MM-DD); defaults to today UTC
        #[arg(long)]
        date: Option<String>,
        /// Validate and preview outputs without writing files
        #[arg(long)]
        dry_run: bool,
    },
    /// Create a starter blog story or announcement Markdown file
    #[command(after_help = "\
Examples:
  catalog-build new post my-ride --title \"Sunday Ride\" --kind story --draft")]
    Post {
        /// Stable lowercase kebab-case slug (prefixed with date)
        slug: String,
        /// Human-readable post title
        #[arg(long)]
        title: String,
        /// Post kind
        #[arg(long, value_enum, default_value_t = PostKindArg::Story)]
        kind: PostKindArg,
        /// Mark post as draft
        #[arg(long)]
        draft: bool,
        /// Override ISO date (YYYY-MM-DD); defaults to today UTC
        #[arg(long)]
        date: Option<String>,
        /// Validate and preview outputs without writing files
        #[arg(long)]
        dry_run: bool,
    },
    /// Append a starter entry to content/road-advisories.json
    #[command(after_help = "\
Examples:
  catalog-build new advisory fm-123-closure --road \"FM 123\" --kind Z --valid-for-days 30")]
    Advisory {
        /// Stable lowercase kebab-case advisory ID
        id: String,
        /// Road name (e.g. \"RM 337\")
        #[arg(long)]
        road: String,
        /// Advisory type: Z (closure) or C (construction/work)
        #[arg(long, value_enum, default_value_t = AdvisoryKindArg::C)]
        kind: AdvisoryKindArg,
        /// Validity window in days (1..=180)
        #[arg(long, default_value_t = 30)]
        valid_for_days: u32,
        /// Override ISO date (YYYY-MM-DD); defaults to today UTC
        #[arg(long)]
        date: Option<String>,
        /// Validate and preview outputs without writing files
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Subcommand)]
enum Command {
    /// Summarize catalog, posts, advisories, and local cache state
    #[command(after_help = "\
Examples:
  catalog-build info
  catalog-build info --json")]
    Info,
    /// Validate catalog schemas, references, geometry, posts, and road advisories
    #[command(after_help = "\
Examples:
  catalog-build validate
  catalog-build validate --audit-spurs --json")]
    Validate {
        /// Report potential off-route spur artifacts
        #[arg(long)]
        audit_spurs: bool,
    },
    /// Build the static catalog site and compose an optional /map/ UI bundle
    #[command(after_help = "\
Examples:
  catalog-build build --out dist --ui-dir ./.build/ui
  catalog-build build --out dist --environment production --json")]
    Build {
        /// Output directory for the generated static site
        #[arg(long, default_value = "dist")]
        out: PathBuf,
        /// Target build environment
        #[arg(long, value_enum, default_value_t = BuildEnvironment::Development)]
        environment: BuildEnvironment,
        /// Directory containing a prebuilt /map/ UI bundle
        #[arg(long)]
        ui_dir: Option<PathBuf>,
    },
    /// Refresh cached route telemetry in content/route-metrics.json
    #[command(after_help = "\
Examples:
  catalog-build enrich --route triangle
  catalog-build enrich --only elevation --force --json")]
    Enrich {
        /// Specific route ID(s) to recalculate (repeatable); defaults to incremental update
        #[arg(long = "route")]
        routes: Vec<String>,
        /// Force recalculation even when geometry hash matches
        #[arg(long)]
        force: bool,
        /// Limit enrichment to a specific layer (elevation, osm, coverage, all)
        #[arg(long)]
        only: Option<String>,
    },
    /// Scaffold valid starter content files
    New {
        #[command(subcommand)]
        kind: NewKind,
    },
}

#[derive(Serialize)]
struct ErrorPayload<'a> {
    status: &'static str,
    code: &'a str,
    message: String,
}

#[derive(Serialize)]
struct InfoPayload {
    status: &'static str,
    version: &'static str,
    site_title: String,
    production_url: String,
    routes: usize,
    places: usize,
    roads: usize,
    posts: usize,
    draft_posts: usize,
    advisories: usize,
    social_maps_cache: usize,
    social_renders_cache: usize,
    census_zips_cache: usize,
}

fn count_dir_entries(path: &Path) -> usize {
    fs::read_dir(path)
        .map(|entries| entries.filter_map(|e| e.ok()).count())
        .unwrap_or(0)
}

fn emit_error(opts: &GlobalOpts, code: &str, err: &anyhow::Error) {
    if opts.is_json() {
        let payload = ErrorPayload {
            status: "error",
            code,
            message: format!("{err:#}"),
        };
        if let Ok(json) = serde_json::to_string(&payload) {
            println!("{json}");
            return;
        }
    }
    let mark = paint("✗", "31", opts.use_color_stderr());
    eprintln!("{mark} error: {err:#}");
}

fn run_info(opts: &GlobalOpts) -> Result<u8> {
    let root = opts.resolve_root();
    let site_config = crate::builder::load_site_config(&root)?;
    let catalog = catalog_model::load_catalog(&root).map_err(|diags| {
        let first = diags
            .first()
            .map(|d| format!(": {} ({})", d.message, d.file))
            .unwrap_or_default();
        anyhow::anyhow!("Failed to load catalog ({} error(s)){first}", diags.len())
    })?;
    let posts = catalog_model::load_posts(&root)
        .map_err(|diags| anyhow::anyhow!("Failed to load posts ({} error(s))", diags.len()))?;
    let advisories = catalog_model::load_road_advisories(&root)
        .map_err(|diags| anyhow::anyhow!("Failed to load advisories ({} error(s))", diags.len()))?;

    let routes = catalog
        .objects
        .iter()
        .filter(|o| o.key.kind == ObjectKind::Route)
        .count();
    let places = catalog
        .objects
        .iter()
        .filter(|o| o.key.kind == ObjectKind::Place)
        .count();
    let roads = catalog
        .objects
        .iter()
        .filter(|o| o.key.kind == ObjectKind::Road)
        .count();
    let draft_posts = posts.iter().filter(|p| p.draft).count();
    let social_maps_cache = count_dir_entries(&root.join(".cache/social-maps"));
    let social_renders_cache = count_dir_entries(&root.join(".cache/social-renders"));
    let census_zips_cache = count_dir_entries(&root.join(".cache/census-zips"));

    let payload = InfoPayload {
        status: "ok",
        version: env!("CARGO_PKG_VERSION"),
        site_title: site_config.title,
        production_url: site_config.production_url,
        routes,
        places,
        roads,
        posts: posts.len(),
        draft_posts,
        advisories: advisories.advisories.len(),
        social_maps_cache,
        social_renders_cache,
        census_zips_cache,
    };

    if opts.is_json() {
        println!("{}", serde_json::to_string(&payload)?);
    } else if !opts.quiet {
        let color = opts.use_color_stdout();
        println!(
            "{} {} ({})",
            paint("Ride Atlas SSG", "1", color),
            payload.version,
            payload.production_url
        );
        println!(
            "  Catalog:    {} routes, {} places, {} roads",
            payload.routes, payload.places, payload.roads
        );
        println!(
            "  Blog posts: {} total ({} draft)",
            payload.posts, payload.draft_posts
        );
        println!("  Advisories: {} entries", payload.advisories);
        println!(
            "  Caches:     {} social maps, {} rendered previews, {} census zip files",
            payload.social_maps_cache, payload.social_renders_cache, payload.census_zips_cache
        );
    }
    Ok(EXIT_OK)
}

fn run_validate(opts: &GlobalOpts, audit_spurs: bool) -> Result<u8> {
    let root = opts.resolve_root();
    let root = root.as_path();
    let catalog = match catalog_model::load_catalog(root) {
        Ok(c) => c,
        Err(diags) => {
            if opts.is_json() {
                println!("{}", serde_json::to_string(&diags)?);
            } else {
                let mark = paint("✗", "31", opts.use_color_stderr());
                for d in &diags {
                    eprintln!(
                        "{mark} [{:?}] {}: {} ({})",
                        d.severity, d.code, d.message, d.file
                    );
                }
            }
            return Ok(EXIT_VALIDATION_ERROR);
        }
    };

    let mut diagnostics = catalog_model::validate_catalog_with_options(&catalog, audit_spurs);
    match catalog_model::load_posts(root) {
        Ok(posts) => {
            diagnostics.extend(catalog_model::validate_posts(&posts, &catalog, root));
        }
        Err(post_diags) => diagnostics.extend(post_diags),
    }
    match catalog_model::load_road_advisories(root) {
        Ok(advisories_file) => {
            let (_resolved, advisory_diags) =
                catalog_model::validate_road_advisories(&advisories_file, &catalog);
            diagnostics.extend(advisory_diags);
        }
        Err(advisory_diags) => diagnostics.extend(advisory_diags),
    }

    let has_blocking = diagnostics
        .iter()
        .any(|d| d.severity != catalog_model::Severity::Warning);

    if !diagnostics.is_empty() {
        if opts.is_json() {
            println!("{}", serde_json::to_string(&diagnostics)?);
        } else {
            let err_mark = paint("✗", "31", opts.use_color_stderr());
            let warn_mark = paint("!", "33", opts.use_color_stderr());
            for diag in &diagnostics {
                let mark = if diag.severity == catalog_model::Severity::Warning {
                    &warn_mark
                } else {
                    &err_mark
                };
                eprintln!(
                    "{mark} [{:?}] {}: {} ({})",
                    diag.severity, diag.code, diag.message, diag.file
                );
            }
        }
        if has_blocking {
            return Ok(EXIT_VALIDATION_ERROR);
        }
    }

    if opts.is_json() {
        println!(
            "{}",
            serde_json::json!({
                "status": "valid",
                "route_count": catalog.objects.len()
            })
        );
    } else if !opts.quiet {
        let ok = paint("✓", "32", opts.use_color_stdout());
        println!(
            "{ok} Catalog is valid ({} objects checked).",
            catalog.objects.len()
        );
    }
    Ok(EXIT_OK)
}

fn run_build(
    opts: &GlobalOpts,
    out: PathBuf,
    environment: BuildEnvironment,
    ui_dir: Option<PathBuf>,
) -> Result<u8> {
    let build_config = crate::BuildConfig {
        root: opts.resolve_root(),
        out,
        environment: environment.as_str().to_string(),
        ui_dir,
    };
    crate::build_site(&build_config)?;
    if opts.is_json() {
        println!(
            "{}",
            serde_json::json!({
                "status": "success",
                "out": build_config.out.to_string_lossy()
            })
        );
    } else if !opts.quiet {
        let ok = paint("✓", "32", opts.use_color_stdout());
        println!(
            "{ok} Site built successfully to '{}'.",
            build_config.out.display()
        );
    }
    Ok(EXIT_OK)
}

fn run_enrich(
    opts: &GlobalOpts,
    routes: Vec<String>,
    force: bool,
    only: Option<String>,
) -> Result<u8> {
    let report = crate::enrich_routes(&crate::EnrichOptions {
        root: opts.resolve_root(),
        routes,
        force,
        only,
    })?;
    if opts.is_json() {
        println!(
            "{}",
            serde_json::json!({
                "status": "ok",
                "updated": report.updated,
                "skipped": report.skipped,
                "total_routes": report.total_routes
            })
        );
    } else if !opts.quiet {
        let ok = paint("✓", "32", opts.use_color_stdout());
        println!(
            "{ok} Route metrics enriched: {} updated, {} unchanged ({} total routes).",
            report.updated, report.skipped, report.total_routes
        );
    }
    Ok(EXIT_OK)
}

fn run_new(opts: &GlobalOpts, kind: NewKind) -> Result<u8> {
    let root = opts.resolve_root();
    let root = root.as_path();
    let result = match kind {
        NewKind::Route {
            id,
            title,
            category,
            route_type,
            date,
            dry_run,
        } => crate::scaffold_route(
            root,
            &id,
            &title,
            &category,
            route_type.into_model(),
            date.as_deref(),
            dry_run,
        ),
        NewKind::Place {
            id,
            title,
            category,
            lat,
            lon,
            date,
            dry_run,
        } => crate::scaffold_place(
            root,
            &id,
            &title,
            category.as_str(),
            lat,
            lon,
            date.as_deref(),
            dry_run,
        ),
        NewKind::Post {
            slug,
            title,
            kind,
            draft,
            date,
            dry_run,
        } => crate::scaffold_post(
            root,
            &slug,
            &title,
            kind.as_str(),
            draft,
            date.as_deref(),
            dry_run,
        ),
        NewKind::Advisory {
            id,
            road,
            kind,
            valid_for_days,
            date,
            dry_run,
        } => crate::scaffold_advisory(
            root,
            &id,
            &road,
            kind.as_str(),
            valid_for_days,
            date.as_deref(),
            dry_run,
        ),
    };

    let report = match result {
        Ok(r) => r,
        Err(err) => {
            emit_error(opts, "scaffold_error", &err);
            return Ok(EXIT_VALIDATION_ERROR);
        }
    };

    if opts.is_json() {
        println!("{}", serde_json::to_string(&report)?);
    } else if !opts.quiet {
        let color = opts.use_color_stdout();
        let verb = if report.dry_run {
            "Would create"
        } else {
            "Created"
        };
        let ok = paint("✓", "32", color);
        println!("{ok} {verb} {} '{}':", report.kind, report.id);
        for file in &report.created_files {
            println!("  - {file}");
        }
        println!("Next steps:");
        for step in &report.next_steps {
            println!("  * {step}");
        }
    }
    Ok(EXIT_OK)
}

pub fn run() -> ExitCode {
    let cli = Cli::parse();
    let opts = cli.global;
    let res = match cli.command {
        Command::Info => run_info(&opts),
        Command::Validate { audit_spurs } => run_validate(&opts, audit_spurs),
        Command::Build {
            out,
            environment,
            ui_dir,
        } => run_build(&opts, out, environment, ui_dir),
        Command::Enrich {
            routes,
            force,
            only,
        } => run_enrich(&opts, routes, force, only),
        Command::New { kind } => run_new(&opts, kind),
    };
    match res {
        Ok(code) => ExitCode::from(code),
        Err(err) => {
            emit_error(&opts, "runtime_error", &err);
            ExitCode::from(EXIT_RUNTIME_ERROR)
        }
    }
}
