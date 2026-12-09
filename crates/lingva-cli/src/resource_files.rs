//! Portable file declarations and ownership of repository translation keys.
//!
//! Dictionary paths and keys have exactly one owner across locales. All reads and
//! serializations finish before a batch is committed. A sync fills missing
//! translations in their owning files and repeated runs produce no extra writes.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Component, Path, PathBuf},
};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::{
    config::{Config, DEFAULT_TRANSLATION_FILES},
    local::{self, Dictionary, SyncFile, SyncResult},
    translation_format::{self, TranslationFormat},
};

#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum TranslationFiles {
    Legacy(String),
    Declared(Vec<FileDeclaration>),
}

impl Default for TranslationFiles {
    fn default() -> Self {
        Self::Legacy(DEFAULT_TRANSLATION_FILES.into())
    }
}

impl From<&str> for TranslationFiles {
    fn from(path: &str) -> Self {
        Self::Legacy(path.into())
    }
}

impl From<String> for TranslationFiles {
    fn from(path: String) -> Self {
        Self::Legacy(path)
    }
}

impl<'de> Deserialize<'de> for TranslationFiles {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        match Value::deserialize(deserializer)? {
            Value::String(path) => Ok(Self::Legacy(path)),
            Value::Array(values) => values
                .into_iter()
                .enumerate()
                .map(|(index, value)| {
                    let path = value
                        .get("path")
                        .and_then(Value::as_str)
                        .unwrap_or("<missing path>")
                        .to_owned();
                    serde_json::from_value(value).map_err(|error| {
                        D::Error::custom(format!(
                            "translationFiles entry {} ({path}): {error}",
                            index + 1
                        ))
                    })
                })
                .collect::<Result<Vec<_>, _>>()
                .map(Self::Declared),
            _ => Err(D::Error::custom(
                "translationFiles must be a path string or a list of file declarations",
            )),
        }
    }
}

impl TranslationFiles {
    pub fn legacy(&self) -> Option<&str> {
        match self {
            Self::Legacy(path) => Some(path),
            Self::Declared(_) => None,
        }
    }

