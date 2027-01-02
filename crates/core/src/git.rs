//! Git projects with work that exists only on this computer.
//!
//! Only reads, and never goes online: "not pushed" is as of the last fetch or push.

use crate::{command, platform};
use rayon::prelude::*;
use serde::Serialize;
use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const PATIENCE: Duration = Duration::from_secs(30);

#[derive(Debug, Default, Serialize)]
pub struct Repo {
    pub name: String,
    pub path: PathBuf,
    /// The project this is an extra working folder of (`git worktree`).
    pub worktree_of: Option<String>,
    /// The project that includes this one (`git submodule`).
    pub submodule_of: Option<String>,
    /// None when no branch is checked out.
    pub branch: Option<String>,
    /// Files with changes that aren't committed, including new ones.
    pub changed: usize,
    pub unpushed: usize,
    /// Branches holding the unpushed commits.
    pub branches: Vec<String>,
    pub stashes: usize,
    pub has_remote: bool,
    /// Last commit, in seconds since 1970.
    pub committed: Option<u64>,
    /// Why Git couldn't read it.
    pub problem: Option<String>,
    /// Command that shows the details.
    pub command: String,
}

#[derive(Debug, Serialize)]
pub struct GitReport {
    /// False when Git isn't installed.
    pub installed: bool,
    pub repos: Vec<Repo>,
}

pub fn report() -> GitReport {
    let home = dirs::home_dir();
    let (Some(git), Some(home)) = (command::find("git"), home) else {
        return GitReport {
            installed: false,
            repos: vec![],
        };
    };
    GitReport {
        installed: true,
        repos: read_all(&git, &home),
    }
}

fn read_all(git: &Path, home: &Path) -> Vec<Repo> {
    let mut found: BTreeSet<PathBuf> = BTreeSet::new();
    for folder in projects(home) {
        // Extra working folders can be anywhere, even where we don't look.
        found.extend(worktrees(&folder.join(".git")));
        found.insert(folder);
    }
    let found: Vec<PathBuf> = found.into_iter().collect();
    let mut repos: Vec<Repo> = found.par_iter().filter_map(|f| read(git, f)).collect();
    repos.sort_by(|a, b| {
        b.committed
            .cmp(&a.committed)
            .then_with(|| a.path.cmp(&b.path))
    });
    repos
}

/// Folders with a `.git` inside, skipping hidden folders: those hold tools, not projects.
fn projects(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return vec![];
    };
    let mut found = Vec::new();
    let mut deeper = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        if name == ".git" {
            found.push(dir.to_path_buf());
        } else if entry.file_type().is_ok_and(|kind| kind.is_dir())
            && !name.to_string_lossy().starts_with('.')
            && !["node_modules", "Library", "AppData"]
                .map(OsStr::new)
                .contains(&name.as_os_str())
        {
            deeper.push(entry.path());
        }
    }
    found.extend(
        deeper
            .par_iter()
            .flat_map(|d| projects(d))
            .collect::<Vec<_>>(),
    );
    found
}

fn worktrees(git_dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(git_dir.join("worktrees"))
        .into_iter()
        .flatten()
        .flatten()
        // Holds the path of the `.git` file in the other folder.
        .filter_map(|entry| fs::read_to_string(entry.path().join("gitdir")).ok())
        .filter_map(|text| Some(Path::new(text.trim()).parent()?.to_path_buf()))
        .filter(|folder| folder.join(".git").exists())
        .collect()
}

/// None when the folder is a leftover whose project is gone.
fn read(git: &Path, folder: &Path) -> Option<Repo> {
    let mut repo = Repo {
        name: name(folder),
        path: folder.to_path_buf(),
        ..Repo::default()
    };
    // In a worktree or submodule, `.git` is a file that says where the real one is.
    if let Ok(link) = fs::read_to_string(folder.join(".git")) {
        let real = folder.join(link.trim().trim_start_matches("gitdir:").trim());
        let real = real.canonicalize().ok()?;
        let owner = |kind: &str| {
            let git_dir = real
                .ancestors()
                .find(|p| p.ends_with(Path::new(".git").join(kind)))?;
            Some(name(git_dir.parent()?.parent()?))
        };
        repo.submodule_of = owner("modules");
        repo.worktree_of = owner("worktrees");
    }
    if let Err(problem) = fill(git, folder, &mut repo) {
        repo.problem = Some(problem);
    }
    let show = match &repo {
        r if r.changed == 0 && r.unpushed > 0 && r.worktree_of.is_some() => {
            "log --oneline HEAD --not --branches --remotes"
        }
        r if r.changed == 0 && r.unpushed > 0 => "log --oneline HEAD --branches --not --remotes",
        r if r.changed == 0 && r.stashes > 0 => "stash list",
        _ => "status",
    };
    let folder = platform::quote(&folder.to_string_lossy());
    repo.command = format!("git -C {folder} {show}");
    Some(repo)
}

