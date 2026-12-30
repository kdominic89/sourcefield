//! Public-shaped responses, always served by the bounded transport fixture.

use super::{DistributionMember, Failure, Provider, Selection, Transport, Value, fetch};
use Provider::*;
use serde_json::json;

const SHA: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

async fn run(
    provider: Provider,
    name: &str,
    selector: &str,
    target: Option<&str>,
    bodies: Vec<String>,
) -> (Result<Selection, Failure>, Vec<String>) {
    let member = DistributionMember {
        name: name.into(),
        selectors: vec![selector.into()],
        target: target.map(str::to_owned),
        ..Default::default()
    };
    let responses = bodies
        .into_iter()
        .map(|body| {
            if body.is_empty() {
                (404, Default::default(), vec![])
            } else {
                (200, Default::default(), body.into_bytes())
            }
        })
        .collect();
    let ctx = Transport::fixture(provider, responses);
    let result = fetch(&ctx, provider, &member, selector, &mut Default::default()).await;

    (result, ctx.requests())
}

fn cargo_index(name: &str, yank: bool) -> String {
    [("2.0.0-rc.1", yank), ("1.1.0", true), ("1.0.0", yank)]
        .map(|(version, yanked)| {
            json!({
                "name": name, "vers": version, "cksum": SHA, "yanked": yanked
            })
            .to_string()
        })
        .join("\n")
}

fn cargo_release(version: &str, digest: &str) -> String {
    json!({"version":{"crate":"kit", "num": version, "checksum": digest, "yanked":false}})
        .to_string()
}

#[tokio::test]
async fn cargo_reads_sparse_path_and_excludes_yanked_stable() {
    let docs = vec![cargo_index("kit", false), cargo_release("1.0.0", SHA)];

    let (release, urls) = run(CratesIo, "kit", "latest", None, docs).await;

    let release = release.unwrap();
    assert_eq!(release.version, "1.0.0");
    assert_eq!(release.facts.digest, Some(format!("sha256:{SHA}")));
    assert_eq!(urls[0], "https://index.crates.io/3/k/kit");
}

#[tokio::test]
async fn cargo_prerelease_requires_opt_in() {
    let docs = vec![cargo_index("kit", false), cargo_release("2.0.0-rc.1", SHA)];

    let (release, _) = run(CratesIo, "kit", "prerelease", None, docs).await;

    assert_eq!(release.unwrap().version, "2.0.0-rc.1");
}

#[tokio::test]
async fn cargo_uses_conclusive_failure_for_yanks_or_conflicting_evidence() {
    for (docs, expected) in [
        (vec![cargo_index("kit", true)], Failure::Withdrawn),
        (vec![cargo_index("other", false)], Failure::Invalid),
        (
            vec![
                cargo_index("kit", false),
                cargo_release("1.0.0", &"f".repeat(64)),
            ],
            Failure::Invalid,
        ),
    ] {
        let (release, _) = run(CratesIo, "kit", "latest", None, docs).await;

        assert_eq!(release.unwrap_err(), expected);
    }
}

fn python_history(legacy: &str, advertised: &[&str]) -> Value {
    let file = |name| json!({"filename": name, "hashes":{"sha256":SHA}});

    json!({
        "name":"example.kit",
        "versions": advertised,
        "files":[file(legacy), file("example_kit-2.0.tar.gz")]
    })
}

#[tokio::test]
async fn python_ignores_historic_build_suffixes_without_inventing_post_releases() {
    // Arrange
    let index = python_history("example_kit-1.0.2-2.tar.gz", &["1.0.2", "2.0"]);

    // Act
    let (release, _) = run(PyPi, "example-kit", "latest", None, vec![index.to_string()]).await;

    // Assert
    assert_eq!(release.unwrap().version, "2.0");
}

#[tokio::test]
async fn python_does_not_promote_an_unlisted_post_release_to_an_exact_match() {
    // Arrange
    let index = python_history("example-kit-2.0-1.tar.gz", &["2.0"]);

    // Act
    let (release, _) = run(
        PyPi,
        "example-kit",
        "2.0.post1",
        None,
        vec![index.to_string()],
    )
    .await;

    // Assert
    assert_eq!(release.unwrap_err(), Failure::Missing);
}

#[tokio::test]
async fn python_combines_post_release_wheels_and_source_under_the_index_spelling() {
    // Arrange
    let mut index = python_history("example-kit-3.1.26-1.tar.gz", &["2.0", "3.1.26-1"]);
    index["files"].as_array_mut().unwrap().push(json!({
        "filename":"example_kit-3.1.26.post1-py3-none-any.whl", "hashes":{"sha256":SHA}
    }));

    // Act
    let (release, _) = run(PyPi, "example-kit", "latest", None, vec![index.to_string()]).await;

    // Assert
    let release = release.unwrap();
    assert_eq!(release.version, "3.1.26-1");
    assert_eq!(
        release.facts.artifacts,
        [
            "example-kit-3.1.26-1.tar.gz",
            "example_kit-3.1.26.post1-py3-none-any.whl"
        ]
    );
}

#[tokio::test]
async fn python_resolves_exact_post_aliases_in_both_directions() {
    // Arrange
    let cases = [("1.2-3", "1.2.post3"), ("1.2.post3", "1.2-3")];

    for (selector, listed) in cases {
        let index = python_history("example-kit-1.2-3.zip", &[listed, "2.0"]);

        // Act
        let (release, _) = run(PyPi, "example-kit", selector, None, vec![index.to_string()]).await;

        // Assert
        assert_eq!(release.unwrap().version, listed);
    }
}

#[tokio::test]
async fn python_refuses_two_advertised_spellings_for_one_post_release() {
    // Arrange
    let index = python_history("example-kit-3.1-2.tar.gz", &["3.1-2", "3.1.post2", "2.0"]);

    // Act
    let (release, _) = run(PyPi, "example-kit", "latest", None, vec![index.to_string()]).await;

    // Assert
    assert_eq!(release.unwrap_err(), Failure::Invalid);
}

#[tokio::test]
async fn python_does_not_assign_a_build_suffix_to_the_base_release() {
    // Arrange
    let index = python_history("example_kit-2.0-1.tar.gz", &["2.0"]);

    // Act
    let (release, _) = run(PyPi, "example-kit", "2.0", None, vec![index.to_string()]).await;

    // Assert
    assert_eq!(release.unwrap().facts.artifacts, ["example_kit-2.0.tar.gz"]);
}

#[tokio::test]
async fn python_never_uses_a_yanked_post_release_under_another_spelling() {
    // Arrange
    let mut index = python_history("example_kit-1.2.post3-py3-none-any.whl", &["1.2-3", "2.0"]);
    index["files"][0]["yanked"] = json!(true);

    // Act
    let (release, _) = run(PyPi, "example-kit", "1.2-3", None, vec![index.to_string()]).await;

    // Assert
    assert_eq!(release.unwrap_err(), Failure::Withdrawn);
}

/// A historic file must not supply artifacts or change either selection policy.
async fn assert_public_file_only(filename: &str, listed: &[&str], selector: &str) {
    // Arrange
    let page = python_history(filename, listed);

    // Act
    let (result, _) = run(PyPi, "example-kit", selector, None, vec![page.to_string()]).await;

    // Assert
    let selected = result.unwrap();
    assert_eq!(selected.version, "2.0");
    assert_eq!(selected.facts.artifacts, ["example_kit-2.0.tar.gz"]);
}

/// Exercise both exact and floating selection against a Python 3.12 target.
async fn python_target(index: Value, selector: &str) -> Result<Selection, Failure> {
    run(
        PyPi,
        "example-kit",
        selector,
        Some("3.12"),
        vec![index.to_string()],
    )
    .await
    .0
}

#[tokio::test]
async fn python_malformed_metadata_does_not_demote_the_latest_release() {
    // Arrange
    let mut index = python_history("example_kit-3.0.tar.gz", &["2.0", "3.0"]);
    index["files"][0]["requires-python"] = json!(">=3.6.*");

    // Act
    let release = python_target(index, "latest").await;

    // Assert
    assert_eq!(release.unwrap().version, "3.0");
}

#[tokio::test]
async fn python_legacy_requirement_does_not_block_a_different_pin() {
    // Arrange
    let mut index = python_history("example_kit-1.0.tar.gz", &["1.0", "2.0"]);
    index["files"][0]["requires-python"] = json!(">= '2.7'");

    // Act
    let release = python_target(index, "2.0").await;

    // Assert
    assert_eq!(release.unwrap().facts.artifacts, ["example_kit-2.0.tar.gz"]);
}

