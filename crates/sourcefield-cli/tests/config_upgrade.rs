//! Conversion of earlier configuration files through the public CLI.

use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};

use sourcefield_core::{IconDefinition, Snapshot, read_svg_icon};

const PROFILE: &str =
    include_str!("../../sourcefield-core/fixtures/earlier/multi-organization.toml");
const FIRST: &str = include_str!("../../sourcefield-core/fixtures/earlier/organization.toml");
const SECOND: &str =
    include_str!("../../sourcefield-core/fixtures/earlier/second-organization.toml");
const ICON: &str = "\n[icons.signal]\nradius = 16\n[[icons.signal.elements]]\n\
                    geometry = { shape = \"circle\", center = [0, 0], radius = 4 }\n";

static NEXT: AtomicU64 = AtomicU64::new(0);

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "sourcefield-upgrade-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let fixture = Self(root);

        fixture.write("config/profile.toml", PROFILE);
        fixture.write("config/organization.toml", FIRST);
        fixture.write("config/second-organization.toml", SECOND);
        fixture.write(
            "config/offline-snapshot.json",
            &serde_json::to_string(&Snapshot::default()).unwrap(),
        );

        fixture
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.0.join(path);

        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.0.join(path)).unwrap()
    }

    fn run(&self, arguments: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_sourcefield"))
            .arg("--root")
            .arg(&self.0)
            .args(arguments)
            .env_remove("GH_TOKEN")
            .env_remove("GITHUB_TOKEN")
            .env_remove("PROFILE_TOKEN")
            .env_remove("SOURCEFIELD_PRIVATE_COUNTS")
            .output()
            .unwrap()
    }

    fn generate(&self) -> Output {
        self.run(&["generate", "--offline", "--no-history"])
    }

    /// Select an icon of the first organization, which its file defines inline.
    fn add_icon(&self) {
        let text = FIRST.replacen("[[projects]]\n", "[[projects]]\nicon = \"signal\"\n", 1);

        self.write("config/organization.toml", &(text + ICON));
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // Cleanup must not replace an assertion failure with a second panic during unwinding.
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn success(output: &Output) -> String {
    assert!(output.status.success(), "{}", error(output));

    portable(&output.stdout)
}

fn error(output: &Output) -> String {
    portable(&output.stderr)
}

/// Messages name files with the separator of the platform.
fn portable(text: &[u8]) -> String {
    String::from_utf8_lossy(text).replace('\\', "/")
}

#[test]
fn a_profile_and_its_local_imports_are_converted_together() {
    // Arrange
    let fixture = Fixture::new();
    fixture.add_icon();

    // Act
    let refused = fixture.generate();
    let message = success(&fixture.run(&["config", "upgrade"]));
    let again = success(&fixture.run(&["config", "upgrade"]));
    success(&fixture.generate());

    // Assert
    assert!(!refused.status.success());
    assert!(
        error(&refused).contains("sourcefield config upgrade"),
        "{}",
        error(&refused)
    );
    assert!(
        message.contains("wrote config/organization.toml"),
        "{message}"
    );
    assert!(
        message.contains("next: run `sourcefield generate`"),
        "{message}"
    );
    assert!(again.contains("already uses the current format"), "{again}");

    for file in ["profile", "organization", "second-organization"] {
        let text = fixture.read(&format!("config/{file}.toml"));
        assert!(text.starts_with("schema_version = 3\n"), "{file}: {text}");
    }

    let icon: IconDefinition = read_svg_icon(&fixture.read("config/icons/signal.svg")).unwrap();
    assert_eq!(icon.radius, 16.0);
    assert!(
        fixture
            .read("assets/profile-state.json")
            .contains("example-labs/signal")
    );
}

#[test]
fn an_organization_is_converted_on_its_own() {
    // Arrange
    let fixture = Fixture::new();

    // Act
    success(&fixture.run(&["config", "upgrade", "--config", "config/organization.toml"]));
    success(&fixture.run(&["config", "upgrade"]));
    success(&fixture.generate());

    // Assert
    let text = fixture.read("config/organization.toml");
    assert!(
        text.contains("[organization]\nid = \"example-labs\""),
        "{text}"
    );
}

#[test]
fn a_remote_import_comes_from_the_last_capture() {
    // Arrange
    let fixture = Fixture::new();
    let remote = "kind = \"remote\"\nrepository = \"example-labs/.github\"\n\
                  ref = \"main\"\npath = \"config/organization.toml\"";
    let text = PROFILE.replacen("kind = \"local\"\npath = \"organization.toml\"", remote, 1);
    fixture.write("config/profile.toml", &text);
    let capture = serde_json::json!({
        "schema_version": 1,
        "imports": [{
            "id": "example-labs",
            "source": {
                "kind": "remote",
                "repository": "example-labs/.github",
                "ref": "main",
                "path": "config/organization.toml",
            },
            "repository": "example-labs/.github",
            "commit": "a".repeat(40),
            "manifest": FIRST,
            "digest": sourcefield_io::sha256_bytes(FIRST.as_bytes()),
        }],
    });

    // Act
    let missing = fixture.run(&["config", "upgrade"]);
    let untouched = fixture.read("config/profile.toml");
    fixture.write("assets/import-capture.json", &capture.to_string());
    let message = success(&fixture.run(&["config", "upgrade"]));

    // Assert
    assert!(!missing.status.success());
    assert_eq!(untouched, text);
    assert!(
        message.contains("next: convert the repository of example-labs as well"),
        "{message}"
    );
    assert!(
        fixture
            .read("config/profile.toml")
            .contains("repository = \"example-labs/.github\"")
    );
    assert_eq!(fixture.read("config/organization.toml"), FIRST);
}

#[test]
fn an_icon_file_with_other_content_stops_the_conversion() {
    // Arrange
    let fixture = Fixture::new();
    fixture.add_icon();
    fixture.write("config/icons/signal.svg", "<svg/>");

    // Act
    let result = fixture.run(&["config", "upgrade"]);

    // Assert
    assert!(!result.status.success());
    assert!(
        error(&result).contains("config/icons/signal.svg already exists with other content"),
        "{}",
        error(&result)
    );
    assert_eq!(fixture.read("config/profile.toml"), PROFILE);
    assert_eq!(fixture.read("config/icons/signal.svg"), "<svg/>");
}