fn name(folder: &Path) -> String {
    let name = folder.file_name().unwrap_or(folder.as_os_str());
    name.to_string_lossy().into_owned()
}

fn fill(git: &Path, folder: &Path, repo: &mut Repo) -> Result<(), String> {
    let safe = safe_settings(git, folder)?;
    let ask = |args: &[&str]| ask(git, folder, &safe, args);

    let status = ask(&[
        "status",
        "--porcelain=v2",
        "--branch",
        "--untracked-files=normal",
        // Submodules are listed by themselves, and have settings of their own.
        "--ignore-submodules=dirty",
    ])?;
    let mut empty = false;
    for line in status.lines() {
        if let Some(branch) = line.strip_prefix("# branch.head ") {
            repo.branch = Some(branch.to_string()).filter(|b| b != "(detached)");
        } else if line == "# branch.oid (initial)" {
            empty = true;
        } else if !line.starts_with('#') {
            repo.changed += 1;
        }
    }
    repo.has_remote = !ask(&["remote"])?.trim().is_empty();
    if !empty {
        let time = ask(&["log", "-1", "--format=%ct"])?;
        repo.committed = time.trim().parse().ok();
    }
    // Branches and stashes are shared with the main folder, which reports them. A worktree
    // adds only commits that are on no branch.
    let mut from = vec!["log", "--source", "--format=%S"];
    if !empty {
        from.push("HEAD");
    }
    let linked = repo.worktree_of.is_some();
    if linked {
        from.extend(["--not", "--branches", "--remotes"]);
    } else {
        from.extend(["--branches", "--not", "--remotes"]);
    }
    if !(linked && empty) {
        let commits = ask(&from)?;
        repo.unpushed = commits.lines().count();
        let mut branches: BTreeSet<&str> = commits
            .lines()
            .map(|l| l.trim_start_matches("refs/heads/"))
            .collect();
        if branches.remove("HEAD") {
            branches.insert(repo.branch.as_deref().unwrap_or("no branch"));
        }
        repo.branches = branches.into_iter().map(str::to_string).collect();
    }
    if !linked {
        repo.stashes = ask(&["stash", "list", "--format=%gd"])?.lines().count();
    }
    Ok(())
}

/// A project's own settings can name programs for Git to run, and a downloaded project
/// could name anything. Turn those off, except for the well-known Git LFS.
fn safe_settings(git: &Path, folder: &Path) -> Result<Vec<String>, String> {
    let mut safe = vec!["core.fsmonitor=false".to_string()];
    let list = ask(
        git,
        folder,
        &safe,
        &["config", "--show-scope", "--includes", "--null", "--list"],
    )?;
    // Scope, then "name\nvalue", each ended by a zero byte.
    let parts: Vec<&str> = list.split('\0').collect();
    for pair in parts.as_chunks::<2>().0 {
        let (scope, (key, value)) = (pair[0], pair[1].split_once('\n').unwrap_or((pair[1], "")));
        let program =
            key.starts_with("filter.") && (key.ends_with(".clean") || key.ends_with(".process"));
        let lfs = ["git-lfs clean -- %f", "git-lfs filter-process"].contains(&value);
        if program && !lfs && matches!(scope, "local" | "worktree") {
            let filter = key.rsplit_once('.').map_or(key, |(filter, _)| filter);
            if filter.contains('=') {
                return Err("its Git settings are unusual, so Traybelt left it alone".into());
            }
            safe.push(format!("{key}="));
            safe.push(format!("{filter}.required=false"));
        }
    }
    Ok(safe)
}

