#[cfg(feature = "noise-compile")]
mod noise_compile;
#[cfg(feature = "noise-image")]
mod noise_image;
mod tfsave;

#[derive(clap::Parser)]
struct Command {
    #[clap(subcommand)]
    subcommand: Subcommand,
}

#[derive(clap::Subcommand)]
enum Subcommand {
    #[clap(alias = "t2j")]
    TfsaveToJson(tfsave::ToJson),
    #[cfg(feature = "noise-image")]
    NoiseImage(noise_image::Command),
    #[cfg(feature = "noise-compile")]
    NoiseCompile(noise_compile::Command),
}

fn main() -> rootcause::Result<()> {
    let command = <Command as clap::Parser>::parse();

    match command.subcommand {
        Subcommand::TfsaveToJson(cmd) => cmd.run()?,
        #[cfg(feature = "noise-image")]
        Subcommand::NoiseImage(cmd) => cmd.run()?,
        #[cfg(feature = "noise-compile")]
        Subcommand::NoiseCompile(cmd) => cmd.run()?,
    }

    Ok(())
}