#[tokio::test]
async fn python_trailing_comma_does_not_admit_an_incompatible_pin() {
    // Arrange
    let mut index = python_history("example_kit-3.0.tar.gz", &["2.0", "3.0"]);
    index["files"][0]["requires-python"] = json!(">=3.13,");

    // Act
    let release = python_target(index, "3.0").await;

    // Assert
    assert_eq!(release.unwrap_err(), Failure::Missing);
}

#[tokio::test]
async fn python_invalid_metadata_cannot_restore_a_yanked_file() {
    // Arrange
    let mut index = python_history("example_kit-3.0.tar.gz", &["2.0", "3.0"]);
    index["files"][0]["requires-python"] = json!(">=3.6.*");
    index["files"][0]["yanked"] = json!(true);

    // Act
    let release = python_target(index, "3.0").await;

    // Assert
    assert_eq!(release.unwrap_err(), Failure::Withdrawn);
}

#[tokio::test]
async fn python_non_text_requirement_is_a_schema_error() {
    // Arrange
    let mut index = python_history("example_kit-3.0.tar.gz", &["2.0", "3.0"]);
    index["files"][0]["requires-python"] = json!(false);

    // Act
    let release = python_target(index, "latest").await;

    // Assert
    assert_eq!(release.unwrap_err(), Failure::Invalid);
}

#[tokio::test]
async fn python_legacy_comma_tags_cannot_block_a_stable_release() {
    let wheel = "example_kit-0.0b0-py27,py36,py37-none-any.whl";

    assert_public_file_only(wheel, &["0.0b0", "2.0"], "latest").await;
}

#[tokio::test]
async fn python_unsupported_tags_do_not_contribute_files_to_an_eligible_pin() {
    // Arrange
    let mut index = python_history("example_kit-2.0-py3,py312-none-any.whl", &["2.0"]);
    index["files"][0]["hashes"] = json!({});

    // Act
    let release = python_target(index, "2.0").await;

    // Assert
    assert_eq!(release.unwrap().facts.artifacts, ["example_kit-2.0.tar.gz"]);
}

#[tokio::test]
async fn python_unsupported_wheel_alone_cannot_satisfy_an_exact_pin() {
    // Arrange
    let index = python_history("example_kit-3.0-py3,py312-none-any.whl", &["2.0", "3.0"]);

    // Act
    let release = python_target(index, "3.0").await;

    // Assert
    assert_eq!(release.unwrap_err(), Failure::Missing);
}

#[tokio::test]
async fn python_ignores_local_wheels_even_if_the_index_lists_them() {
    assert_public_file_only(
        "example_kit-15.3.0+fix-cp27-cp27m-win32.whl",
        &["2.0", "15.3.0+fix"],
        "latest",
    )
    .await;
}

#[tokio::test]
async fn python_accepts_wheels_with_a_numbered_build_tag() {
    // Arrange
    let wheel = "example_kit-3.0-1build-cp311-none-any.whl";
    let page = python_history(wheel, &["2.0", "3.0"]);

    // Act
    let (result, _) = run(
        PyPi,
        "example-kit",
        "latest",
        Some("3.11"),
        vec![page.to_string()],
    )
    .await;

    // Assert
    let selected = result.unwrap();
    assert_eq!(selected.version, "3.0");
    assert_eq!(selected.facts.artifacts, [wheel]);
}

#[tokio::test]
async fn python_does_not_promote_a_malformed_wheel() {
    assert_public_file_only(
        "example_kit-3.0-build-cp311-none-any.whl",
        &["2.0", "3.0"],
        "latest",
    )
    .await;
}

#[tokio::test]
async fn python_without_versions_skips_local_files_before_hash_validation() {
    // Arrange
    let mut page = python_history("example_kit-3.0+build.tar.gz", &[]);
    page.as_object_mut().unwrap().remove("versions");
    page["files"][0]["hashes"] = Value::Null;

    // Act
    let (result, _) = run(PyPi, "example-kit", "latest", None, vec![page.to_string()]).await;

    // Assert
    assert_eq!(result.unwrap().facts.artifacts, ["example_kit-2.0.tar.gz"]);
}

#[tokio::test]
async fn python_without_versions_cannot_resolve_ambiguous_archive_names() {
    // Arrange
    let mut page = python_history("example-kit-3.0-1.tar.gz", &[]);
    page.as_object_mut().unwrap().remove("versions");

    // Act
    let (result, _) = run(
        PyPi,
        "example-kit",
        "3.0.post1",
        None,
        vec![page.to_string()],
    )
    .await;

    // Assert
    assert_eq!(result.unwrap_err(), Failure::Missing);
}

#[tokio::test]
async fn python_accepts_the_full_release_after_a_normalized_project_name() {
    // Arrange
    let archive = "Example..__kit-3.0-rc1.tar.gz";
    let page = python_history(archive, &["3.0-rc1", "2.0"]);

    // Act
    let (result, _) = run(
        PyPi,
        "example-kit",
        "prerelease",
        None,
        vec![page.to_string()],
    )
    .await;

    // Assert
    assert_eq!(result.unwrap().facts.artifacts, [archive]);
}

#[tokio::test]
async fn python_never_attaches_local_builds_to_public_pins() {
    assert_public_file_only("example_kit-2.0+local-py3-none-any.whl", &["2.0"], "2.0").await;
}

#[tokio::test]
async fn python_skips_archives_with_platform_suffixes_after_dev_releases() {
    assert_public_file_only(
        "example-kit-2.2.0-dev.linux-x86_64.tar.gz",
        &["2.0", "2.2.0-dev"],
        "latest",
    )
    .await;
}

#[tokio::test]
async fn python_skips_archives_with_multiple_platform_components() {
    assert_public_file_only(
        "Example_Kit-0.0.1.macosx-10.4-i386.tar.gz",
        &["0.0.1", "2.0"],
        "2.0",
    )
    .await;
}

#[tokio::test]
async fn python_does_not_infer_a_release_from_an_unknown_suffix() {
    assert_public_file_only(
        "example-kit-2.0.site-build-71-preview.zip",
        &["2.0", "71"],
        "latest",
    )
    .await;
}

#[tokio::test]
async fn python_drops_foreign_wheels_for_the_requested_version() {
    assert_public_file_only("other-2.0-py3-none-any.whl", &["2.0"], "2.0").await;
}

#[tokio::test]
async fn python_cannot_use_an_unrelated_file_as_the_only_evidence_for_a_pin() {
    // Arrange
    let index = python_history("other-3.0.tar.gz", &["2.0", "3.0"]);

    // Act
    let (release, _) = run(PyPi, "example-kit", "3.0", None, vec![index.to_string()]).await;

    // Assert
    assert_eq!(release.unwrap_err(), Failure::Missing);
}

#[tokio::test]
async fn python_ignores_hashes_only_for_unassignable_files() {
    // Arrange
    let mut index = python_history("example_kit-3.0.tar.gz", &["2.0"]);
    index["files"][0]["hashes"] = Value::Null;

    // Act
    let (release, _) = run(PyPi, "example-kit", "latest", None, vec![index.to_string()]).await;

    // Assert
    assert_eq!(release.unwrap().version, "2.0");
}

#[tokio::test]
async fn python_cannot_fall_back_to_an_older_release_on_a_bad_hash() {
    // Arrange
    let mut index = python_history("example_kit-3.0.tar.gz", &["2.0", "3.0"]);
    index["files"][0]["hashes"]["sha256"] = json!("invalid");

    // Act
    let (release, _) = run(PyPi, "example-kit", "latest", None, vec![index.to_string()]).await;

    // Assert
    assert_eq!(release.unwrap_err(), Failure::Invalid);
}

#[tokio::test]
async fn python_rejects_an_index_for_another_project_even_with_matching_filenames() {
    // Arrange
    let mut index = python_history("example_kit-1.0.tar.gz", &["1.0", "2.0"]);
    index["name"] = json!("other");

    // Act
    let (release, _) = run(PyPi, "example-kit", "2.0", None, vec![index.to_string()]).await;

    // Assert
    assert_eq!(release.unwrap_err(), Failure::Invalid);
}

#[tokio::test]
async fn python_empty_inventory_cannot_be_replaced_by_filename_guesses() {
    // Arrange
    let index = python_history("example_kit-1.0.tar.gz", &[]);

    // Act
    let (release, _) = run(PyPi, "example-kit", "latest", None, vec![index.to_string()]).await;

    // Assert
    assert_eq!(release.unwrap_err(), Failure::Missing);
}

