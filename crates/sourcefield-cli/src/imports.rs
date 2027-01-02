//! Resolve canonical organization manifests with immutable, replayable provenance.

use std::{collections::BTreeSet, path::Path, time::Duration};

use crate::modes::ExecutionMode;
use anyhow::{Context, Result, bail, ensure};
use reqwest::{
    Client, Url,
    header::{ACCEPT, AUTHORIZATION, USER_AGENT},
};
use serde::{Deserialize, Serialize};
use sourcefield_core::{
    AuthoredFiles, AuthoredProfile, Config, ConfigError, EffectiveValue, IconDirectory,
    LayoutAssignments, OrganizationImport, OrganizationManifest, OrganizationSource,
    compose_organizations, parse_organization_files,
};

mod icons;

use icons::{CapturedIcons, CapturingIcons, RemoteOrganization, SavedIcons};

// A canonical catalog with per-package geometry expands when TOML emits nested tables.
// Keep the original aggregate budget so many small imports cannot multiply peak memory.
const MANIFEST_LIMIT: usize = 1024 * 1024;
const TOTAL_MANIFEST_LIMIT: usize = 8 * 1024 * 1024;
const IMPORT_LIMIT: usize = 32;
/// A commit identity in text form, with room for a line break.
const COMMIT_LIMIT: usize = 64;
const CAPTURE_SCHEMA: u32 = 1;
const MESSAGE: &str = "invalid canonical organization manifest";
const GITHUB_API: &str = "https://api.github.com/";

/// Persisted canonical inputs sufficient to replay imports without network access.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportCapture {
    /// Version of this capture envelope, independent from generator SemVer.
    pub schema_version: u32,
    /// Ordered organization inputs, including their authored source declarations.
    pub imports: Vec<CapturedImport>,
}

/// One exact manifest and the identity of the source from which it was obtained.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapturedImport {
    /// Consumer-selected stable organization namespace.
    pub id: String,
    /// Source declaration used to resolve this input.
    pub source: OrganizationSource,
    /// Resolved remote or clean first-party commit; absent for local development input.
    pub commit: Option<String>,
    /// Verified repository identity, absent for uncommitted local development input.
    pub repository: Option<String>,
    /// Lowercase SHA-256 of the exact UTF-8 manifest bytes.
    pub digest: String,
    /// Captured canonical facts; credentials and HTTP diagnostics are never stored.
    pub manifest: String,
    /// Icon files that the manifest uses, by name relative to its icon directory.
    #[serde(default, skip_serializing_if = "CapturedIcons::is_empty")]
    pub icons: CapturedIcons,
}

/// Import execution boundaries supplied by the CLI's staging transaction.
pub struct ResolveOptions<'a> {
    /// Consumer configuration directory against which local paths are resolved.
    pub root: &'a Path,
    /// Prior stable slot assignments retained while composing new organization facts.
    pub previous: &'a LayoutAssignments,
    /// Previously captured input set for locked or offline replay.
    pub captured: Option<&'a ImportCapture>,
    /// Validated execution intent controlling network, replay, and publication boundaries.
    pub mode: ExecutionMode,
    /// Optional GitHub credential; used only with the fixed GitHub API origin.
    pub token: Option<&'a str>,
}

/// Fully composed facts and reproducibility inputs for the caller's staged write.
#[derive(Debug)]
pub struct ResolvedImports {
    /// Validated configuration with canonical organization facts composed into it.
    pub config: Config,
    /// Stable layout assignments to persist alongside captured inputs.
    pub layout: LayoutAssignments,
    /// Captured input vector in authored organization order.
    pub capture: ImportCapture,
    /// Effective values of the profile, followed by those of each organization.
    pub values: Vec<EffectiveValue>,
}

/// Resolve every configured organization before returning any candidate output.
///
/// Locked mode requires offline replay. Failure never mutates files; the caller
/// owns the complete output transaction and retains its previous published state.
pub async fn resolve(
    profile: &AuthoredProfile,
    options: ResolveOptions<'_>,
) -> Result<ResolvedImports> {
    resolve_at(profile, options, GITHUB_API).await
}

/// An injectable API origin is private so production callers cannot redirect credentials.
async fn resolve_at(
    profile: &AuthoredProfile,
    options: ResolveOptions<'_>,
    api: &str,
) -> Result<ResolvedImports> {
    let config = profile.settings();

    ensure!(
        config.imports.len() <= IMPORT_LIMIT,
        "too many organization imports"
    );

    if options.mode.is_offline()
        && let Some(capture) = options.captured
    {
        validate_capture(capture)?;
    }

    if options.mode.is_replay() {
        let capture = options
            .captured
            .context("locked imports require captured inputs")?;

        ensure!(
            capture.imports.len() == config.imports.len(),
            "captured import inventory differs"
        );
    }

    // A replay never even constructs an HTTP client, making the offline boundary explicit.
    let client = if options.mode.is_offline() {
        None
    } else {
        Some(
            Client::builder()
                .timeout(Duration::from_secs(24))
                .connect_timeout(Duration::from_secs(8))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .map_err(|_| anyhow::anyhow!("cannot initialize import transport"))?,
        )
    };

    let mut inputs = Vec::with_capacity(config.imports.len());
    let mut manifests = Vec::with_capacity(config.imports.len());
    let mut imported_values = Vec::new();
    let mut ids = BTreeSet::new();

    let mut budget = TOTAL_MANIFEST_LIMIT;
    for import in &config.imports {
        ensure!(ids.insert(&import.id), "duplicate organization import ID");

        let replayed = options.mode.is_replay()
            || (options.mode.is_offline()
                && matches!(import.source, OrganizationSource::Remote { .. }));
        let mut input = if replayed {
            let capture = options
                .captured
                .context("offline remote imports require captured inputs")?;

            let saved = capture
                .imports
                .iter()
                .find(|saved| saved.id == import.id)
                .context("organization missing from captured inputs")?;

            verify_saved(import, saved)?;
            saved.clone()
        } else {
            match &import.source {
                OrganizationSource::Local { path } => {
                    let manifest = read_local(options.root, path)?;

                    let identity = if options.mode.requires_published_imports() {
                        Some(verify_first_party(config, options.root, path, &manifest)?)
                    } else {
                        None
                    };

                    CapturedImport {
                        id: import.id.clone(),
                        source: import.source.clone(),
                        repository: identity.as_ref().map(|(repository, _)| repository.clone()),
                        commit: identity.map(|(_, commit)| commit),
                        digest: digest(&manifest),
                        manifest,
                        icons: CapturedIcons::new(),
                    }
                }
                OrganizationSource::Remote { .. } => fetch_remote(
                    client
                        .as_ref()
                        .context("network forbidden in offline mode")?,
                    import,
                    options.token,
                    api,
                    options.captured,
                    budget,
                )
                .await
                .with_context(|| {
                    format!(
                        "required remote organization import {:?} failed; observation fallback does not substitute configuration",
                        import.id
                    )
                })?,
            }
        };

        ensure!(
            !options.mode.requires_published_imports() || input.commit.is_some(),
            "local development imports cannot be published"
        );

        charge_manifest(&mut budget, &input.manifest)?;

        let organization = match &import.source {
            OrganizationSource::Local { path } if !replayed => {
                let icons = CapturingIcons::new(IconDirectory::beside(&options.root.join(path)));
                let organization = parse_organization_files(&input.manifest, &icons);
                input.icons = icons.into_files();

                organization
            }
            _ => parse_organization_files(&input.manifest, &SavedIcons(&input.icons)),
        }
        .map_err(|error| manifest_error(import, options.mode, &input.manifest, error))?;
        let manifest = organization.manifest;

        for icon in input.icons.values() {
            charge_manifest(&mut budget, &icon.text)?;
        }

        if !replayed
            && options.mode.requires_published_imports()
            && let OrganizationSource::Local { path } = &import.source
        {
            for (name, icon) in &input.icons {
                let path = Path::new(path).with_file_name(format!("icons/{name}.svg"));
                let path = path.to_str().context("icon path is not UTF-8")?;

                verify_first_party(config, options.root, path, &icon.text)
                    .with_context(|| format!("icon file {path}"))?;
            }
        }

        imported_values.extend(organization.values.into_iter().map(|mut value| {
            value.path = format!("{}: {}", import.id, value.path);
            value
        }));

        if let OrganizationSource::Remote { repository, .. } = &import.source {
            let owner = repository
                .split('/')
                .next()
                .context("import repository has no owner")?;

            ensure!(
                manifest.owner.eq_ignore_ascii_case(owner),
                "canonical organization owner differs from source repository"
            );
        }

        if options.mode.requires_published_imports()
            && matches!(import.source, OrganizationSource::Local { .. })
        {
            ensure!(
                config.profile.variant == sourcefield_core::ProfileVariant::Organization
                    && manifest
                        .owner
                        .eq_ignore_ascii_case(&config.profile.organization),
                "local canonical source does not belong to this organization profile"
            );
            let repository = input
                .repository
                .as_deref()
                .context("local canonical source has no repository identity")?;

            ensure!(
                repository
                    .eq_ignore_ascii_case(&format!("{}/.github", config.profile.organization)),
                "local canonical source repository differs from profile organization"
            );
        }

        ensure!(
            manifest.id == import.id,
            "organization manifest namespace differs from import ID"
        );
        manifests.push(manifest);
        inputs.push(input);
    }

    let (config, mut values) = profile.resolve(&mut manifests)?;
    let (config, layout) = compose_organizations(&config, &manifests, options.previous)?;

    values.extend(imported_values);

    Ok(ResolvedImports {
        config,
        layout,
        capture: ImportCapture {
            schema_version: CAPTURE_SCHEMA,
            imports: inputs,
        },
        values,
    })
}

