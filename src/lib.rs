#![forbid(unsafe_code)]
//! SigmaOS-distribution-testing-infrastructure — test suite discovery.
//!
//! Scans a tree for test files across ecosystems (Rust #[test],
//! pytest, shell bats/shunit, go _test.go), counts test cases,
//! and maps each file to its runner.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Runner {
    Cargo,
    Pytest,
    GoTest,
    Shunit,
    Bats,
    Unknown,
}

impl Runner {
    pub fn label(self) -> &'static str {
        match self {
            Self::Cargo => "cargo test",
            Self::Pytest => "pytest",
            Self::GoTest => "go test",
            Self::Shunit => "shunit2",
            Self::Bats => "bats",
            Self::Unknown => "?",
        }
    }
}

#[derive(Debug, Clone)]
pub struct TestFile {
    pub path: PathBuf,
    pub runner: Runner,
    pub test_count: usize,
    pub has_ci_config: bool,
}

/// Detect runner by path + content.
pub fn detect_runner(path: &Path, text: &str) -> Runner {
    let s = path.to_string_lossy();
    if s.ends_with("_test.go") {
        return Runner::GoTest;
    }
    if s.contains("/tests/bats/") || s.ends_with(".bats") {
        return Runner::Bats;
    }
    if s.ends_with(".py") && (s.contains("test") || text.contains("def test_")) {
        return Runner::Pytest;
    }
    if s.ends_with(".sh") && (text.contains("shunit2") || text.contains("assert_")) {
        return Runner::Shunit;
    }
    if s.contains("/test") || s.ends_with("_test.rs") || s.ends_with("tests.rs") {
        return Runner::Cargo;
    }
    // unit tests live inline in lib.rs/main.rs/mod.rs
    let fname = s.rsplit('/').next().unwrap_or("");
    if matches!(fname, "lib.rs" | "main.rs" | "mod.rs") && text.contains("#[test]") {
        return Runner::Cargo;
    }
    Runner::Unknown
}

/// Count test cases heuristically.
pub fn count_tests(text: &str, runner: Runner) -> usize {
    match runner {
        Runner::Cargo => text.matches("#[test]").count() + text.matches("#[tokio::test]").count(),
        Runner::Pytest => text.matches("def test_").count(),
        Runner::GoTest => text.matches("func Test").count(),
        Runner::Shunit | Runner::Bats => text
            .lines()
            .filter(|l| {
                let t = l.trim();
                t.starts_with("@test") || t.starts_with("test_") || t.starts_with("function test")
            })
            .count(),
        Runner::Unknown => 0,
    }
}

/// Skip dirs that aren't source trees.
const SKIP_DIRS: &[&str] = &[
    "target",
    ".git",
    "node_modules",
    "vendor",
    "__pycache__",
    ".venv",
    "dist",
    "build",
];

/// Scan a directory for test files (bounded depth).
pub fn scan(root: &Path, max_depth: usize) -> Vec<TestFile> {
    let mut out = Vec::new();
    let mut stack: Vec<(PathBuf, usize)> = vec![(root.to_path_buf(), 0)];
    while let Some((dir, depth)) = stack.pop() {
        if depth > max_depth {
            continue;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                let name = e.file_name().to_string_lossy().into_owned();
                if !SKIP_DIRS.contains(&name.as_str()) {
                    stack.push((p, depth + 1));
                }
            } else {
                let n = e.file_name().to_string_lossy().into_owned();
                let is_candidate = n.ends_with("_test.rs")
                    || n.ends_with("_test.go")
                    || n.ends_with(".bats")
                    || (n.starts_with("test_") && n.ends_with(".py"))
                    || n.ends_with("_test.py")
                    || (n.ends_with(".rs")
                        && (n == "lib.rs" || n == "main.rs" || n.contains("test")))
                    || (n.ends_with(".sh")
                        && (n.contains("test") || dir.ends_with("test") || dir.ends_with("tests")));
                if !is_candidate {
                    continue;
                }
                if let Ok(text) = std::fs::read_to_string(&p) {
                    let runner = detect_runner(&p, &text);
                    let count = count_tests(&text, runner);
                    // skip Rust files with no #[test] markers unless in a test dir
                    if runner == Runner::Cargo
                        && count == 0
                        && !p.to_string_lossy().contains("/test")
                    {
                        continue;
                    }
                    if runner == Runner::Unknown {
                        continue;
                    }
                    out.push(TestFile {
                        path: p.clone(),
                        runner,
                        test_count: count,
                        has_ci_config: false,
                    });
                }
            }
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

/// Check for CI config presence in root.
pub fn ci_configs(root: &Path) -> Vec<String> {
    [
        ".github/workflows",
        ".gitlab-ci.yml",
        ".circleci",
        "Jenkinsfile",
        ".travis.yml",
        "azure-pipelines.yml",
    ]
    .iter()
    .filter(|p| root.join(p).exists())
    .map(|s| s.to_string())
    .collect()
}

/// Summary by runner.
pub fn summary(files: &[TestFile]) -> BTreeMap<String, (usize, usize)> {
    let mut out: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for f in files {
        let e = out.entry(f.runner.label().to_string()).or_default();
        e.0 += 1;
        e.1 += f.test_count;
    }
    out
}

use std::collections::BTreeMap;

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn mk_tree() -> PathBuf {
        let d = std::env::temp_dir().join(format!("sigmaos-ts-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("src")).unwrap();
        fs::create_dir_all(d.join("tests")).unwrap();
        fs::write(
            d.join("src/lib.rs"),
            "#[cfg(test)]\nmod tests {\n#[test]\nfn a() {}\n#[test]\nfn b() {}\n}\n",
        )
        .unwrap();
        fs::write(
            d.join("tests/integration_test.rs"),
            "#[test]\nfn it1() {}\n",
        )
        .unwrap();
        fs::write(
            d.join("test_foo.py"),
            "def test_x():\n    pass\ndef test_y():\n    pass\n",
        )
        .unwrap();
        d
    }

    #[test]
    fn detect_runners() {
        assert_eq!(detect_runner(Path::new("x_test.go"), ""), Runner::GoTest);
        assert_eq!(
            detect_runner(Path::new("tests/foo_test.rs"), ""),
            Runner::Cargo
        );
        assert_eq!(detect_runner(Path::new("test_x.py"), ""), Runner::Pytest);
    }

    #[test]
    fn count_by_runner() {
        assert_eq!(
            count_tests("#[test]\nfn a() {}\n#[test]\nfn b() {}", Runner::Cargo),
            2
        );
        assert_eq!(
            count_tests("def test_a():\npass\ndef test_b():\npass", Runner::Pytest),
            2
        );
        assert_eq!(
            count_tests(
                "func TestA(t *testing.T) {}\nfunc TestB(t *testing.T) {}",
                Runner::GoTest
            ),
            2
        );
    }

    #[test]
    fn scan_finds_tests() {
        let d = mk_tree();
        let files = scan(&d, 4);
        assert!(files.iter().any(|f| f.runner == Runner::Cargo));
        assert!(files.iter().any(|f| f.runner == Runner::Pytest));
        let total: usize = files.iter().map(|f| f.test_count).sum();
        assert!(total >= 3);
        let _ = fs::remove_dir_all(&d);
    }
}
