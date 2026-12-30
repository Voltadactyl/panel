//! Fetches the code of services that are built from a GitHub repository.

use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use futures_util::{Stream, stream};
use serde::{Deserialize, Serialize};
use tokio::{io::AsyncReadExt, process::Command, time::timeout};

use crate::{
    auth::random_hex,
    error::ApiError,
    recipes::{self, Commands, Files},
    secrets::Sealed,
    templates::Env,
};

/// Where a Dockerfile usually is.
const DOCKERFILE: &str = "Dockerfile";
/// The one that the panel writes itself.
const OWN_DOCKERFILE: &str = ".voltadactyl.Dockerfile";

/// Where to find the code of a service.
#[derive(Clone, sqlx::FromRow)]
pub struct Repo {
    pub repo: String,
    pub branch: String,
    pub dockerfile: String,
    pub token: Sealed,
    pub auto_deploy: bool,
    /// These two are only for repositories without a Dockerfile.
    pub build_command: String,
    pub start_command: String,
}

/// What an admin fills in about a repository.
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct NewRepo {
    repo: String,
    /// The repository's default branch if left out.
    branch: String,
    dockerfile: String,
    /// Keeps the saved token if left out.
    token: String,
    auto_deploy: bool,
    build_command: String,
    start_command: String,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Source {
    repo: String,
    branch: String,
    dockerfile: String,
    has_token: bool,
    auto_deploy: bool,
    build_command: String,
    start_command: String,
    /// What kind of app it is, if the panel wrote its Dockerfile.
    recipe: Option<String>,
    commit: Option<String>,
    message: Option<String>,
    /// Unix timestamp in seconds.
    deployed_at: Option<i64>,
    /// Why the last deploy failed.
    pub error: Option<String>,
    pub log: String,
}

/// The columns of a [`Source`].
pub const SOURCE: &str = "repo, branch, dockerfile, token <> '' AS has_token, auto_deploy,
                          build_command, start_command, recipe, commit,
                          message, extract(epoch FROM deployed_at)::bigint AS deployed_at,
                          error, log";

impl NewRepo {
    /// Checks that the repository and branch exist and can be read.
    pub async fn check(self, saved_token: Sealed) -> Result<Repo, ApiError> {
        let repo = read_name(&self.repo).ok_or(ApiError::Invalid(
            "Enter the repository as owner/name, or paste its address on GitHub.",
        ))?;
        let branch = self.branch.trim();
        // These are passed to git, so they can't look like options.
        if branch.len() > 200
            || branch.starts_with('-')
            || !branch.bytes().all(|b| b.is_ascii_graphic())
        {
            return Err(ApiError::Invalid("Enter a branch such as main."));
        }
        let dockerfile = match self.dockerfile.trim().trim_start_matches("./") {
            "" => DOCKERFILE,
            path => path,
        };
        if dockerfile.len() > 200
            || dockerfile.starts_with(['-', '/'])
            || dockerfile.split('/').any(|part| part == "..")
            || dockerfile.contains(char::is_control)
        {
            return Err(ApiError::Invalid(
                "Enter where the Dockerfile is in the repository, such as app/Dockerfile.",
            ));
        }
        let token = match self.token.trim() {
            "" => saved_token,
            token => Sealed(token.into()),
        };
        if token.len() > 500 || !token.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(ApiError::Invalid("This doesn't look like an access token."));
        }
        let commands = [&self.build_command, &self.start_command].map(|text| text.trim());
        if commands
            .iter()
            .any(|text| text.len() > 1000 || text.contains(char::is_control))
        {
            return Err(ApiError::Invalid(
                "Enter each command on one line, of up to 1000 characters.",
            ));
        }
        let mut checked = Repo {
            build_command: commands[0].into(),
            start_command: commands[1].into(),
            repo,
            branch: branch.into(),
            dockerfile: dockerfile.into(),
            token,
            auto_deploy: self.auto_deploy,
        };
        if checked.branch.is_empty() {
            checked.branch = checked.default_branch().await.map_err(ApiError::Refused)?;
        }
        checked.latest().await.map_err(ApiError::Refused)?;
        Ok(checked)
    }
}