#[tokio::test]
async fn python_local_pins_are_rejected_before_fetching_the_index() {
    // Arrange
    let selector = "2.0+local";

    // Act
    let (release, requests) = run(PyPi, "example-kit", selector, None, vec![]).await;

    // Assert
    assert_eq!(release.unwrap_err(), Failure::Invalid);
    assert!(requests.is_empty());
}

#[tokio::test]
async fn python_requires_the_full_project_name_for_post_releases() {
    assert_public_file_only(
        "example-kit-tools-1.0-1.tar.gz",
        &["1.0.post1", "2.0"],
        "latest",
    )
    .await;
}

#[tokio::test]
async fn python_cannot_guess_the_release_from_the_final_number() {
    assert_public_file_only("example-kit-1-2.tar.gz", &["2", "2.0"], "latest").await;
}

#[tokio::test]
async fn python_ignores_historical_versions_outside_pep440() {
    // Arrange
    let index = python_history("example_kit-2004d.tar.gz", &["2004d", "2.0"]);

    // Act
    let (release, _) = run(PyPi, "example-kit", "latest", None, vec![index.to_string()]).await;

    // Assert
    let release = release.unwrap();
    assert_eq!(release.version, "2.0");
    assert_eq!(release.facts.artifacts, ["example_kit-2.0.tar.gz"]);
}

#[tokio::test]
async fn python_skips_legacy_archive_suffixes_for_a_pinned_release() {
    // Arrange
    let mut index = python_history("example-kit-0.1-bulbasaur.zip", &["0.1-bulbasaur", "2.0"]);
    index["files"].as_array_mut().unwrap().push(json!({
        "filename":"Example_Kit-1.0-rc1.tar.gz", "hashes":{"sha256":SHA}
    }));

    // Act
    let (release, _) = run(PyPi, "example-kit", "2.0", None, vec![index.to_string()]).await;

    // Assert
    assert_eq!(release.unwrap().facts.artifacts, ["example_kit-2.0.tar.gz"]);
}

#[tokio::test]
async fn python_does_not_require_a_version_alias_for_an_unselected_archive() {
    // Arrange
    let index = python_history("example_kit-1.3.tar.gz", &["1.3.0", "2.0"]);

    // Act
    let (release, _) = run(PyPi, "example-kit", "latest", None, vec![index.to_string()]).await;

    // Assert
    assert_eq!(release.unwrap().version, "2.0");
}

#[tokio::test]
async fn python_cannot_pin_an_unadvertised_file_even_with_other_valid_releases() {
    // Arrange
    let index = python_history("example_kit-1.3.tar.gz", &["1.3.0", "2.0"]);

    // Act
    let (release, _) = run(PyPi, "example-kit", "1.3", None, vec![index.to_string()]).await;

    // Assert
    assert_eq!(release.unwrap_err(), Failure::Missing);
}

#[tokio::test]
async fn python_rejects_conflicting_hashes_for_one_artifact() {
    // Arrange
    let mut index = python_history("example_kit-2.0.tar.gz", &["2.0"]);
    index["files"][0]["hashes"]["sha256"] = json!("d".repeat(64));

    // Act
    let (release, _) = run(PyPi, "example-kit", "latest", None, vec![index.to_string()]).await;

    // Assert
    assert_eq!(release.unwrap_err(), Failure::Invalid);
}

#[tokio::test]
async fn python_excludes_foreign_prefix_matches_from_exact_selection() {
    assert_public_file_only("example-kit-tools-1.0.tar.gz", &["1.0", "2.0"], "2.0").await;
}

#[tokio::test]
async fn python_excludes_foreign_numeric_project_suffixes() {
    assert_public_file_only("example-kit-1-v1.0.tar.gz", &["v1.0", "2.0"], "latest").await;
}

#[tokio::test]
async fn python_never_uses_an_unorderable_version_as_an_exact_selector() {
    // Arrange
    let index = python_history("example_kit-2004d.tar.gz", &["2004d", "2.0"]);

    // Act
    let (release, urls) = run(PyPi, "example-kit", "2004d", None, vec![index.to_string()]).await;

    // Assert
    assert_eq!(release.unwrap_err(), Failure::Invalid);
    assert!(urls.is_empty());
}

fn python_index(project: &str, yanked: bool) -> String {
    let file = |suffix: &str, yank: bool| {
        json!({
            "filename": format!("{project}-{suffix}"),"hashes":{"sha256":SHA},
            "yanked": yank, "requires-python":">=3.10,!=3.12.*"
        })
    };
    json!({"name":"example.kit","files":[
        file("1.0.tar.gz", false), file("2.0rc1.tar.gz", false),
        file("1.0.post1-py3-none-any.whl", yanked), file("1.0.post1.tar.gz", true),
        file("1.0.post1-py3-none-any.whl", yanked)
    ]})
    .to_string()
}

#[tokio::test]
async fn python_keeps_one_compatible_wheel_and_normalizes_project_aliases() {
    let docs = vec![python_index("example_kit", false)];

    let (release, urls) = run(PyPi, "Example_Kit", "latest", Some("3.11"), docs).await;

    let release = release.unwrap();
    assert_eq!(release.version, "1.0.post1");
    assert_eq!(
        release.facts.artifacts,
        ["example_kit-1.0.post1-py3-none-any.whl"]
    );
    assert_eq!(urls, ["https://pypi.org/simple/example-kit/"]);
}

#[tokio::test]
async fn python_applies_yanks_before_pep440_ordering() {
    let docs = vec![python_index("example_kit", true)];

    let (release, _) = run(PyPi, "example-kit", "latest", None, docs).await;

    assert_eq!(release.unwrap().version, "1.0");
}

#[tokio::test]
async fn python_explicit_prerelease_accepts_rc() {
    let docs = vec![python_index("example_kit", false)];

    let (release, _) = run(PyPi, "example-kit", "prerelease", None, docs).await;

    assert_eq!(release.unwrap().version, "2.0rc1");
}

#[tokio::test]
async fn python_rejects_foreign_or_incompatible_distribution_files() {
    for (name, target, failure) in [
        ("other", "3.11", Failure::Invalid),
        ("example_kit", "3.12", Failure::Missing),
    ] {
        let docs = vec![python_index(name, false)];

        let (release, _) = run(PyPi, "example-kit", "latest", Some(target), docs).await;

        assert_eq!(release.unwrap_err(), failure);
    }
}

const MODULE: &str = "example.com/Kit/v2";

#[tokio::test]
async fn go_applies_head_retractions_before_selecting_and_checks_the_winner() {
    let docs = vec![
        "v2.0.0\nv2.1.0\nv2.2.0".into(),
        format!("module {MODULE}\nretract (\n [v2.1.0, v2.2.0] // bad\n)"),
        format!("module {MODULE}"),
        json!({"Version":"v2.0.0"}).to_string(),
    ];

    let (release, urls) = run(GoModules, MODULE, "latest", None, docs).await;

    assert_eq!(release.unwrap().version, "v2.0.0");
    assert_eq!(
        urls[0],
        "https://proxy.golang.org/example.com/!kit/v2/@v/list"
    );
    assert!(urls[1].ends_with("/v2.2.0.mod"));
    assert!(urls[2].ends_with("/v2.0.0.mod"));
}

#[tokio::test]
async fn go_keeps_a_pinned_pseudo_version_on_the_base_module() {
    let pin = "v0.0.0-20240101010203-0123456789ab";
    let module = "module example.com/Kit";
    let docs = vec![
        "v1.0.0".into(),
        module.into(),
        module.into(),
        json!({"Version":pin}).to_string(),
    ];

    let (release, _) = run(GoModules, "example.com/Kit", pin, None, docs).await;

    assert_eq!(release.unwrap().version, pin);
}

#[tokio::test]
async fn go_rejects_wrong_module_major_and_info_version() {
    for docs in [
        vec!["v1.0.0".into()],
        vec!["v2.0.0".into(), "module example.com/kit/v2".into()],
        vec![
            "v2.0.0".into(),
            format!("module {MODULE}"),
            json!({"Version":"v2.1.0"}).to_string(),
        ],
    ] {
        let (release, _) = run(GoModules, MODULE, "latest", None, docs).await;

        assert_eq!(release.unwrap_err(), Failure::Invalid);
    }
}

const BASE: &str = "example.com/kit";
const MIXED: &str = "v2.0.0+incompatible\nv1.0.0\nv2.0.3+incompatible";
const MODULAR: &str = "module example.com/kit\ngo 1.20\n";
const SYNTHETIC: &str = "module example.com/kit\n";

