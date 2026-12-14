//! Owns the local, read-only Lingva MCP server and its checkout report.
//!
//! Every call reads fresh project inputs inside the configured workspace. The
//! report uses the engine's validation and bundle fallback rules and never
//! persists state, runs config code, merges remote data, or recovers a journal.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io,
    path::{Component, Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use clap::Args;
use rmcp::{
    ServerHandler, ServiceExt,
    handler::server::wrapper::Parameters,
    model::{CallToolResult, ContentBlock, Implementation, ServerCapabilities, ServerConfig},
    schemars::{self, JsonSchema},
    tool, tool_handler, tool_router,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    config::{Config, DEFAULT_CONFIG_FILE},
    customer::policy,
    extraction::{self, DEFAULT_EXTENSIONS},
    local,
    project::Project,
    transaction,
};

const MAX_REPORT_ITEMS: usize = 100;
const MAX_LOCATIONS_PER_KEY: usize = 10;
const MAX_SOURCE_FILES: usize = 32;

#[derive(Debug, Args)]
pub struct McpArgs {
    /// Workspace directory selected by the person configuring the MCP client.
    #[arg(long)]
    workspace: PathBuf,
    /// Portable YAML or JSON config, relative to the workspace.
    #[arg(long, default_value = DEFAULT_CONFIG_FILE)]
    config: PathBuf,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CheckArgs {
    /// Configured target locale to inspect.
    locale: String,
    /// Optional translation keys to include in the report.
    #[serde(default)]
    keys: BTreeSet<String>,
    /// Up to 32 workspace-relative JS/TS files. The scanner reads literal translation calls.
    #[serde(default)]
    source_files: BTreeSet<PathBuf>,
}

#[derive(Clone)]
struct Workspace {
    root: PathBuf,
    config: PathBuf,
}

#[derive(Serialize)]
struct Location {
    file: String,
    line: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    Resolved,
    Fallback,
    Missing,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    key: String,
    status: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_locale: Option<String>,
    locations: Vec<Location>,
}

pub fn serve(args: McpArgs) -> Result<()> {
    let root = args
        .workspace
        .canonicalize()
        .context("Cannot open the MCP workspace.")?;
    ensure!(root.is_dir(), "The MCP workspace must be a directory.");
    let workspace = Workspace {
        config: root.join(args.config),
        root,
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build()?;
    runtime.block_on(async {
        let server = workspace.serve(rmcp::transport::stdio_pipes()).await?;
        server.waiting().await?;
        Ok(())
    })
}

#[tool_handler]
impl ServerHandler for Workspace {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("lingva", env!("CARGO_PKG_VERSION")))
            .with_instructions(
                "Check local translation keys and fallback locales before a pull request.",
            )
    }
}

#[tool_router]
impl Workspace {
    #[tool(
        description = "Check a Lingva checkout for missing translations and fallback in a target locale. Pass changed JS/TS files and/or keys to focus on a pull request.",
        annotations(read_only_hint = true, open_world_hint = false)
    )]
    async fn check_localization(&self, Parameters(args): Parameters<CheckArgs>) -> CallToolResult {
        let workspace = self.clone();
        match tokio::task::spawn_blocking(move || workspace.inspect(args)).await {
            Ok(Ok(report)) => CallToolResult::structured(report),
            Ok(Err(error)) => CallToolResult::error(vec![ContentBlock::text(error.to_string())]),
            Err(_) => CallToolResult::error(vec![ContentBlock::text(
                "The localization check could not finish.",
            )]),
        }
    }

    fn inspect(&self, args: CheckArgs) -> Result<Value> {
        ensure!(
            matches!(
                self.config
                    .extension()
                    .and_then(|extension| extension.to_str()),
                Some("yaml" | "yml" | "json")
            ),
            "Lingva MCP requires a portable YAML or JSON config."
        );
        ensure!(
            self.regular_input(&self.config)?,
            "The portable config does not exist in the workspace."
        );
        ensure!(
            args.source_files.len() <= MAX_SOURCE_FILES,
            "Check at most {MAX_SOURCE_FILES} source files per request."
        );
        ensure!(
            args.keys.len() <= MAX_REPORT_ITEMS,
            "Check at most {MAX_REPORT_ITEMS} explicit keys per request."
        );
        for key in &args.keys {
            local::validate_key(key)?;
        }

        let [journal, lock] = transaction::reserved_paths(&self.config);
        let guard = if self.regular_input(&lock)? {
            let file = File::open(&lock)?;
            fs2::FileExt::try_lock_shared(&file)
                .context("A translation transaction is active. Retry after it finishes.")?;
            Some(file)
        } else {
            None
        };
        ensure!(
            !self.regular_input(&journal)?,
            "An unfinished translation transaction is present. Run normal Lingva CLI recovery before retrying."
        );

        let config =
            Config::load_for_inspection(&self.config, |config| self.check_project_inputs(config))?;
        ensure!(
            config.locales.contains(&args.locale),
            "Unknown locale {:?}. Configured locales: {}.",
            args.locale,
            config.locales.join(", ")
        );
        let project = Project::from_config(config)?;
        let bundle = local::build_bundle(&project.config, &args.locale, &project.resources)?;
        let extract_policy = policy(&project.config, "extract", None)?;
        let callees = extraction::configured_callees(&extract_policy);
        let mut keys = args.keys;
        let mut locations = BTreeMap::<String, Vec<Location>>::new();
        let mut dynamic = Vec::new();
        let mut truncated = false;
        for file in &args.source_files {
            let (display, scan) = self.scan_source(file, &callees)?;
            for (key, line) in scan.keys {
                let matches = locations.entry(key.clone()).or_default();
                if matches.len() < MAX_LOCATIONS_PER_KEY {
                    matches.push(Location {
                        file: display.clone(),
                        line,
                    });
                } else {
                    truncated = true;
                }
                keys.insert(key);
            }
            for line in scan.dynamic {
                if dynamic.len() < MAX_REPORT_ITEMS {
                    dynamic.push(Location {
                        file: display.clone(),
                        line,
                    });
                } else {
                    truncated = true;
                }
            }
        }
        if keys.is_empty() && args.source_files.is_empty() {
            keys.extend(project.keys()?);
        }

        let mut issues = project.issues().into_iter().filter(|issue| {
            issue["key"].as_str().is_some_and(|key| keys.contains(key))
                && issue["locale"]
                    .as_str()
                    .is_none_or(|locale| locale == args.locale)
        });
        let findings = issues.by_ref().take(MAX_REPORT_ITEMS).map(|issue| {
            json!({"code": issue["code"], "severity": issue["severity"], "key": issue["key"], "locale": issue["locale"]})
        }).collect::<Vec<_>>();
        let entries = keys
            .iter()
            .take(MAX_REPORT_ITEMS)
            .map(|key| {
                let source_locale = bundle["sources"][key].as_str().map(str::to_owned);
                let status = match source_locale.as_deref() {
                    None => Status::Missing,
                    Some(source) if source == args.locale => Status::Resolved,
                    Some(_) => Status::Fallback,
                };
                Entry {
                    key: key.clone(),
                    status,
                    source_locale,
                    locations: locations.remove(key).unwrap_or_default(),
                }
            })
            .collect::<Vec<_>>();

        if guard.is_none() {
            // The writer's lock file persists. If it appeared during the first
            // inspection, discard the report instead of mixing file revisions.
            ensure!(
                !self.regular_input(&lock)?,
                "A translation transaction started during the check. Retry now."
            );
        }
        Ok(json!({
            "projectId": project.config.project_id,
            "locale": args.locale,
            "defaultLocale": project.config.default_locale,
            "fallbackLocale": project.config.fallback_locale,
            "keyCount": keys.len(),
            "entries": entries,
            "issues": findings,
            "dynamicCalls": dynamic,
            "truncated": truncated || keys.len() > MAX_REPORT_ITEMS || issues.next().is_some()
        }))
    }

    fn check_project_inputs(&self, config: &Config) -> Result<()> {
        self.regular_input(&config.metadata_path())?;
        for locale in &config.locales {
            if let Some(files) = config.translation_files.declarations() {
                for file in files {
                    self.regular_input(&file.path_for(config, locale))?;
                }
            } else if !config.settings.contains_key("resources") {
                self.regular_input(&config.translation_path(locale))?;
            }
        }
        Ok(())
    }

    fn scan_source(&self, file: &Path, callees: &[String]) -> Result<(String, extraction::Scan)> {
        ensure!(
            !file.is_absolute(),
            "Source files must be relative paths inside the workspace."
        );
        let path = self.root.join(file);
        ensure!(
            self.regular_input(&path)?,
            "Source file {:?} does not exist in the workspace.",
            file
        );
        let extension = file
            .extension()
            .and_then(|extension| extension.to_str())
            .filter(|extension| DEFAULT_EXTENSIONS.contains(extension))
            .context("Choose a JS/TS source file.")?;
        let display = path
            .canonicalize()?
            .strip_prefix(&self.root)?
            .to_string_lossy()
            .replace('\\', "/");
        let source =
            fs::read_to_string(&path).with_context(|| format!("Cannot read {display}."))?;
        let scan = extraction::scan(&source, extension, callees)
            .map_err(|error| anyhow::anyhow!("Cannot extract {display}: {error}"))?;
        Ok((display, scan))
    }

    /// Verify every ancestor before opening an input. Missing locale files
    /// remain valid inputs so the normal bundle fallback behavior can apply.
    fn regular_input(&self, path: &Path) -> Result<bool> {
        let relative = path
            .strip_prefix(&self.root)
            .context("MCP inputs must be inside the workspace.")?;
        let mut cursor = self.root.clone();
        for component in relative.components() {
            match component {
                Component::Normal(part) => {
                    cursor.push(part);
                    if let Some(metadata) = input_metadata(&cursor)? {
                        ensure!(!metadata.is_symlink(), "MCP inputs must not use symlinks.");
                    }
                }
                Component::CurDir => {}
                Component::ParentDir if cursor != self.root => {
                    cursor.pop();
                }
                _ => bail!("MCP inputs must be inside the workspace."),
            }
        }
        if let Some(metadata) = input_metadata(path)? {
            ensure!(metadata.is_file(), "MCP inputs must be regular files.");
            ensure!(
                path.canonicalize()?.starts_with(&self.root),
                "MCP inputs must be inside the workspace."
            );
            Ok(true)
        } else {
            Ok(false)
        }
    }
}

fn input_metadata(path: &Path) -> Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).context("Cannot inspect a workspace input."),
    }
}