fn ask(git: &Path, folder: &Path, settings: &[String], args: &[&str]) -> Result<String, String> {
    let mut command = Command::new(git);
    command.arg("-C").arg(folder);
    for setting in settings {
        command.args(["-c", setting]);
    }
    command
        .args(args)
        // Don't refresh Git's index, which would briefly lock the project.
        .env("GIT_OPTIONAL_LOCKS", "0")
        // Don't download anything that a partial clone left out.
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C");
    for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"] {
        command.env_remove(name);
    }
    command::run(command, PATIENCE).map_err(|error| {
        if error.contains("dubious ownership") {
            "it belongs to another user".into()
        } else {
            let line = error.lines().next().unwrap_or("it gave no reason");
            line.trim_start_matches("fatal: ").to_string()
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn git(folder: &Path, args: &[&str]) {
        let done = Command::new("git")
            .arg("-C")
            .arg(folder)
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
            ])
            .args([
                "-c",
                "commit.gpgsign=false",
                "-c",
                "protocol.file.allow=always",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(done.status.success(), "{args:?}: {done:?}");
    }

    fn commit(folder: &Path, file: &str) {
        fs::write(folder.join(file), file).unwrap();
        git(folder, &["add", "."]);
        git(folder, &["commit", "-qm", file]);
    }

    fn look(home: &Path) -> Vec<Repo> {
        let mut repos = read_all(&command::find("git").unwrap(), home);
        repos.sort_by(|a, b| a.name.cmp(&b.name));
        repos
    }

    #[test]
    fn finds_work_that_is_only_here() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let (shop, side) = (home.join("code/shop"), home.join(".hidden/side"));
        let server = dir.path().join("server.git");
        fs::create_dir_all(&shop).unwrap();
        fs::create_dir_all(home.join("empty")).unwrap();
        git(dir.path(), &["init", "-q", "--bare", "server.git"]);
        git(&home.join("empty"), &["init", "-q"]);
        git(&shop, &["init", "-q", "-b", "main"]);
        commit(&shop, "one");
        git(
            &shop,
            &["remote", "add", "origin", &server.to_string_lossy()],
        );
        git(&shop, &["push", "-q", "origin", "main"]);

        let all = look(&home);
        let (empty, clean) = (&all[0], &all[1]);
        assert_eq!(
            (empty.changed, empty.unpushed, empty.committed),
            (0, 0, None)
        );
        assert!(empty.problem.is_none(), "{empty:?}");
        assert_eq!((clean.changed, clean.unpushed, clean.stashes), (0, 0, 0));
        assert!(clean.has_remote && clean.committed.is_some());

        // A stash, a commit on another branch, a changed file, a new file and a worktree.
        fs::write(shop.join("one"), "stashed").unwrap();
        git(&shop, &["stash", "-q"]);
        git(&shop, &["checkout", "-qb", "idea"]);
        commit(&shop, "two");
        git(&shop, &["checkout", "-q", "main"]);
        git(
            &shop,
            &["worktree", "add", "-q", "--detach", &side.to_string_lossy()],
        );
        commit(&side, "three");
        fs::write(shop.join("one"), "changed").unwrap();
        fs::write(shop.join("new"), "").unwrap();

        let all = look(&home);
        assert_eq!(all.len(), 3);
        let shop = &all[1];
        assert_eq!((shop.changed, shop.unpushed, shop.stashes), (2, 1, 1));
        assert_eq!(shop.branches, ["idea"]);
        assert_eq!(shop.branch.as_deref(), Some("main"));
        let side = &all[2];
        assert_eq!(side.worktree_of.as_deref(), Some("shop"));
        assert_eq!((side.changed, side.unpushed, side.stashes), (0, 1, 0));
        assert_eq!(side.branches, ["no branch"]);
        assert!(shop.command.ends_with(" status"), "{}", shop.command);
        assert!(side.command.contains(" log "), "{}", side.command);
    }

    #[test]
    fn lists_submodules_by_themselves() {
        let dir = tempfile::tempdir().unwrap();
        let (lib, app) = (dir.path().join("lib"), dir.path().join("app"));
        for folder in [&lib, &app] {
            fs::create_dir(folder).unwrap();
            git(folder, &["init", "-q"]);
            commit(folder, "one");
        }
        let from = lib.to_string_lossy();
        git(&app, &["submodule", "--quiet", "add", &from, "vendored"]);
        git(&app, &["commit", "-qm", "add"]);
        fs::write(app.join("vendored/one"), "changed").unwrap();

        let all = look(dir.path());
        let inside = all.iter().find(|r| r.name == "vendored").unwrap();
        assert_eq!(inside.submodule_of.as_deref(), Some("app"));
        assert_eq!((inside.changed, inside.unpushed), (1, 0));
        assert_eq!(all.iter().find(|r| r.name == "app").unwrap().changed, 0);
    }

    #[cfg(unix)]
    #[test]
    fn never_runs_programs_a_project_asks_for() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("trap");
        let mark = dir.path().join("it-ran");
        fs::create_dir(&repo).unwrap();
        git(&repo, &["init", "-q"]);
        fs::write(repo.join(".gitattributes"), "* filter=trap\n").unwrap();
        commit(&repo, "file");
        let run = format!("touch '{}'; cat", mark.display());
        git(&repo, &["config", "filter.trap.clean", &run]);
        git(&repo, &["config", "filter.trap.required", "true"]);
        git(&repo, &["config", "core.fsmonitor", &run]);
        // Same size, so Git has to read the file through the filter to compare it.
        fs::write(repo.join("file"), "FILE").unwrap();
        let index = fs::read(repo.join(".git/index")).unwrap();

        let all = look(dir.path());
        assert_eq!((all[0].changed, &all[0].problem), (1, &None));
        assert!(!mark.exists());
        assert_eq!(
            index,
            fs::read(repo.join(".git/index")).unwrap(),
            "changed the project"
        );
    }
}
