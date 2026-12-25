//! What a copy of FFmpeg can encode (Phase 9, subphase 9A; docs/phase-9-plan.md, section 4.1):
//! `ffmpeg -hide_banner -encoders` run once for a copy through the wrapper, under the limits of
//! a version, and read into the few names the program cares about. A target of a conversion is
//! offered only where its encoder is in the list, so that the lists the interface shows are
//! honest by construction; whether an H.264 encoder that is listed works on this machine is a
//! question of its own (the probe of subphase 9C), since a build lists `h264_nvenc` whatever the
//! machine has.
//!
//! The list is text the tool printed: it is read line by line, a name taken from the second
//! word of a line of the table and from nowhere else, and nothing of it is kept but the names
//! that are known here.

use std::path::Path;

use ipc_protocol::{AudioCodec, Tool};

use super::fetch::Unanswered;
use super::run::{Argument, FfmpegArgument, Limits, Run, execute};
use super::starter::Starter;

/// The H.264 encoders the program knows, in the order they are tried: the hardware's first
/// (NVIDIA, Intel, AMD, then Windows' Media Foundation, which fronts whichever the system
/// has), then the software's (x264 where a copy of the user's own has it, since no LGPL build
/// does; OpenH264, which the LGPL build has).
pub const H264_ENCODERS: &[&str] = &[
    "h264_nvenc",
    "h264_qsv",
    "h264_amf",
    "h264_mf",
    "libx264",
    "libopenh264",
];

/// An H.264 encoder the program knows (subphase 9C), each with the quality flag of its own
/// ([`super::run::FfmpegArgument::H264Quality`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum H264Encoder {
    Nvenc,
    Qsv,
    Amf,
    Mf,
    X264,
    OpenH264,
}

impl H264Encoder {
    /// The name FFmpeg lists the encoder under.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Nvenc => "h264_nvenc",
            Self::Qsv => "h264_qsv",
            Self::Amf => "h264_amf",
            Self::Mf => "h264_mf",
            Self::X264 => "libx264",
            Self::OpenH264 => "libopenh264",
        }
    }

    /// The encoder of that name, where the program knows it.
    pub fn of(name: &str) -> Option<Self> {
        [
            Self::Nvenc,
            Self::Qsv,
            Self::Amf,
            Self::Mf,
            Self::X264,
            Self::OpenH264,
        ]
        .into_iter()
        .find(|encoder| encoder.name() == name)
    }

    /// Whether the machine's hardware does the work (the dialog says so).
    pub const fn is_hardware(self) -> bool {
        matches!(self, Self::Nvenc | Self::Qsv | Self::Amf | Self::Mf)
    }
}

/// The least and the most bit rate `libopenh264` is told, in bits a second: a quality on the
/// H.264 scale is mapped onto the source's rate, and held within these bounds whatever the
/// source said (the owner's note for 9C).
pub const OPENH264_LEAST_BITS: u64 = 200_000;
pub const OPENH264_MOST_BITS: u64 = 50_000_000;

/// The bit rate `libopenh264`, which takes a rate and no quality, is told for `quality` of the
/// H.264 scale: the source's rate halved for every six steps above 23 and doubled for every
/// six below, which is what the scale itself means (docs/phase-9-plan.md, section 4.6),
/// `b = b_source × 2^((23 − q) / 6)`, held to the bounds.
pub fn openh264_bit_rate(source_bits_a_second: u64, quality: u32) -> u64 {
    let quality = f64::from(quality.min(51));
    let scaled = source_bits_a_second as f64 * 2_f64.powf((23.0 - quality) / 6.0);
    (scaled.round() as u64).clamp(OPENH264_LEAST_BITS, OPENH264_MOST_BITS)
}

/// The encoders of a copy, of those the program cares about.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Encoders {
    /// Of the sound: the encoder of each codec of the vocabulary the copy has.
    audio: Vec<(AudioCodec, &'static str)>,
    /// Of H.264: the encoders the copy lists, in the order of [`H264_ENCODERS`].
    h264: Vec<&'static str>,
}

/// The encoder of each codec of the sound, by the name FFmpeg lists it under.
const AUDIO_ENCODERS: &[(AudioCodec, &str)] = &[
    (AudioCodec::Aac, "aac"),
    (AudioCodec::Opus, "libopus"),
    (AudioCodec::Mp3, "libmp3lame"),
    (AudioCodec::Flac, "flac"),
];