/// Report coordinates only. Parser messages can quote private manifest data.
fn manifest_error(
    import: &OrganizationImport,
    mode: ExecutionMode,
    text: &str,
    error: ConfigError,
) -> anyhow::Error {
    if matches!(error, ConfigError::EarlierFormat) {
        return anyhow::anyhow!("{MESSAGE} for {}: {error}", import.id);
    }

    // A replay of a local import still reads captured bytes, not the file on disk.
    if !mode.is_replay() && matches!(import.source, OrganizationSource::Local { .. }) {
        return match error {
            ConfigError::Parse(error) => parse_error(import, text, &error),
            // These messages name only the mistaken entry of a file that the caller owns.
            ConfigError::Authored { .. } | ConfigError::Icon { .. } => {
                anyhow::anyhow!("{MESSAGE} for {}: {error}", import.id)
            }
            _ => anyhow::anyhow!(MESSAGE),
        };
    }

    match error {
        ConfigError::Authored { line, .. } => {
            anyhow::anyhow!("{MESSAGE} for {} at line {line}", import.id)
        }
        ConfigError::Icon { file, .. } => {
            anyhow::anyhow!("{MESSAGE} for {}: invalid icon file {file}", import.id)
        }
        _ => anyhow::anyhow!(MESSAGE),
    }
}

/// Point at the position without repeating text from the file.
fn parse_error(import: &OrganizationImport, text: &str, error: &toml::de::Error) -> anyhow::Error {
    let Some(prefix) = error.span().and_then(|span| text.get(..span.start)) else {
        return anyhow::anyhow!(MESSAGE);
    };
    let line = prefix.bytes().filter(|byte| *byte == b'\n').count() + 1;
    let column = prefix
        .rsplit_once('\n')
        .map_or(prefix, |(_, tail)| tail)
        .chars()
        .count()
        + 1;

    anyhow::anyhow!(
        "{MESSAGE} for {} at line {line}, column {column}",
        import.id
    )
}

/// Charge original UTF-8 bytes before parsing the next catalog.
fn charge_manifest(remaining: &mut usize, text: &str) -> Result<()> {
    ensure!(
        text.len() <= MANIFEST_LIMIT,
        "captured manifest exceeds size limit"
    );
    *remaining = remaining
        .checked_sub(text.len())
        .context("combined organization manifests exceed size limit")?;

    Ok(())
}

/// Check capture bounds before cloning payloads or interpreting their contents.
pub(super) fn validate_capture(capture: &ImportCapture) -> Result<()> {
    ensure!(
        capture.schema_version == CAPTURE_SCHEMA,
        "unsupported import capture schema"
    );
    ensure!(
        capture.imports.len() <= IMPORT_LIMIT,
        "too many captured imports"
    );

    let mut ids = BTreeSet::new();

    let mut budget = TOTAL_MANIFEST_LIMIT;
    for input in &capture.imports {
        ensure!(ids.insert(&input.id), "duplicate captured import ID");
        charge_manifest(&mut budget, &input.manifest)?;

        for icon in input.icons.values() {
            charge_manifest(&mut budget, &icon.text)?;
        }
    }

    Ok(())
}

/// Return a captured remote manifest with its icons after the checks that every replay makes.
pub(crate) fn replay(
    import: &OrganizationImport,
    captured: Option<&ImportCapture>,
) -> Result<AuthoredFiles> {
    let capture = captured.context("offline remote imports require captured inputs")?;

    validate_capture(capture)?;

    let saved = capture
        .imports
        .iter()
        .find(|saved| saved.id == import.id)
        .context("organization missing from captured inputs")?;

    verify_saved(import, saved)?;

    Ok(files(saved))
}

/// Read every captured organization, in the order of the profile.
pub(crate) fn manifests(capture: &ImportCapture) -> Result<Vec<OrganizationManifest>> {
    capture.imports.iter().map(content).collect()
}

/// Read one captured organization. It parsed before, so a failure means a damaged capture.
pub(crate) fn content(input: &CapturedImport) -> Result<OrganizationManifest> {
    Ok(parse_organization_files(&input.manifest, &SavedIcons(&input.icons))?.manifest)
}

/// Return the captured files as they were in the repository of the organization.
pub(crate) fn files(input: &CapturedImport) -> AuthoredFiles {
    AuthoredFiles {
        text: input.manifest.clone(),
        icons: input
            .icons
            .iter()
            .map(|(name, icon)| (name.clone(), icon.text.clone()))
            .collect(),
    }
}

