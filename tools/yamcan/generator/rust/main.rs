use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use clap::Parser;

use crate::artifact::{ArtifactDirectory, RenderArtifact};
use crate::network::{Manifest, ManifestFile, NetworkReports};
use crate::network_model::Network;

mod artifact;
mod codegen;
mod network;
mod network_builder;
mod network_model;
mod wire;

#[derive(Parser)]
#[command(
    name = "yamcan",
    about = "Generate CAN network artifacts from Yamcan definitions"
)]
struct Args {
    /// Path to the network definition directory.
    #[arg(long, requires = "build")]
    data_dir: Option<PathBuf>,

    /// Process network definitions into a resolved network.
    #[arg(short, long, requires = "data_dir")]
    build: bool,

    /// Read a resolved JSON network, or write it when --build is supplied.
    #[arg(long)]
    resolved_network: Option<PathBuf>,

    /// Directory for generated DBC and statistics files.
    #[arg(long)]
    output_dir: Option<PathBuf>,

    /// Generate DBC files.
    #[arg(long, requires = "output_dir")]
    gen_dbc: bool,

    /// Generate bus load statistics.
    #[arg(long, requires = "output_dir")]
    gen_stats: bool,

    /// Write a YAML manifest of message IDs.
    #[arg(long)]
    manifest_output: Option<PathBuf>,

    /// Bus label accepted by callers of the manifest generator.
    #[arg(long, requires = "manifest_output")]
    manifest_bus: Option<String>,

    /// Message name or substring, optionally with a node prefix and output alias.
    #[arg(long, requires = "manifest_output")]
    manifest_filter: Vec<String>,

    /// Exclude a node from the manifest.
    #[arg(long, requires = "manifest_output")]
    ignore_node: Vec<String>,
}

fn write_network(path: &Path, network: &Network) -> Result<()> {
    if let Some(directory) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(directory)
            .with_context(|| format!("creating {}", directory.display()))?;
    }
    let file = File::create(path).with_context(|| format!("writing {}", path.display()))?;
    let mut writer = BufWriter::new(file);
    serde_json::to_writer(&mut writer, network)?;
    writer.flush()?;
    Ok(())
}

fn read_network(path: &Path) -> Result<Network> {
    let file = File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let network: Network = serde_json::from_reader(BufReader::new(file))
        .with_context(|| format!("reading resolved network {}", path.display()))?;
    ensure!(
        network.version == 1,
        "unsupported resolved network version {}",
        network.version
    );
    Ok(network)
}

fn main() -> Result<()> {
    let args = Args::parse();
    let network = if let Some(directory) = args.data_dir {
        println!("Parsing network...");
        let network = network_builder::build(&directory)?;
        if let Some(path) = &args.resolved_network {
            write_network(path, &network)?;
        }
        network
    } else if let Some(path) = &args.resolved_network {
        read_network(path)?
    } else {
        ensure!(
            args.manifest_output.is_none() && args.output_dir.is_none(),
            "generation requires --build or --resolved-network"
        );
        return Ok(());
    };
    if let Some(path) = args.manifest_output {
        let manifest = Manifest::new(&network, &args.manifest_filter, &args.ignore_node)?;
        ManifestFile::render_artifact(&manifest)?.write_to(&path)?;
    }
    if let Some(directory) = args.output_dir {
        let both = !args.gen_dbc && !args.gen_stats;
        let output = ArtifactDirectory::new(&directory)?;
        let reports = NetworkReports::new(&network, args.gen_dbc || both, args.gen_stats || both)?;
        reports.write_artifacts(&network, &output)?;
    }
    Ok(())
}