#[tokio::test]
async fn go_uses_the_modular_authority_before_ranking_legacy_tags() {
    // Arrange
    let docs = vec![
        MIXED.into(),
        MODULAR.into(),
        json!({"Version":"v1.0.0"}).to_string(),
    ];

    // Act
    let (release, urls) = run(GoModules, BASE, "latest", None, docs).await;

    // Assert
    assert_eq!(release.unwrap().version, "v1.0.0");
    assert_eq!(urls.len(), 3);
    assert!(urls[1].ends_with("/v1.0.0.mod"));
}

#[tokio::test]
async fn go_uses_exact_legacy_file_bytes_instead_of_trimming_directives() {
    // Arrange
    let docs = vec![
        MIXED.into(),
        format!("{SYNTHETIC}\n"),
        json!({"Version":"v1.0.0"}).to_string(),
    ];

    // Act
    let (release, _) = run(GoModules, BASE, "latest", None, docs).await;

    // Assert
    assert_eq!(release.unwrap().version, "v1.0.0");
}

#[tokio::test]
async fn go_keeps_incompatible_releases_for_a_synthetic_module() {
    // Arrange
    let docs = vec![
        MIXED.into(),
        SYNTHETIC.into(),
        SYNTHETIC.into(),
        json!({"Version":"v2.0.3+incompatible"}).to_string(),
    ];

    // Act
    let (release, urls) = run(GoModules, BASE, "latest", None, docs).await;

    // Assert
    assert_eq!(release.unwrap().version, "v2.0.3+incompatible");
    assert_eq!(urls.len(), 4);
    assert!(urls[1].ends_with("/v1.0.0.mod"));
    assert!(urls[2].ends_with("/v2.0.3+incompatible.mod"));
}

#[tokio::test]
async fn go_accepts_an_explicit_unwithdrawn_legacy_pin_despite_a_modular_head() {
    // Arrange
    let docs = vec![
        MIXED.into(),
        MODULAR.into(),
        SYNTHETIC.into(),
        json!({"Version":"v2.0.0+incompatible"}).to_string(),
    ];

    // Act
    let (release, _) = run(GoModules, BASE, "v2.0.0+incompatible", None, docs).await;

    // Assert
    assert_eq!(release.unwrap().version, "v2.0.0+incompatible");
}

#[tokio::test]
async fn go_range_retraction_beats_an_explicit_legacy_pin() {
    // Arrange
    let docs = vec![
        MIXED.into(),
        format!("{MODULAR}retract [v2.0.0+incompatible, v2.0.3+incompatible]\n"),
    ];

    // Act
    let (release, urls) = run(GoModules, BASE, "v2.0.3+incompatible", None, docs).await;

    // Assert
    assert_eq!(release.unwrap_err(), Failure::Withdrawn);
    assert_eq!(urls.len(), 2);
    assert!(urls[1].ends_with("/v1.0.0.mod"));
}

#[tokio::test]
async fn go_probes_the_highest_compatible_prerelease_before_reading_stable_retractions() {
    // Arrange
    let docs = vec![
        format!("{MIXED}\nv1.1.0-rc.1"),
        MODULAR.into(),
        format!("{MODULAR}retract v2.0.3+incompatible\n"),
        json!({"Version":"v1.0.0"}).to_string(),
    ];

    // Act
    let (release, urls) = run(GoModules, BASE, "latest", None, docs).await;

    // Assert
    assert_eq!(release.unwrap().version, "v1.0.0");
    assert_eq!(urls.len(), 4);
    assert!(urls[1].ends_with("/v1.1.0-rc.1.mod"));
    assert!(urls[2].ends_with("/v1.0.0.mod"));
}

#[tokio::test]
async fn go_rechecks_compatibility_after_the_authority_retracts_itself() {
    // Arrange
    let docs = vec![
        format!("{MIXED}\nv1.1.0"),
        format!("{MODULAR}retract v1.1.0\n"),
        SYNTHETIC.into(),
        SYNTHETIC.into(),
        json!({"Version":"v2.0.3+incompatible"}).to_string(),
    ];

    // Act
    let (release, urls) = run(GoModules, BASE, "latest", None, docs).await;

    // Assert
    assert_eq!(release.unwrap().version, "v2.0.3+incompatible");
    assert!(urls[1].ends_with("/v1.1.0.mod"));
    assert!(urls[2].ends_with("/v1.0.0.mod"));
    assert!(urls[3].ends_with("/v2.0.3+incompatible.mod"));
}

#[tokio::test]
async fn go_keeps_a_compatible_prerelease_when_no_compatible_stable_tag_exists() {
    // Arrange
    let docs = vec![
        "v1.0.0-rc.1\nv2.0.0+incompatible".into(),
        MODULAR.into(),
        json!({"Version":"v1.0.0-rc.1"}).to_string(),
    ];

    // Act
    let (release, _) = run(GoModules, BASE, "latest", None, docs).await;

    // Assert
    assert_eq!(release.unwrap().version, "v1.0.0-rc.1");
}

#[tokio::test]
async fn go_preserves_a_legacy_only_history() {
    // Arrange
    let docs = vec![
        "v2.0.0+incompatible".into(),
        SYNTHETIC.into(),
        json!({"Version":"v2.0.0+incompatible"}).to_string(),
    ];

    // Act
    let (release, _) = run(GoModules, BASE, "latest", None, docs).await;

    // Assert
    assert_eq!(release.unwrap().version, "v2.0.0+incompatible");
}

#[tokio::test]
async fn go_renamed_authority_does_not_invalidate_an_older_matching_pin() {
    // Arrange
    let docs = vec![
        "v1.0.0\nv1.1.0".into(),
        "module example.com/replacement".into(),
        MODULAR.into(),
        json!({"Version":"v1.0.0"}).to_string(),
    ];

    // Act
    let (release, _) = run(GoModules, BASE, "v1.0.0", None, docs).await;

    // Assert
    assert_eq!(release.unwrap().version, "v1.0.0");
}

#[tokio::test]
async fn go_renamed_authority_can_still_retract_an_old_pin() {
    // Arrange
    let docs = vec![
        "v1.0.0\nv1.1.0".into(),
        "module example.com/replacement\nretract v1.0.0".into(),
    ];

    // Act
    let (release, urls) = run(GoModules, BASE, "v1.0.0", None, docs).await;

    // Assert
    assert_eq!(release.unwrap_err(), Failure::Withdrawn);
    assert_eq!(urls.len(), 2);
}

#[tokio::test]
async fn go_renamed_selected_tag_cannot_borrow_the_authority_identity() {
    // Arrange
    let docs = vec![
        "v1.0.0\nv1.1.0".into(),
        MODULAR.into(),
        "module example.com/replacement".into(),
        json!({"Version":"v1.0.0"}).to_string(),
    ];

    // Act
    let (release, urls) = run(GoModules, BASE, "v1.0.0", None, docs).await;

    // Assert
    assert_eq!(release.unwrap_err(), Failure::Invalid);
    assert_eq!(urls.len(), 3);
}

#[tokio::test]
async fn go_legacy_gopkg_v1_pseudo_pin_keeps_the_exact_proxy_identity() {
    // Arrange
    let pin = "v0.0.0-20201130134442-10cb98267c6c";
    let name = "gopkg.in/check.v1";
    let docs = vec![
        "v1.0.0".into(),
        format!("module {name}"),
        format!("module {name}"),
        json!({"Version":pin}).to_string(),
    ];

    // Act
    let (release, urls) = run(GoModules, name, pin, None, docs).await;

    // Assert
    assert_eq!(release.unwrap().version, pin);
    assert!(urls[2].ends_with(&format!("/{pin}.mod")));
}

#[tokio::test]
async fn go_retraction_head_cannot_declare_multiple_module_paths() {
    // Arrange
    let docs = vec![
        "v1.0.0\nv1.1.0".into(),
        format!("{MODULAR}module example.com/renamed"),
        MODULAR.into(),
        json!({"Version":"v1.0.0"}).to_string(),
    ];

    // Act
    let (release, urls) = run(GoModules, BASE, "v1.0.0", None, docs).await;

    // Assert
    assert_eq!(release.unwrap_err(), Failure::Invalid);
    assert_eq!(urls.len(), 2);
}

#[tokio::test]
async fn go_rejects_malformed_authority_even_if_the_pin_is_older() {
    // Arrange
    let docs = vec![
        "v1.0.0\nv1.1.0".into(),
        "module ../outside\nretract v1.0.0".into(),
    ];

    // Act
    let (release, _) = run(GoModules, BASE, "v1.0.0", None, docs).await;

    // Assert
    assert_eq!(release.unwrap_err(), Failure::Invalid);
}