/// Reads owner/name, also from an address on GitHub.
fn read_name(text: &str) -> Option<String> {
    let text = text.trim();
    let path = ["https://github.com/", "http://github.com/", "github.com/"]
        .iter()
        .find_map(|start| text.strip_prefix(start))
        .unwrap_or(text);
    let mut parts = path.trim_end_matches('/').split('/');
    let (owner, name) = (parts.next()?, parts.next()?);
    let name = name.strip_suffix(".git").unwrap_or(name);
    let ok = parts.next().is_none()
        && (1..=39).contains(&owner.len())
        && !owner.starts_with('-')
        && owner
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && (1..=100).contains(&name.len())
        && !matches!(name, "." | "..")
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
    ok.then(|| format!("{owner}/{name}"))
}

impl Repo {
    fn url(&self) -> String {
        format!("https://github.com/{}", self.repo)
    }

    /// The commit at the end of the branch.
    pub async fn latest(&self) -> Result<String, String> {
        let branch = format!("refs/heads/{}", self.branch);
        let output = self.git(&["ls-remote", "--", &self.url(), &branch]).await?;
        output
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .find(|(_, name)| *name == branch)
            .map(|(commit, _)| commit.into())
            .ok_or_else(|| format!("The repository has no branch named {}.", self.branch))
    }

    async fn default_branch(&self) -> Result<String, String> {
        let output = self
            .git(&["ls-remote", "--symref", "--", &self.url(), "HEAD"])
            .await?;
        output
            .lines()
            .find_map(|line| line.strip_prefix("ref: refs/heads/")?.split('\t').next())
            .map(Into::into)
            .ok_or_else(|| "The repository is still empty.".into())
    }

    /// Downloads the newest version of the code.
    pub async fn fetch(&self) -> Result<Code, String> {
        let id = random_hex(8).map_err(|_| "The panel couldn't make a folder.")?;
        let code = Code {
            folder: std::env::temp_dir().join(format!("voltadactyl-code-{id}")),
        };
        let folder = code.folder.to_string_lossy();
        self.git(&[
            "clone",
            "--quiet",
            "--depth=1",
            "--single-branch",
            &format!("--branch={}", self.branch),
            "--",
            &self.url(),
            &folder,
        ])
        .await?;
        Ok(code)
    }

    /// The Dockerfile to use. Writes one if the repository doesn't have it, and then also says
    /// what kind of app it found.
    pub fn prepare(&self, code: &Code, env: &Env) -> Result<(String, Option<String>), String> {
        if code.folder.join(&self.dockerfile).is_file() {
            return Ok((self.dockerfile.clone(), None));
        }
        if self.dockerfile != DOCKERFILE {
            return Err(format!("The repository has no file {}.", self.dockerfile));
        }
        let files = Files::new(&code.folder).ok_or("The code is gone.")?;
        let commands = Commands {
            build: &self.build_command,
            start: &self.start_command,
        };
        let recipe = recipes::write(&files, commands, env)?;
        let ignored = files.read(".dockerignore").unwrap_or_default();
        // Packages from another computer may not work here.
        let ignored = format!("{ignored}\n**/node_modules\n**/.venv\n");
        for (name, text) in [
            (OWN_DOCKERFILE.to_owned(), &recipe.dockerfile),
            (format!("{OWN_DOCKERFILE}.dockerignore"), &ignored),
        ] {
            let path = code.folder.join(name);
            // The repository could have a link here that leads to another file.
            let _ = fs::remove_file(&path);
            let made = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path);
            made.and_then(|mut file| file.write_all(text.as_bytes()))
                .map_err(|error| format!("The panel couldn't write a Dockerfile: {error}"))?;
        }
        Ok((OWN_DOCKERFILE.into(), Some(recipe.name)))
    }

    async fn git(&self, args: &[&str]) -> Result<String, String> {
        // Only GitHub gets the token, and it doesn't show up in the list of processes.
        let helper =
            "!f() { echo username=x-access-token; echo \"password=$VOLTADACTYL_TOKEN\"; }; f";
        let mut git = Command::new("git");
        git.args(["-c", "credential.helper="]);
        if !self.token.is_empty() {
            git.arg("-c")
                .arg(format!("credential.https://github.com.helper={helper}"));
        }
        run(git
            .args(args)
            .env("VOLTADACTYL_TOKEN", &*self.token)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env_remove("GIT_ASKPASS")
            .env_remove("SSH_ASKPASS"))
        .await
    }
}

