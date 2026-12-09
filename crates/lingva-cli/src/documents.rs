//! Keyed Markdown files, locale fallback, and the CLI document workflow.
//!
//! A project owns source and translated paths explicitly. Lookup falls back by
//! whole file. Translation edits are checked against the source and applied to
//! the requested locale as one recoverable write, preserving unedited content.

use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail};
use clap::{Args, Subcommand};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    OutputFormat,
    config::{Config, DEFAULT_CONFIG_FILE},
    markdown::{self, Segment},
    resource_files::FileDeclaration,
};

pub const MISSING_LOCALE_DOCUMENT: &str = "missing_locale_document";

#[derive(Debug, Args)]
struct DocumentKey {
    key: String,
    #[arg(long, default_value = DEFAULT_CONFIG_FILE)]
    config: PathBuf,
}

#[derive(Debug, Args)]
pub struct GetArgs {
    #[command(flatten)]
    document: DocumentKey,
    #[arg(long)]
    locale: String,
    #[arg(long, value_enum, default_value_t = OutputFormat::Text)]
    format: OutputFormat,
    #[arg(long)]
    output: Option<PathBuf>,
}

#[derive(Debug, Args)]
pub struct ExtractArgs {
    #[command(flatten)]
    document: DocumentKey,
    #[arg(long)]
    output: Option<PathBuf>,
}

#[derive(Debug, Args)]
pub struct ApplyArgs {
    #[command(flatten)]
    document: DocumentKey,
    #[arg(long)]
    locale: String,
    #[arg(long)]
    input: PathBuf,
    #[arg(long)]
    dry_run: bool,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Resolve a complete Markdown file, using locale fallback if needed.
    Get(GetArgs),
    /// Export the translatable segments and source hashes for a Markdown file.
    Extract(ExtractArgs),
    /// Apply translated segments to a configured Markdown file.
    Apply(ApplyArgs),
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentCheck {
    pub key: String,
    pub locale: String,
    pub path: PathBuf,
    pub available: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ResolvedDocument<'a> {
    key: &'a str,
    locale: &'a str,
    source_locale: &'a str,
    fallback: bool,
    path: PathBuf,
    content: String,
}

#[derive(Deserialize)]
struct Edits {
    key: String,
    segments: Vec<Segment>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentArtifact {
    key: String,
    locale: String,
    source_locale: String,
    fallback: bool,
    file_name: String,
    sha256: String,
    source_revision: String,
}

pub struct DocumentArtifacts {
    pub descriptors: Vec<DocumentArtifact>,
    pub files: Vec<(PathBuf, Vec<u8>)>,
}

fn declarations(config: &Config) -> impl Iterator<Item = &FileDeclaration> {
    config
        .translation_files
        .declarations()
        .unwrap_or_default()
        .iter()
        .filter(|file| file.key.is_some())
}

fn declaration<'a>(config: &'a Config, key: &str) -> Result<&'a FileDeclaration> {
    declarations(config)
        .find(|file| file.key.as_deref() == Some(key))
        .with_context(|| format!("No Markdown document is configured for key {key:?}."))
}

fn read(path: &Path) -> Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(content) => Ok(Some(content)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => {
            Err(error).with_context(|| format!("Cannot read Markdown document {}.", path.display()))
        }
    }
}

fn read_source(config: &Config, file: &FileDeclaration) -> Result<(PathBuf, String)> {
    let path = file.path_for(config, &config.default_locale);
    let content = read(&path)?
        .with_context(|| format!("Missing source Markdown document {}.", path.display()))?;
    Ok((path, content))
}

fn resolve<'a>(
    config: &'a Config,
    file: &'a FileDeclaration,
    locale: &'a str,
) -> Result<ResolvedDocument<'a>> {
    let key = file.key.as_deref().expect("document declaration");
    // The source is required even if a translated file exists. Missing target
    // files fall back. IO and structure failures remain visible to the caller.
    let (source_path, source) = read_source(config, file)?;
    let candidates = [locale, &config.fallback_locale];
    for (index, candidate) in candidates.into_iter().enumerate() {
        if candidate == config.default_locale {
            break;
        }
        if index == 1 && candidate == locale {
            continue;
        }
        let path = file.path_for(config, candidate);
        if let Some(content) = read(&path)? {
            return Ok(ResolvedDocument {
                key,
                locale,
                source_locale: candidate,
                fallback: candidate != locale,
                path,
                content,
            });
        }
    }
    Ok(ResolvedDocument {
        key,
        locale,
        source_locale: &config.default_locale,
        fallback: config.default_locale != locale,
        path: source_path,
        content: source,
    })
}

pub fn check(config: &Config) -> Result<Vec<DocumentCheck>> {
    let mut checks = Vec::new();
    for file in declarations(config) {
        let key = file.key.as_deref().expect("document declaration");
        let (source_path, source) = read_source(config, file)?;
        markdown::extract(&source)
            .with_context(|| format!("Invalid Markdown file {}.", source_path.display()))?;
        for locale in &config.locales {
            let path = file.path_for(config, locale);
            let available = if locale == &config.default_locale {
                true
            } else if let Some(content) = read(&path)? {
                markdown::extract(&content)
                    .with_context(|| format!("Invalid Markdown file {}.", path.display()))?;
                true
            } else {
                false
            };
            checks.push(DocumentCheck {
                key: key.into(),
                locale: locale.clone(),
                path,
                available,
            });
        }
    }
    Ok(checks)
}