    pub fn declarations(&self) -> Option<&[FileDeclaration]> {
        match self {
            Self::Legacy(_) => None,
            Self::Declared(files) => Some(files),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FileDeclaration {
    pub path: String,
    #[serde(default)]
    pub format: TranslationFormat,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key_prefix: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}

impl FileDeclaration {
    pub fn path_for(&self, config: &Config, locale: &str) -> PathBuf {
        let template = if locale == config.default_locale {
            self.source_path.as_deref().unwrap_or(&self.path)
        } else {
            &self.path
        };
        config.resolve_locale_path(template, locale)
    }
}

/// Detect aliased destinations, including a symlink in an existing parent of a
/// file that does not exist yet. Actual writes still use the configured path.
fn canonical_target(path: &Path) -> Result<PathBuf> {
    match fs::canonicalize(path) {
        Ok(path) => Ok(path),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let parent = path.parent().context("Translation path has no parent.")?;
            let resolved = canonical_target(parent)?;
            match path.components().next_back() {
                Some(Component::ParentDir) => Ok(resolved.parent().unwrap_or(&resolved).to_owned()),
                Some(Component::Normal(name)) => Ok(resolved.join(name)),
                _ => Ok(resolved),
            }
        }
        Err(error) => Err(error).with_context(|| format!("Cannot resolve {}.", path.display())),
    }
}

fn target_identity(path: &Path) -> Result<PathBuf> {
    let canonical = canonical_target(path)?;
    // Future destinations can alias on a case-insensitive checkout even when
    // canonicalize has no existing file to resolve. Check portable identities.
    Ok(PathBuf::from(canonical.to_string_lossy().to_lowercase()))
}

fn reserved_paths(config: &Config) -> Result<BTreeMap<PathBuf, PathBuf>> {
    let root = config.path.parent().unwrap_or(Path::new("."));
    let metadata = root.join(
        config
            .settings
            .get("metadataFile")
            .and_then(Value::as_str)
            .unwrap_or(crate::project::DEFAULT_METADATA_FILE),
    );
    let [journal, lock] = crate::transaction::reserved_paths(&config.path);
    [
        config.path.clone(),
        metadata,
        root.join(crate::state::STATE_FILE),
        journal,
        lock,
    ]
    .into_iter()
    .map(|path| Ok((target_identity(&path)?, path)))
    .collect()
}

fn reserve(paths: &mut BTreeMap<PathBuf, PathBuf>, path: PathBuf) -> Result<()> {
    let identity = target_identity(&path)?;
    let overlapping = identity
        .ancestors()
        .find_map(|ancestor| paths.get(ancestor))
        .or_else(|| {
            paths
                .range(identity.clone()..)
                .next()
                .filter(|(other, _)| other.starts_with(&identity))
                .map(|(_, original)| original)
        });
    if let Some(other) = overlapping {
        bail!(
            "Overlapping translation file paths: {} and {}.",
            path.display(),
            other.display()
        );
    }
    paths.insert(identity, path);
    Ok(())
}

pub fn validate_artifact_paths(config: &Config, outputs: &[(PathBuf, Vec<u8>)]) -> Result<()> {
    let Some(files) = config.translation_files.declarations() else {
        return Ok(());
    };
    let mut paths = reserved_paths(config)?;
    for file in files {
        for locale in &config.locales {
            reserve(&mut paths, file.path_for(config, locale))?;
        }
    }
    for (path, _) in outputs {
        reserve(&mut paths, path.clone()).with_context(|| {
            format!(
                "Publish output would overlap an owned file: {}.",
                path.display()
            )
        })?;
    }
    Ok(())
}

pub fn validate_declarations(config: &Config, files: &[FileDeclaration]) -> Result<()> {
    if files.is_empty() {
        bail!("translationFiles must contain at least one file declaration.");
    }
    if config.settings.contains_key("resources") {
        bail!("Choose file declarations or inline resources as the translation owner.");
    }
    let mut paths = reserved_paths(config)?;
    let mut documents = BTreeSet::new();
    let mut prefixes = BTreeSet::new();
    for file in files {
        if file.path.trim().is_empty()
            || file
                .source_path
                .as_ref()
                .is_some_and(|path| path.trim().is_empty())
        {
            bail!("translationFiles paths must be non-empty.");
        }
        if file.format == TranslationFormat::Markdown {
            let key = file
                .key
                .as_deref()
                .context("Markdown files require a document key.")?;
            local::validate_key(key)
                .with_context(|| format!("Invalid document key {key:?} for {}.", file.path))?;
            if file.key_prefix.is_some() {
                bail!("Markdown document {key:?} uses key and cannot have a keyPrefix.");
            }
            if !documents.insert(key) {
                bail!("Duplicate Markdown document key {key:?}.");
            }
        } else {
            if file.key.is_some() {
                bail!("Dictionary {} cannot declare a document key.", file.path);
            }
            if let Some(prefix) = file.key_prefix.as_deref() {
                local::validate_key(prefix)
                    .with_context(|| format!("Invalid keyPrefix {prefix:?} for {}.", file.path))?;
                if !prefixes.insert(prefix) {
                    bail!(
                        "Duplicate dictionary keyPrefix {prefix:?} for {}.",
                        file.path
                    );
                }
            }
        }
        for locale in &config.locales {
            let path = file.path_for(config, locale);
            if path.is_dir() {
                bail!(
                    "Translation file path must refer to a file: {}.",
                    path.display()
                );
            }
            reserve(&mut paths, path)?;
        }
    }
    Ok(())
}

/// A project-wide snapshot keeps physical file ownership consistent with logical
/// keys. Normalized dictionaries use literal dotted keys; file writes retain the
/// nested or dotted layout of existing entries.
pub struct Catalog<'a> {
    files: Vec<&'a FileDeclaration>,
    locales: BTreeMap<String, Vec<LoadedFile>>,
    owners: BTreeMap<String, usize>,
    documents: BTreeSet<&'a str>,
}

struct LoadedFile {
    path: PathBuf,
    bytes: Option<Vec<u8>>,
    dictionary: Dictionary,
    values: BTreeMap<String, Value>,
}

impl<'a> Catalog<'a> {
    pub fn load(config: &'a Config, declarations: &'a [FileDeclaration]) -> Result<Self> {
        let files = declarations
            .iter()
            .filter(|file| file.key.is_none())
            .collect::<Vec<_>>();
        let documents = declarations
            .iter()
            .filter_map(|file| file.key.as_deref())
            .collect::<BTreeSet<_>>();
        let mut owners = BTreeMap::new();
        let mut locales = BTreeMap::new();
        let mut owner_paths = BTreeMap::<String, PathBuf>::new();
        for locale in &config.locales {
            let loaded = files
                .iter()
                .enumerate()
                .map(|(index, file)| {
                    let path = file.path_for(config, locale);
                    let bytes = crate::transaction::snapshot(&path)?;
                    let dictionary = bytes
                        .as_deref()
                        .map(|bytes| translation_format::decode_dictionary(file.format, bytes))
                        .transpose()
                        .with_context(|| {
                            format!(
                                "Invalid {:?} translation file {}.",
                                file.format,
                                path.display()
                            )
                        })?
                        .unwrap_or_default();
                    let values = local::flatten(&dictionary).with_context(|| {
                        format!("Invalid translation dictionary {}.", path.display())
                    })?;
                    for key in values.keys() {
                        let key = qualified_key(file.key_prefix.as_deref(), key);
                        local::validate_key(&key).with_context(|| {
                            format!("Invalid key {key:?} in {}.", path.display())
                        })?;
                        if documents.contains(key.as_str()) {
                            bail!(
                                "Dictionary {} and a Markdown document both own key {key:?}.",
                                path.display()
                            );
                        }
                        if let Some(previous) = owners.insert(key.clone(), index) {
                            if previous != index {
                                bail!(
                                    "Duplicate ownership of translation key {key:?}: {} and {}.",
                                    owner_paths[&key].display(),
                                    path.display()
                                );
                            }
                        }
                        owner_paths.entry(key).or_insert_with(|| path.clone());
                    }
                    Ok(LoadedFile {
                        path,
                        bytes,
                        dictionary,
                        values,
                    })
                })
                .collect::<Result<Vec<_>>>()?;
            locales.insert(locale.clone(), loaded);
        }
        validate_leaf_paths(&owner_paths)?;
        Ok(Self {
            files,
            locales,
            owners,
            documents,
        })
    }

