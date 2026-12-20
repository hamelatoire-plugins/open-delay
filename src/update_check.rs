//! The update notice (ADR 0018): an opt-in, once-a-day check for a newer release, shown as a
//! header menu that links to the release page. It never downloads or installs anything.
//!
//! Off by default. When the user turns it on, the editor starts one background thread that
//! reads the release's `latest.json` (or the REST API, if the file is missing) with a timeout,
//! and stores the answer in a shared slot the UI reads without waiting. Failures are silent.
//! Nothing here runs on the audio thread, and `process` never touches it.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The version this build was stamped with (CI sets it from the release tag, ADR 0010).
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
/// Every release URL must start with this, so a bad file never opens another site.
pub const REPO_PREFIX: &str = "https://github.com/hamelatoire-plugins/open-delay/";
const LATEST_ASSET: &str = "https://github.com/hamelatoire-plugins/open-delay/releases/latest/download/latest.json";
const LATEST_API: &str = "https://api.github.com/repos/hamelatoire-plugins/open-delay/releases/latest";
const TIMEOUT: Duration = Duration::from_secs(5);
/// Larger than any `latest.json` or release-API answer we need, so a huge response stops early.
const MAX_BYTES: u64 = 64 * 1024;
const DAY: u64 = 24 * 60 * 60;

/// A version as the tags are written: `v<major>.<minor>.<patch>`.
pub type Version = (u64, u64, u64);

/// A release newer than the running build, as the check found it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Notice {
    pub version: Version,
    pub tag: String,
    pub url: String,
}

/// What the plugin keeps between sessions, in `update.json` (ADR 0018). Global, not per session,
/// so every instance shares one daily check and one skipped version. Missing or unreadable means
/// the defaults: off, never checked, nothing skipped.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub enabled: bool,
    /// Unix seconds of the last attempt. A failed attempt counts, so an offline machine doesn't retry on every open.
    pub last_attempt: Option<u64>,
    /// The tag the user chose to skip.
    pub skipped: Option<String>,
    /// The newest release the last successful check found, kept so the notice survives the daily throttle.
    pub found: Option<Notice>,
}

/// A version as the tags are written. A leading `v` is accepted; anything else (a pre-release
/// suffix, a fourth part, an empty part) is `None`, so a malformed tag never makes a notice.
pub fn parse_version(text: &str) -> Option<Version> {
    let text = text.strip_prefix('v').unwrap_or(text);
    let mut parts = text.split('.');
    let major = parse_part(parts.next()?)?;
    let minor = parse_part(parts.next()?)?;
    let patch = parse_part(parts.next()?)?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

fn parse_part(part: &str) -> Option<u64> {
    if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    part.parse().ok()
}

/// Builds a notice from a tag and URL, refusing a tag that isn't a version or a URL outside this repository.
fn notice_from(tag: &str, url: &str, repo_prefix: &str) -> Option<Notice> {
    let version = parse_version(tag)?;
    if !url.starts_with(repo_prefix) {
        return None;
    }
    Some(Notice { version, tag: tag.to_string(), url: url.to_string() })
}

/// Reads the `latest.json` each release carries (ADR 0018). Malformed input is `None`.
pub fn parse_latest(json: &str, repo_prefix: &str) -> Option<Notice> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    notice_from(value.get("tag")?.as_str()?, value.get("url")?.as_str()?, repo_prefix)
}

/// Reads the REST API's answer for `releases/latest` (the fallback for releases without the file).
pub fn parse_release_api(json: &str, repo_prefix: &str) -> Option<Notice> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    notice_from(value.get("tag_name")?.as_str()?, value.get("html_url")?.as_str()?, repo_prefix)
}

/// Whether to show a notice: the release is newer than the running build and not skipped.
pub fn should_show(notice: &Notice, current: Version, skipped: Option<&str>) -> bool {
    notice.version > current && skipped != Some(notice.tag.as_str())
}

/// The daily throttle: a check runs when the last attempt was at least 24 hours ago, or never.
/// A clock that moved backwards doesn't count as due.
pub fn check_due(last_attempt: Option<u64>, now: u64) -> bool {
    match last_attempt {
        None => true,
        Some(last) => now.saturating_sub(last) >= DAY,
    }
}

/// The only User-Agent the check sends: the plugin's name and version.
pub fn user_agent(version: &str) -> String {
    format!("OpenDelay/{version}")
}