fn checksum(content: &str) -> String {
    format!("{:x}", Sha256::digest(content.as_bytes()))
}

pub fn artifacts(config: &Config, locales: &[String]) -> Result<DocumentArtifacts> {
    let mut descriptors = Vec::new();
    let mut files = Vec::new();
    for file in declarations(config) {
        let (path, source) = read_source(config, file)?;
        markdown::extract(&source)
            .with_context(|| format!("Invalid Markdown file {}.", path.display()))?;
        let source_revision = checksum(&source);
        for locale in locales {
            let document = resolve(config, file, locale)?;
            markdown::extract(&document.content)
                .with_context(|| format!("Invalid Markdown file {}.", document.path.display()))?;
            let file_name = format!("documents/{}/{}.md", document.locale, document.key);
            descriptors.push(DocumentArtifact {
                key: document.key.into(),
                locale: locale.clone(),
                source_locale: document.source_locale.into(),
                fallback: document.fallback,
                file_name: file_name.clone(),
                sha256: checksum(&document.content),
                source_revision: source_revision.clone(),
            });
            files.push((PathBuf::from(file_name), document.content.into_bytes()));
        }
    }
    Ok(DocumentArtifacts { descriptors, files })
}

fn output(path: Option<&Path>, bytes: &[u8]) -> Result<()> {
    if let Some(path) = path {
        crate::atomic_file::write(path, bytes, false)?;
    } else {
        io::stdout().lock().write_all(bytes)?;
    }
    Ok(())
}

pub fn run(command: Command) -> Result<u8> {
    match command {
        Command::Get(args) => {
            let config = Config::load(&args.document.config)?;
            crate::validate_locales(&config, std::slice::from_ref(&args.locale))?;
            let file = declaration(&config, &args.document.key)?;
            config.catalog()?;
            let document = resolve(&config, file, &args.locale)?;
            markdown::extract(&document.content)
                .with_context(|| format!("Invalid Markdown file {}.", document.path.display()))?;
            match args.format {
                OutputFormat::Text => output(args.output.as_deref(), document.content.as_bytes())?,
                OutputFormat::Json => output(args.output.as_deref(), &json_bytes(&document)?)?,
            }
        }
        Command::Extract(args) => {
            let config = Config::load(&args.document.config)?;
            let file = declaration(&config, &args.document.key)?;
            config.catalog()?;
            let (path, source) = read_source(&config, file)?;
            let segments = markdown::extract(&source)
                .with_context(|| format!("Cannot extract Markdown file {}.", path.display()))?;
            let report = serde_json::json!({
                "key": args.document.key,
                "sourceLocale": config.default_locale,
                "sourceRevision": checksum(&source),
                "segments": segments,
            });
            output(args.output.as_deref(), &json_bytes(&report)?)?;
        }
        Command::Apply(args) => apply(args)?,
    }
    Ok(0)
}

fn json_bytes(value: &impl Serialize) -> Result<Vec<u8>> {
    let mut bytes = serde_json::to_vec_pretty(value)?;
    bytes.push(b'\n');
    Ok(bytes)
}

fn apply(args: ApplyArgs) -> Result<()> {
    let config = Config::load(&args.document.config)?;
    crate::validate_locales(&config, std::slice::from_ref(&args.locale))?;
    if args.locale == config.default_locale {
        bail!("Edit the source Markdown file directly for the default locale.");
    }
    let file = declaration(&config, &args.document.key)?;
    let catalog = config
        .catalog()?
        .expect("Markdown requires file declarations");
    let input = fs::read(&args.input)
        .with_context(|| format!("Cannot read document edits {}.", args.input.display()))?;
    let edits: Edits = serde_json::from_slice(&input)
        .with_context(|| format!("Invalid document edits {}.", args.input.display()))?;
    if edits.key != args.document.key {
        bail!(
            "Document edits for {:?} cannot be applied to {:?}.",
            edits.key,
            args.document.key
        );
    }
    let (source_path, source) = read_source(&config, file)?;
    let path = file.path_for(&config, &args.locale);
    let localized = read(&path)?;
    let next = markdown::apply(&source, localized.as_deref(), &edits.segments)
        .with_context(|| format!("Cannot apply document edits to {}.", path.display()))?;
    let changed = localized.as_deref() != Some(&next);
    if changed && !args.dry_run {
        let mut expected = catalog.expectations();
        expected.extend([
            (source_path, Some(source.into_bytes())),
            (path.clone(), localized.map(String::into_bytes)),
        ]);
        crate::transaction::write_checked(
            &config.path,
            vec![(path.clone(), next.into_bytes())],
            &expected,
            &[],
        )?;
    }
    let report = serde_json::json!({
        "key": args.document.key, "locale": args.locale, "path": path, "changed": changed, "dryRun": args.dry_run,
    });
    output(None, &json_bytes(&report)?)
}