#[tokio::test]
async fn go_hides_a_legacy_prerelease_when_the_compatible_head_has_a_module_file() {
    // Arrange
    let docs = vec!["v2.0.0-rc.1+incompatible\nv1.0.0".into(), MODULAR.into()];

    // Act
    let (release, urls) = run(GoModules, BASE, "prerelease", None, docs).await;

    // Assert
    assert_eq!(release.unwrap_err(), Failure::Missing);
    assert_eq!(urls.len(), 2);
}

#[tokio::test]
async fn go_does_not_infer_synthetic_metadata_when_the_compatibility_probe_is_missing() {
    // Arrange
    let docs = vec![MIXED.into(), String::new()];

    // Act
    let (release, urls) = run(GoModules, BASE, "latest", None, docs).await;

    // Assert
    assert_eq!(release.unwrap_err(), Failure::Missing);
    assert_eq!(urls.len(), 2);
    assert!(urls[1].ends_with("/v1.0.0.mod"));
}

#[tokio::test]
async fn go_retraction_metadata_does_not_disqualify_the_entire_module() {
    let docs = vec![
        "v0.0.7\nv0.0.13".into(),
        format!("{MODULAR}retract [v0.0.7+incompatible, v0.0.7+incompatible]\n"),
        json!({"Version":"v0.0.13"}).to_string(),
    ];

    let (release, _) = run(GoModules, BASE, "latest", None, docs).await;

    assert_eq!(release.unwrap().version, "v0.0.13");
}

#[tokio::test]
async fn go_retraction_metadata_cannot_hide_a_withdrawn_pin() {
    let docs = vec![
        "v0.0.7\nv0.0.13".into(),
        format!("{MODULAR}retract v0.0.7+incompatible\n"),
    ];

    let (release, urls) = run(GoModules, BASE, "v0.0.7", None, docs).await;

    assert_eq!(release.unwrap_err(), Failure::Withdrawn);
    assert_eq!(urls.len(), 2);
}

#[tokio::test]
async fn go_ignores_unreadable_directives_when_selecting_latest() {
    let docs = vec![
        "v1.0.0\nv1.1.0\nv1.2.0".into(),
        format!("{MODULAR}retract [v1.1.0, v1.0.0]\nretract [v1.2.0]\nretract nonsense\nretract\n"),
        json!({"Version":"v1.2.0"}).to_string(),
    ];

    let (release, _) = run(GoModules, BASE, "latest", None, docs).await;

    assert_eq!(release.unwrap().version, "v1.2.0");
}

#[tokio::test]
async fn go_bad_block_entries_do_not_cancel_valid_retractions() {
    let docs = vec![
        "v1.0.0\nv1.1.0\nv1.2.0".into(),
        format!("{MODULAR}retract (\n [broken]\n v1.2.0\n [v1.1.0,]\n)\n"),
        MODULAR.into(),
        json!({"Version":"v1.1.0"}).to_string(),
    ];

    let (release, urls) = run(GoModules, BASE, "latest", None, docs).await;

    assert_eq!(release.unwrap().version, "v1.1.0");
    assert!(urls[2].ends_with("/v1.1.0.mod"));
}

#[tokio::test]
async fn go_quoted_intervals_keep_both_endpoints_despite_trailing_tokens() {
    let docs = vec![
        "v1.0.0\nv1.1.0\nv1.2.0".into(),
        format!("{MODULAR}retract [\"v1.1.0\", \"v1.2.0\"] extra\n"),
        MODULAR.into(),
        json!({"Version":"v1.0.0"}).to_string(),
    ];

    let (release, _) = run(GoModules, BASE, "latest", None, docs).await;

    assert_eq!(release.unwrap().version, "v1.0.0");
}