/// Where `update.json` lives: the per-user data folder, under the plugin's name.
pub fn state_path() -> Option<PathBuf> {
    dirs::data_dir().map(|dir| dir.join("open-delay").join("update.json"))
}

/// Serialises every read and write of the state file, so a check and a menu click can't clobber each other.
static STATE_FILE: Mutex<()> = Mutex::new(());

pub fn load(path: &Path) -> State {
    let _guard = STATE_FILE.lock().unwrap_or_else(|e| e.into_inner());
    read_state(path)
}

fn read_state(path: &Path) -> State {
    fs::read_to_string(path).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
}

/// Loads, changes and saves the state in one locked step. Write errors are ignored: the notice
/// is a convenience, and a folder that can't be written just means the choice isn't remembered.
pub fn update<T>(path: &Path, change: impl FnOnce(&mut State) -> T) -> T {
    let _guard = STATE_FILE.lock().unwrap_or_else(|e| e.into_inner());
    let mut state = read_state(path);
    let out = change(&mut state);
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    if let Ok(text) = serde_json::to_string_pretty(&state) {
        let _ = fs::write(path, text);
    }
    out
}

/// One check, with the network passed in so tests never make a request. Returns the release to
/// show, or `None`. Off means no fetch at all. Within a day of the last attempt it returns the
/// cached answer without fetching. Otherwise it records the attempt first, then fetches, and
/// keeps the previous answer if the fetch fails.
pub fn run_check(path: &Path, now: u64, fetch: impl FnOnce() -> Option<Notice>) -> Option<Notice> {
    enum Step {
        Off,
        Cached(Option<Notice>),
        Fetch,
    }
    let step = update(path, |s| {
        if !s.enabled {
            return Step::Off;
        }
        if !check_due(s.last_attempt, now) {
            return Step::Cached(s.found.clone());
        }
        s.last_attempt = Some(now);
        Step::Fetch
    });
    match step {
        Step::Off => None,
        Step::Cached(found) => found,
        Step::Fetch => {
            let fetched = fetch();
            update(path, |s| {
                if let Some(found) = fetched {
                    s.found = Some(found);
                }
                s.found.clone()
            })
        }
    }
}

/// The real fetch: `latest.json` from the release, then the REST API if that file is missing.
/// Every error is `None`. Only called from the background thread.
pub fn fetch_notice() -> Option<Notice> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .user_agent(user_agent(CURRENT))
        .build()
        .into();
    match get_text(&agent, LATEST_ASSET) {
        Ok(text) => parse_latest(&text, REPO_PREFIX),
        Err(ureq::Error::StatusCode(404)) => get_text(&agent, LATEST_API).ok().and_then(|t| parse_release_api(&t, REPO_PREFIX)),
        Err(_) => None,
    }
}

fn get_text(agent: &ureq::Agent, url: &str) -> Result<String, ureq::Error> {
    let mut response = agent.get(url).call()?;
    response.body_mut().with_config().limit(MAX_BYTES).read_to_string()
}

