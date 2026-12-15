//! Publish named source artifacts produced by the language emitters.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

pub(crate) struct Artifact {
    name: String,
    contents: String,
    console_report: Option<ConsoleReport>,
}

impl Artifact {
    pub(crate) fn new(name: impl Into<String>, contents: String) -> Self {
        Self {
            name: name.into(),
            contents,
            console_report: None,
        }
    }

    /// Print the file and its diagnostics after a successful write.
    pub(crate) fn with_console_report(
        mut self,
        warning: Option<String>,
        result: Result<()>,
    ) -> Self {
        self.console_report = Some(ConsoleReport { warning, result });
        self
    }

    pub(crate) fn write_to(self, path: &Path) -> Result<()> {
        fs::write(path, &self.contents).with_context(|| format!("writing {}", path.display()))?;
        if let Some(report) = self.console_report {
            print!("{}", self.contents);
            if let Some(warning) = report.warning {
                println!("{warning}");
            }
            return report.result;
        }
        Ok(())
    }
}

impl From<Artifact> for Result<Artifact> {
    fn from(artifact: Artifact) -> Self {
        Ok(artifact)
    }
}

struct ConsoleReport {
    warning: Option<String>,
    result: Result<()>,
}

/// Assemble one file from prepared data in generated-file order.
///
/// Source blocks belong in the artifact's rendering modules.
pub(crate) trait RenderArtifact<Input, Output = Artifact> {
    fn render_artifact(input: Input) -> Output;
}

/// Render the files for a generator or artifact group. An output can carry
/// a rendering error instead of a file.
pub(crate) trait RenderArtifacts<Input, Output = Artifact> {
    type Artifacts: IntoIterator<Item = Output>;

    fn render_artifacts(&self, input: Input) -> Self::Artifacts;
}

pub(crate) struct ArtifactDirectory {
    path: PathBuf,
}

impl ArtifactDirectory {
    pub(crate) fn new(path: &Path) -> Result<Self> {
        fs::create_dir_all(path).with_context(|| format!("creating {}", path.display()))?;
        Ok(Self {
            path: path.to_owned(),
        })
    }

    pub(crate) fn write(
        &self,
        artifacts: impl IntoIterator<Item = impl Into<Result<Artifact>>>,
    ) -> Result<()> {
        for artifact in artifacts {
            let artifact = artifact.into()?;
            let path = self.path.join(&artifact.name);
            artifact.write_to(&path)?;
        }
        Ok(())
    }
}