#[tokio::test]
async fn go_extra_tokens_do_not_hide_a_retracted_pin() {
    let docs = vec![
        "v1.0.0\nv1.1.0".into(),
        format!(r#"{MODULAR}retract "v1.0.0\x2bbuild" extra"#),
    ];

    let (release, _) = run(GoModules, BASE, "v1.0.0", None, docs).await;

    assert_eq!(release.unwrap_err(), Failure::Withdrawn);
}

#[tokio::test]
async fn go_unterminated_retraction_block_still_invalidates_the_module() {
    let docs = vec!["v1.0.0".into(), format!("{MODULAR}retract (\n v1.0.0\n")];

    let (release, _) = run(GoModules, BASE, "latest", None, docs).await;

    assert_eq!(release.unwrap_err(), Failure::Invalid);
}

#[tokio::test]
async fn go_compact_directives_keep_their_retractions() {
    let docs = vec![
        "v1.0.0\nv1.1.0\nv1.2.0".into(),
        format!("{MODULAR}retract[v1.1.0,v1.1.0]\nretract(\n v1.2.0,extra\n)\n"),
        MODULAR.into(),
        json!({"Version":"v1.0.0"}).to_string(),
    ];

    let (release, _) = run(GoModules, BASE, "latest", None, docs).await;

    assert_eq!(release.unwrap().version, "v1.0.0");
}

#[tokio::test]
async fn go_long_unknown_version_does_not_invalidate_a_dependency() {
    let unknown = "b".repeat(132);
    let docs = vec![
        "v1.0.0".into(),
        format!("{MODULAR}retract \"{unknown}\"\n"),
        json!({"Version":"v1.0.0"}).to_string(),
    ];

    let (release, _) = run(GoModules, BASE, "latest", None, docs).await;

    assert_eq!(release.unwrap().version, "v1.0.0");
}

#[tokio::test]
async fn go_quoted_lower_token_keeps_separators_and_comment_markers() {
    let docs = vec![
        "v1.0.0\nv1.1.0".into(),
        format!("{MODULAR}retract [\"bad // token, here\", v1.0.0]\n"),
    ];

    let (release, _) = run(GoModules, BASE, "v1.0.0", None, docs).await;

    assert_eq!(release.unwrap_err(), Failure::Withdrawn);
}

#[tokio::test]
async fn go_unterminated_retraction_string_invalidates_the_authority() {
    let docs = vec![
        "v1.0.0".into(),
        format!("{MODULAR}retract \"v1.0.0\n"),
        json!({"Version":"v1.0.0"}).to_string(),
    ];

    let (release, _) = run(GoModules, BASE, "latest", None, docs).await;

    assert_eq!(release.unwrap_err(), Failure::Invalid);
}

const PIN: &str = "v0.0.0-20240101010203-0123456789ab";
const PIN_INFO: &str = r#"{"Version":"v0.0.0-20240101010203-0123456789ab"}"#;
const HEAD_INFO: &str = r#"{"Version":"v0.0.0-20250101010203-123456789abc"}"#;

/// An empty successful index is distinct from the 404 used by the shared fixture.
fn untagged_module(responses: &[(u16, &str)]) -> Transport {
    let list = (200, Default::default(), Vec::new());
    let replies = responses
        .iter()
        .map(|&(status, body)| (status, Default::default(), body.as_bytes().to_vec()));

    Transport::fixture(GoModules, std::iter::once(list).chain(replies).collect())
}

#[tokio::test]
async fn go_untagged_authority_checks_the_pin_without_upgrading_it() {
    let ctx = untagged_module(&[
        (200, HEAD_INFO),
        (200, MODULAR),
        (200, MODULAR),
        (200, PIN_INFO),
    ]);

    let release = super::go::fetch(&ctx, BASE, PIN, &mut Vec::new())
        .await
        .unwrap();

    let urls = ctx.requests();
    assert_eq!(release.version, PIN);
    assert!(!crate::go_retractions_unchecked(&release.facts));
    assert_eq!(urls.len(), 5);
    assert_eq!(urls[1], "https://proxy.golang.org/example.com/kit/@latest");
    assert!(urls[2].ends_with("/@v/v0.0.0-20250101010203-123456789abc.mod"));
    assert!(urls[3].ends_with(&format!("/@v/{PIN}.mod")));
    assert!(urls[4].ends_with(&format!("/@v/{PIN}.info")));
}

#[tokio::test]
async fn go_untagged_authority_can_retract_an_older_pin_across_a_rename() {
    let body = format!("module example.org/renamed\nretract {PIN}\n");
    let ctx = untagged_module(&[(200, HEAD_INFO), (200, &body)]);

    let release = super::go::fetch(&ctx, BASE, PIN, &mut Vec::new()).await;

    assert_eq!(release.unwrap_err(), Failure::Withdrawn);
    assert_eq!(ctx.requests().len(), 3);
}

#[tokio::test]
async fn go_untagged_matching_head_reuses_the_module_and_checks_exact_info() {
    let ctx = untagged_module(&[(200, PIN_INFO), (200, MODULAR), (200, PIN_INFO)]);

    let release = super::go::fetch(&ctx, BASE, PIN, &mut Vec::new())
        .await
        .unwrap();

    assert_eq!(release.version, PIN);
    assert!(!crate::go_retractions_unchecked(&release.facts));
    assert_eq!(ctx.requests().len(), 4);
}

#[tokio::test]
async fn go_untagged_matching_head_cannot_retract_itself_silently() {
    let body = format!("{MODULAR}retract {PIN}\n");
    let ctx = untagged_module(&[(200, PIN_INFO), (200, &body)]);

    let release = super::go::fetch(&ctx, BASE, PIN, &mut Vec::new()).await;

    assert_eq!(release.unwrap_err(), Failure::Withdrawn);
    assert_eq!(ctx.requests().len(), 3);
}

#[tokio::test]
async fn go_untagged_pseudo_pin_cannot_overrule_its_own_withdrawal() {
    let body = format!("{MODULAR}retract {PIN}\n");
    let ctx = untagged_module(&[(404, ""), (200, &body)]);

    let release = super::go::fetch(&ctx, BASE, PIN, &mut Vec::new()).await;

    assert_eq!(release.unwrap_err(), Failure::Withdrawn);
    assert_eq!(ctx.requests().len(), 3);
}

#[tokio::test]
async fn go_untagged_missing_latest_marks_an_otherwise_valid_pin_unchecked() {
    let ctx = untagged_module(&[(404, ""), (200, MODULAR), (200, PIN_INFO)]);

    let release = super::go::fetch(&ctx, BASE, PIN, &mut Vec::new())
        .await
        .unwrap();

    assert_eq!(release.version, PIN);
    assert_eq!(release.facts.evidence, [crate::GO_RETRACTIONS_UNCHECKED]);
}

#[tokio::test]
async fn go_untagged_missing_auxiliary_module_marks_the_pin_unchecked() {
    let ctx = untagged_module(&[(200, HEAD_INFO), (404, ""), (200, MODULAR), (200, PIN_INFO)]);

    let release = super::go::fetch(&ctx, BASE, PIN, &mut Vec::new())
        .await
        .unwrap();

    assert_eq!(release.facts.evidence, [crate::GO_RETRACTIONS_UNCHECKED]);
}

#[tokio::test]
async fn go_untagged_matching_head_requires_the_selected_module() {
    let ctx = untagged_module(&[(200, PIN_INFO), (404, "")]);

    let release = super::go::fetch(&ctx, BASE, PIN, &mut Vec::new()).await;

    assert_eq!(release.unwrap_err(), Failure::Missing);
    assert_eq!(ctx.requests().len(), 3);
}

#[tokio::test]
async fn go_untagged_invalid_tip_cannot_supply_a_module_url() {
    let versions = [
        "latest",
        "prerelease",
        "",
        "../mod",
        "v2.0.1",
        "v1.0.0+build",
        "v1",
    ];

    for version in versions {
        let body = json!({"Version":version}).to_string();
        let ctx = untagged_module(&[(200, &body)]);

        let release = super::go::fetch(&ctx, BASE, PIN, &mut Vec::new()).await;

        assert_eq!(release.unwrap_err(), Failure::Invalid);
        assert!(ctx.requests()[1].ends_with("/@latest"));
        assert_eq!(ctx.requests().len(), 2);
    }
}

#[tokio::test]
async fn go_untagged_selected_module_cannot_borrow_the_authority_identity() {
    let ctx = untagged_module(&[
        (200, HEAD_INFO),
        (200, MODULAR),
        (200, "module example.com/other"),
    ]);

    let release = super::go::fetch(&ctx, BASE, PIN, &mut Vec::new()).await;

    assert_eq!(release.unwrap_err(), Failure::Invalid);
    assert_eq!(ctx.requests().len(), 4);
}

#[tokio::test]
async fn go_untagged_same_head_cannot_replace_the_pins_version_info() {
    let ctx = untagged_module(&[(200, PIN_INFO), (200, MODULAR), (200, HEAD_INFO)]);

    let release = super::go::fetch(&ctx, BASE, PIN, &mut Vec::new()).await;

    assert_eq!(release.unwrap_err(), Failure::Invalid);
    assert_eq!(ctx.requests().len(), 4);
}

#[tokio::test]
async fn go_untagged_automatic_and_absent_tag_selectors_do_not_query_latest() {
    for selector in ["latest", "prerelease", "v1.0.0"] {
        let ctx = untagged_module(&[]);

        let release = super::go::fetch(&ctx, BASE, selector, &mut Vec::new()).await;

        assert_eq!(release.unwrap_err(), Failure::Missing);
        assert_eq!(ctx.requests().len(), 1);
    }
}

#[tokio::test]
async fn go_untagged_auxiliary_gone_is_not_a_pin_withdrawal() {
    let ctx = untagged_module(&[(200, HEAD_INFO), (410, "")]);

    let release = super::go::fetch(&ctx, BASE, PIN, &mut Vec::new()).await;

    assert_eq!(release.unwrap_err(), Failure::Invalid);
    assert_eq!(ctx.requests().len(), 3);
}

/// The first compatible tag is only a probe unless it is also the requested pin.
fn gone_probe() -> Transport {
    Transport::fixture(
        GoModules,
        vec![
            (
                200,
                Default::default(),
                b"v1.0.0\nv2.0.0+incompatible".to_vec(),
            ),
            (410, Default::default(), Vec::new()),
        ],
    )
}

#[tokio::test]
async fn go_gone_compatibility_probe_is_not_a_pin_withdrawal() {
    let ctx = gone_probe();

    let release = super::go::fetch(&ctx, BASE, "v2.0.0+incompatible", &mut Vec::new()).await;

    assert_eq!(release.unwrap_err(), Failure::Invalid);
    assert_eq!(ctx.requests().len(), 2);
}

#[tokio::test]
async fn go_gone_module_still_withdraws_the_probe_when_it_is_the_pin() {
    let ctx = gone_probe();

    let release = super::go::fetch(&ctx, BASE, "v1.0.0", &mut Vec::new()).await;

    assert_eq!(release.unwrap_err(), Failure::Withdrawn);
    assert_eq!(ctx.requests().len(), 2);
}

#[tokio::test]
async fn go_untagged_malformed_latest_cannot_authorize_a_pin() {
    let ctx = untagged_module(&[(200, r#"{"Version":"v1.0.0","Version":"v1.1.0"}"#)]);

    let release = super::go::fetch(&ctx, BASE, PIN, &mut Vec::new()).await;

    assert_eq!(release.unwrap_err(), Failure::Invalid);
    assert_eq!(ctx.requests().len(), 2);
}

#[tokio::test]
async fn go_untagged_authority_can_be_a_tag_published_after_the_listing() {
    let ctx = untagged_module(&[
        (200, r#"{"Version":"v1.0.0"}"#),
        (200, MODULAR),
        (200, MODULAR),
        (200, PIN_INFO),
    ]);

    let release = super::go::fetch(&ctx, BASE, PIN, &mut Vec::new())
        .await
        .unwrap();

    assert_eq!(release.version, PIN);
    assert!(ctx.requests()[2].ends_with("/@v/v1.0.0.mod"));
}

#[tokio::test]
async fn go_untagged_authority_can_lift_a_historical_self_retraction() {
    let body = format!("{MODULAR}retract {PIN}\n");
    let ctx = untagged_module(&[
        (200, HEAD_INFO),
        (200, MODULAR),
        (200, &body),
        (200, PIN_INFO),
    ]);

    let release = super::go::fetch(&ctx, BASE, PIN, &mut Vec::new())
        .await
        .unwrap();

    assert_eq!(release.version, PIN);
    assert!(!crate::go_retractions_unchecked(&release.facts));
}

#[tokio::test]
async fn go_listed_revisions_do_not_turn_into_tags() {
    let docs = vec![format!("{PIN} 2024-01-01T01:02:03Z\n")];

    let (release, urls) = run(GoModules, BASE, "latest", None, docs).await;

    assert_eq!(release.unwrap_err(), Failure::Missing);
    assert_eq!(urls.len(), 1);
}

#[tokio::test]
async fn go_pin_survives_a_missing_compatibility_probe() {
    let pin = "v2.0.0+incompatible";
    let docs = vec![
        MIXED.into(),
        String::new(),
        SYNTHETIC.into(),
        json!({"Version":pin}).to_string(),
    ];

    let (release, urls) = run(GoModules, BASE, pin, None, docs).await;
    let selected = release.unwrap();

    assert_eq!(selected.version, pin);
    assert_eq!(selected.facts.evidence, ["go:retractions-unchecked:v1"]);
    assert!(urls[1].ends_with("/v1.0.0.mod"));
    assert!(urls[2].ends_with("/v2.0.0+incompatible.mod"));
    assert!(urls[3].ends_with("/v2.0.0+incompatible.info"));
}

#[tokio::test]
async fn go_pin_survives_a_missing_legacy_authority() {
    let pin = "v2.0.0+incompatible";
    let docs = vec![
        MIXED.into(),
        SYNTHETIC.into(),
        String::new(),
        SYNTHETIC.into(),
        json!({"Version":pin}).to_string(),
    ];

    let (release, urls) = run(GoModules, BASE, pin, None, docs).await;
    let selected = release.unwrap();

    assert_eq!(selected.version, pin);
    assert_eq!(selected.facts.evidence, ["go:retractions-unchecked:v1"]);
    assert!(urls[2].ends_with("/v2.0.3+incompatible.mod"));
}

#[tokio::test]
async fn go_missing_authority_cannot_excuse_a_missing_selected_module() {
    let docs = vec![MIXED.into(), String::new()];

    let (release, urls) = run(GoModules, BASE, "v1.0.0", None, docs).await;

    assert_eq!(release.unwrap_err(), Failure::Missing);
    assert_eq!(urls.len(), 2);
}

#[tokio::test]
async fn go_missing_authority_cannot_excuse_a_mismatched_pin_identity() {
    let docs = vec![
        "v1.0.0\nv1.1.0".into(),
        String::new(),
        "module example.com/other".into(),
    ];

    let (release, urls) = run(GoModules, BASE, "v1.0.0", None, docs).await;

    assert_eq!(release.unwrap_err(), Failure::Invalid);
    assert_eq!(urls.len(), 3);
}

#[tokio::test]
async fn go_missing_authority_cannot_excuse_a_mismatched_pin_version() {
    let docs = vec![
        "v1.0.0\nv1.1.0".into(),
        String::new(),
        MODULAR.into(),
        json!({"Version":"v1.1.0"}).to_string(),
    ];

    let (release, _) = run(GoModules, BASE, "v1.0.0", None, docs).await;

    assert_eq!(release.unwrap_err(), Failure::Invalid);
}

#[tokio::test]
async fn go_missing_authority_cannot_override_the_pins_own_retraction() {
    let docs = vec![
        "v1.0.0\nv1.1.0".into(),
        String::new(),
        format!("{MODULAR}retract v1.0.0\n"),
    ];

    let (release, urls) = run(GoModules, BASE, "v1.0.0", None, docs).await;

    assert_eq!(release.unwrap_err(), Failure::Withdrawn);
    assert_eq!(urls.len(), 3);
}

#[tokio::test]
async fn go_missing_authority_never_promotes_a_floating_prerelease() {
    let docs = vec!["v1.0.0-rc.1\nv1.1.0".into(), String::new()];

    let (release, urls) = run(GoModules, BASE, "prerelease", None, docs).await;

    assert_eq!(release.unwrap_err(), Failure::Missing);
    assert_eq!(urls.len(), 2);
}

#[tokio::test]
async fn go_unlisted_exact_tag_stays_missing_without_an_authority() {
    let docs = vec!["v1.1.0".into(), String::new()];

    let (release, urls) = run(GoModules, BASE, "v1.0.0", None, docs).await;

    assert_eq!(release.unwrap_err(), Failure::Missing);
    assert_eq!(urls.len(), 2);
}

fn composer(delta: Value) -> String {
    json!({"minified":"composer/2.0","packages":{"kit/log":[
        {"name":"kit/log","version":"dev-main","version_normalized":"dev-main"},
        {"version":"v2.0.0-beta","version_normalized":"2.0.0.0-beta","abandoned":"kit/next"},
        delta,
        {"version":"v1.2","version_normalized":"1.2.0.0","abandoned":"__unset"}
    ]}})
    .to_string()
}

#[tokio::test]
async fn composer_expands_deltas_before_ranking_stable_tags() {
    let docs = vec![composer(
        json!({"version":"v1.10","version_normalized":"1.10.0.0"}),
    )];

    let (release, _) = run(Packagist, "kit/log", "latest", None, docs).await;

    let release = release.unwrap();
    assert_eq!(release.version, "v1.10");
    assert!(release.facts.deprecated);
}

#[tokio::test]
async fn composer_rejects_conflicting_or_removed_identity_and_malformed_deltas() {
    for delta in [
        json!({"name":"bad/log"}),
        json!({"name":"__unset"}),
        json!({"version_normalized":"__unset"}),
        json!({"unknown":"__unset"}),
    ] {
        let docs = vec![composer(delta)];

        let (release, _) = run(Packagist, "kit/log", "latest", None, docs).await;

        assert_eq!(release.unwrap_err(), Failure::Invalid);
    }
}

fn hex_index(repo: &str) -> String {
    let entries = ["2.0.0-alpha", "1.2.0", "1.1.0"].map(|v| json!({
        "version": v, "url": format!("https://hex.pm/api/packages/kit/releases/{v}"), "checksum":SHA
    }));
    json!({"name":"kit","url":"https://hex.pm/api/packages/kit","repository":repo,
        "retirements":{"1.2.0":{"reason":"invalid"}},"releases":entries})
    .to_string()
}

fn hex_release(digest: &str) -> String {
    json!({"version":"1.1.0","url":"https://hex.pm/api/packages/kit/releases/1.1.0",
        "package_url":"https://hex.pm/api/packages/kit","retirement":null,"checksum":digest})
    .to_string()
}

#[tokio::test]
async fn hex_excludes_retired_versions_and_keeps_retirement_fact() {
    let docs = vec![hex_index("hexpm"), hex_release(SHA)];

    let (release, _) = run(Hex, "kit", "latest", None, docs).await;

    let release = release.unwrap();
    assert_eq!(release.version, "1.1.0");
    assert_eq!(release.facts.evidence, ["has-retired-releases"]);
    assert_eq!(release.facts.digest, Some(format!("sha256:{SHA}")));
}

#[tokio::test]
async fn hex_rejects_repository_checksum_or_release_mismatch() {
    for (docs, failure) in [
        (vec![hex_index("other")], Failure::Invalid),
        (
            vec![hex_index("hexpm"), hex_release(&"e".repeat(64))],
            Failure::Invalid,
        ),
        (vec![hex_index("hexpm"), String::new()], Failure::Missing),
    ] {
        let (release, _) = run(Hex, "kit", "latest", None, docs).await;

        assert_eq!(release.unwrap_err(), failure);
    }
}

fn opam_docs(directory: &str, hash: &str) -> Vec<String> {
    let entries = ["kit.1.0", "kit.1.0~beta"].map(|v| {
        json!({
            "name":v, "path":format!("packages/{directory}/{v}"), "type":"dir"
        })
    });
    vec![
        json!({"sha":COMMIT}).to_string(),
        json!(entries).to_string(),
        format!(
            "opam-version: \"2.0\"\nurl {{ src: \"https://x.test\" checksum: [\"sha256={hash}\"] }}"
        ),
    ]
}

#[tokio::test]
async fn opam_uses_a_single_revision_for_directory_and_selected_metadata() {
    let docs = opam_docs("kit", SHA);

    let (release, urls) = run(Opam, "kit", "latest", None, docs).await;

    let release = release.unwrap();
    assert_eq!(release.version, "1.0");
    assert_eq!(release.facts.revision.as_deref(), Some(COMMIT));
    assert_eq!(release.facts.digest, Some(format!("sha256:{SHA}")));
    assert!(urls[1].ends_with(&format!("?ref={COMMIT}")));
    assert!(urls[2].ends_with(&format!("{COMMIT}/packages/kit/kit.1.0/opam")));
}

#[tokio::test]
async fn opam_rejects_directory_or_checksum_conflicts() {
    for docs in [opam_docs("other", SHA), opam_docs("kit", "1234")] {
        let (release, _) = run(Opam, "kit", "latest", None, docs).await;

        assert_eq!(release.unwrap_err(), Failure::Invalid);
    }
}

/// Model historic, unrevisioned keys alongside one published rock.
fn rock_history() -> Value {
    json!({"repository":{"kit":{
        "3.1.1":[{"arch":"rockspec"}],
        "git":[{"arch":"src"}],
        "3.2.1-1":[{"arch":"rockspec"}]
    }}})
}

#[tokio::test]
async fn rocks_legacy_keys_do_not_disqualify_the_latest_revision() {
    let docs = vec![rock_history().to_string()];

    let (release, _) = run(LuaRocks, "lab/kit", "latest", None, docs).await;

    let selected = release.unwrap();
    assert_eq!(selected.version, "3.2.1");
    assert_eq!(selected.facts.revision.as_deref(), Some("1"));
}

#[tokio::test]
async fn rocks_legacy_keys_never_supply_artifacts_for_a_pin() {
    let docs = vec![rock_history().to_string()];

    let (release, _) = run(LuaRocks, "lab/kit", "3.2.1-1", None, docs).await;

    assert_eq!(release.unwrap().facts.artifacts, ["rockspec"]);
}

#[tokio::test]
async fn rocks_without_any_revision_have_no_eligible_release() {
    let mut index = rock_history();
    index["repository"]["kit"]
        .as_object_mut()
        .unwrap()
        .remove("3.2.1-1");

    let (release, _) = run(LuaRocks, "lab/kit", "latest", None, vec![index.to_string()]).await;

    assert_eq!(release.unwrap_err(), Failure::Missing);
}

#[tokio::test]
async fn rocks_require_an_explicit_revision_for_an_authored_pin() {
    let docs = vec![rock_history().to_string()];

    let (release, requests) = run(LuaRocks, "lab/kit", "3.1.1", None, docs).await;

    assert_eq!(release.unwrap_err(), Failure::Invalid);
    assert!(requests.is_empty());
}

#[tokio::test]
async fn rocks_still_reject_invalid_architectures_on_the_selected_release() {
    let mut index = rock_history();
    index["repository"]["kit"]["3.2.1-1"][0]["arch"] = json!("bad/arch");

    let (release, _) = run(LuaRocks, "lab/kit", "latest", None, vec![index.to_string()]).await;

    assert_eq!(release.unwrap_err(), Failure::Invalid);
}

fn rocks() -> String {
    json!({"repository":{"kit":{
        "dev-1":[{"arch":"rockspec"}],
        "1.0-2":[{"arch":"rockspec"}],
        "1.0-10":[{"arch":"src"},{"arch":"rockspec"}]
    }}})
    .to_string()
}

#[tokio::test]
async fn rocks_use_the_publishers_target_manifest_and_numeric_revision() {
    let docs = vec![rocks()];

    let (release, urls) = run(LuaRocks, "lab/kit", "latest", Some("5.4"), docs).await;

    let release = release.unwrap();
    assert_eq!(release.version, "1.0");
    assert_eq!(release.facts.revision.as_deref(), Some("10"));
    assert_eq!(release.facts.artifacts, ["rockspec", "src"]);
    assert_eq!(
        urls,
        ["https://luarocks.org/manifests/lab/manifest-5.4.json"]
    );
}

#[tokio::test]
async fn rocks_reject_wrong_root_target_or_executable_manifest() {
    for (name, body, failure) in [
        ("other/lab/kit", rocks(), Failure::Invalid),
        (
            "lab/kit",
            json!({"repository":{}}).to_string(),
            Failure::Missing,
        ),
        (
            "lab/kit",
            json!({"repository":{"kit":1}}).to_string(),
            Failure::Invalid,
        ),
        (
            "lab/kit",
            "return { repository = {} }".into(),
            Failure::Invalid,
        ),
    ] {
        let (release, _) = run(LuaRocks, name, "latest", Some("5.1"), vec![body]).await;

        assert_eq!(release.unwrap_err(), failure);
    }
}

fn maven(group: &str, release: &str) -> String {
    format!(
        r#"<metadata><groupId>{group}</groupId><artifactId>kit</artifactId>
        <versioning><latest>2.0</latest><release>{release}</release>
        <versions><version>1.0</version><version>2.0</version></versions>
        </versioning></metadata>"#
    )
}

#[tokio::test]
async fn maven_release_wins_over_latest_with_exact_classifier() {
    let docs = vec![maven("org.example", "1.0"), COMMIT.into()];

    let (release, urls) = run(
        MavenCentral,
        "org.example:kit",
        "latest",
        Some("jar:sources"),
        docs,
    )
    .await;

    let release = release.unwrap();
    assert_eq!(release.version, "1.0");
    assert_eq!(release.facts.artifacts, ["kit-1.0-sources.jar"]);
    assert!(urls[1].ends_with("/org/example/kit/1.0/kit-1.0-sources.jar.sha1"));
}

#[tokio::test]
async fn maven_rejects_foreign_group_unlisted_release_or_absent_variant() {
    for (name, docs, failure) in [
        (
            "org.example:kit",
            vec![maven("org.other", "1.0")],
            Failure::Invalid,
        ),
        (
            "org.example:kit",
            vec![maven("org.example", "3.0")],
            Failure::Invalid,
        ),
        (
            "org.example:kit",
            vec![maven("org.example", "1.0"), String::new()],
            Failure::Missing,
        ),
        ("org.example:kit:bad", vec![], Failure::Invalid),
    ] {
        let (release, _) = run(MavenCentral, name, "latest", Some("jar:test"), docs).await;

        assert_eq!(release.unwrap_err(), failure);
    }
}

#[tokio::test]
async fn opam_rejects_conflicting_hashes_and_mismatched_stanza_delimiters() {
    for checks in [
        format!(
            "url {{ checksum: [\"sha256={SHA}\" \"sha256={}\"] }}",
            "b".repeat(64)
        ),
        format!("url {{ checksum: \"sha256={SHA}\" ]"),
    ] {
        let mut docs = opam_docs("kit", SHA);
        docs[2] = format!("opam-version: \"2.0\"\n{checks}");

        let (release, _) = run(Opam, "kit", "latest", None, docs).await;

        assert_eq!(release.unwrap_err(), Failure::Invalid);
    }
}

#[tokio::test]
async fn python_selects_only_releases_listed_by_the_project() {
    // Arrange
    let mut index: Value = serde_json::from_str(&python_index("example_kit", false)).unwrap();
    index["versions"] = json!(["1.0", "2.0rc1"]);

    // Act
    let (release, _) = run(PyPi, "example-kit", "latest", None, vec![index.to_string()]).await;

    // Assert
    let selected = release.unwrap();
    assert_eq!(selected.version, "1.0");
    assert_eq!(selected.facts.artifacts, ["example_kit-1.0.tar.gz"]);
}

#[tokio::test]
async fn maven_rejects_duplicate_coordinates_and_entity_declarations() {
    let metadata = maven("org.example", "1.0");
    let inputs = [
        metadata.replace("<groupId>", "<groupId>org.other</groupId><groupId>"),
        format!("<!DOCTYPE metadata>{metadata}"),
    ];

    for document in inputs {
        let (release, _) = run(
            MavenCentral,
            "org.example:kit",
            "latest",
            None,
            vec![document],
        )
        .await;

        assert_eq!(release.unwrap_err(), Failure::Invalid);
    }
}

#[tokio::test]
async fn maven_accepts_comments_and_reordered_siblings_in_artifact_metadata() {
    let xml = r#"<?xml version="1.0"?>
    <metadata modelVersion="1.1.0">
      <artifactId>kit</artifactId>
      <!-- Coordinates are fields, not positions. -->
      <groupId>org.example</groupId>
      <versioning>
        <versions><version>1.0</version></versions>
        <release>1.0</release>
      </versioning>
    </metadata>"#;

    let (release, _) = run(
        MavenCentral,
        "org.example:kit",
        "latest",
        None,
        vec![xml.into()],
    )
    .await;

    assert_eq!(release.unwrap().version, "1.0");
}

#[tokio::test]
async fn python_requires_a_named_project_object() {
    // Arrange
    let page = json!(["example-kit", ["1.0"], []]);

    // Act
    let (result, _) = run(PyPi, "example-kit", "latest", None, vec![page.to_string()]).await;

    // Assert
    assert_eq!(result.unwrap_err(), Failure::Invalid);
}

#[tokio::test]
async fn python_rejects_an_explicit_null_version_inventory() {
    // Arrange
    let mut page = python_history("example_kit-1.0.tar.gz", &["1.0", "2.0"]);
    page["versions"] = Value::Null;

    // Act
    let (result, _) = run(PyPi, "example-kit", "latest", None, vec![page.to_string()]).await;

    // Assert
    assert_eq!(result.unwrap_err(), Failure::Invalid);
}
