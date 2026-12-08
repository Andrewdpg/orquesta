//! What an agent asks of the project's environment (phase F.6).
//!
//! A step may leave `needs.yaml` beside its handoff note when the environment lacks something:
//! a package, a tool, a baseline check. Orquesta validates it, turns it into a preparation proposal and
//! stops the job until a person saves it. An agent never changes the environment: it only proposes.

use serde::Deserialize;

/// The most needs one file may carry; more is a sign the agent is guessing.
pub const MAX_NEEDS: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    /// A Debian package (`apt-get install`).
    Apt,
    /// A Python package (`pip install`).
    Pip,
    /// A Node package, installed globally (`npm install -g`).
    Npm,
    /// A single `RUN`, `ENV` or `ARG` line written as it goes in the Dockerfile.
    DockerfileLine,
    /// A check the project should measure; `name` is its name and `check` its command.
    Baseline,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Need {
    pub kind: Kind,
    pub name: String,
    pub why: String,
    /// A command that must pass once the need is met (it runs while the image is built).
    #[serde(default)]
    pub check: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    needs: Vec<Need>,
}

fn single_line(s: &str) -> bool {
    !s.contains(['\n', '\r', '\0'])
}

/// A package name as the package managers write it: no spaces, quotes or shell operators.
fn package(s: &str) -> bool {
    let first = s
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphanumeric() || c == '@');
    first
        && s.len() <= 100
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "._+-=@/:".contains(c))
}

fn problem(n: &Need) -> Option<String> {
    let name = &n.name;
    if n.why.trim().is_empty() || n.why.len() > 500 {
        return Some(format!(
            "`{name}`: `why` is required and at most 500 characters"
        ));
    }
    if let Some(check) = &n.check
        && (check.trim().is_empty() || check.len() > 300 || !single_line(check))
    {
        return Some(format!(
            "`{name}`: `check` must be one line of at most 300 characters"
        ));
    }
    match n.kind {
        Kind::Apt | Kind::Pip | Kind::Npm if !package(name) => Some(format!(
            "`{name}`: not a package name (letters, digits and `._+-=@/:` only)"
        )),
        Kind::DockerfileLine
            if !single_line(name)
                || !["RUN ", "ENV ", "ARG "].iter().any(|k| name.starts_with(k)) =>
        {
            Some(format!(
                "`{name}`: a Dockerfile line must be one line starting with RUN, ENV or ARG"
            ))
        }
        Kind::Baseline
            if n.check.is_none()
                || name.is_empty()
                || !name.chars().all(|c| {
                    c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_'
                }) =>
        {
            Some(format!(
                "`{name}`: a baseline needs a lowercase slug as `name` and its command in `check`"
            ))
        }
        _ => None,
    }
}

/// The needs of a file, or every problem it has (the agent gets them back as they are).
pub fn parse(text: &str) -> Result<Vec<Need>, Vec<String>> {
    let file: File = serde_saphyr::from_str(text).map_err(|e| vec![format!("not valid: {e}")])?;
    let mut problems: Vec<String> = Vec::new();
    if file.needs.is_empty() || file.needs.len() > MAX_NEEDS {
        problems.push(format!(
            "`needs` must have between 1 and {MAX_NEEDS} entries"
        ));
    }
    problems.extend(file.needs.iter().filter_map(problem));
    if problems.is_empty() {
        Ok(file.needs)
    } else {
        Err(problems)
    }
}

/// The Dockerfile lines that meet a need; a baseline adds none (it goes to `baselines.yaml`).
pub fn dockerfile_lines(n: &Need) -> Vec<String> {
    let name = &n.name;
    let install = match n.kind {
        Kind::Apt => Some(format!(
            "RUN apt-get update && apt-get install -y --no-install-recommends {name} && rm -rf /var/lib/apt/lists/*"
        )),
        Kind::Pip => Some(format!(
            "RUN pip3 install --no-cache-dir --break-system-packages {name}"
        )),
        Kind::Npm => Some(format!("RUN npm install -g {name}")),
        Kind::DockerfileLine => Some(name.clone()),
        Kind::Baseline => None,
    };
    let check = install
        .as_ref()
        .and(n.check.as_ref())
        .map(|c| format!("RUN {c}"));
    install.into_iter().chain(check).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_good_file_becomes_dockerfile_lines() {
        let needs = parse(
            "needs:\n  - {kind: apt, name: graphviz, why: draws the diagrams, check: dot -V}\n  - {kind: pip, name: python-docx, why: writes the docx}\n  - {kind: baseline, name: kit-builds, why: the kit must regenerate, check: python3 generar.py}\n",
        )
        .unwrap();
        assert_eq!(needs.len(), 3);
        let lines: Vec<String> = needs.iter().flat_map(dockerfile_lines).collect();
        assert_eq!(lines.len(), 3, "{lines:?}");
        assert!(lines[0].contains("apt-get install") && lines[0].contains("graphviz"));
        assert_eq!(lines[1], "RUN dot -V");
        assert!(lines[2].contains("pip3 install") && lines[2].ends_with("python-docx"));
    }

    #[test]
    fn what_could_inject_a_command_is_refused() {
        for bad in [
            "needs:\n  - {kind: apt, name: 'graphviz; rm -rf /', why: x}\n",
            "needs:\n  - {kind: dockerfile-line, name: 'FROM scratch', why: x}\n",
            "needs:\n  - {kind: dockerfile-line, name: \"RUN a\\nRUN b\", why: x}\n",
            "needs:\n  - {kind: apt, name: graphviz, why: ''}\n",
            "needs:\n  - {kind: baseline, name: Bad Name, why: x, check: 'true'}\n",
            "needs: []\n",
            "needs:\n  - {kind: apt, name: a, why: x, surprise: 1}\n",
        ] {
            let problems = parse(bad).expect_err(bad);
            assert!(!problems.is_empty(), "{bad}");
        }
    }
}
