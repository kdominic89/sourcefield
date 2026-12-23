//! Exercise the supported policy and props dialect without a checkout or MSBuild process.

use super::{active_lines, frameworks};

const REPO: &str = "example/service";

fn policy(lines: &str) -> String {
    format!(r#"{{"schemaVersion":1,"repository":"{REPO}","lines":[{lines}]}}"#)
}

#[test]
fn active_lines_keep_branch_identity_and_sort_by_package_major() {
    // Arrange
    let document = policy(
        r#"{"state":"active","packageMajor":10,"sourceRef":"refs/heads/maintenance/10.x"},
           {"state":"retired","packageMajor":9,"sourceRef":"refs/heads/old"},
           {"state":"active","packageMajor":11,"sourceRef":"refs/heads/main","role":"main"}"#,
    );

    // Act
    let lines = active_lines(document.as_bytes(), "Example/Service");

    // Assert
    assert_eq!(
        lines,
        Some(vec![(11, "main".into()), (10, "maintenance/10.x".into())])
    );
}

#[test]
fn four_lines_include_both_major_limits() {
    // Arrange
    let document = policy(
        r#"{"state":"active","packageMajor":0,"sourceRef":"refs/heads/zero"},
           {"state":"active","packageMajor":1,"sourceRef":"refs/heads/one"},
           {"state":"active","packageMajor":2,"sourceRef":"refs/heads/two"},
           {"state":"active","packageMajor":999,"sourceRef":"refs/heads/main"}"#,
    );

    // Act
    let lines = active_lines(document.as_bytes(), REPO);

    // Assert
    assert_eq!(lines.unwrap().len(), 4);
}

#[test]
fn literal_targets_are_sorted_independently_of_the_package_major() {
    // Arrange
    let props = br#"<Project>
        <!-- <TargetFramework>net9.0</TargetFramework> -->
        <PropertyGroup Label="Build outputs">
          <TargetFrameworks>net11.0;net10.0</TargetFrameworks>
          <ArtifactsPath>$(MSBuildThisFileDirectory)artifacts</ArtifactsPath>
        </PropertyGroup>
        <PropertyGroup Label="CI">
          <RestoreLockedMode Condition="'$(CI)' == 'true'">true</RestoreLockedMode>
        </PropertyGroup>
    </Project>"#;

    // Act
    let targets = frameworks(props);

    // Assert
    assert_eq!(targets, Some(vec![10, 11]));
}

#[test]
fn one_unconditional_framework_is_supported() {
    // Arrange
    let props = b"<Project><PropertyGroup><TargetFramework>net10.0</TargetFramework>\
                  </PropertyGroup></Project>";

    // Act
    let targets = frameworks(props);

    // Assert
    assert_eq!(targets, Some(vec![10]));
}

#[test]
fn four_distinct_frameworks_include_both_major_limits() {
    // Arrange
    let props = plural("net999.0;net1.0;net10.0;net11.0");

    // Act
    let targets = frameworks(props.as_bytes());

    // Assert
    assert_eq!(targets, Some(vec![1, 10, 11, 999]));
}

/// Keep each malformed document an independent test and a single observation.
macro_rules! rejects {
    ($parser:ident; $($name:ident: $document:expr),+ $(,)?) => {
        $(
            #[test]
            fn $name() {
                // Arrange
                let source = $document;
                let bytes = source.as_bytes();

                // Act
                let observed = $parser(bytes);

                // Assert
                assert_eq!(observed, None);
            }
        )+
    };
}

fn one_line(reference: &str) -> String {
    policy(&format!(
        r#"{{"state":"active","packageMajor":1,"sourceRef":"{reference}"}}"#
    ))
}

fn lines(bytes: &[u8]) -> Option<Vec<(u32, String)>> {
    active_lines(bytes, REPO)
}

rejects! {
    lines;
    wrong_repository: one_line("refs/heads/main").replace(REPO, "other/service"),
    unknown_schema: one_line("refs/heads/main").replace("Version\":1", "Version\":2"),
    duplicate_schema: one_line("refs/heads/main").replacen('{', r#"{"schemaVersion":1,"#, 1),
    malformed_json: "{",
    no_lines: policy(""),
    no_active_lines: one_line("refs/heads/main").replace("active", "retired"),
    negative_major: policy(r#"{"state":"active","packageMajor":-1,"sourceRef":"refs/heads/a"}"#),
    major_too_large: policy(r#"{"state":"active","packageMajor":1000,"sourceRef":"refs/heads/a"}"#),
    missing_major: policy(r#"{"state":"active","sourceRef":"refs/heads/main"}"#),
    missing_reference: policy(r#"{"state":"active","packageMajor":10}"#),
    duplicate_major: policy(
        r#"{"state":"active","packageMajor":1,"sourceRef":"refs/heads/main"},
           {"state":"active","packageMajor":1,"sourceRef":"refs/heads/maintenance"}"#
    ),
    duplicate_branch: policy(
        r#"{"state":"active","packageMajor":1,"sourceRef":"refs/heads/main"},
           {"state":"active","packageMajor":2,"sourceRef":"refs/heads/main"}"#
    ),
    five_active_lines: policy(
        r#"{"state":"active","packageMajor":1,"sourceRef":"refs/heads/a"},
           {"state":"active","packageMajor":2,"sourceRef":"refs/heads/b"},
           {"state":"active","packageMajor":3,"sourceRef":"refs/heads/c"},
           {"state":"active","packageMajor":4,"sourceRef":"refs/heads/d"},
           {"state":"active","packageMajor":5,"sourceRef":"refs/heads/e"}"#
    ),
    oversized_policy: one_line("refs/heads/main") + &" ".repeat(super::MAX_DOCUMENT_BYTES),
    tag: one_line("refs/tags/v1"),
    symbolic_ref: one_line("refs/heads/HEAD"),
    nested_ref_namespace: one_line("refs/heads/refs/tags/v1"),
    commit_instead_of_branch: one_line(&format!("refs/heads/{}", "a".repeat(40))),
    empty_branch: one_line("refs/heads/"),
    empty_segment: one_line("refs/heads/main//other"),
    traversal: one_line("refs/heads/../other"),
    encoded_separator: one_line("refs/heads/main%2fother"),
    unsafe_query: one_line("refs/heads/main?branch=other"),
    revision_expression: one_line("refs/heads/main~1"),
    hidden_segment: one_line("refs/heads/main/.hidden"),
    lock_suffix: one_line("refs/heads/main.lock"),
    oversized_branch: one_line(&format!("refs/heads/{}", "a".repeat(129))),
}

const TARGET: &str = "<TargetFramework>net10.0</TargetFramework>";

fn props(text: &str) -> String {
    format!("<Project><PropertyGroup>{text}</PropertyGroup></Project>")
}

fn plural(targets: &str) -> String {
    props(&format!("<TargetFrameworks>{targets}</TargetFrameworks>"))
}

rejects! {
    frameworks;
    missing_framework: props("<IsPackable>true</IsPackable>"),
    commented_assignment: props(&format!("<!-- {TARGET} -->")),
    unterminated_comment: props(&format!("<!-- {TARGET}")),
    broken_comment: props(&format!("<!-- invalid -- body -->{TARGET}")),
    conditional_target: props("<TargetFramework Condition='true'>net10.0</TargetFramework>"),
    conditional_group: props(TARGET).replace("<PropertyGroup>", "<PropertyGroup Condition='true'>"),
    ambiguous_assignment: props(&format!("{TARGET}{TARGET}")),
    alternate_case_override: props(&format!("{TARGET}{}", TARGET.to_ascii_lowercase())),
    duplicate_across_groups: props(&format!("{TARGET}</PropertyGroup><PropertyGroup>{TARGET}")),
    mixed_forms: props(&format!("{TARGET}<TargetFrameworks>net11.0</TargetFrameworks>")),
    imported_project: props(TARGET).replace("</Project>", "<Import Project='other'/></Project>"),
    target_outside_group: format!("<Project>{TARGET}</Project>"),
    nested_target: props(&format!("<Other>{TARGET}</Other>")),
    target_in_attribute: props(&format!("<Other Label='{TARGET}'>test</Other>")),
    targets_in_cdata: props(&format!("<![CDATA[{TARGET}]]>")),
    unsupported_declaration: format!("<!DOCTYPE Project>{}", props(TARGET)),
    duplicate_attributes: props(TARGET)
        .replace("<PropertyGroup>", "<PropertyGroup Label='a' Label='b'>"),
    mismatched_tag: props("<TargetFramework>net10.0</TargetFrameworks>"),
    unterminated_project: props(TARGET).replace("</Project>", ""),
    trailing_element: props(TARGET) + "<Other/>",
    invalid_control: props(&format!("<!-- \0 -->{TARGET}")),
    computed_target: plural("net10.0;$(OtherTarget)"),
    embedded_comment: plural("net1<!-- ignored -->0.0"),
    unexpected_entity: plural("net&#49;0.0"),
    empty_item: plural("net10.0;"),
    repeated_target: plural("net10.0;net10.0"),
    singular_list: props("<TargetFramework>net10.0;net11.0</TargetFramework>"),
    unsupported_platform: plural("net10.0-windows"),
    zero_framework: plural("net0.0"),
    leading_zero: plural("net010.0"),
    noncanonical_major: plural("net+10.0"),
    excessive_major: plural("net1000.0"),
    nonzero_minor: plural("net10.1"),
    five_targets: plural("net6.0;net7.0;net8.0;net9.0;net10.0"),
    oversized_props: props(TARGET) + &" ".repeat(super::MAX_DOCUMENT_BYTES),
}
