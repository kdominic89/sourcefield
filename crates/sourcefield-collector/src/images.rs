//! Read the newest version of public container images from the tag list of GHCR.

use std::collections::BTreeSet;

use reqwest::{
    StatusCode,
    header::{ACCEPT, AUTHORIZATION, HeaderValue},
};
use serde::{Deserialize, de::DeserializeOwned};
use sourcefield_core::{Config, IMAGE_SOURCE, Snapshot, image_path, image_version};

use super::{Collector, CollectorError, bounded_body, record, record_status, send_read_request};

const PAGE_SIZE: usize = 1000;
const MAX_PAGES: usize = 20;
const MAX_TAG_BYTES: usize = 128;
const MAX_LIST_BYTES: usize = 1024 * 1024;

#[derive(Deserialize)]
struct Access {
    token: String,
}

#[derive(Deserialize)]
struct TagList {
    name: String,
    // The registry reports an image without tags as null.
    tags: Option<Vec<String>>,
}

impl Collector {
    /// Images are independent of each other, so one failure leaves the others untouched.
    pub(super) async fn collect_image_versions(&self, config: &Config, snapshot: &mut Snapshot) {
        let images = config
            .repositories
            .iter()
            .filter_map(|entry| entry.image.as_deref())
            .filter_map(|image| Some((image, image_path(image)?)))
            .collect::<BTreeSet<_>>();

        for (image, path) in images {
            let source = format!("{IMAGE_SOURCE}{image}");

            match self.newest_image_version(path).await {
                Ok(version) => {
                    record(snapshot, &source, true);
                    snapshot
                        .image_versions
                        .extend(version.map(|version| (image.to_owned(), version)));
                }
                Err(error) => record_status(snapshot, &source, error.source_status()),
            }
        }
    }

    /// The registry sorts its list by age or by name, so every page has to be read.
    async fn newest_image_version(&self, path: &str) -> Result<Option<String>, CollectorError> {
        let access: Access = self
            .registry_document(
                self.client
                    .get(format!("{}/token", self.image_registry))
                    .query(&[
                        ("service", "ghcr.io"),
                        ("scope", &format!("repository:{path}:pull")),
                    ]),
            )
            .await?;
        let mut token = HeaderValue::from_str(&format!("Bearer {}", access.token))
            .map_err(|_| invalid_list())?;
        token.set_sensitive(true);

        let size = PAGE_SIZE.to_string();
        let mut newest: Option<([u32; 4], String)> = None;
        let mut last: Option<String> = None;

        for _ in 0..MAX_PAGES {
            let mut request = self
                .client
                .get(format!("{}/v2/{path}/tags/list", self.image_registry))
                .header(AUTHORIZATION, token.clone())
                .query(&[("n", &size)]);

            if let Some(last) = &last {
                request = request.query(&[("last", last)]);
            }

            let page: TagList = self.registry_document(request).await?;
            let tags = page.tags.unwrap_or_default();

            if page.name != path || tags.iter().any(|tag| !valid_tag(tag)) {
                return Err(invalid_list());
            }

            let full = tags.len() >= PAGE_SIZE;
            let next = tags.last().cloned();

            for tag in tags {
                if let Some(version) = image_version(&tag)
                    && newest.as_ref().is_none_or(|(best, _)| version > *best)
                {
                    newest = Some((version, tag));
                }
            }

            if !full {
                return Ok(newest.map(|(_, tag)| tag));
            }

            if next == last {
                return Err(invalid_list());
            }

            last = next;
        }

        // An incomplete list cannot prove which version is the newest.
        Err(invalid_list())
    }

    async fn registry_document<T: DeserializeOwned>(
        &self,
        request: reqwest::RequestBuilder,
    ) -> Result<T, CollectorError> {
        let response = send_read_request(request.header(ACCEPT, "application/json")).await?;

        if response.status() != StatusCode::OK {
            return Err(CollectorError::Http {
                status: response.status(),
            });
        }

        let body = bounded_body(response, MAX_LIST_BYTES).await?;

        serde_json::from_slice(&body).map_err(|_| invalid_list())
    }
}

fn valid_tag(tag: &str) -> bool {
    (1..=MAX_TAG_BYTES).contains(&tag.len())
        && tag
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
}

fn invalid_list() -> CollectorError {
    CollectorError::Response("invalid container registry evidence".into())
}
