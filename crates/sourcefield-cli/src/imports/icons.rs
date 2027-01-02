//! Icon files of organization imports, with checksums and reuse of unchanged files.

use std::{cell::RefCell, collections::BTreeMap, io};

use anyhow::{Context, Result, ensure};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use sourcefield_core::{IconDirectory, IconFiles, MAX_SVG_ICON_BYTES, parse_organization_files};

use super::{api_url, charge_manifest, digest, is_commit, request};

/// Most icon files that one organization can use.
const ICON_FILE_LIMIT: usize = 256;
/// Largest accepted file listing of a repository.
const LISTING_LIMIT: usize = 8 * 1024 * 1024;

/// Captured icon files by name relative to the icon directory.
pub type CapturedIcons = BTreeMap<String, CapturedIcon>;

/// One exact icon file.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapturedIcon {
    /// Lowercase SHA-256 of the exact UTF-8 file bytes.
    pub digest: String,
    /// Git identity of a remote file. An equal identity means that the file did not change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blob: Option<String>,
    /// Complete text of the file.
    pub text: String,
}

impl CapturedIcon {
    fn new(text: String, blob: Option<String>) -> Self {
        Self {
            digest: digest(&text),
            blob,
            text,
        }
    }
}

/// Capture local icon files, which have no Git identity yet.
pub(super) fn capture(files: &BTreeMap<String, String>) -> CapturedIcons {
    files
        .iter()
        .map(|(name, text)| (name.clone(), CapturedIcon::new(text.clone(), None)))
        .collect()
}

/// Serve icon files from a capture instead of the file system.
pub(super) struct SavedIcons<'a>(pub(super) &'a CapturedIcons);

impl IconFiles for SavedIcons<'_> {
    fn read(&self, name: &str) -> io::Result<Option<String>> {
        Ok(self.0.get(name).map(|icon| icon.text.clone()))
    }
}

/// Remember every icon file that a local manifest uses, so a replay has the same input.
pub(super) struct CapturingIcons {
    directory: IconDirectory,
    files: RefCell<CapturedIcons>,
}

impl CapturingIcons {
    pub(super) fn new(directory: IconDirectory) -> Self {
        Self {
            directory,
            files: RefCell::default(),
        }
    }

    pub(super) fn into_files(self) -> CapturedIcons {
        self.files.into_inner()
    }
}

impl IconFiles for CapturingIcons {
    fn read(&self, name: &str) -> io::Result<Option<String>> {
        let text = self.directory.read(name)?;

        if let Some(text) = &text {
            self.files
                .borrow_mut()
                .insert(name.to_owned(), CapturedIcon::new(text.clone(), None));
        }

        Ok(text)
    }
}

/// Check the number, the checksums and the origin of captured files.
pub(super) fn verify(icons: &CapturedIcons, remote: bool) -> Result<()> {
    ensure!(icons.len() <= ICON_FILE_LIMIT, "too many captured icons");

    for (name, icon) in icons {
        ensure!(
            icon.digest == digest(&icon.text),
            "captured icon digest mismatch: {name}"
        );
        ensure!(
            icon.blob.is_some() == remote && icon.blob.as_deref().is_none_or(is_commit),
            "captured icon has an invalid origin: {name}"
        );
    }

    Ok(())
}

/// A remote organization at one resolved commit.
pub(super) struct RemoteOrganization<'a> {
    pub(super) client: &'a Client,
    pub(super) token: Option<&'a str>,
    pub(super) api: &'a str,
    pub(super) repository: &'a str,
    pub(super) commit: &'a str,
    /// Path of the manifest within the repository.
    pub(super) path: &'a str,
    pub(super) manifest: &'a str,
}

