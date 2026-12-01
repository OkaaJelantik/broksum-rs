//! Shared helpers for the offline test suite.
//!
//! Every test in this repository is offline: fixtures are read from
//! `tests/fixtures/` (paths resolved against `CARGO_MANIFEST_DIR`, so tests run
//! from any working directory) and HTTP is simulated with `wiremock`.
//!
//! Included via `mod common;` from a test binary; a directory module is not
//! compiled as its own test target.

#![allow(dead_code)]

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde_json::Value;

/// Absolute path to `tests/fixtures/`.
pub fn fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
}

/// Absolute path to one fixture file (name relative to `tests/fixtures/`).
pub fn fixture_path(name: &str) -> PathBuf {
    fixtures_dir().join(name)
}

/// Raw text of one fixture, panicking with an actionable message.
pub fn fixture_text(name: &str) -> String {
    let path = fixture_path(name);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("fixture {} could not be read: {error}", path.display()))
}

/// Parse one fixture into JSON, panicking with an actionable message.
pub fn fixture_json(name: &str) -> Value {
    let path = fixture_path(name);
    let raw = fixture_text(name);
    serde_json::from_str(&raw)
        .unwrap_or_else(|error| panic!("fixture {} is not valid JSON: {error}", path.display()))
}

/// Names (file names only) of every `*.json` fixture, sorted.
pub fn fixture_names() -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(fixtures_dir())
        .unwrap_or_else(|error| {
            panic!(
                "fixtures directory {} could not be read: {error}",
                fixtures_dir().display()
            )
        })
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.path().is_file())
        .filter(|entry| {
            entry
                .path()
                .extension()
                .map(|extension| extension == "json")
                .unwrap_or(false)
        })
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Absolute path to a repository file (relative to `CARGO_MANIFEST_DIR`).
pub fn workspace_path(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(relative)
}

/// Process-wide lock for tests that mutate environment variables.
///
/// Environment variables are global to the test process, so every env-mutating
/// test must hold this lock; [`EnvVar`] restores the previous value on drop.
pub fn env_lock() -> &'static std::sync::Mutex<()> {
    static LOCK: OnceLock<std::sync::Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| std::sync::Mutex::new(()))
}

/// Async-friendly variant of [`env_lock`] for `#[tokio::test]` bodies.
pub fn async_env_lock() -> &'static tokio::sync::Mutex<()> {
    static LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
}

/// Environment variable that is set/unset for a test and restored on drop.
pub struct EnvVar {
    key: &'static str,
    previous: Option<OsString>,
}

impl EnvVar {
    /// Set `key` to `value`, remembering the previous value.
    pub fn set(key: &'static str, value: &str) -> Self {
        let previous = std::env::var_os(key);
        std::env::set_var(key, value);
        EnvVar { key, previous }
    }

    /// Remove `key`, remembering the previous value.
    pub fn unset(key: &'static str) -> Self {
        let previous = std::env::var_os(key);
        std::env::remove_var(key);
        EnvVar { key, previous }
    }
}

impl Drop for EnvVar {
    fn drop(&mut self) {
        match self.previous.take() {
            Some(previous) => std::env::set_var(self.key, previous),
            None => std::env::remove_var(self.key),
        }
    }
}