    pub fn resources(&self) -> BTreeMap<String, Dictionary> {
        self.locales
            .iter()
            .map(|(locale, files)| {
                let dictionary = files
                    .iter()
                    .zip(&self.files)
                    .flat_map(|(loaded, file)| {
                        loaded.values.iter().map(|(key, value)| {
                            (
                                qualified_key(file.key_prefix.as_deref(), key),
                                value.clone(),
                            )
                        })
                    })
                    .collect();
                (locale.clone(), dictionary)
            })
            .collect()
    }

    fn owner(&self, key: &str) -> Result<usize> {
        if self.documents.contains(key) {
            bail!(
                "Translation key {key:?} belongs to a Markdown document. Use lingva document apply."
            );
        }
        if let Some(index) = self.owners.get(key) {
            return Ok(*index);
        }
        let prefixed = self
            .files
            .iter()
            .enumerate()
            .filter_map(|(index, file)| {
                let prefix = file.key_prefix.as_deref()?;
                key.strip_prefix(prefix)?
                    .starts_with('.')
                    .then_some((prefix.len(), index))
            })
            .max();
        if let Some((_, index)) = prefixed {
            return Ok(index);
        }
        let candidates = self
            .files
            .iter()
            .enumerate()
            .filter(|(_, file)| file.key_prefix.is_none())
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        match candidates.as_slice() {
            [index] => Ok(*index),
            [] => bail!(
                "No dictionary owns new translation key {key:?}. Declare a matching keyPrefix or an unprefixed dictionary."
            ),
            _ => bail!(
                "Ambiguous owner for new translation key {key:?}. Add a matching keyPrefix or place the key in one configured dictionary."
            ),
        }
    }

    pub fn destination(&self, locale: &str, key: &str) -> Result<&Path> {
        let index = self.owner(key)?;
        Ok(&self
            .locales
            .get(locale)
            .with_context(|| format!("Unknown locale {locale:?}."))?[index]
            .path)
    }

    pub fn expectations(&self) -> Vec<(PathBuf, Option<Vec<u8>>)> {
        self.locales
            .values()
            .flatten()
            .map(|file| (file.path.clone(), file.bytes.clone()))
            .collect()
    }

    pub fn edit_updates(
        &self,
        default_locale: &str,
        locale: &str,
        updated: Dictionary,
        sync: bool,
    ) -> BTreeMap<String, Dictionary> {
        if !sync {
            return BTreeMap::from([(locale.into(), updated)]);
        }
        let mut resources = self.resources();
        resources.insert(locale.into(), updated);
        let source = resources[default_locale].clone();
        for (locale, current) in &mut resources {
            if locale != default_locale {
                *current = local::merge_missing(&source, current);
            }
        }
        resources
    }

