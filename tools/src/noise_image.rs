use std::ffi::OsStr;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use std::{fs, io};

use clap::builder::TypedValueParser;
use image::{GrayImage, Luma};
use rootcause::prelude::ResultExt;
use traffloat_util::noise;

#[derive(clap::Args)]
pub struct Command {
    input:  PathBuf,
    output: PathBuf,
    #[clap(long, default_value_t = 0)]
    seed:   u64,
    #[clap(long, default_value_t = 0.0)]
    z:      f32,

    /// World coordinates at the upper left corner.
    #[clap(long, value_parser = ParseCoords, default_value = "0,100")]
    min: (f32, f32),
    /// World coordinates at the lower right corner.
    #[clap(long, value_parser = ParseCoords, default_value = "100,0")]
    max: (f32, f32),

    /// Size (side length) represented by each pixel.
    #[clap(long, default_value_t = 1.0)]
    frequency: f32,

    /// The value mapped to black.
    #[clap(long, default_value_t = 0.0)]
    min_amplitude: f32,
    /// The value mapped to white.
    #[clap(long, default_value_t = 1.0)]
    max_amplitude: f32,
}

impl Command {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "working with user inputs directly"
    )]
    pub fn run(self) -> rootcause::Result<()> {
        let input = if self.input.as_path() == "-" {
            io::read_to_string(io::stdin())
        } else {
            fs::read_to_string(&self.input)
        }
        .context("Failed to open input file")?;
        let input: noise::NonValidatedPipeline =
            serde_json::from_str(&input).context("Failed to parse input file")?;

        let width = ((self.max.0 - self.min.0) / self.frequency).abs() as u32;
        let height = ((self.max.1 - self.min.1) / self.frequency).abs() as u32;

        if width == 0 || height == 0 {
            return Err(rootcause::report!("Invalid image dimensions"));
        }

        let x_freq = (self.max.0 - self.min.0) / (width as f32);
        let y_freq = (self.max.1 - self.min.1) / (height as f32);

        let mut pipeline = noise::ValidatedPipeline::new(input).context("Invalid pipeline")?;
        pipeline.seed(self.seed);
        let mut buffer = pipeline.new_data();

        let mut image = GrayImage::new(width, height);
        let mut actual_extrema = (f32::INFINITY, f32::NEG_INFINITY);

        let mut eval_time = Duration::ZERO;
        let mut eval_count = 0;

        for img_y in 0..height {
            let world_y = self.min.1 + (img_y as f32) * y_freq;

            let vectors: Vec<_> = (0..width)
                .map(|img_x| {
                    let world_x = self.min.0 + (img_x as f32) * x_freq;
                    noise::Vec3::new(world_x, world_y, self.z)
                })
                .collect();
            buffer.set_num_coords(vectors.len());

            let start_eval = Instant::now();
            pipeline.evaluate(&vectors, &mut buffer);
            eval_time += start_eval.elapsed();
            eval_count += vectors.len();

            let values = &*buffer
                .get_mut(pipeline.output_registers[0])
                .expect("pipeline has been validated");

            for img_x in 0..width {
                let f = values[img_x as usize];
                actual_extrema.0 = actual_extrema.0.min(f);
                actual_extrema.1 = actual_extrema.1.max(f);

                let lerp = (f - self.min_amplitude) / (self.max_amplitude - self.min_amplitude);
                let clamped = lerp.clamp(0.0, 1.0);
                let pixel_value = (clamped * 255.0).round() as u8;
                image.put_pixel(img_x, img_y, Luma([pixel_value]));
            }
        }

        if actual_extrema.0 < self.min_amplitude {
            eprintln!(
                "Actual minimum output is {}, clamped to {}",
                actual_extrema.0, self.min_amplitude
            );
        }
        if actual_extrema.1 > self.max_amplitude {
            eprintln!(
                "Actual maximum output is {}, clamped to {}",
                actual_extrema.1, self.max_amplitude
            );
        }

        eprintln!("Finished sampling {eval_count} vectors in {eval_time:?} ({:?}/vector)", eval_time.div_f32(eval_count as f32));

        let start_save = Instant::now();
        image.save(&self.output).context("Failed to save output image")?;
        let save_time = start_save.elapsed();

        eprintln!("Saved image to {} in {save_time:?}", self.output.display());

        Ok(())
    }
}

#[derive(Clone)]
struct ParseCoords;

impl TypedValueParser for ParseCoords {
    type Value = (f32, f32);

    fn parse_ref(
        &self,
        cmd: &clap::Command,
        arg: Option<&clap::Arg>,
        value: &OsStr,
    ) -> Result<Self::Value, clap::Error> {
        let value = value
            .to_str()
            .ok_or_else(|| clap::Error::new(clap::error::ErrorKind::InvalidUtf8).with_cmd(cmd))?;
        let (x, y) = value
            .split_once(',')
            .ok_or_else(|| clap::Error::new(clap::error::ErrorKind::InvalidValue).with_cmd(cmd))?;
        let x = x
            .parse::<f32>()
            .map_err(|_| clap::Error::new(clap::error::ErrorKind::InvalidValue).with_cmd(cmd))?;
        let y = y
            .parse::<f32>()
            .map_err(|_| clap::Error::new(clap::error::ErrorKind::InvalidValue).with_cmd(cmd))?;
        Ok((x, y))
    }
}