/// The most bytes of the list that are read: the fetched build prints 14 KB.
const MOST_BYTES: usize = 64 * 1024;

impl Encoders {
    /// Reads the list as `ffmpeg -encoders` prints it: a heading, a legend, a line of dashes,
    /// then one line an encoder, `<flags> <name> <description>`. Only what is after the dashes
    /// is read; a name is the second word of such a line, and only the names known here are
    /// kept. Anything else (another program's output, junk) reads as a copy with no encoder.
    pub fn parse(printed: &str) -> Self {
        let mut names: Vec<&str> = Vec::new();
        let mut in_the_table = false;
        for line in printed.lines().take(4_096) {
            let trimmed = line.trim();
            if !in_the_table {
                in_the_table = trimmed.starts_with("------");
                continue;
            }
            let mut words = trimmed.split_whitespace();
            let (Some(flags), Some(name)) = (words.next(), words.next()) else {
                continue;
            };
            // The flags of an encoder are six characters of letters and dots; a line that
            // begins otherwise is no row of the table.
            if flags.len() != 6 || !flags.chars().all(|c| c.is_ascii_alphabetic() || c == '.') {
                continue;
            }
            names.push(name);
        }
        Self {
            audio: AUDIO_ENCODERS
                .iter()
                .filter(|(_, encoder)| names.contains(encoder))
                .copied()
                .collect(),
            h264: H264_ENCODERS
                .iter()
                .filter(|encoder| names.contains(encoder))
                .copied()
                .collect(),
        }
    }

    /// The encoder of `codec`, where the copy has one.
    pub fn audio_encoder(&self, codec: AudioCodec) -> Option<&'static str> {
        self.audio
            .iter()
            .find(|(known, _)| *known == codec)
            .map(|(_, encoder)| *encoder)
    }

    /// The codecs of the sound the copy can encode, in the order of the vocabulary.
    pub fn audio_codecs(&self) -> Vec<AudioCodec> {
        self.audio.iter().map(|(codec, _)| *codec).collect()
    }

    /// The H.264 encoders the copy lists, in the order they are to be tried.
    pub fn h264_encoders(&self) -> &[&'static str] {
        &self.h264
    }

    /// Whether the copy lists any encoder the program cares about.
    pub fn is_empty(&self) -> bool {
        self.audio.is_empty() && self.h264.is_empty()
    }
}

/// Asks the copy of FFmpeg at `program` for its encoders through the wrapper, with
/// `tools_folder` as its working folder (made before, with [`super::run::make_folders`]):
/// what it listed, of the names the program knows.
///
/// # Errors
///
/// [`Unanswered`]: the program could not be run, ended with a code, or printed nothing.
pub async fn ask_encoders(
    starter: &dyn Starter,
    tools_folder: &Path,
    program: &Path,
) -> Result<Encoders, Unanswered> {
    let run = Run::new(
        Tool::Ffmpeg,
        program.to_path_buf(),
        tools_folder.to_path_buf(),
        tools_folder.to_path_buf(),
    )
    .with(Argument::Encoders)
    .within(Limits {
        output: MOST_BYTES,
        ..Limits::VERSION
    });
    let outcome = execute(starter, &run).await.map_err(Unanswered::Run)?;
    match outcome.code {
        Some(0) => {}
        Some(code) => {
            return Err(Unanswered::Code {
                code,
                last: super::fetch::last_line_of(&outcome.stderr_tail),
            });
        }
        None => return Err(Unanswered::NoCode),
    }
    let printed = String::from_utf8_lossy(&outcome.stdout);
    if printed.trim().is_empty() {
        return Err(Unanswered::Silent);
    }
    Ok(Encoders::parse(&printed))
}

/// The frame the probe of an encoder encodes: 320 by 240 of yuv420p, which is 115,200 bytes,
/// all zero (a black frame). Large enough for every hardware encoder's least width and
/// height (NVENC wants about 145 by 49 or more), so that none is refused for the frame's size
/// (the audit of 9C, M-c).
pub const PROBE_FRAME_BYTES: usize = PROBE_FRAME_WIDTH * PROBE_FRAME_HEIGHT * 3 / 2;
pub const PROBE_FRAME_WIDTH: usize = 320;
pub const PROBE_FRAME_HEIGHT: usize = 240;

