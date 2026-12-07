use std::io::BufWriter;
use std::path::PathBuf;
use std::{fs, io};

use rootcause::prelude::ResultExt;
use rootcause::report;

/// Compile noise command
#[derive(clap::Args)]
pub struct Command {
    input:  PathBuf,
    output: PathBuf,
}

impl Command {
    pub fn run(self) -> rootcause::Result<()> {
        let input = if self.input.as_path() == "-" {
            io::read_to_string(io::stdin())
        } else {
            fs::read_to_string(&self.input)
        }
        .context("Failed to read input file")?;

        let ctx = match traffloat_npl::parse(input, self.input.display().to_string()) {
            Ok(ctx) => ctx,
            Err(err) => {
                eprintln!("{err:?}");
                return Err(report!("Input parse error: {err}"));
            }
        };

        let pipeline = traffloat_npl::compile(ctx).context("NPL Compile error")?;

        let writer = if self.output.as_path() == "-" {
            Box::new(BufWriter::new(io::stdout())) as Box<dyn io::Write>
        } else {
            Box::new(BufWriter::new(
                fs::File::create(&self.output).context("Failed to open output file for writing")?,
            ))
        };
        serde_json::to_writer(writer, &pipeline.pipeline()).context("Failed to write output")?;

        eprintln!(
            "Compiled pipeline with {} instructions using {} registers",
            pipeline.pipeline().entries.len(),
            pipeline.num_registers()
        );

        Ok(())
    }
}
