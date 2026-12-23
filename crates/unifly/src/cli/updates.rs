//! Release checks use a separate client, independent of controller credentials and TLS settings.

use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use semver::Version;
use serde::{Deserialize, Serialize};

use super::error::CliError;
use super::{GlobalOpts, OutputFormat, output};

const ENDPOINT: &str = "https://api.github.com/repos/hyperb1iss/unifly/releases/latest";
const RELEASES: &str = "https://github.com/hyperb1iss/unifly/releases/latest";
const CURRENT: &str = env!("CARGO_PKG_VERSION");

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
}

#[derive(Serialize)]
struct Report {
    current: &'static str,
    latest: String,
    update_available: bool,
    url: &'static str,
}

impl Report {
    fn describe(&self) -> String {
        if self.update_available {
            format!(
                "unifly {} available (installed {})  {}",
                self.latest, self.current, self.url
            )
        } else {
            format!(
                "unifly {} installed. Latest stable release is {}.",
                self.current, self.latest
            )
        }
    }
}

async fn fetch(endpoint: &str) -> Result<Report, CliError> {
    let network_error = |err: reqwest::Error| CliError::UpdateCheck(err.to_string());
    unifly_api::transport::ensure_crypto_provider();
    let release = reqwest::Client::builder()
        .user_agent("unifly-update-check")
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(5))
        .build()
        .map_err(network_error)?
        .get(endpoint)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(network_error)?
        .json::<Release>()
        .await
        .map_err(network_error)?;
    if release.draft || release.prerelease {
        return Err(CliError::UpdateCheck(
            "expected a published stable release".into(),
        ));
    }
    stable(&release.tag_name)
        .ok_or_else(|| CliError::UpdateCheck("expected a stable release tag like v1.2.3".into()))
}

fn stable(tag: &str) -> Option<Report> {
    let latest = Version::parse(tag.strip_prefix('v')?).ok()?;
    if !latest.pre.is_empty() || !latest.build.is_empty() {
        return None;
    }
    let current = Version::parse(CURRENT).expect("Cargo versions use SemVer");
    Some(Report {
        current: CURRENT,
        latest: latest.to_string(),
        update_available: latest.cmp_precedence(&current).is_gt(),
        url: RELEASES,
    })
}

pub async fn handle(global: &GlobalOpts) -> Result<(), CliError> {
    let report = fetch(ENDPOINT).await?;
    let rendered = output::render_single(&global.output, &report, Report::describe, |r| {
        r.latest.clone()
    });
    output::print_output(&rendered, global.quiet)?;
    Ok(())
}

pub fn enabled(global: &GlobalOpts) -> bool {
    !global.quiet
        && !global.demo
        && !global.demo_fleet
        && matches!(global.output, OutputFormat::Table)
        && std::env::var_os("CI").is_none()
        && std::env::var_os("UNIFLY_NO_UPDATE_CHECK").is_none()
        && io::stdin().is_terminal()
        && io::stdout().is_terminal()
        && io::stderr().is_terminal()
}

/// A positive check counts toward the daily interval only when the caller shows it.
pub struct Notice {
    report: Report,
    cache: PathBuf,
}

impl Notice {
    pub fn message(&self) -> String {
        self.report.describe()
    }

    pub fn shown(self) {
        if let Some(_guard) = lock(&self.cache)
            && std::fs::read_to_string(&self.cache).ok() == Some(format!("v{}", self.report.latest))
        {
            let _ = record(&self.cache, "seen");
        }
    }
}

struct CheckLock(std::fs::File);

impl Drop for CheckLock {
    fn drop(&mut self) {
        // A concurrent fork can hold a copy of the descriptor until exec.
        let _ = self.0.unlock();
    }
}

// Atomic replacement changes the cache inode, so lock a stable sibling.
// Contention means a different process already owns the check.
fn lock(cache: &Path) -> Option<CheckLock> {
    let file = std::fs::File::options()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(cache.with_extension("lock"))
        .ok()?;
    file.try_lock().ok()?;
    Some(CheckLock(file))
}