impl RemoteOrganization<'_> {
    /// Load every icon file that the manifest uses, taking unchanged files from `saved`.
    ///
    /// Mistakes in the manifest or in an icon end the search. The caller reads the complete
    /// input afterwards and reports them.
    pub(super) async fn icons(
        &self,
        saved: Option<&CapturedIcons>,
        mut budget: usize,
    ) -> Result<CapturedIcons> {
        let mut icons = CapturedIcons::new();

        if missing_icon(self.manifest, &icons, None).is_none() {
            return Ok(icons);
        }

        let listing = self.listing().await?;

        while let Some(name) = missing_icon(self.manifest, &icons, Some(&listing)) {
            ensure!(
                icons.len() < ICON_FILE_LIMIT,
                "organization uses too many icon files"
            );
            let file = listing.get(&name).context("icon file is not listed")?;
            let icon = match saved.and_then(|saved| saved.get(&name)) {
                Some(icon)
                    if icon.blob.as_ref() == Some(&file.blob)
                        && icon.digest == digest(&icon.text) =>
                {
                    icon.clone()
                }
                _ => self
                    .download(file)
                    .await
                    .with_context(|| format!("icon file icons/{name}.svg"))?,
            };

            charge_manifest(&mut budget, &icon.text)?;
            icons.insert(name, icon);
        }

        Ok(icons)
    }

    /// Identify all icon files of the commit with one request.
    async fn listing(&self) -> Result<Listing> {
        let mut url = api_url(self.api, self.repository, ["git", "trees", self.commit])?;
        url.query_pairs_mut().append_pair("recursive", "1");

        let bytes = request(
            self.client,
            url,
            self.token,
            "application/vnd.github+json",
            LISTING_LIMIT,
        )
        .await
        .context("list the files of the repository")?;
        let tree: Tree = serde_json::from_slice(&bytes)
            .map_err(|_| anyhow::anyhow!("invalid file listing of the repository"))?;

        ensure!(
            !tree.truncated,
            "the repository has too many files to list its icons completely"
        );

        let directory = self.path.rsplit_once('/').map_or_else(
            || "icons/".to_owned(),
            |(parent, _)| format!("{parent}/icons/"),
        );

        Ok(tree
            .tree
            .into_iter()
            .filter(TreeEntry::is_regular_file)
            .filter_map(|entry| {
                let name = entry.path.strip_prefix(&directory)?.strip_suffix(".svg")?;

                Some((
                    name.to_owned(),
                    ListedFile {
                        blob: entry.sha,
                        size: entry.size.unwrap_or_default(),
                    },
                ))
            })
            .collect())
    }

    /// Fetch a file by its content identity, which cannot change between listing and download.
    async fn download(&self, file: &ListedFile) -> Result<CapturedIcon> {
        ensure!(is_commit(&file.blob), "invalid file identity");
        ensure!(
            file.size <= MAX_SVG_ICON_BYTES,
            "icon file exceeds size limit"
        );

        let bytes = request(
            self.client,
            api_url(self.api, self.repository, ["git", "blobs", &file.blob])?,
            self.token,
            "application/vnd.github.raw+json",
            MAX_SVG_ICON_BYTES,
        )
        .await?;
        let text = String::from_utf8(bytes).context("icon file is not UTF-8")?;

        Ok(CapturedIcon::new(text, Some(file.blob.clone())))
    }
}

/// Icon files of a commit by name relative to the icon directory.
type Listing = BTreeMap<String, ListedFile>;

struct ListedFile {
    blob: String,
    size: usize,
}

#[derive(Deserialize)]
struct Tree {
    truncated: bool,
    tree: Vec<TreeEntry>,
}

#[derive(Deserialize)]
struct TreeEntry {
    path: String,
    mode: String,
    sha: String,
    /// Absent for directories and submodules.
    size: Option<usize>,
}

impl TreeEntry {
    /// Exclude directories, submodules and symbolic links.
    fn is_regular_file(&self) -> bool {
        matches!(self.mode.as_str(), "100644" | "100755")
    }
}

/// Stop reading at the first icon file that is not loaded yet.
struct PendingIcons<'a> {
    icons: &'a CapturedIcons,
    /// Without a listing every file counts as not loaded.
    listing: Option<&'a Listing>,
    missing: RefCell<Option<String>>,
}

impl IconFiles for PendingIcons<'_> {
    fn read(&self, name: &str) -> io::Result<Option<String>> {
        if let Some(icon) = self.icons.get(name) {
            return Ok(Some(icon.text.clone()));
        }

        if self
            .listing
            .is_some_and(|listing| !listing.contains_key(name))
        {
            return Ok(None);
        }

        *self.missing.borrow_mut() = Some(name.to_owned());

        Err(io::Error::other("icon file is not loaded yet"))
    }
}

/// Name the next icon file that the manifest needs, if any.
fn missing_icon(
    manifest: &str,
    icons: &CapturedIcons,
    listing: Option<&Listing>,
) -> Option<String> {
    let files = PendingIcons {
        icons,
        listing,
        missing: RefCell::default(),
    };

    match parse_organization_files(manifest, &files) {
        Ok(_) => None,
        Err(_) => files.missing.into_inner(),
    }
}
