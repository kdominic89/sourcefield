//! The collector delegates signatures to established verifiers and constrains their inputs.

use super::{Failure, ManifestSource, Transport, commit};
use crate::providers::transport::Body;
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, SystemTime},
};
use tokio::time::{sleep, timeout};

struct Input(PathBuf);

impl Input {
    fn create(bytes: &[u8]) -> Result<Self, Failure> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_err(|_| Failure::Invalid)?
            .as_nanos();
        let name = format!("sourcefield-{}-{now}-{id}", std::process::id());
        let path = std::env::temp_dir().join(name);
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&path).map_err(|_| Failure::Invalid)?;
        let subject = Self(path.join("subject.json"));
        File::create_new(&subject.0)
            .and_then(|mut file| file.write_all(bytes))
            .map_err(|_| Failure::Invalid)?;

        Ok(subject)
    }
}

impl Drop for Input {
    fn drop(&mut self) {
        // The private directory also owns the temporary TUF root and key cache.
        if let Some(parent) = self.0.parent() {
            let _ = fs::remove_dir_all(parent);
        }
    }
}

struct Verifier(Child);

impl Drop for Verifier {
    fn drop(&mut self) {
        // WHY: Aborting a refresh must also terminate pending child verification.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

async fn verified(command: &mut Command) -> Result<String, Failure> {
    let child = command
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| Failure::Invalid)?;
    let mut verifier = Verifier(child);
    timeout(Duration::from_secs(30), async {
        loop {
            if let Some(status) = verifier.0.try_wait().map_err(|_| Failure::Invalid)? {
                if !status.success() {
                    return Err(Failure::Invalid);
                }

                let mut result = String::new();
                if let Some(stdout) = verifier.0.stdout.take() {
                    stdout
                        .take(128)
                        .read_to_string(&mut result)
                        .map_err(|_| Failure::Invalid)?;
                }

                return Ok(result);
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .map_err(|_| Failure::Invalid)?
}

pub(super) fn supports_attestations(version: &str) -> bool {
    let Some(value) = version
        .strip_prefix("gh version ")
        .and_then(|s| s.split_whitespace().next())
    else {
        return false;
    };
    let mut parts = value.split('.').map(|s| s.parse::<u32>());
    matches!(
        (parts.next(), parts.next(), parts.next(), parts.next()),
        (Some(Ok(2)), Some(Ok(102..)), Some(Ok(_)), None)
    )
}

fn isolated(program: &str) -> Command {
    let mut command = Command::new(program);
    command.env_clear();
    for variable in ["PATH", "SystemRoot"] {
        if let Some(value) = std::env::var_os(variable) {
            command.env(variable, value);
        }
    }

    command
}

pub(super) fn github(token: &std::ffi::OsStr, directory: &std::path::Path) -> Command {
    let mut command = isolated("gh");
    command
        // gh can create device state even for --version. Keep both invocations in
        // the private scratch directory, independent of the consumer workspace.
        .current_dir(directory)
        .env("GH_TOKEN", token)
        .env("GH_CONFIG_DIR", directory)
        .env("HOME", directory)
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1");

    command
}

pub(super) async fn report(
    source: &ManifestSource,
    revision: &str,
    bytes: Body,
) -> Result<(), Failure> {
    let subject = Input::create(&bytes)?;
    drop(bytes);

    let directory = subject.0.parent().ok_or(Failure::Invalid)?;
    // Earlier GitHub CLI builds accepted incomplete attestation constraints.
    let version = verified(
        github(std::ffi::OsStr::new(""), directory)
            .arg("--version")
            .stdout(Stdio::piped()),
    )
    .await?;
    if !supports_attestations(&version) {
        return Err(Failure::Invalid);
    }

    let workflow = format!("{}/{}", source.repository, source.workflow);
    let token = std::env::var_os("GH_TOKEN")
        .or_else(|| std::env::var_os("GITHUB_TOKEN"))
        .filter(|value| !value.is_empty())
        .ok_or(Failure::Invalid)?;
    let mut gh = github(&token, directory);
    gh.args(["attestation", "verify"])
        .arg(&subject.0)
        .args([
            "--hostname",
            "github.com",
            "--repo",
            &source.repository,
            "--signer-workflow",
            &workflow,
            "--signer-digest",
            revision,
            "--source-digest",
            revision,
            "--cert-oidc-issuer",
            "https://token.actions.githubusercontent.com",
            "--deny-self-hosted-runners",
        ])
        .stdout(Stdio::null());
    verified(&mut gh).await?;

    Ok(())
}

pub(super) async fn npm(
    ctx: &Transport,
    source: &ManifestSource,
    name: &str,
    version: &str,
    digest: &str,
) -> Result<String, Failure> {
    let root = std::env::var_os("SOURCEFIELD_NPM_PROOF_ROOT")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute() && path.is_dir())
        .ok_or(Failure::Invalid)?;
    let lock = include_bytes!("../../../../../tools/publication-proof/package-lock.json");
    if !digest.starts_with("sha512-")
        || fs::read(root.join("package-lock.json")).map_err(|_| Failure::Invalid)? != lock
    {
        return Err(Failure::Invalid);
    }

    let encoded = name.replace('@', "%40").replace('/', "%2F");
    let endpoint = format!("https://registry.npmjs.org/-/npm/v1/attestations/{encoded}@{version}");
    let bytes = ctx.get(&endpoint).await?;
    let input = Input::create(&bytes)?;
    drop(bytes);

    let mut node = isolated("node");
    node.args(["--eval", include_str!("npm-proof.cjs"), "--"])
        .arg(&input.0)
        .arg(root)
        .args([
            name,
            version,
            digest,
            &source.repository,
            &source.repository_id.to_string(),
            &source.workflow,
        ])
        .stdout(Stdio::piped());

    let revision = verified(&mut node).await?;
    if !commit(&revision) {
        return Err(Failure::Invalid);
    }

    Ok(revision)
}