/// Capture files that were just written beside the profile.
pub(crate) fn capture_local(import: &OrganizationImport, files: &AuthoredFiles) -> CapturedImport {
    CapturedImport {
        id: import.id.clone(),
        source: import.source.clone(),
        commit: None,
        repository: None,
        digest: digest(&files.text),
        manifest: files.text.clone(),
        icons: icons::capture(&files.icons),
    }
}

/// Bind replay to both the source declaration and the exact captured bytes.
fn verify_saved(import: &OrganizationImport, saved: &CapturedImport) -> Result<()> {
    ensure!(
        serde_json::to_value(&import.source)? == serde_json::to_value(&saved.source)?,
        "captured import source differs"
    );
    ensure!(
        saved.digest == digest(&saved.manifest),
        "captured manifest digest mismatch"
    );
    icons::verify(
        &saved.icons,
        matches!(import.source, OrganizationSource::Remote { .. }),
    )?;

    match &import.source {
        OrganizationSource::Local { .. } => {
            ensure!(
                saved.commit.is_some() == saved.repository.is_some(),
                "local input claims remote provenance"
            );

            if let Some(commit) = saved.commit.as_deref() {
                validate_commit(commit, "HEAD")?;
            }
        }
        OrganizationSource::Remote {
            reference,
            repository,
            ..
        } => {
            ensure!(
                saved.repository.as_deref() == Some(repository.as_str()),
                "captured repository differs"
            );
            let commit = saved
                .commit
                .as_deref()
                .context("remote capture has no commit")?;

            validate_commit(commit, reference)?;
        }
    }

    Ok(())
}

/// Stream a local file with the same upper bound enforced on HTTP input.
fn read_local(root: &Path, path: &str) -> Result<String> {
    ensure!(!path.is_empty(), "local manifest path is empty");

    let candidate = root.join(path);
    let file = std::fs::File::open(candidate).context("cannot read local organization manifest")?;
    sourcefield_io::read_utf8_bounded(file, MANIFEST_LIMIT as u64)
        .context("cannot read bounded UTF-8 organization manifest")
}

/// Authenticate an organization's own checked-out canonical file without fetching or mutating Git.
fn verify_first_party(
    config: &Config,
    root: &Path,
    path: &str,
    manifest: &str,
) -> Result<(String, String)> {
    ensure!(
        config.profile.variant == sourcefield_core::ProfileVariant::Organization,
        "personal profiles cannot publish local organization imports"
    );

    let checkout = git_text(root, &["rev-parse", "--show-toplevel"])?;
    let checkout =
        std::fs::canonicalize(checkout.trim()).context("cannot resolve canonical checkout")?;

    let candidate = root.join(path);
    let resolved =
        std::fs::canonicalize(&candidate).context("cannot resolve canonical manifest")?;

    let relative = resolved
        .strip_prefix(&checkout)
        .context("canonical manifest is outside checkout")?;

    // A symlink could race between reading bytes and proving Git identity; refuse it in canonical publication.
    let mut ancestor = candidate.as_path();

    while ancestor != root && ancestor.starts_with(root) {
        ensure!(
            !std::fs::symlink_metadata(ancestor)?
                .file_type()
                .is_symlink(),
            "canonical manifest path contains a symlink"
        );
        ancestor = ancestor.parent().context("invalid canonical path")?;
    }

    let origin = git_text(root, &["remote", "get-url", "origin"])?;
    let repository = github_repository(origin.trim())?;
    ensure!(
        repository.eq_ignore_ascii_case(&format!("{}/.github", config.profile.organization)),
        "canonical checkout origin differs from organization profile"
    );

    let commit = git_text(root, &["rev-parse", "HEAD"])?;
    let commit = commit.trim().to_owned();
    validate_commit(&commit, "HEAD")?;

    let tree_path = relative
        .to_str()
        .context("canonical path is not UTF-8")?
        .replace('\\', "/");

    let object = format!("{commit}:{tree_path}");
    let size = git_text(root, &["cat-file", "-s", &object])?;
    ensure!(
        size.trim().parse::<usize>()? <= MANIFEST_LIMIT,
        "committed manifest exceeds size limit"
    );

    let tracked = git_bytes(root, &["show", &object])?;
    ensure!(
        tracked == manifest.as_bytes(),
        "canonical manifest differs from committed HEAD"
    );

    Ok((repository, commit))
}

/// Accept only ordinary GitHub origin forms, excluding credentials embedded in HTTPS URLs.
fn github_repository(origin: &str) -> Result<String> {
    let repository = origin
        .strip_prefix("https://github.com/")
        .or_else(|| origin.strip_prefix("git@github.com:"))
        .or_else(|| origin.strip_prefix("ssh://git@github.com/"))
        .context("canonical origin must identify GitHub")?
        .trim_end_matches('/')
        .trim_end_matches(".git");

    let parts = repository.split('/').collect::<Vec<_>>();
    ensure!(
        parts.len() == 2 && parts.iter().all(|part| valid_component(part)),
        "invalid canonical repository identity"
    );

    Ok(repository.into())
}

fn git_text(root: &Path, arguments: &[&str]) -> Result<String> {
    String::from_utf8(git_bytes(root, arguments)?).context("Git metadata is not UTF-8")
}

fn git_bytes(root: &Path, arguments: &[&str]) -> Result<Vec<u8>> {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(arguments)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .context("cannot inspect canonical checkout")?;

    ensure!(
        output.status.success(),
        "canonical checkout identity or tracked manifest unavailable"
    );
    ensure!(
        output.stdout.len() <= MANIFEST_LIMIT,
        "canonical checkout metadata exceeds size limit"
    );

    Ok(output.stdout)
}

/// Address a resource of one repository at the GitHub API.
fn api_url<'a>(
    api: &str,
    repository: &str,
    segments: impl IntoIterator<Item = &'a str>,
) -> Result<Url> {
    let mut url = Url::parse(api).context("invalid GitHub API origin")?;
    url.path_segments_mut()
        .map_err(|_| anyhow::anyhow!("invalid API origin"))?
        .push("repos")
        .extend(repository.split('/'))
        .extend(segments);

    Ok(url)
}