/// Opens the release page in the user's browser. Only ever called with a URL that passed `REPO_PREFIX`.
pub fn open_release_page(url: &str) {
    let mut command = if cfg!(target_os = "windows") {
        let mut c = std::process::Command::new("rundll32");
        c.arg("url.dll,FileProtocolHandler").arg(url);
        c
    } else if cfg!(target_os = "macos") {
        let mut c = std::process::Command::new("open");
        c.arg(url);
        c
    } else {
        let mut c = std::process::Command::new("xdg-open");
        c.arg(url);
        c
    };
    let _ = command.spawn();
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// The editor's view of the update check: the saved choices, the last answer and the thread
/// that fetches it. Lives in the editor only; `process` never sees it.
pub struct Updates {
    path: Option<PathBuf>,
    /// A copy of the saved state for the menu. The check thread also writes the file.
    pub state: State,
    /// The last answer, written by the check thread and read by the UI without waiting.
    found: Arc<Mutex<Option<Notice>>>,
    /// Dismissed for this window only.
    dismissed: bool,
}

impl Updates {
    pub fn new() -> Self {
        let path = state_path();
        let state = path.as_deref().map(load).unwrap_or_default();
        let found = Arc::new(Mutex::new(state.found.clone()));
        Self { path, state, found, dismissed: false }
    }

    /// Called when the window opens. If the user has turned the check on, starts one background
    /// check (which does nothing on the network within a day of the last attempt).
    pub fn start(&mut self) {
        if self.state.enabled {
            self.spawn_check();
        }
    }

    fn spawn_check(&self) {
        let (Some(path), slot) = (self.path.clone(), self.found.clone()) else {
            return;
        };
        std::thread::spawn(move || {
            let result = run_check(&path, now_secs(), fetch_notice);
            if let Ok(mut found) = slot.lock() {
                *found = result;
            }
        });
    }

    pub fn set_enabled(&mut self, on: bool) {
        let Some(path) = self.path.clone() else {
            return;
        };
        self.state = update(&path, |s| {
            s.enabled = on;
            s.clone()
        });
        if on {
            self.spawn_check();
        }
    }

    pub fn skip(&mut self, tag: &str) {
        let Some(path) = self.path.clone() else {
            return;
        };
        self.state = update(&path, |s| {
            s.skipped = Some(tag.to_string());
            s.clone()
        });
    }

    pub fn dismiss(&mut self) {
        self.dismissed = true;
    }

    /// The notice to show now, if any: the check is on, the user hasn't dismissed it or skipped that release,
    /// and the release is newer than this build. Never waits for the check thread.
    pub fn visible(&self) -> Option<Notice> {
        if !self.state.enabled || self.dismissed {
            return None;
        }
        let found = self.found.try_lock().ok()?.clone()?;
        let current = parse_version(CURRENT)?;
        should_show(&found, current, self.state.skipped.as_deref()).then_some(found)
    }
}

impl Default for Updates {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PREFIX: &str = "https://github.com/hamelatoire-plugins/open-delay/";

    fn latest(tag: &str, url: &str) -> String {
        format!(r#"{{"version":"{}","tag":"{tag}","url":"{url}","published":"2026-12-01T10:00:00Z"}}"#, tag.trim_start_matches('v'))
    }

    fn notice(tag: &str) -> Notice {
        parse_latest(&latest(tag, &format!("{PREFIX}releases/tag/{tag}")), PREFIX).expect("valid")
    }

    /// A scratch file in the temp folder, unique to the test, removed when dropped.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("od-update-test-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            Self(dir.join("update.json"))
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            if let Some(dir) = self.0.parent() {
                let _ = fs::remove_dir_all(dir);
            }
        }
    }

    #[test]
    fn parses_tags_with_and_without_the_v() {
        assert_eq!(parse_version("v0.6.0"), Some((0, 6, 0)));
        assert_eq!(parse_version("1.2.3"), Some((1, 2, 3)));
    }

    #[test]
    fn rejects_what_is_not_a_plain_three_part_version() {
        for bad in ["", "v", "v1.2", "v1.2.3.4", "v1.2.3-rc1", "v1.x.3", "v.1.2", "v1..2", "v-1.2.3", "latest"] {
            assert_eq!(parse_version(bad), None, "{bad}");
        }
    }

    #[test]
    fn compares_numbers_not_text() {
        // As text, "0.10.0" sorts before "0.9.0"; as versions it is newer.
        assert!(parse_version("v0.10.0") > parse_version("v0.9.0"));
        assert!(parse_version("v0.6.1") > parse_version("v0.6.0"));
        assert!(parse_version("v1.0.0") > parse_version("v0.99.99"));
        assert!(!(parse_version("v0.6.0") > parse_version("v0.6.0")));
    }

    #[test]
    fn parses_a_latest_json_for_this_plugin() {
        let json = latest("v0.6.0", "https://github.com/hamelatoire-plugins/open-delay/releases/tag/v0.6.0");
        let notice = parse_latest(&json, PREFIX).expect("valid file");
        assert_eq!(notice.version, (0, 6, 0));
        assert_eq!(notice.tag, "v0.6.0");
    }

    #[test]
    fn parses_the_rest_api_answer_for_this_plugin() {
        let json = r#"{"tag_name":"v0.6.1","html_url":"https://github.com/hamelatoire-plugins/open-delay/releases/tag/v0.6.1","draft":false}"#;
        let notice = parse_release_api(json, PREFIX).expect("valid answer");
        assert_eq!(notice.version, (0, 6, 1));
        assert_eq!(parse_release_api(r#"{"tag_name":"v0.6.1"}"#, PREFIX), None, "no page URL");
    }

    #[test]
    fn refuses_a_url_outside_this_repository() {
        let json = latest("v0.6.0", "https://example.com/evil");
        assert_eq!(parse_latest(&json, PREFIX), None);
        let other_repo = latest("v0.6.0", "https://github.com/hamelatoire-plugins/open-lofi/releases/tag/v0.6.0");
        assert_eq!(parse_latest(&other_repo, PREFIX), None);
    }

    #[test]
    fn malformed_files_fail_silently() {
        assert_eq!(parse_latest("", PREFIX), None);
        assert_eq!(parse_latest("not json", PREFIX), None);
        assert_eq!(parse_latest(r#"{"tag":"v0.6.0"}"#, PREFIX), None);
        assert_eq!(parse_latest(&latest("latest", &format!("{PREFIX}releases/tag/latest")), PREFIX), None);
    }

    #[test]
    fn shows_only_a_newer_unskipped_release() {
        let n = notice("v0.6.1");
        assert!(should_show(&n, (0, 6, 0), None));
        assert!(!should_show(&n, (0, 6, 1), None), "same version");
        assert!(!should_show(&n, (0, 7, 0), None), "running newer");
        assert!(!should_show(&n, (0, 6, 0), Some("v0.6.1")), "skipped");
        assert!(should_show(&n, (0, 6, 0), Some("v0.6.0")), "skipping an older one");
    }

    #[test]
    fn checks_at_most_once_a_day() {
        assert!(check_due(None, 1_000));
        assert!(!check_due(Some(1_000), 1_000 + DAY - 1));
        assert!(check_due(Some(1_000), 1_000 + DAY));
        // A clock that moved backwards doesn't underflow into a check every time.
        assert!(!check_due(Some(2_000), 1_000));
    }

    #[test]
    fn user_agent_carries_no_identifiers() {
        assert_eq!(user_agent("0.6.0"), "OpenDelay/0.6.0");
    }

    #[test]
    fn the_default_is_off_and_nothing_is_fetched() {
        let scratch = Scratch::new("default-off");
        assert!(!load(&scratch.0).enabled);
        let result = run_check(&scratch.0, 1_000, || panic!("off must not fetch"));
        assert_eq!(result, None);
    }

    #[test]
    fn a_check_runs_once_a_day_and_keeps_the_answer() {
        let scratch = Scratch::new("throttle");
        update(&scratch.0, |s| s.enabled = true);
        let mut calls = 0;
        let first = run_check(&scratch.0, 1_000, || {
            calls += 1;
            Some(notice("v0.6.1"))
        });
        assert_eq!(first.map(|n| n.tag), Some("v0.6.1".to_string()));
        // Within a day: the cached answer, no fetch.
        let again = run_check(&scratch.0, 1_000 + 60, || panic!("throttled"));
        assert_eq!(again.map(|n| n.tag), Some("v0.6.1".to_string()));
        // After a day: fetches again. A failed fetch keeps the previous answer.
        let later = run_check(&scratch.0, 1_000 + DAY, || None);
        assert_eq!(later.map(|n| n.tag), Some("v0.6.1".to_string()));
        assert_eq!(calls, 1);
    }

    #[test]
    fn an_offline_attempt_counts_against_the_day() {
        let scratch = Scratch::new("offline");
        update(&scratch.0, |s| s.enabled = true);
        assert_eq!(run_check(&scratch.0, 5_000, || None), None);
        assert_eq!(load(&scratch.0).last_attempt, Some(5_000));
        run_check(&scratch.0, 5_000 + 60, || panic!("failed attempt must throttle"));
    }

    #[test]
    fn the_state_survives_a_round_trip_and_missing_files_are_defaults() {
        let scratch = Scratch::new("round-trip");
        assert_eq!(load(&scratch.0), State::default());
        update(&scratch.0, |s| {
            s.enabled = true;
            s.skipped = Some("v0.6.1".into());
            s.found = Some(notice("v0.6.2"));
        });
        let state = load(&scratch.0);
        assert!(state.enabled);
        assert_eq!(state.skipped.as_deref(), Some("v0.6.1"));
        assert_eq!(state.found.map(|n| n.version), Some((0, 6, 2)));
    }

    #[test]
    fn the_state_file_holds_only_the_choices_and_the_answer() {
        let scratch = Scratch::new("contents");
        update(&scratch.0, |s| s.enabled = true);
        let text = fs::read_to_string(&scratch.0).expect("written");
        for key in ["enabled", "last_attempt", "skipped", "found"] {
            assert!(text.contains(key), "{key}");
        }
        let value: serde_json::Value = serde_json::from_str(&text).expect("json");
        let keys: Vec<&str> = value.as_object().expect("object").keys().map(String::as_str).collect();
        assert_eq!(keys.len(), 4, "no identifiers beyond the four fields: {keys:?}");
    }
}