/// The most characters of an encoder's reason that are kept: enough for the numbers NVENC
/// gives after its sentence.
const REASON_CHARACTERS: usize = 200;

/// The probes begun in this process, for the name of each one's frame.
static PROBES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// What the probe of the H.264 encoders found: the first that passed, and why each before
/// it did not (for the log of the service; this crate keeps no log).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct H264Probe {
    pub passed: Option<H264Encoder>,
    /// The encoders tried before the one that passed, or all of them, each with the tool's
    /// code and the first line of its standard error (the encoder's own reason, since the
    /// tool is run at the level `error`, where the lines that follow are the consequences:
    /// "Error while opening encoder", "Conversion failed"), or why the run did not come to
    /// a code.
    pub refused: Vec<(&'static str, String)>,
}

/// Tries the H.264 encoders the copy at `program` lists, in their order, each by a null-sink
/// encode of one black frame (`-f rawvideo -pix_fmt yuv420p -s 320x240 -i
/// <tools>/tmp/frame-<pid>-<n>.yuv -frames:v 1 -c:v <encoder> -f null -`, under the limits of
/// a version), until one ends with 0: that one is the copy's H.264 encoder
/// (docs/phase-9-plan.md, section 4.1). A hardware encoder the build lists fails at its first
/// frame where its device or driver is absent, which is what the probe is for. The frame is
/// written before and removed after, under a name of this process's and this probe's own, so
/// that two probes at once (two copies asked for the first time together) never remove each
/// other's frame. Nothing passed where the frame could not be written.
pub async fn probe_h264(
    starter: &dyn Starter,
    tools_folder: &Path,
    program: &Path,
    candidates: &[&'static str],
) -> H264Probe {
    let mut probe = H264Probe::default();
    let temporary = tools_folder.join("tmp");
    if std::fs::create_dir_all(&temporary).is_err() {
        probe.refused.push((
            "",
            "the temporary folder of the tools could not be made".to_owned(),
        ));
        return probe;
    }
    let count = PROBES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let frame = temporary.join(format!("frame-{}-{count}.yuv", std::process::id()));
    if std::fs::write(&frame, vec![0_u8; PROBE_FRAME_BYTES]).is_err() {
        probe
            .refused
            .push(("", "the frame of the probe could not be written".to_owned()));
        return probe;
    }
    for candidate in candidates {
        let Some(encoder) = H264Encoder::of(candidate) else {
            continue;
        };
        let run = Run::new(
            Tool::Ffmpeg,
            program.to_path_buf(),
            tools_folder.to_path_buf(),
            tools_folder.to_path_buf(),
        )
        .with(Argument::Ffmpeg(FfmpegArgument::RawFrameInput(frame.clone())))
        .with(Argument::Ffmpeg(FfmpegArgument::Frames(1)))
        .with(Argument::Ffmpeg(FfmpegArgument::VideoEncoder(
            encoder.name().to_owned(),
        )))
        .with(Argument::Ffmpeg(FfmpegArgument::NullOutput))
        .within(Limits {
            output: MOST_BYTES,
            ..Limits::VERSION
        });
        match execute(starter, &run).await {
            Ok(outcome) if outcome.code == Some(0) => {
                probe.passed = Some(encoder);
                break;
            }
            Ok(outcome) => probe.refused.push((
                encoder.name(),
                format!(
                    "code {}: {}",
                    outcome
                        .code
                        .map_or_else(|| "none".to_owned(), |code| code.to_string()),
                    super::fetch::first_line_within(&outcome.stderr_tail, REASON_CHARACTERS)
                ),
            )),
            Err(error) => probe.refused.push((encoder.name(), error.to_string())),
        }
    }
    let _ = std::fs::remove_file(&frame);
    probe
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::super::fetch::tests::{ScriptedStarter, Start};
    use super::super::run::FFMPEG_FIXED_FLAGS;
    use super::*;

    #[test]
    fn the_rate_of_openh264_follows_the_scale_and_is_held_to_its_bounds() {
        assert_eq!(openh264_bit_rate(4_000_000, 23), 4_000_000);
        assert_eq!(openh264_bit_rate(4_000_000, 29), 2_000_000);
        assert_eq!(openh264_bit_rate(4_000_000, 17), 8_000_000);
        assert!((600_000..660_000).contains(&openh264_bit_rate(16_000_000, 51)));
        // Held to the bounds: the least where the source is small or the quality low, the
        // most where the source is large or the quality high.
        assert_eq!(openh264_bit_rate(100_000, 51), OPENH264_LEAST_BITS);
        assert_eq!(openh264_bit_rate(40_000_000, 0), OPENH264_MOST_BITS);
        assert_eq!(H264Encoder::of("h264_nvenc"), Some(H264Encoder::Nvenc));
        assert_eq!(H264Encoder::of("libx265"), None);
        assert!(H264Encoder::Qsv.is_hardware() && !H264Encoder::OpenH264.is_hardware());
        for name in H264_ENCODERS {
            assert_eq!(H264Encoder::of(name).map(H264Encoder::name), Some(*name));
        }
    }

    /// What the fetched LGPL build prints, read on 2026-12-25 (`tests/fixtures/ffmpeg`).
    const LGPL_BUILD: &str = include_str!("../../tests/fixtures/ffmpeg/encoders-lgpl-shared-9.1.txt");

    #[test]
    fn the_list_of_the_fetched_build_is_read_into_the_names_the_program_knows() {
        let encoders = Encoders::parse(LGPL_BUILD);
        assert_eq!(
            encoders.audio_codecs(),
            [
                AudioCodec::Aac,
                AudioCodec::Opus,
                AudioCodec::Mp3,
                AudioCodec::Flac
            ]
        );
        assert_eq!(encoders.audio_encoder(AudioCodec::Mp3), Some("libmp3lame"));
        assert_eq!(encoders.audio_encoder(AudioCodec::Opus), Some("libopus"));
        // No x264 in an LGPL build; OpenH264 is its software encoder, after the hardware's.
        assert_eq!(
            encoders.h264_encoders(),
            ["h264_nvenc", "h264_qsv", "h264_amf", "h264_mf", "libopenh264"]
        );
        assert!(!encoders.is_empty());
    }

    #[test]
    fn a_list_without_the_encoders_or_without_the_table_reads_as_none() {
        let only_aac = "Encoders:\n V..... = Video\n ------\n A....D aac                  AAC (Advanced Audio Coding)\n V..... libx264              libx264 H.264\n";
        let encoders = Encoders::parse(only_aac);
        assert_eq!(encoders.audio_codecs(), [AudioCodec::Aac]);
        assert_eq!(encoders.h264_encoders(), ["libx264"]);
        // Before the dashes nothing is a row, whatever it says.
        let before_the_table = "Encoders:\n A....D aac AAC\n V....D h264_nvenc NVENC\n";
        assert!(Encoders::parse(before_the_table).is_empty());
        // A row whose flags are not six letters and dots is no row; a name is the second word.
        let hostile =
            "------\naac\n-f aac\n A....D  aac\nA....D flac FLAC\n V....D libopus x\n xxxxxxx h264_mf y\n";
        let parsed = Encoders::parse(hostile);
        assert_eq!(
            parsed.audio_codecs(),
            [AudioCodec::Aac, AudioCodec::Opus, AudioCodec::Flac]
        );
        assert!(parsed.h264_encoders().is_empty());
        assert!(Encoders::parse("").is_empty());
        assert!(Encoders::parse("the program is not FFmpeg\n------\n").is_empty());
        assert_eq!(Encoders::default(), Encoders::parse(""));
    }

    #[tokio::test]
    async fn the_copy_is_asked_once_through_the_wrapper_and_an_answer_that_is_none_is_said() {
        let folder = test_support::scratch_dir();
        let tools = folder.path().join("tools");
        super::super::run::make_folders(&tools).unwrap();
        let program = tools.join("ffmpeg.exe");
        std::fs::write(&program, b"the program").unwrap();
        let starter = ScriptedStarter::default().answering("ffmpeg.exe", LGPL_BUILD, 0);
        let encoders = ask_encoders(&starter, &tools, &program).await.unwrap();
        assert_eq!(encoders.audio_encoder(AudioCodec::Aac), Some("aac"));
        {
            let starts = starter.starts.lock().unwrap();
            assert_eq!(starts.len(), 1);
            assert_eq!(starts[0].1, ["-hide_banner", "-encoders"]);
        }

        let silent = ScriptedStarter::default().answering("ffmpeg.exe", "", 0);
        assert!(matches!(
            ask_encoders(&silent, &tools, &program).await,
            Err(Unanswered::Silent)
        ));
        let failing = ScriptedStarter::default().answering("ffmpeg.exe", "", 1);
        assert!(matches!(
            ask_encoders(&failing, &tools, &program).await,
            Err(Unanswered::Code { code: 1, .. })
        ));
    }

    /// The probe writes a frame of its own name for each probe, tries each encoder on it with
    /// the fixed flags, keeps the first line the tool says of an encoder that failed (its own
    /// reason, as the fetched build says it of `h264_nvenc` on a driver too old), and removes
    /// the frame after (the audit of 9C, M-c).
    #[tokio::test]
    async fn the_probe_names_its_frame_for_itself_and_keeps_the_encoders_own_reason() {
        assert_eq!(PROBE_FRAME_BYTES, 115_200);
        let folder = test_support::scratch_dir();
        let tools = folder.path().join("tools");
        super::super::run::make_folders(&tools).unwrap();
        let program = tools.join("ffmpeg.exe");
        std::fs::write(&program, b"the program").unwrap();
        let complaint = "[h264_nvenc @ 000001e446d966c0] Driver does not support the required nvenc API version. Required: 13.1 Found: 12.1\n\
            [h264_nvenc @ 000001e446d966c0] The minimum required Nvidia driver for nvenc is 610.00 or newer\n\
            [vost#0:0/h264_nvenc @ 000001e446e72d80] [enc:h264_nvenc @ 000001e446da78c0] Error while opening encoder - maybe incorrect parameters such as bit_rate, rate, width or height.\n\
            Conversion failed!\n";
        let starter = ScriptedStarter::default()
            .answering("ffmpeg.exe", "", 1)
            .complaining("ffmpeg.exe", complaint);
        let probe = probe_h264(&starter, &tools, &program, &["h264_nvenc", "libx265"]).await;
        assert_eq!(probe.passed, None);
        assert_eq!(
            probe.refused,
            [(
                "h264_nvenc",
                "code 1: [h264_nvenc @ 000001e446d966c0] Driver does not support the required nvenc API version. Required: 13.1 Found: 12.1".to_owned()
            )]
        );
        let frame_of = |start: &Start| -> PathBuf {
            let arguments = &start.1;
            let at = arguments.iter().position(|word| word == "-i").unwrap();
            PathBuf::from(&arguments[at + 1])
        };
        let first = {
            let starts = starter.starts.lock().unwrap();
            assert_eq!(
                starts.len(),
                1,
                "an encoder the program does not know is not tried"
            );
            let arguments = &starts[0].1;
            assert_eq!(
                &arguments[..FFMPEG_FIXED_FLAGS.len()],
                FFMPEG_FIXED_FLAGS,
                "{arguments:?}"
            );
            let rest = arguments[FFMPEG_FIXED_FLAGS.len()..].join(" ");
            assert!(
                rest.starts_with("-f rawvideo -pix_fmt yuv420p -s 320x240 -i ")
                    && rest.ends_with("-frames:v 1 -c:v h264_nvenc -f null -"),
                "{rest}"
            );
            frame_of(&starts[0])
        };
        let name = first.file_name().unwrap().to_string_lossy().into_owned();
        assert!(
            name.starts_with(&format!("frame-{}-", std::process::id())) && name.ends_with(".yuv"),
            "{name}"
        );
        assert_eq!(first.parent().unwrap(), tools.join("tmp"));
        assert!(!first.exists(), "the frame is removed after the probe");
        // A second probe names a frame of its own, never the first one's.
        let passing = ScriptedStarter::default().answering("ffmpeg.exe", "", 0);
        let probe = probe_h264(&passing, &tools, &program, &["h264_nvenc"]).await;
        assert_eq!(probe.passed, Some(H264Encoder::Nvenc));
        assert!(probe.refused.is_empty());
        let second = frame_of(&passing.starts.lock().unwrap()[0]);
        assert_ne!(first, second);
        assert!(!second.exists());
    }
}
