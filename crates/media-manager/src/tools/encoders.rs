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
use super::run::{Argument, Limits, Run, execute};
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

#[cfg(test)]
mod tests {
    use super::super::fetch::tests::ScriptedStarter;
    use super::*;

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
}