/// Resolve a branch once, then fetch content exclusively through the immutable commit.
///
/// Icon files that did not change since `captured` are not requested again.
async fn fetch_remote(
    client: &Client,
    import: &OrganizationImport,
    token: Option<&str>,
    api: &str,
    captured: Option<&ImportCapture>,
    mut budget: usize,
) -> Result<CapturedImport> {
    let OrganizationSource::Remote {
        repository,
        reference,
        path,
    } = &import.source
    else {
        bail!("remote resolver received local input");
    };

    let parts: Vec<_> = repository.split('/').collect();
    ensure!(
        parts.len() == 2 && parts.iter().all(|part| valid_component(part)),
        "invalid import repository"
    );
    ensure!(
        !reference.is_empty() && reference.len() <= 255,
        "invalid import ref"
    );
    ensure!(
        !path.is_empty()
            && !path.starts_with('/')
            && path
                .split('/')
                .all(|part| part != "." && part != ".." && !part.is_empty()),
        "invalid remote manifest path"
    );

    let commit_url = api_url(api, repository, ["commits", reference])?;

    // GitHub's SHA media type omits commit messages, author data, and the potentially large diff.
    let bytes = request(
        client,
        commit_url,
        token,
        "application/vnd.github.sha",
        COMMIT_LIMIT,
    )
    .await?;
    let text = std::str::from_utf8(&bytes).context("commit response is not UTF-8")?;
    let commit = text.trim();

    validate_commit(commit, reference)?;

    let mut contents_url = api_url(
        api,
        repository,
        std::iter::once("contents").chain(path.split('/')),
    )?;
    contents_url.query_pairs_mut().append_pair("ref", commit);

    // The contents API's JSON `sha` is a blob ID, so it must never substitute for commit provenance.
    let bytes = request(
        client,
        contents_url,
        token,
        "application/vnd.github.raw+json",
        MANIFEST_LIMIT,
    )
    .await?;

    let manifest = String::from_utf8(bytes).context("organization manifest is not UTF-8")?;
    charge_manifest(&mut budget, &manifest)?;

    let saved = captured
        .and_then(|capture| capture.imports.iter().find(|saved| saved.id == import.id))
        .map(|saved| &saved.icons);
    let icons = RemoteOrganization {
        client,
        token,
        api,
        repository,
        commit,
        path,
        manifest: &manifest,
    }
    .icons(saved, budget)
    .await?;

    Ok(CapturedImport {
        id: import.id.clone(),
        source: import.source.clone(),
        commit: Some(commit.into()),
        repository: Some(repository.clone()),
        digest: digest(&manifest),
        manifest,
        icons,
    })
}

/// Read bounded bytes without retaining upstream bodies or URL-bearing transport errors.
async fn request(
    client: &Client,
    url: Url,
    token: Option<&str>,
    accept: &'static str,
    limit: usize,
) -> Result<Vec<u8>> {
    let mut request = client
        .get(url)
        .header(USER_AGENT, "sourcefield-imports")
        .header(ACCEPT, accept)
        .header("X-GitHub-Api-Version", "2022-11-28");

    if let Some(token) = token.filter(|token| !token.trim().is_empty()) {
        request = request.header(AUTHORIZATION, format!("Bearer {token}"));
    }

    let mut response = sourcefield_collector::send_read_request(request)
        .await
        .map_err(|_| anyhow::anyhow!("import transport failed"))?;

    ensure!(
        response.status().is_success(),
        "import upstream returned HTTP {}",
        response.status().as_u16()
    );
    ensure!(
        !response
            .content_length()
            .is_some_and(|length| length > limit as u64),
        "import response exceeds size limit"
    );

    let mut bytes = Vec::new();

    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| anyhow::anyhow!("import transport failed"))?
    {
        ensure!(
            chunk.len() <= limit.saturating_sub(bytes.len()),
            "import response exceeds size limit"
        );
        bytes.extend_from_slice(&chunk);
    }

    Ok(bytes)
}

fn validate_commit(commit: &str, reference: &str) -> Result<()> {
    ensure!(is_commit(commit), "invalid resolved commit SHA");
    ensure!(
        !is_commit(reference) || commit.eq_ignore_ascii_case(reference),
        "resolved commit differs from pinned ref"
    );

    Ok(())
}

