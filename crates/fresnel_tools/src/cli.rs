//! The command line: which tool to run, on what.

use std::ffi::OsString;
use std::path::PathBuf;

use crate::blender::Script;
use crate::error::Error;

/// What the tools do and how to call them, shown by `help` and after a mistake on the command line.
pub(crate) const USAGE: &str = "usage:
  fresnel_tools render <model.blend> --output <directory> [--project <project.ron>] [--surfaces <surfaces.ron>]
                       [--blender <executable>]
      Renders a Blender model into sprite layers, at the angle and scale of the project's settings
      (`project.ron` in the working directory by default) and in the directions of the model's own pack
      settings (`<model>.pack.ron` next to it, if any), and exports its collision, checked against the
      game's surfaces (`content/physics/surfaces.ron` by default: without it, no collision is exported), and,
      for a static model, the shadow mesh of what is rendered and collides.
  fresnel_tools pack <rendered directory> --output <directory> [--project <project.ron>]
      Packs the frames of a rendered sprite into atlases, one image per layer, and a description of where
      each frame lies, as its model's pack settings say (mipmaps, layers kept uncompressed); carries its
      collision and shadow mesh.
  fresnel_tools test-model <model.blend> [--blender <executable>]
      Builds the test model, a small animated character, into a new Blender file.
  fresnel_tools test-scene <directory> [--blender <executable>]
      Builds the test scene, static props to judge lighting on, into a Blender file per prop in the directory.
  fresnel_tools test-kit <directory> [--blender <executable>]
      Builds the mini golf test kit, pieces of a course with their collision, into a Blender file per piece in
      the directory.
  fresnel_tools light-reference <captures directory> --models <directory> [--blender <executable>]
      Renders in Blender what the light test demo captured (each subdirectory holding a `shot.json`), with
      the models' Blender files of the directory `--models` names (`<model>.blend`), and compares each
      render with the demo's frame.
  fresnel_tools steadiness <frames directory> [--pan-px <pixels>] [--region <x>,<y>,<width>,<height>]
                           [--heatmap <file.png>]
      Measures how much a run of frames captured from a demo (the light test's `--capture-run`) varies where
      nothing should: the frames are the directory's PNG files, the camera panning `--pan-px` pixels to the right
      between two (0 by default; with a fraction, a drift, the frames are moved back between their pixels).
      `--heatmap` writes a picture of where they vary. `--region` measures a rectangle of that picture alone, in
      its pixels from its top-left corner.
  fresnel_tools ltc-fit <directory>
      Fits the tables through which area lights light polished surfaces to the lighting's BRDF, and writes them
      into the directory: `crates/fresnel_render/src/ltc` of the engine's repository, whenever the BRDF changes.
  fresnel_tools help
      Shows this text.

Blender is the executable `--blender` names, else the one the FRESNEL_BLENDER environment variable names, else
`blender` on the PATH. See docs/asset-pipeline.md.";

/// The project settings file `render` and `pack` read when `--project` is not given: at the root of the game's
/// repository, where the tools run from (ADR 0036).
const DEFAULT_PROJECT_FILE: &str = "project.ron";

/// A tool to run, with its arguments.
#[derive(Debug, PartialEq)]
pub(crate) enum Command {
    /// Render a Blender model into sprite layers.
    Render(RenderRequest),
    /// Pack a rendered sprite into atlases.
    Pack(PackRequest),
    /// Build test content: the test model, the test scene or the test kit.
    BuildTest {
        /// The script building it.
        script: Script,
        /// The Blender file, or the directory of Blender files, to write.
        output: PathBuf,
        /// Blender's executable, if the command line names one.
        blender: Option<PathBuf>,
    },
    /// Render the light test's captures in Blender, and compare them with the demo's frames.
    LightReference(LightReferenceRequest),
    /// Measure how steady a run of captured frames is.
    Steadiness(SteadinessRequest),
    /// Fit the area lights' tables, and write them into this directory.
    LtcFit(PathBuf),
    /// Show the usage.
    Help,
}

/// What `light-reference` renders, with what.
#[derive(Debug, PartialEq)]
pub(crate) struct LightReferenceRequest {
    /// The directory of the captures.
    pub(crate) captures: PathBuf,
    /// The directory of the models' Blender files.
    pub(crate) models: PathBuf,
    /// Blender's executable, if the command line names one.
    pub(crate) blender: Option<PathBuf>,
}

/// What `steadiness` measures, and how.
#[derive(Debug, PartialEq)]
pub(crate) struct SteadinessRequest {
    /// The directory of the run's frames.
    pub(crate) frames: PathBuf,
    /// Pixels the camera panned to the right between two frames: a whole number, or with a fraction for a drift.
    pub(crate) pan_px: f32,
    /// The part of what every frame shows that is measured, if the command line names one: all of it otherwise.
    pub(crate) region: Option<Region>,
    /// The file the heat map is written into, if the command line names one.
    pub(crate) heatmap: Option<PathBuf>,
}

/// A rectangle of a picture, in its pixels from its top-left corner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Region {
    pub(crate) x: u32,
    pub(crate) y: u32,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

impl Region {
    /// The region `text` names: `<x>,<y>,<width>,<height>`, whole numbers of pixels, some along each side.
    fn parse(text: &str) -> Option<Self> {
        let mut numbers = text.split(',').map(|number| number.trim().parse().ok());
        let region = Self {
            x: numbers.next()??,
            y: numbers.next()??,
            width: numbers.next()??,
            height: numbers.next()??,
        };
        (numbers.next().is_none() && region.width > 0 && region.height > 0).then_some(region)
    }
}

/// What `render` renders, where to, and how.
#[derive(Debug, PartialEq)]
pub(crate) struct RenderRequest {
    /// The Blender file of the model.
    pub(crate) model: PathBuf,
    /// The game's project settings file.
    pub(crate) project: PathBuf,
    /// The directory the sprite is rendered into.
    pub(crate) output: PathBuf,
    /// The game's list of surfaces, if the command line names one.
    pub(crate) surfaces: Option<PathBuf>,
    /// Blender's executable, if the command line names one.
    pub(crate) blender: Option<PathBuf>,
}

/// What `pack` packs, where to, and how.
#[derive(Debug, PartialEq)]
pub(crate) struct PackRequest {
    /// The directory the sprite was rendered into.
    pub(crate) input: PathBuf,
    /// The game's project settings file: its directory is the game's root, which the rendered sprite's model
    /// path starts from.
    pub(crate) project: PathBuf,
    /// The directory the packed sprite is written into.
    pub(crate) output: PathBuf,
}

/// Reads the command line, without the program's name.
///
/// # Errors
///
/// [`Error::Usage`] if it names no command or an unknown one, or if the command's arguments are wrong.
pub(crate) fn parse(arguments: impl IntoIterator<Item = OsString>) -> Result<Command, Error> {
    let mut arguments = arguments.into_iter();
    let command = arguments.next().ok_or_else(|| usage("no command given"))?;
    let mut arguments = Arguments::parse(arguments)?;
    match command.to_str() {
        Some("render") => {
            let project = arguments.option("--project")?;
            let output = arguments.option("--output")?;
            let surfaces = arguments.option("--surfaces")?;
            let blender = arguments.option("--blender")?;
            let model = arguments.finish("<model.blend>")?;
            Ok(Command::Render(RenderRequest {
                model,
                project: project.unwrap_or_else(|| DEFAULT_PROJECT_FILE.into()),
                output: output.ok_or_else(|| usage("`render` needs `--output <directory>`"))?,
                surfaces,
                blender,
            }))
        }
        Some("pack") => {
            let output = arguments.option("--output")?;
            let project = arguments.option("--project")?;
            let input = arguments.finish("<rendered directory>")?;
            Ok(Command::Pack(PackRequest {
                input,
                project: project.unwrap_or_else(|| DEFAULT_PROJECT_FILE.into()),
                output: output.ok_or_else(|| usage("`pack` needs `--output <directory>`"))?,
            }))
        }
        Some("test-model") => arguments.build_test(Script::TestModel, "<model.blend>"),
        Some("test-scene") => arguments.build_test(Script::TestScene, "<directory>"),
        Some("test-kit") => arguments.build_test(Script::TestKit, "<directory>"),
        Some("light-reference") => {
            let models = arguments.option("--models")?;
            let blender = arguments.option("--blender")?;
            let captures = arguments.finish("<captures directory>")?;
            Ok(Command::LightReference(LightReferenceRequest {
                captures,
                models: models
                    .ok_or_else(|| usage("`light-reference` needs `--models <directory>`"))?,
                blender,
            }))
        }
        Some("steadiness") => {
            let pan_px = arguments.option("--pan-px")?;
            let heatmap = arguments.option("--heatmap")?;
            let region = arguments.option("--region")?;
            let frames = arguments.finish("<frames directory>")?;
            let pan_px = pan_px.map_or(Ok(0.0), |pixels| {
                let pixels = pixels
                    .to_str()
                    .and_then(|pixels| pixels.parse::<f32>().ok());
                let pixels = pixels.filter(|pixels| pixels.is_finite() && *pixels >= 0.0);
                pixels.ok_or_else(|| usage("`--pan-px` needs a number of pixels, zero or more"))
            })?;
            let region = region
                .map(|region| {
                    let region = region.to_str().and_then(Region::parse);
                    region.ok_or_else(|| {
                        usage("`--region` needs `<x>,<y>,<width>,<height>`, in whole pixels")
                    })
                })
                .transpose()?;
            Ok(Command::Steadiness(SteadinessRequest {
                frames,
                pan_px,
                region,
                heatmap,
            }))
        }
        Some("ltc-fit") => Ok(Command::LtcFit(arguments.finish("<directory>")?)),
        Some("help" | "--help" | "-h") => Ok(Command::Help),
        _ => Err(usage(format!("unknown command `{}`", command.display()))),
    }
}

fn usage(problem: impl Into<String>) -> Error {
    Error::Usage(problem.into())
}

/// A command's arguments: options (`--name value`) and positional arguments, taken out as the command reads them.
struct Arguments {
    options: Vec<(String, PathBuf)>,
    positional: Vec<PathBuf>,
}

impl Arguments {
    fn parse(mut arguments: impl Iterator<Item = OsString>) -> Result<Self, Error> {
        let mut parsed = Self {
            options: Vec::new(),
            positional: Vec::new(),
        };
        while let Some(argument) = arguments.next() {
            match argument.to_str() {
                Some(name) if name.starts_with("--") => {
                    let value = arguments
                        .next()
                        .ok_or_else(|| usage(format!("`{name}` needs a value")))?;
                    parsed.options.push((name.to_owned(), value.into()));
                }
                _ => parsed.positional.push(argument.into()),
            }
        }
        Ok(parsed)
    }

    /// The value of the option `name`, if given, taken out of the arguments.
    fn option(&mut self, name: &str) -> Result<Option<PathBuf>, Error> {
        let mut values = Vec::new();
        self.options.retain(|(option, value)| {
            let is_match = option == name;
            if is_match {
                values.push(value.clone());
            }
            !is_match
        });
        if values.len() > 1 {
            return Err(usage(format!("`{name}` is given {} times", values.len())));
        }
        Ok(values.pop())
    }

    /// The command building test content with `script`, into its single positional argument, `output`.
    fn build_test(mut self, script: Script, output: &str) -> Result<Command, Error> {
        let blender = self.option("--blender")?;
        let output = self.finish(output)?;
        Ok(Command::BuildTest {
            script,
            output,
            blender,
        })
    }

    /// The single positional argument, `what`, once every option the command knows has been taken out.
    fn finish(mut self, what: &str) -> Result<PathBuf, Error> {
        if let Some((option, _)) = self.options.first() {
            return Err(usage(format!("unknown option `{option}`")));
        }
        match self.positional.len() {
            1 => Ok(self.positional.remove(0)),
            0 => Err(usage(format!("{what} is missing"))),
            _ => Err(usage(format!(
                "one {what} expected, {} arguments given",
                self.positional.len()
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blender::BLENDER_ENV_VAR;

    fn parse_line(line: &str) -> Result<Command, Error> {
        parse(line.split_whitespace().map(OsString::from))
    }

    fn usage_problem(line: &str) -> String {
        match parse_line(line) {
            Err(Error::Usage(problem)) => problem,
            other => panic!("`{line}` should be refused, got {other:?}"),
        }
    }

    #[test]
    fn render_reads_every_option_in_any_order() {
        let command = parse_line(
            "render --blender b.exe --output out hero.blend --surfaces s.ron --project game/project.ron",
        );
        assert_eq!(
            command.expect("the line is valid"),
            Command::Render(RenderRequest {
                model: "hero.blend".into(),
                project: "game/project.ron".into(),
                output: "out".into(),
                surfaces: Some("s.ron".into()),
                blender: Some("b.exe".into()),
            })
        );
    }

    #[test]
    fn render_reads_the_project_settings_of_the_working_directory_by_default() {
        let Ok(Command::Render(request)) = parse_line("render hero.blend --output out") else {
            panic!("the line is valid");
        };
        assert_eq!(request.project, PathBuf::from(DEFAULT_PROJECT_FILE));
        assert_eq!(request.surfaces, None);
        assert_eq!(request.blender, None);
    }

    #[test]
    fn pack_reads_the_rendered_directory_the_output_and_the_project() {
        assert_eq!(
            parse_line("pack --output content/hero target/hero --project game/project.ron")
                .expect("the line is valid"),
            Command::Pack(PackRequest {
                input: "target/hero".into(),
                project: "game/project.ron".into(),
                output: "content/hero".into(),
            })
        );
        let Ok(Command::Pack(request)) = parse_line("pack target/hero --output content/hero")
        else {
            panic!("the line is valid");
        };
        assert_eq!(request.project, PathBuf::from(DEFAULT_PROJECT_FILE));
    }

    #[test]
    fn test_model_reads_its_file_and_blender() {
        assert_eq!(
            parse_line("test-model --blender b.exe hero.blend").expect("the line is valid"),
            Command::BuildTest {
                script: Script::TestModel,
                output: "hero.blend".into(),
                blender: Some("b.exe".into()),
            }
        );
    }

    #[test]
    fn test_scene_reads_its_directory() {
        assert_eq!(
            parse_line("test-scene target/test_scene").expect("the line is valid"),
            Command::BuildTest {
                script: Script::TestScene,
                output: "target/test_scene".into(),
                blender: None,
            }
        );
    }

    #[test]
    fn test_kit_reads_its_directory() {
        assert_eq!(
            parse_line("test-kit target/test_kit").expect("the line is valid"),
            Command::BuildTest {
                script: Script::TestKit,
                output: "target/test_kit".into(),
                blender: None,
            }
        );
    }

    #[test]
    fn light_reference_reads_the_captures_and_the_models() {
        assert_eq!(
            parse_line("light-reference target/light_test --models target/test_scene")
                .expect("the line is valid"),
            Command::LightReference(LightReferenceRequest {
                captures: "target/light_test".into(),
                models: "target/test_scene".into(),
                blender: None,
            })
        );
        assert_eq!(
            usage_problem("light-reference target/light_test"),
            "`light-reference` needs `--models <directory>`"
        );
    }

    #[test]
    fn steadiness_reads_the_frames_the_pan_and_the_heat_map() {
        assert_eq!(
            parse_line("steadiness target/light_test/run").expect("the line is valid"),
            Command::Steadiness(SteadinessRequest {
                frames: "target/light_test/run".into(),
                pan_px: 0.0,
                region: None,
                heatmap: None,
            })
        );
        assert_eq!(
            parse_line("steadiness run --heatmap heat.png --pan-px 1 --region 210,250,160,270")
                .expect("the line is valid"),
            Command::Steadiness(SteadinessRequest {
                frames: "run".into(),
                pan_px: 1.0,
                region: Some(Region {
                    x: 210,
                    y: 250,
                    width: 160,
                    height: 270,
                }),
                heatmap: Some("heat.png".into()),
            })
        );
        for region in ["1,2,3", "1,2,3,4,5", "1,2,0,4", "1,2,3,-4", "a,b,c,d"] {
            assert_eq!(
                usage_problem(&format!("steadiness run --region {region}")),
                "`--region` needs `<x>,<y>,<width>,<height>`, in whole pixels"
            );
        }
        assert_eq!(
            parse_line("steadiness run --pan-px 1.25").expect("the line is valid"),
            Command::Steadiness(SteadinessRequest {
                frames: "run".into(),
                pan_px: 1.25,
                region: None,
                heatmap: None,
            })
        );
        for pan in ["-1", "many", "inf"] {
            assert_eq!(
                usage_problem(&format!("steadiness run --pan-px {pan}")),
                "`--pan-px` needs a number of pixels, zero or more"
            );
        }
    }

    #[test]
    fn ltc_fit_reads_its_directory() {
        assert_eq!(
            parse_line("ltc-fit crates/fresnel_render/src/ltc").expect("the line is valid"),
            Command::LtcFit("crates/fresnel_render/src/ltc".into())
        );
        assert_eq!(usage_problem("ltc-fit"), "<directory> is missing");
    }

    #[test]
    fn help_has_three_spellings() {
        for line in ["help", "--help", "-h"] {
            assert_eq!(parse_line(line).expect("help is valid"), Command::Help);
        }
    }

    #[test]
    fn mistakes_are_named() {
        let cases = [
            ("", "no command given"),
            ("draw hero.blend", "unknown command `draw`"),
            ("render hero.blend", "`render` needs `--output <directory>`"),
            ("render --output out", "<model.blend> is missing"),
            (
                "render a.blend b.blend --output out",
                "one <model.blend> expected, 2 arguments given",
            ),
            ("render hero.blend --output", "`--output` needs a value"),
            (
                "render hero.blend --output a --output b",
                "`--output` is given 2 times",
            ),
            (
                "test-model hero.blend --output out",
                "unknown option `--output`",
            ),
            ("test-scene", "<directory> is missing"),
            ("pack target/hero", "`pack` needs `--output <directory>`"),
            ("pack --output out", "<rendered directory> is missing"),
            (
                "pack target/hero --output out --blender b.exe",
                "unknown option `--blender`",
            ),
        ];
        for (line, problem) in cases {
            assert_eq!(usage_problem(line), problem, "for `{line}`");
        }
    }

    #[test]
    fn usage_names_the_blender_environment_variable() {
        assert!(USAGE.contains(BLENDER_ENV_VAR));
    }
}