async fn run(command: &mut Command) -> Result<String, String> {
    let output = command.stdin(Stdio::null()).kill_on_drop(true).output();
    let output = timeout(Duration::from_secs(300), output)
        .await
        .map_err(|_| "GitHub took too long to answer.")?
        .map_err(|error| {
            tracing::error!(%error, "couldn't run git");
            "The panel couldn't run git. Check that it's installed."
        })?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    let reason = String::from_utf8_lossy(&output.stderr);
    tracing::warn!(%reason, "git failed");
    Err(explain(&reason))
}

fn explain(reason: &str) -> String {
    let has = |texts: &[&str]| texts.iter().any(|text| reason.contains(text));
    if has(&[
        "not found",
        "could not read Username",
        "Authentication failed",
        "error: 403",
    ]) {
        "GitHub doesn't show this repository to the panel. Check its name. If it's private, add an access token that can read it.".into()
    } else if has(&["Could not resolve host", "Failed to connect", "timed out"]) {
        "The panel can't reach GitHub.".into()
    } else {
        let mut lines = reason.lines().rev();
        let line = lines.find_map(|line| line.strip_prefix("fatal: "));
        format!("Git failed: {}", line.unwrap_or(reason.trim()))
    }
}

/// A folder with a repository's code, which is deleted when dropped.
pub struct Code {
    folder: PathBuf,
}

impl Drop for Code {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

impl Code {
    /// The commit and the first line of its message.
    pub async fn commit(&self) -> Result<(String, String), String> {
        let mut git = Command::new("git");
        git.arg("-C")
            .arg(&self.folder)
            .args(["log", "-1", "--format=%H%n%s"]);
        let output = run(&mut git).await?;
        let (commit, message) = output.split_once('\n').ok_or("The commit has no id.")?;
        Ok((commit.into(), message.trim().into()))
    }

    /// The files to build with, as a tar file.
    pub fn pack(
        &self,
        dockerfile: &str,
    ) -> io::Result<impl Stream<Item = io::Result<Vec<u8>>> + Send + use<>> {
        // A Dockerfile can have a list of its own.
        let ignore = [&format!("{dockerfile}.dockerignore"), ".dockerignore"]
            .iter()
            .find_map(|name| Files::new(&self.folder)?.read(name))
            .unwrap_or_default();
        let ignore = Ignore::read(&ignore);
        let mut paths = Vec::new();
        list(&self.folder, "", &mut |path| {
            if path == dockerfile || !ignore.matches(path) {
                paths.extend_from_slice(path.as_bytes());
                paths.push(0);
            }
        })?;
        // Inside git's own folder, so that it's never one of the files.
        let names = self.folder.join(".git/voltadactyl-files");
        fs::write(&names, paths)?;

        let mut tar = Command::new("tar")
            .arg("-C")
            .arg(&self.folder)
            .args([
                "--create",
                "--no-recursion",
                "--null",
                "--verbatim-files-from",
            ])
            .arg("--files-from")
            .arg(names)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;
        let output = tar.stdout.take().ok_or(io::Error::other("no output"))?;
        // Holds on to the process, because it stops when dropped.
        Ok(stream::try_unfold(
            (tar, output),
            async |(mut tar, mut output)| {
                let mut chunk = vec![0; 64 * 1024];
                let length = output.read(&mut chunk).await?;
                if length == 0 {
                    let status = tar.wait().await?;
                    return if status.success() {
                        Ok(None)
                    } else {
                        Err(io::Error::other("tar failed"))
                    };
                }
                chunk.truncate(length);
                Ok(Some((chunk, (tar, output))))
            },
        ))
    }
}

/// Goes over everything in a folder except git's own files. Doesn't follow links.
fn list(root: &Path, folder: &str, found: &mut impl FnMut(&str)) -> io::Result<()> {
    for entry in fs::read_dir(root.join(folder))? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name
            .to_str()
            .ok_or(io::Error::other("a file name isn't valid UTF-8"))?;
        if folder.is_empty() && name == ".git" {
            continue;
        }
        let path = if folder.is_empty() {
            name.into()
        } else {
            format!("{folder}/{name}")
        };
        if entry.file_type()?.is_dir() {
            list(root, &path, found)?;
        } else {
            found(&path);
        }
    }
    Ok(())
}