    /// Partition a complete normalized dictionary back to its physical files.
    /// Serialize every change first so an unsupported value cannot partially
    /// update another locale or dispatch a remote approval.
    pub fn plan(&self, updates: &BTreeMap<String, Dictionary>) -> Result<Vec<(PathBuf, Vec<u8>)>> {
        let mut key_paths = BTreeMap::new();
        for (locale, loaded) in &self.locales {
            if !updates.contains_key(locale) {
                for (file, declaration) in loaded.iter().zip(&self.files) {
                    for key in file.values.keys() {
                        key_paths.insert(
                            qualified_key(declaration.key_prefix.as_deref(), key),
                            file.path.as_path(),
                        );
                    }
                }
            }
        }
        let mut writes = Vec::new();
        for (locale, dictionary) in updates {
            let loaded = self
                .locales
                .get(locale)
                .with_context(|| format!("Unknown locale {locale:?}."))?;
            let values = local::flatten(dictionary)?;
            let mut partitions = vec![BTreeMap::new(); self.files.len()];
            for (key, value) in values {
                let index = self.owner(&key)?;
                let local_key = match self.files[index].key_prefix.as_deref() {
                    Some(prefix) => key
                        .strip_prefix(prefix)
                        .and_then(|suffix| suffix.strip_prefix('.'))
                        .context("Translation key no longer belongs to its configured prefix.")?,
                    None => &key,
                };
                partitions[index].insert(local_key.to_owned(), value);
                key_paths.insert(key, loaded[index].path.as_path());
            }
            for (index, (file, mut desired)) in loaded.iter().zip(partitions).enumerate() {
                if file.values == desired {
                    continue;
                }
                let mut next = retain_shape(&file.dictionary, "", &mut desired);
                for (key, value) in desired {
                    local::set_dotted(&mut next, &key, value)?;
                }
                let bytes = translation_format::dictionary_bytes(self.files[index].format, &next)
                    .with_context(|| {
                    format!(
                        "Cannot write translation dictionary {}.",
                        file.path.display()
                    )
                })?;
                writes.push((file.path.clone(), bytes));
            }
        }
        validate_leaf_paths(&key_paths)?;
        Ok(writes)
    }
}

fn validate_leaf_paths(paths: &BTreeMap<String, impl AsRef<Path>>) -> Result<()> {
    for (key, path) in paths {
        let prefix = format!("{key}.");
        if let Some((other, other_path)) = paths.range(prefix.clone()..).next() {
            if other.starts_with(&prefix) {
                bail!(
                    "Conflicting translation keys {key:?} and {other:?} in {} and {}.",
                    path.as_ref().display(),
                    other_path.as_ref().display(),
                );
            }
        }
    }
    Ok(())
}

fn qualified_key(prefix: Option<&str>, key: &str) -> String {
    match prefix {
        Some(prefix) => format!("{prefix}.{key}"),
        None => key.to_owned(),
    }
}

fn retain_shape(
    dictionary: &Dictionary,
    prefix: &str,
    desired: &mut BTreeMap<String, Value>,
) -> Dictionary {
    let mut next = Dictionary::new();
    for (name, value) in dictionary {
        let key = qualified_key((!prefix.is_empty()).then_some(prefix), name);
        if let Some(nested) = value.as_object() {
            let retained = retain_shape(nested, &key, desired);
            if !retained.is_empty() || nested.is_empty() {
                next.insert(name.clone(), Value::Object(retained));
            }
        } else if let Some(value) = desired.remove(&key) {
            next.insert(name.clone(), value);
        }
    }
    next
}

pub fn sync(config: &Config, declarations: &[FileDeclaration], write: bool) -> Result<SyncResult> {
    let catalog = Catalog::load(config, declarations)?;
    let mut files = Vec::new();
    let mut updates = BTreeMap::new();
    let source = &catalog.locales[&config.default_locale];
    for locale in &config.locales {
        let is_default = locale == &config.default_locale;
        let mut next = Dictionary::new();
        for ((file, default), declaration) in catalog.locales[locale]
            .iter()
            .zip(source)
            .zip(&catalog.files)
        {
            let source = default
                .values
                .iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect();
            let current = file
                .values
                .iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect();
            let drift = local::analyze_drift(&source, &current);
            for (key, value) in local::merge_missing(&source, &current) {
                next.insert(
                    qualified_key(declaration.key_prefix.as_deref(), &key),
                    value,
                );
            }
            files.push(SyncFile {
                locale: locale.clone(),
                file_path: file.path.display().to_string(),
                drift,
                written: false,
            });
        }
        if !is_default {
            updates.insert(locale.clone(), next);
        }
    }
    let writes = catalog.plan(&updates)?;
    let documents = crate::documents::check(config)?;
    if write {
        for file in &mut files {
            file.written = writes
                .iter()
                .any(|(path, _)| path.to_string_lossy() == file.file_path);
        }
        crate::transaction::write_checked(&config.path, writes, &catalog.expectations(), &[])?;
    }
    Ok(SyncResult {
        config_file: config.path.display().to_string(),
        default_locale: config.default_locale.clone(),
        locales: config.locales.clone(),
        has_drift: files.iter().any(|file| file.drift.has_drift())
            || documents.iter().any(|file| !file.available),
        files,
        documents,
    })
}