fn is_commit(value: &str) -> bool {
    value.len() == 40 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn valid_component(value: &str) -> bool {
    !value.is_empty()
        && value != "."
        && value != ".."
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
}

fn digest(value: &str) -> String {
    sourcefield_io::sha256_bytes(value.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        sync::{Arc, Mutex},
        thread,
    };

    const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";
    const MANIFEST: &str = "schema_version = 3\n[organization]\nid = 'example'\naccount = 'example-labs'\nlabel = 'Example'\nsummary = 'Public tools'\n";

    fn config() -> Config {
        serde_json::from_value(serde_json::json!({
            "schema_version":1,
            "profile":{
                "variant":"personal", "username":"owner", "organization":"example-labs",
                "display_name":"Owner", "headline":"Tools", "tagline":"Tools",
                "pages_url":"https://example.invalid", "source_url":"https://github.com/owner/profile"
            },
            "collection":{"github_user":"owner","collect_contributions":false},
            "render":{"width":1200,"height":1400}
        })).unwrap()
    }

    fn remote() -> OrganizationImport {
        OrganizationImport {
            id: "example".into(),
            source: OrganizationSource::Remote {
                repository: "example-labs/.github".into(),
                reference: "main".into(),
                path: "config/organization.toml".into(),
            },
        }
    }

    fn saved() -> CapturedImport {
        CapturedImport {
            id: "example".into(),
            source: remote().source,
            commit: Some(COMMIT.into()),
            repository: Some("example-labs/.github".into()),
            digest: digest(MANIFEST),
            manifest: MANIFEST.into(),
            icons: CapturedIcons::new(),
        }
    }

    #[test]
    fn expanded_artwork_fits_a_single_manifest() {
        // Arrange
        let mut budget = TOTAL_MANIFEST_LIMIT;
        let catalog = "a".repeat(MANIFEST_LIMIT);

        // Act
        let result = charge_manifest(&mut budget, &catalog);

        // Assert
        assert!(result.is_ok());
        assert_eq!(budget, TOTAL_MANIFEST_LIMIT - MANIFEST_LIMIT);
    }

    /// A profile and an organization in one directory, as in the repository of an organization.
    fn authored(directory: &Path, icon: &str) -> AuthoredProfile {
        let config = directory.join("config");
        std::fs::create_dir_all(config.join("icons")).unwrap();
        std::fs::write(config.join("icons/tool.svg"), icon).unwrap();
        std::fs::write(
            config.join("organization.toml"),
            "schema_version = 3\n\n[organization]\nid = \"example-labs\"\nsummary = \"Tools\"\n\n\
             [[projects]]\nid = \"tool\"\nsummary = \"A tool\"\nbuilt = [{ with = [\"rust\"] }]\n",
        )
        .unwrap();
        std::fs::write(
            config.join("profile.toml"),
            "schema_version = 3\n\n[profile]\nvariant = \"organization\"\nusername = \"example-labs\"\n\
             organization = \"example-labs\"\nheadline = \"Tools\"\n\
             pages_url = \"https://example.invalid\"\n\
             source_url = \"https://github.com/example-labs/.github\"\n\n\
             [readme]\nheight = 1400\n\n[[imports]]\npath = \"organization.toml\"\n",
        )
        .unwrap();

        sourcefield_core::load_profile(config.join("profile.toml")).unwrap()
    }

    const ICON: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"-50 -50 100 100\" \
        data-radius=\"40\" fill=\"none\"><g><circle r=\"40\" stroke=\"currentColor\"/></g></svg>";

    #[tokio::test]
    async fn icon_files_of_a_local_import_replay_from_the_capture() {
        // Arrange
        let directory = crate::tests::TemporaryDirectory::new();
        let profile = authored(&directory.0, ICON);
        let root = directory.0.join("config");
        let layout = LayoutAssignments::new();
        let mut policy = options(&layout, None);
        policy.root = &root;
        policy.mode = ExecutionMode::OfflinePreview;
        let first = resolve(&profile, policy).await.unwrap();
        std::fs::remove_dir_all(&root).unwrap();

        // Act
        let replay = resolve(&profile, options(&layout, Some(&first.capture)))
            .await
            .unwrap();

        // Assert
        assert_eq!(first.capture.imports[0].icons["tool"].text, ICON);
        assert!(replay.config.projects[0].icon.is_some());
        assert_eq!(
            serde_json::to_value(&replay.config).unwrap(),
            serde_json::to_value(&first.config).unwrap()
        );
    }

    #[tokio::test]
    async fn a_mistake_in_a_local_icon_names_the_file() {
        // Arrange
        let directory = crate::tests::TemporaryDirectory::new();
        let profile = authored(&directory.0, &ICON.replace("<g>", "<g onclick=\"x\">"));
        let root = directory.0.join("config");
        let layout = LayoutAssignments::new();
        let mut policy = options(&layout, None);
        policy.root = &root;
        policy.mode = ExecutionMode::OfflinePreview;

        // Act
        let result = resolve(&profile, policy).await;

        // Assert
        let message = result.unwrap_err().to_string();
        assert!(message.contains("icons/tool.svg"), "{message}");
    }

    #[test]
    fn aggregate_manifest_overflow_does_not_consume_the_remaining_budget() {
        // Arrange
        let mut budget = 5;

        // Act
        let result = charge_manifest(&mut budget, "abcdef");

        // Assert
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("combined organization")
        );
        assert_eq!(budget, 5);
    }

    fn options<'a>(
        layout: &'a LayoutAssignments,
        capture: Option<&'a ImportCapture>,
    ) -> ResolveOptions<'a> {
        ResolveOptions {
            root: Path::new("."),
            previous: layout,
            captured: capture,
            mode: ExecutionMode::LockedReplay,
            token: Some("never-send-this"),
        }
    }

    /// Real HTTP fixture captures only test credentials and bounds each connection's wait.
    fn server(
        responses: Vec<(u16, String)>,
    ) -> (String, Arc<Mutex<Vec<String>>>, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let endpoint = format!("http://{}/", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let captured = Arc::clone(&requests);
        let worker = thread::spawn(move || {
            for (status, body) in responses {
                let deadline = std::time::Instant::now() + Duration::from_secs(10);
                let mut stream = loop {
                    match listener.accept() {
                        Ok((stream, _)) => break stream,
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            assert!(
                                std::time::Instant::now() < deadline,
                                "missing fixture request"
                            );
                            thread::sleep(Duration::from_millis(5));
                        }
                        Err(error) => panic!("fixture accept failed: {error}"),
                    }
                };

                // Accepted sockets can inherit nonblocking mode on macOS. Use bounded blocking
                // reads so a request arriving just after accept is not mistaken for a failure.
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_write_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut buffer = [0; 8192];
                let length = stream.read(&mut buffer).unwrap();
                captured
                    .lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&buffer[..length]).into_owned());
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} Fixture\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });

        (endpoint, requests, worker)
    }

    #[tokio::test]
    async fn permissive_remote_failure_does_not_substitute_a_captured_manifest() {
        let mut config = config();
        config.imports.push(remote());
        let capture = ImportCapture {
            schema_version: 1,
            imports: vec![saved()],
        };
        let layout = LayoutAssignments::new();
        let (api, requests, worker) = server(vec![(404, "never-expose-response-body".into())]);
        let mut policy = options(&layout, Some(&capture));
        policy.mode = ExecutionMode::Refresh(crate::modes::FailurePolicy::AllowFallback);

        let result = resolve_at(&config.clone().into(), policy, &api).await;

        worker.join().unwrap();
        let message = format!("{:#}", result.unwrap_err());
        assert!(
            message.contains("required remote organization import"),
            "{message}"
        );
        assert!(message.contains("observation fallback"), "{message}");
        assert!(message.contains("example"), "{message}");
        assert!(!message.contains("never-expose-response-body"));
        assert!(!message.contains("never-send-this"));
        assert_eq!(requests.lock().unwrap().len(), 1);
        assert_eq!(capture.imports[0].digest, digest(MANIFEST));
        assert!(layout.is_empty());
    }

    #[tokio::test]
    async fn immutable_fetch_uses_resolved_commit_for_raw_contents() {
        let (api, requests, worker) = server(vec![(200, COMMIT.into()), (200, MANIFEST.into())]);

        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap();

        let input = fetch_remote(
            &client,
            &remote(),
            Some("test-token"),
            &api,
            None,
            TOTAL_MANIFEST_LIMIT,
        )
        .await
        .unwrap();

        worker.join().unwrap();
        let requests = requests.lock().unwrap();
        assert!(requests[0].starts_with("GET /repos/example-labs/.github/commits/main "));
        assert!(requests[0].contains("application/vnd.github.sha"));
        assert!(requests[1].contains(&format!("/contents/config/organization.toml?ref={COMMIT}")));
        assert!(requests[1].contains("application/vnd.github.raw+json"));
        assert_eq!(input.commit.as_deref(), Some(COMMIT));
        assert_eq!(input.digest, digest(MANIFEST));
        assert!(
            !serde_json::to_string(&input)
                .unwrap()
                .contains("test-token")
        );
    }

    #[tokio::test]
    async fn offline_replay_succeeds_with_unreachable_transport_origin() {
        let mut config = config();
        config.imports.push(remote());
        let capture = ImportCapture {
            schema_version: 1,
            imports: vec![saved()],
        };

        let layout = LayoutAssignments::new();

        let result = resolve_at(
            &config.clone().into(),
            options(&layout, Some(&capture)),
            "http://127.0.0.1:1/",
        )
        .await
        .unwrap();

        assert_eq!(result.config.domains[0].id, "example");
        assert_eq!(result.capture.imports[0].digest, digest(MANIFEST));
    }

    const BLOB: &str = "89abcdef0123456789abcdef0123456789abcdef";
    const OTHER_BLOB: &str = "fedcba9876543210fedcba9876543210fedcba98";
    const OTHER_COMMIT: &str = "76543210fedcba9876543210fedcba9876543210";
    const ICON_MANIFEST: &str = "schema_version = 3\n\n[organization]\nid = \"example\"\n\
        account = \"example-labs\"\nsummary = \"Tools\"\n\n[[projects]]\nid = \"tool\"\n\
        summary = \"A tool\"\nbuilt = [{ with = [\"rust\"] }]\n";

    /// A file listing with one icon, an unused icon and a file outside the icon directory.
    fn listing(mode: &str, blob: &str, truncated: bool) -> String {
        let entry = |path: &str, mode: &str, sha: &str| {
            serde_json::json!({
                "path": path, "mode": mode, "type": "blob", "sha": sha, "size": ICON.len(),
            })
        };

        serde_json::json!({
            "sha": COMMIT,
            "truncated": truncated,
            "tree": [
                {"path": "config/icons", "mode": "040000", "type": "tree", "sha": COMMIT},
                entry("config/icons/tool.svg", mode, blob),
                entry("config/icons/unused.svg", "100644", OTHER_BLOB),
                entry("icons/tool.svg", "100644", OTHER_BLOB),
            ],
        })
        .to_string()
    }

    /// Resolve an organization with icon files online and return the request lines.
    async fn online(
        capture: Option<&ImportCapture>,
        manifest: &str,
        responses: Vec<(u16, String)>,
    ) -> (Result<ResolvedImports>, Vec<String>) {
        let mut config = config();
        config.imports.push(remote());
        let layout = LayoutAssignments::new();
        let mut policy = options(&layout, capture);
        policy.mode = ExecutionMode::Refresh(crate::modes::FailurePolicy::Strict);
        let (commit, files) = responses.split_first().unwrap();
        let mut all = vec![commit.clone(), (200, manifest.to_owned())];
        all.extend_from_slice(files);
        let (api, requests, worker) = server(all);

        let result = resolve_at(&config.into(), policy, &api).await;

        worker.join().unwrap();
        let requests = requests.lock().unwrap();
        let lines = requests
            .iter()
            .map(|request| request.lines().next().unwrap().to_owned())
            .collect();

        (result, lines)
    }

    /// The first online run, which has nothing to reuse.
    async fn first_run() -> (ResolvedImports, Vec<String>) {
        let (result, requests) = online(
            None,
            ICON_MANIFEST,
            vec![
                (200, COMMIT.into()),
                (200, listing("100644", BLOB, false)),
                (200, ICON.into()),
            ],
        )
        .await;

        (result.unwrap(), requests)
    }

    #[tokio::test]
    async fn remote_icons_come_from_the_resolved_commit() {
        // Act
        let (resolved, requests) = first_run().await;

        // Assert
        assert_eq!(requests.len(), 4, "{requests:?}");
        assert!(requests[2].contains(&format!("/git/trees/{COMMIT}?recursive=1")));
        assert!(requests[3].contains(&format!("/git/blobs/{BLOB} ")));
        let icons = &resolved.capture.imports[0].icons;
        assert_eq!(icons.keys().collect::<Vec<_>>(), ["tool"]);
        assert_eq!(icons["tool"].text, ICON);
        assert_eq!(icons["tool"].digest, digest(ICON));
        assert_eq!(icons["tool"].blob.as_deref(), Some(BLOB));
        assert!(resolved.config.icons.contains_key("example/tool"));
    }

    #[tokio::test]
    async fn unchanged_remote_icons_need_one_listing_and_no_download() {
        // Arrange
        let (first, _) = first_run().await;

        // Act
        let (second, requests) = online(
            Some(&first.capture),
            ICON_MANIFEST,
            vec![
                (200, OTHER_COMMIT.into()),
                (200, listing("100644", BLOB, false)),
            ],
        )
        .await;

        // Assert
        let second = second.unwrap();
        assert_eq!(requests.len(), 3, "{requests:?}");
        assert!(requests[2].contains(OTHER_COMMIT));
        assert_eq!(
            serde_json::to_value(&second.config).unwrap(),
            serde_json::to_value(&first.config).unwrap()
        );
    }

    #[tokio::test]
    async fn only_a_changed_remote_icon_is_downloaded_again() {
        // Arrange
        let (first, _) = first_run().await;
        let changed = ICON.replace("r=\"40\"", "r=\"30\"");

        // Act
        let (second, requests) = online(
            Some(&first.capture),
            ICON_MANIFEST,
            vec![
                (200, OTHER_COMMIT.into()),
                (200, listing("100644", OTHER_BLOB, false)),
                (200, changed.clone()),
            ],
        )
        .await;

        // Assert
        assert_eq!(requests.len(), 4, "{requests:?}");
        assert_eq!(
            second.unwrap().capture.imports[0].icons["tool"].text,
            changed
        );
    }

    #[tokio::test]
    async fn remote_icons_replay_identically_without_network() {
        // Arrange
        let (first, _) = first_run().await;
        let mut config = config();
        config.imports.push(remote());
        let layout = LayoutAssignments::new();

        // Act
        let replay = resolve_at(
            &config.into(),
            options(&layout, Some(&first.capture)),
            "http://127.0.0.1:1/",
        )
        .await
        .unwrap();

        // Assert
        assert_eq!(
            serde_json::to_value(&replay.config).unwrap(),
            serde_json::to_value(&first.config).unwrap()
        );
        assert_eq!(
            serde_json::to_value(&replay.capture).unwrap(),
            serde_json::to_value(&first.capture).unwrap()
        );
    }

    #[tokio::test]
    async fn a_changed_icon_in_the_capture_is_rejected_offline_and_replaced_online() {
        // Arrange
        let (mut first, _) = first_run().await;
        let icon = first.capture.imports[0].icons.get_mut("tool").unwrap();
        icon.text = icon.text.replace("r=\"40\"", "r=\"30\"");

        // Act
        let offline = verify_saved(&remote(), &first.capture.imports[0]);
        let (online, requests) = online(
            Some(&first.capture),
            ICON_MANIFEST,
            vec![
                (200, COMMIT.into()),
                (200, listing("100644", BLOB, false)),
                (200, ICON.into()),
            ],
        )
        .await;

        // Assert
        let message = offline.unwrap_err().to_string();
        assert!(message.contains("icon digest mismatch: tool"), "{message}");
        assert_eq!(requests.len(), 4, "{requests:?}");
        assert_eq!(online.unwrap().capture.imports[0].icons["tool"].text, ICON);
    }

    #[tokio::test]
    async fn an_incomplete_listing_is_rejected() {
        // Act
        let (result, _) = online(
            None,
            ICON_MANIFEST,
            vec![(200, COMMIT.into()), (200, listing("100644", BLOB, true))],
        )
        .await;

        // Assert
        let message = format!("{:#}", result.unwrap_err());
        assert!(message.contains("too many files"), "{message}");
    }

    #[tokio::test]
    async fn an_oversized_icon_is_not_requested() {
        // Arrange
        let size = format!("\"size\":{}", ICON.len());
        let large = format!("\"size\":{}", sourcefield_core::MAX_SVG_ICON_BYTES + 1);

        // Act
        let (result, requests) = online(
            None,
            ICON_MANIFEST,
            vec![
                (200, COMMIT.into()),
                (200, listing("100644", BLOB, false).replace(&size, &large)),
            ],
        )
        .await;

        // Assert
        let message = format!("{:#}", result.unwrap_err());
        assert_eq!(requests.len(), 3, "{requests:?}");
        assert!(message.contains("icons/tool.svg"), "{message}");
        assert!(message.contains("exceeds size limit"), "{message}");
    }

    #[tokio::test]
    async fn a_badge_comes_from_its_subdirectory() {
        // Arrange
        let manifest = format!(
            "{ICON_MANIFEST}\n[projects.packages]\nsummary = \"Packages\"\nknown = [\n\
             {{ id = \"Example.Tool\", name = \"Tool\", badge = \"mark\" }},\n]\n"
        );
        let files = listing("100644", BLOB, false).replace("unused.svg", "badges/mark.svg");

        // Act
        let (result, requests) = online(
            None,
            &manifest,
            vec![
                (200, COMMIT.into()),
                (200, files),
                (200, ICON.into()),
                (200, ICON.into()),
            ],
        )
        .await;

        // Assert
        let resolved = result.unwrap();
        let icons = &resolved.capture.imports[0].icons;
        assert_eq!(
            icons.keys().collect::<Vec<_>>(),
            ["badges/mark", "tool"],
            "{requests:?}"
        );
        assert_eq!(icons["badges/mark"].blob.as_deref(), Some(OTHER_BLOB));
    }

    #[tokio::test]
    async fn captured_icons_have_a_common_size_and_number_limit() {
        // Arrange
        let (first, _) = first_run().await;
        let icon = first.capture.imports[0].icons["tool"].clone();
        let mut large = first.capture.clone();
        let mut many = first.capture.imports[0].clone();
        let mut text = icon.clone();
        text.text = "a".repeat(MANIFEST_LIMIT);

        for index in 0..9 {
            large.imports[0]
                .icons
                .insert(format!("large-{index}"), text.clone());
        }

        for index in 0..256 {
            many.icons.insert(format!("small-{index}"), icon.clone());
        }

        // Act
        let size = validate_capture(&large).unwrap_err().to_string();
        let number = verify_saved(&remote(), &many).unwrap_err().to_string();

        // Assert
        assert!(size.contains("exceed size limit"), "{size}");
        assert!(number.contains("too many captured icons"), "{number}");
    }

    #[tokio::test]
    async fn an_organization_without_icon_files_needs_only_the_listing() {
        // Act
        let (result, requests) = online(
            None,
            ICON_MANIFEST,
            vec![
                (200, COMMIT.into()),
                (
                    200,
                    listing("100644", BLOB, false).replace("config/", "other/"),
                ),
            ],
        )
        .await;

        // Assert
        assert_eq!(requests.len(), 3, "{requests:?}");
        assert!(result.unwrap().capture.imports[0].icons.is_empty());
    }

    #[tokio::test]
    async fn a_symbolic_link_does_not_count_as_an_icon_file() {
        // Arrange
        let manifest = ICON_MANIFEST.replace("id = \"tool\"", "id = \"tool\"\nicon = \"tool\"");

        // Act
        let (result, requests) = online(
            None,
            &manifest,
            vec![(200, COMMIT.into()), (200, listing("120000", BLOB, false))],
        )
        .await;

        // Assert
        let message = format!("{:#}", result.unwrap_err());
        assert_eq!(requests.len(), 3, "{requests:?}");
        assert!(message.contains("for example at line 10"), "{message}");
    }

    #[tokio::test]
    async fn a_mistake_in_a_remote_icon_names_only_the_file() {
        // Act
        let (result, _) = online(
            None,
            ICON_MANIFEST,
            vec![
                (200, COMMIT.into()),
                (200, listing("100644", BLOB, false)),
                (200, "never-expose-icon-body".into()),
            ],
        )
        .await;

        // Assert
        let message = format!("{:#}", result.unwrap_err());
        assert!(message.contains("icons/tool.svg"), "{message}");
        assert!(!message.contains("never-expose-icon-body"), "{message}");
    }

    #[tokio::test]
    async fn offline_missing_capture_fails_without_network() {
        let mut config = config();
        config.imports.push(remote());
        let layout = LayoutAssignments::new();

        let result = resolve_at(
            &config.clone().into(),
            options(&layout, None),
            "http://127.0.0.1:1/",
        )
        .await;

        assert!(result.unwrap_err().to_string().contains("captured inputs"));
    }

    #[test]
    fn digest_mismatch_is_rejected() {
        let mut capture = saved();
        capture.manifest.push_str("# changed");

        let result = verify_saved(&remote(), &capture);

        assert!(result.unwrap_err().to_string().contains("digest mismatch"));
    }

    #[test]
    fn changed_source_is_rejected_even_when_digest_matches() {
        let mut import = remote();
        import.source = OrganizationSource::Remote {
            repository: "different/.github".into(),
            reference: "main".into(),
            path: "config/organization.toml".into(),
        };

        let result = verify_saved(&import, &saved());

        assert!(result.unwrap_err().to_string().contains("source differs"));
    }

    #[test]
    fn pinned_commit_mismatch_is_rejected() {
        let expected = "abcdef0123456789abcdef0123456789abcdef01";

        let result = validate_commit(COMMIT, expected);

        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("differs from pinned ref")
        );
    }

    #[test]
    fn blob_or_invalid_commit_identity_is_rejected() {
        let result = validate_commit("not-a-commit", "main");

        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("invalid resolved commit")
        );
    }

    #[test]
    fn local_capture_cannot_claim_remote_commit() {
        let import = OrganizationImport {
            id: "example".into(),
            source: OrganizationSource::Local {
                path: "organization.toml".into(),
            },
        };

        let mut capture = saved();
        capture.source = import.source.clone();
        capture.repository = None;

        let result = verify_saved(&import, &capture);

        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("claims remote provenance")
        );
    }

    #[tokio::test]
    async fn cross_organization_manifest_is_rejected() {
        let mut config = config();
        config.imports.push(remote());
        let mut input = saved();
        input.manifest = MANIFEST.replace("id = 'example'", "id = 'other'");
        input.digest = digest(&input.manifest);
        let capture = ImportCapture {
            schema_version: 1,
            imports: vec![input],
        };

        let layout = LayoutAssignments::new();

        let result = resolve(&config.clone().into(), options(&layout, Some(&capture))).await;

        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("namespace differs")
        );
    }

    #[tokio::test]
    async fn malformed_manifest_is_rejected_without_exposing_body() {
        let mut config = config();
        config.imports.push(remote());
        let mut input = saved();
        input.manifest = "SECRET-CONTENT".into();
        input.digest = digest(&input.manifest);
        let capture = ImportCapture {
            schema_version: 1,
            imports: vec![input],
        };

        let layout = LayoutAssignments::new();

        let result = resolve(&config.clone().into(), options(&layout, Some(&capture))).await;

        assert_eq!(
            result.unwrap_err().to_string(),
            "invalid canonical organization manifest"
        );
    }

    #[test]
    fn duplicate_capture_id_is_rejected() {
        let capture = ImportCapture {
            schema_version: 1,
            imports: vec![saved(), saved()],
        };

        let result = validate_capture(&capture);

        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("duplicate captured")
        );
    }

    #[test]
    fn oversized_capture_is_rejected() {
        let mut input = saved();
        input.manifest = "a".repeat(MANIFEST_LIMIT + 1);
        let capture = ImportCapture {
            schema_version: 1,
            imports: vec![input],
        };

        let result = validate_capture(&capture);

        assert!(result.unwrap_err().to_string().contains("size limit"));
    }

    #[tokio::test]
    async fn oversized_remote_response_is_rejected() {
        let (api, _, worker) = server(vec![(200, "a".repeat(MANIFEST_LIMIT + 1))]);
        let client = Client::new();

        let result = request(
            &client,
            Url::parse(&api).unwrap(),
            None,
            "application/json",
            MANIFEST_LIMIT,
        )
        .await;

        worker.join().unwrap();
        assert!(result.unwrap_err().to_string().contains("size limit"));
    }

    #[tokio::test]
    async fn upstream_failure_body_is_redacted() {
        let (api, _, worker) = server(vec![(403, "SECRET-UPSTREAM-BODY".into())]);
        let client = Client::new();

        let result = request(
            &client,
            Url::parse(&api).unwrap(),
            None,
            "application/json",
            MANIFEST_LIMIT,
        )
        .await;

        worker.join().unwrap();
        assert_eq!(
            result.unwrap_err().to_string(),
            "import upstream returned HTTP 403"
        );
    }

    #[test]
    fn local_paths_are_resolved_relative_to_consumer_root() {
        let root = std::env::temp_dir().join(format!("sourcefield-import-{}", std::process::id()));
        std::fs::create_dir_all(root.join("config")).unwrap();
        std::fs::write(root.join("config/organization.toml"), MANIFEST).unwrap();

        let result = read_local(&root, "config/organization.toml");

        std::fs::remove_dir_all(root).unwrap();
        assert_eq!(result.unwrap(), MANIFEST);
    }
    /// Create isolated committed test data without touching any working repository.
    fn canonical_checkout() -> (std::path::PathBuf, Config) {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "sourcefield-canonical-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));

        std::fs::create_dir_all(&root).unwrap();
        let status = std::process::Command::new("git")
            .arg("init")
            .arg("-q")
            .arg(&root)
            .status()
            .unwrap();

        assert!(status.success());
        let stream = format!(
            "blob\nmark :1\ndata {}\n{}\ncommit refs/heads/main\ncommitter Fixture <fixture@example.invalid> 1 +0000\ndata 7\nfixture\nM 100644 :1 organization.toml\n\ndone\n",
            MANIFEST.len(),
            MANIFEST
        );

        let mut child = std::process::Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(["fast-import", "--quiet"])
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();

        child
            .stdin
            .take()
            .unwrap()
            .write_all(stream.as_bytes())
            .unwrap();
        assert!(child.wait().unwrap().success());
        assert!(
            std::process::Command::new("git")
                .arg("-C")
                .arg(&root)
                .args(["checkout", "-q", "main"])
                .status()
                .unwrap()
                .success()
        );
        assert!(
            std::process::Command::new("git")
                .arg("-C")
                .arg(&root)
                .args([
                    "remote",
                    "add",
                    "origin",
                    "https://github.com/example-labs/.github.git"
                ])
                .status()
                .unwrap()
                .success()
        );
        let mut config = config();
        config.profile.variant = sourcefield_core::ProfileVariant::Organization;

        (root, config)
    }

    #[test]
    fn clean_first_party_manifest_has_commit_and_repository_provenance() {
        let (root, config) = canonical_checkout();

        let result = verify_first_party(&config, &root, "organization.toml", MANIFEST);

        std::fs::remove_dir_all(root).unwrap();
        let (repository, commit) = result.unwrap();
        assert_eq!(repository, "example-labs/.github");
        assert!(is_commit(&commit));
    }

    #[test]
    fn dirty_first_party_manifest_cannot_claim_committed_identity() {
        let (root, config) = canonical_checkout();
        let changed = format!("{MANIFEST}# changed\n");
        std::fs::write(root.join("organization.toml"), &changed).unwrap();

        let result = verify_first_party(&config, &root, "organization.toml", &changed);

        std::fs::remove_dir_all(root).unwrap();
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("differs from committed HEAD")
        );
    }

    #[test]
    fn untracked_first_party_manifest_is_rejected() {
        let (root, config) = canonical_checkout();
        std::fs::write(root.join("untracked.toml"), MANIFEST).unwrap();

        let result = verify_first_party(&config, &root, "untracked.toml", MANIFEST);

        std::fs::remove_dir_all(root).unwrap();
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("tracked manifest unavailable")
        );
    }

    #[test]
    fn different_org_checkout_cannot_publish_first_party_manifest() {
        let (root, mut config) = canonical_checkout();
        config.profile.organization = "other-labs".into();

        let result = verify_first_party(&config, &root, "organization.toml", MANIFEST);

        std::fs::remove_dir_all(root).unwrap();
        assert!(result.unwrap_err().to_string().contains("origin differs"));
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_first_party_manifest_is_rejected() {
        let (root, config) = canonical_checkout();
        std::os::unix::fs::symlink("organization.toml", root.join("linked.toml")).unwrap();

        let result = verify_first_party(&config, &root, "linked.toml", MANIFEST);

        std::fs::remove_dir_all(root).unwrap();
        assert!(result.unwrap_err().to_string().contains("symlink"));
    }
    #[tokio::test]
    async fn redirect_cannot_forward_github_credentials_to_another_origin() {
        let target = TcpListener::bind("127.0.0.1:0").unwrap();
        target.set_nonblocking(true).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = Url::parse(&format!("http://{}/", listener.local_addr().unwrap())).unwrap();
        let destination = format!("http://{}/", target.local_addr().unwrap());
        let worker = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut bytes = [0; 8192];
            let _ = stream.read(&mut bytes).unwrap();
            write!(stream, "HTTP/1.1 302 Found\r\nLocation: {destination}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        });

        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap();

        let result = request(
            &client,
            url,
            Some("private-credential"),
            "application/json",
            MANIFEST_LIMIT,
        )
        .await;

        worker.join().unwrap();
        assert_eq!(
            result.unwrap_err().to_string(),
            "import upstream returned HTTP 302"
        );
        assert_eq!(
            target.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
    #[tokio::test]
    async fn remote_manifest_cannot_claim_another_repository_owner() {
        let mut config = config();
        config.imports.push(remote());
        let mut input = saved();
        input.manifest = MANIFEST.replace("account = 'example-labs'", "account = 'other-labs'");
        input.digest = digest(&input.manifest);
        let capture = ImportCapture {
            schema_version: 1,
            imports: vec![input],
        };

        let layout = LayoutAssignments::new();

        let result = resolve(&config.clone().into(), options(&layout, Some(&capture))).await;

        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("owner differs from source repository")
        );
    }
    #[tokio::test]
    async fn sha_media_response_rejects_full_commit_json() {
        let (api, _, worker) = server(vec![(200, format!("{{\"sha\":\"{COMMIT}\"}}"))]);
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap();

        let result = fetch_remote(&client, &remote(), None, &api, None, TOTAL_MANIFEST_LIMIT).await;

        worker.join().unwrap();
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("invalid resolved commit SHA")
        );
    }

    #[tokio::test]
    async fn sha_media_response_has_a_smaller_bound_than_manifests() {
        let (api, _, worker) = server(vec![(200, "a".repeat(65))]);
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap();

        let result = fetch_remote(&client, &remote(), None, &api, None, TOTAL_MANIFEST_LIMIT).await;

        worker.join().unwrap();
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("response exceeds size limit")
        );
    }
}