/// The rules of a .dockerignore file. Docker only applies them itself to local folders.
struct Ignore(Vec<(bool, Vec<String>)>);

impl Ignore {
    fn read(text: &str) -> Self {
        let rule = |line: &str| {
            let (ignored, pattern) = match line.strip_prefix('!') {
                Some(pattern) => (false, pattern),
                None => (true, line),
            };
            let parts = pattern
                .trim()
                .split('/')
                .filter(|part| !matches!(*part, "" | "."));
            (ignored, parts.map(Into::into).collect())
        };
        Self(
            text.trim_start_matches('\u{feff}')
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty() && !line.starts_with('#'))
                .map(rule)
                .filter(|(_, parts): &(bool, Vec<String>)| !parts.is_empty())
                .collect(),
        )
    }

    /// The last rule that matches a file decides.
    fn matches(&self, path: &str) -> bool {
        let path: Vec<_> = path.split('/').collect();
        self.0
            .iter()
            .rfind(|(_, rule)| matches_path(rule, &path))
            .is_some_and(|(ignored, _)| *ignored)
    }
}

/// Whether a rule matches a path or one of the folders it's in.
fn matches_path(rule: &[String], path: &[&str]) -> bool {
    match rule.split_first() {
        None => true,
        Some((first, rest)) if first == "**" => {
            // At the end, it only matches what's inside a folder.
            let least = usize::from(rest.is_empty());
            (least..=path.len()).any(|skip| matches_path(rest, &path[skip..]))
        }
        Some((first, rest)) => path.split_first().is_some_and(|(name, inside)| {
            let pattern: Vec<_> = first.chars().collect();
            let name: Vec<_> = name.chars().collect();
            matches_name(&pattern, &name) && matches_path(rest, inside)
        }),
    }
}

/// Matches with `*` for any text and `?` for any character.
fn matches_name(pattern: &[char], name: &[char]) -> bool {
    match pattern.split_first() {
        None => name.is_empty(),
        Some(('*', rest)) => (0..=name.len()).any(|skip| matches_name(rest, &name[skip..])),
        Some((first, rest)) => name.split_first().is_some_and(|(char, others)| {
            (first == char || *first == '?') && matches_name(rest, others)
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::{Ignore, read_name};

    #[test]
    fn files_are_ignored() {
        let ignore = Ignore::read(
            "# comment\nnode_modules\n/dist/\n**/*.log\n*.md\n!README.md\ndocs/**\n.env*\n",
        );
        for path in [
            "node_modules/a/b.js",
            "dist/app.js",
            "error.log",
            "a/b/error.log",
            "NOTES.md",
            "docs/a/b",
            ".env.local",
        ] {
            assert!(ignore.matches(path), "{path}");
        }
        for path in [
            "src/node_modules/a.js",
            "src/dist",
            "README.md",
            "src/NOTES.md",
            "docs",
            "log",
        ] {
            assert!(!ignore.matches(path), "{path}");
        }
        let only = Ignore::read("**\n!src\n");
        assert!(only.matches("a") && !only.matches("src/a"));
        assert!(!Ignore::read("").matches("a"));
    }

    #[test]
    fn repositories_are_read() {
        for text in [
            "owner/my.app",
            " https://github.com/owner/my.app ",
            "https://github.com/owner/my.app.git",
            "github.com/owner/my.app/",
        ] {
            assert_eq!(read_name(text).as_deref(), Some("owner/my.app"), "{text}");
        }
        for text in [
            "",
            "owner",
            "-owner/app",
            "owner/..",
            "owner/app/tree/main",
            "https://gitlab.com/owner/app",
            "owner/a b",
            "owner/app?x=y",
        ] {
            assert_eq!(read_name(text), None, "{text}");
        }
    }
}