fn record(cache: &Path, state: &str) -> Option<()> {
    let mut file = tempfile::NamedTempFile::new_in(cache.parent()?).ok()?;
    file.write_all(state.as_bytes()).ok()?;
    file.persist(cache).ok()?;
    Some(())
}

/// Keep GitHub DNS off the controller runtime. Tokio waits for blocking
/// resolver calls at shutdown even if the HTTP future has been dropped.
pub fn background(dashboard: bool) -> tokio::sync::oneshot::Receiver<Notice> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let _ = std::thread::Builder::new()
        .name("unifly-update".into())
        .spawn(move || {
            let Some(dirs) = directories::ProjectDirs::from("", "", "unifly") else {
                return;
            };
            let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            if let Some(notice) = runtime.block_on(automatic(dirs.cache_dir(), ENDPOINT, dashboard))
            {
                let _ = tx.send(notice);
            }
            runtime.shutdown_background();
        });
    rx
}

async fn automatic(dir: &Path, endpoint: &str, dashboard: bool) -> Option<Notice> {
    std::fs::create_dir_all(dir).ok()?;
    let cache = dir.join("update-check");
    let _guard = lock(&cache)?;
    if let Ok(meta) = cache.symlink_metadata()
        && meta.is_file()
        && meta.len() < 128
        && let Ok(modified) = meta.modified()
        && let Ok(age) = modified.elapsed()
        && let Ok(state) = std::fs::read_to_string(&cache)
    {
        match state.as_str() {
            // A short CLI invocation may exit before the request finishes.
            "checking" if !dashboard && age < Duration::from_mins(5) => return None,
            "failed" if age < Duration::from_hours(1) => return None,
            "seen" if age < Duration::from_hours(24) => return None,
            tag => {
                if let Some(report) = stable(tag)
                    && report.update_available
                {
                    return Some(Notice { report, cache });
                }
            }
        }
    }
    record(&cache, "checking")?;
    match fetch(endpoint).await {
        Ok(report) if report.update_available => {
            // Save a pending notice for the next command if this one fails.
            record(&cache, &format!("v{}", report.latest))?;
            return Some(Notice { report, cache });
        }
        Ok(_) => record(&cache, "seen")?,
        Err(_) => record(&cache, "failed")?,
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    async fn github(response: ResponseTemplate) -> MockServer {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/"))
            .respond_with(response)
            .expect(1)
            .mount(&server)
            .await;
        server
    }

    fn release(tag: &str) -> serde_json::Value {
        json!({"tag_name": tag, "draft": false, "prerelease": false})
    }

    #[tokio::test]
    async fn newer_release_produces_one_notice_without_controller_headers() {
        let dir = tempfile::tempdir().expect("cache");
        let server = github(ResponseTemplate::new(200).set_body_json(release("v100.10.0"))).await;
        let notice = automatic(dir.path(), &server.uri(), false)
            .await
            .expect("notice");
        let message = notice.message();
        notice.shown();
        assert!(message.contains("100.10.0") && message.contains(RELEASES));
        assert!(automatic(dir.path(), &server.uri(), false).await.is_none());
        let requests = server.received_requests().await.expect("history");
        let request = requests.first().expect("GET");
        assert_eq!(request.headers["user-agent"], "unifly-update-check");
        for key in ["cookie", "x-api-key", "authorization", "x-csrf-token"] {
            assert!(!request.headers.contains_key(key));
        }
        assert!(request.url.query().is_none() && request.body.is_empty());
    }

    #[tokio::test]
    async fn no_upgrade_for_same_or_older_release() {
        for tag in [format!("v{CURRENT}"), "v0.0.1".to_owned()] {
            let server = github(ResponseTemplate::new(200).set_body_json(release(&tag))).await;
            let report = fetch(&server.uri()).await.expect("report");
            assert!(!report.update_available);
            let json = serde_json::to_value(report).expect("JSON");
            assert_eq!(json["current"], CURRENT);
            assert_eq!(json["latest"], tag.trim_start_matches('v'));
            assert_eq!(json["update_available"], false);
            assert_eq!(json["url"], RELEASES);
        }
    }

    #[tokio::test]
    async fn only_stable_tags_and_successful_replies_count() {
        for body in [
            release("v123.4.5-rc.1"),
            release("v123.4.5\nrun a command"),
            json!({"draft":true,"prerelease":false,"tag_name":"v123.4.5"}),
            json!({"draft":false,"prerelease":true,"tag_name":"v123.4.5"}),
            json!({}),
        ] {
            let server = github(ResponseTemplate::new(200).set_body_json(body)).await;
            assert!(fetch(&server.uri()).await.is_err());
        }
        let server = github(ResponseTemplate::new(403)).await;
        assert!(fetch(&server.uri()).await.is_err());
    }

    #[tokio::test]
    async fn an_unshown_notice_survives_without_another_request() {
        let dir = tempfile::tempdir().expect("cache");
        let server = github(ResponseTemplate::new(200).set_body_json(release("v100.0.0"))).await;
        let pending = automatic(dir.path(), &server.uri(), false)
            .await
            .expect("notice");
        std::fs::File::options()
            .write(true)
            .open(&pending.cache)
            .expect("cache")
            .set_modified(std::time::SystemTime::now() - Duration::from_hours(25))
            .expect("age");
        drop(pending);
        let replay = automatic(dir.path(), &server.uri(), true)
            .await
            .expect("pending");
        assert!(replay.message().contains("100.0.0"));
        replay.shown();
        assert!(automatic(dir.path(), &server.uri(), false).await.is_none());
    }

    #[tokio::test]
    async fn cache_contention_or_failed_marker_skips_the_request() {
        let dir = tempfile::tempdir().expect("cache");
        let cache = dir.path().join("update-check");
        let server = MockServer::start().await;
        let guard = lock(&cache).expect("first writer");
        assert!(automatic(dir.path(), &server.uri(), true).await.is_none());
        let inherited = guard.0.try_clone().expect("duplicate descriptor");
        drop(guard);
        assert!(lock(&cache).is_some());
        drop(inherited);
        // A directory at the target makes atomic persistence fail even as root.
        std::fs::create_dir(&cache).expect("block marker");
        assert!(automatic(dir.path(), &server.uri(), false).await.is_none());
        assert!(
            server
                .received_requests()
                .await
                .expect("history")
                .is_empty()
        );
    }

    #[tokio::test]
    async fn old_acknowledgement_cannot_replace_a_different_pending_update() {
        let dir = tempfile::tempdir().expect("cache");
        let cache = dir.path().join("update-check");
        record(&cache, "v100.0.0").expect("pending");
        let notice = automatic(dir.path(), "", false).await.expect("notice");
        record(&cache, "v101.0.0").expect("new pending");
        notice.shown();
        assert_eq!(std::fs::read_to_string(cache).expect("read"), "v101.0.0");
    }

    #[tokio::test]
    async fn interrupted_cli_checks_do_not_flood_github_or_suppress_dashboard() {
        let dir = tempfile::tempdir().expect("cache");
        record(&dir.path().join("update-check"), "checking").expect("marker");
        let server = github(ResponseTemplate::new(200).set_body_json(release("v100.0.0"))).await;
        assert!(automatic(dir.path(), &server.uri(), false).await.is_none());
        assert!(automatic(dir.path(), &server.uri(), true).await.is_some());
    }

    #[tokio::test]
    async fn failures_are_silent_and_retry_after_cooldown() {
        let dir = tempfile::tempdir().expect("cache");
        let failed = github(ResponseTemplate::new(503)).await;
        assert!(automatic(dir.path(), &failed.uri(), false).await.is_none());
        assert!(automatic(dir.path(), &failed.uri(), false).await.is_none());
        let marker = std::fs::File::options()
            .write(true)
            .open(dir.path().join("update-check"))
            .expect("marker");
        marker
            .set_modified(std::time::SystemTime::now() - Duration::from_secs(3700))
            .expect("age");
        let server = github(ResponseTemplate::new(200).set_body_json(release("v100.0.0"))).await;
        assert!(automatic(dir.path(), &server.uri(), false).await.is_some());
    }
}
