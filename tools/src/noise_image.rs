use std::ffi::OsStr;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use std::{fs, io};

use clap::builder::TypedValueParser;
use image::{GrayImage, Luma};
use rayon::iter::{IndexedParallelIterator, ParallelIterator};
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

        let mut image = GrayImage::new(width, height);

        let eval_wall_start = Instant::now();

        let (eval_time, eval_count, min_value, max_value) = image
            .par_enumerate_pixels_mut()
            .chunks(1024)
            .map(|pixels| {
                let mut eval_time = Duration::ZERO;
                let mut eval_count = 0;

                let mut min_value = f32::INFINITY;
                let mut max_value = f32::NEG_INFINITY;

                let mut buffer = pipeline.new_data();

                let vectors: Vec<_> = pixels
                    .iter()
                    .map(|&(img_x, img_y, _)| {
                        let world_x = self.min.0 + (img_x as f32) * x_freq;
                        let world_y = self.min.1 + (img_y as f32) * y_freq;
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

                for (index, (x, y, pixel)) in pixels.into_iter().enumerate() {
                    let value = values[index];
                    min_value = min_value.min(value);
                    max_value = max_value.max(value);

                    let lerp =
                        (value - self.min_amplitude) / (self.max_amplitude - self.min_amplitude);
                    let clamped = lerp.clamp(0.0, 1.0);
                    let pixel_value = (clamped * 255.0).round() as u8;
                    pixel.0 = [pixel_value];
                }

                (eval_time, eval_count, min_value, max_value)
            })
            .reduce(
                || (Duration::ZERO, 0, f32::INFINITY, f32::NEG_INFINITY),
                |a, b| (a.0 + b.0, a.1 + b.1, a.2.min(b.2), a.3.max(b.3)),
            );
        let eval_wall_time = eval_wall_start.elapsed();
        let eval_time_per_vector = eval_time.div_f32(eval_count as f32);

        if min_value < self.min_amplitude {
            eprintln!("Actual minimum output is {min_value}, clamped to {}", self.min_amplitude);
        }
        if max_value > self.max_amplitude {
            eprintln!("Actual maximum output is {max_value}, clamped to {}", self.max_amplitude);
        }

        eprintln!(
            "Sampled {eval_count} vectors in {eval_wall_time:?} ({eval_time:?}.cpu) \
             ({eval_time_per_vector:?}/vector)",
        );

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
