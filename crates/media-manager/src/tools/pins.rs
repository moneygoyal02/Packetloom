//! The pinned releases of the tools (docs/phase-8-plan.md, sections 2.4, 2.5 and 4.4): data,
//! reviewed with each change. A pin names the release the program fetches on the user's
//! request, the asset, its address on the project's own release host, the SHA-256 the project
//! published for it, its size, the files of a zip asset that are kept, and the floor below
//! which a found copy is too old to be used.
//!
//! Read on 2026-12-22 from the projects' release pages and checksum files
//! (docs/roadmap.md, D146):
//!
//! - yt-dlp 2026.12.12, released 2026-12-13, `yt-dlp.exe` (x64) from `SHA2-256SUMS`.
//! - Deno 2.9.10 (the LTS line of Decision E), released 2026-12-22,
//!   `deno-x86_64-pc-windows-msvc.zip` from its `.sha256sum`.
//! - FFmpeg for Phase 9: the `win64-lgpl-shared` variant of the 9.1 release branch from the
//!   FFmpeg-Builds project (BtbN's; its repository is `FFmpeg-Builds/FFmpeg-Builds` since the
//!   move from `BtbN/FFmpeg-Builds`, which redirects), release `autobuild-2026-11-30-12-45`,
//!   from its `checksums.sha256`. The project keeps the last build of each month for two years
//!   and the last fourteen daily builds, and `latest` floats (its README): a month's last build
//!   is the one that stays, and this one stays until 2028-11-30 (docs/roadmap.md, section 2.1:
//!   the re-pin). Not fetched in Phase 8; fetched since Phase 9, subphase 9A, which read the
//!   zip once on 2026-12-25 (82,792,900 bytes, the digest below; 239 entries, stored or
//!   deflated, none ZIP64) and named the entries it keeps: the two programs, the seven shared
//!   libraries beside them, and the licence text, 162,183,651 bytes of the 202,025,974 the
//!   whole unpacks to (`ffplay.exe`, `lib`, `include`, `doc` and `presets` stay in the zip).
//!   The zip's `LICENSE.txt` is the LGPL version 3: the build is configured `--enable-version3`.

use ipc_protocol::{JsRuntime, Tool};

/// One pinned release.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pin {
    pub tool: Tool,
    /// The version as the project writes it, which is also the folder it is kept in.
    pub version: &'static str,
    /// The release's tag on the project's host, where it is not the version itself.
    pub tag: &'static str,
    /// The file name of the asset.
    pub asset: &'static str,
    /// The address of the asset: on the project's own release host, and nowhere else.
    pub address: &'static str,
    /// The SHA-256 of the asset, in lower-case hexadecimal, as the project published it.
    pub sha256: &'static str,
    /// The size of the asset in bytes, which is the cap of its fetch.
    pub size: u64,
    /// For a zip asset: the entries that are kept, by their names in the zip, each written
    /// under its last component into the version's folder. Empty for an asset that is the
    /// program itself.
    pub keep: &'static [&'static str],
    /// The tool whose folder this one's program is kept in, where one asset holds two
    /// programs: FFprobe's is FFmpeg's (`<tools>/ffmpeg/<version>/`), so that one install
    /// serves both and the removal of either removes both. `None` for a tool with a folder of
    /// its own.
    pub shares_the_folder_of: Option<Tool>,
    /// The name of the program once it is in place.
    pub program: &'static str,
    /// For a zip asset: the most bytes the kept entries may unpack to, together; the cap of
    /// the reader (docs/phase-8-plan.md, Decision D, point 3). Zero for an asset that is the
    /// program itself.
    pub unpacked: u64,
    /// The lowest version of a found copy that is used; one below it is reported as too old.
    pub floor: &'static str,
    /// Whether this build fetches it on request.
    pub fetchable: bool,
}

/// The entries of the FFmpeg zip that are kept, by their last components (Decision D of
/// Phase 8, point 5; docs/phase-9-plan.md, section 4.1): the two programs, the seven shared
/// libraries they load, and the licence text, each once in the zip under `bin/` or at its
/// root. Read from the zip on 2026-12-25; a re-pin reads them again, since the libraries
/// carry their major versions in their names.
pub const FFMPEG_KEEP: &[&str] = &[
    "ffmpeg.exe",
    "ffprobe.exe",
    "avcodec-63.dll",
    "avdevice-63.dll",
    "avfilter-12.dll",
    "avformat-63.dll",
    "avutil-61.dll",
    "swresample-7.dll",
    "swscale-10.dll",
    "LICENSE.txt",
];

/// The pins, one for each tool of `tools.list`; FFprobe shares FFmpeg's asset and its folder.
pub const PINS: &[Pin] = &[
    Pin {
        tool: Tool::YtDlp,
        version: "2026.12.12",
        tag: "2026.12.12",
        asset: "yt-dlp.exe",
        address: "https://github.com/yt-dlp/yt-dlp/releases/download/2026.12.12/yt-dlp.exe",
        sha256: "4ecf269cf8d492df9a1e5c8b52658a2b531bb18cb7739045229707fa3d8c76b6",
        size: 23_676_803,
        keep: &[],
        shares_the_folder_of: None,
        program: "yt-dlp.exe",
        unpacked: 0,
        // The pinned release's year and month, less twelve months (Decision D, point 2).
        floor: "2025.12.00",
        fetchable: true,
    },
    Pin {
        tool: Tool::JsRuntime,
        version: "2.9.10",
        tag: "v2.9.10",
        asset: "deno-x86_64-pc-windows-msvc.zip",
        address: "https://github.com/denoland/deno/releases/download/v2.9.10/deno-x86_64-pc-windows-msvc.zip",
        sha256: "a450f28de01bcad49005eb4a1963883e871c19a0a1f642292882e5d079f3482d",
        size: 44_231_544,
        keep: &["deno.exe"],
        shares_the_folder_of: None,
        program: "deno.exe",
        // The program is about a hundred megabytes unpacked; this is the cap, not the size.
        unpacked: 256 * 1024 * 1024,
        // What the pinned yt-dlp asks of Deno (its `deno` extra: `deno>=2.9.8`).
        floor: "2.9.8",
        fetchable: true,
    },
    Pin {
        tool: Tool::Ffmpeg,
        version: "9.1",
        tag: "autobuild-2026-11-30-12-45",
        asset: "ffmpeg-n9.1-7-gb19b76de55-win64-lgpl-shared-9.1.zip",
        address: "https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/autobuild-2026-11-30-12-45/ffmpeg-n9.1-7-gb19b76de55-win64-lgpl-shared-9.1.zip",
        sha256: "6a8af335105d39a89a4314b03d913e5e2d37a54301ba3c88e9d4a02b04fdced7",
        size: 82_792_900,
        keep: FFMPEG_KEEP,
        shares_the_folder_of: None,
        program: "ffmpeg.exe",
        // The kept entries are 162,183,651 bytes; this is the cap of the reader, not the size.
        unpacked: 512 * 1024 * 1024,
        floor: "4.4",
        fetchable: true,
    },
    Pin {
        tool: Tool::Ffprobe,
        version: "9.1",
        tag: "autobuild-2026-11-30-12-45",
        asset: "ffmpeg-n9.1-7-gb19b76de55-win64-lgpl-shared-9.1.zip",
        address: "https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/autobuild-2026-11-30-12-45/ffmpeg-n9.1-7-gb19b76de55-win64-lgpl-shared-9.1.zip",
        sha256: "6a8af335105d39a89a4314b03d913e5e2d37a54301ba3c88e9d4a02b04fdced7",
        size: 82_792_900,
        keep: FFMPEG_KEEP,
        shares_the_folder_of: Some(Tool::Ffmpeg),
        program: "ffprobe.exe",
        unpacked: 512 * 1024 * 1024,
        floor: "4.4",
        fetchable: true,
    },
];

/// The pin of a tool.
pub fn pin_of(tool: Tool) -> &'static Pin {
    PINS.iter()
        .find(|pin| pin.tool == tool)
        .expect("every tool of the vocabulary has a pin")
}

/// The tool whose folder under the tools folder holds the fetched copies of `tool`: itself,
/// or the one it shares an asset with (FFprobe's is FFmpeg's).
pub fn home_of(tool: Tool) -> Tool {
    pin_of(tool).shares_the_folder_of.unwrap_or(tool)
}

/// The lowest version of a found runtime that is used, by its kind: Deno as the pin has it,
/// Node 22, the first with the permission model yt-dlp asks for, QuickJS-NG 0.12, before which
/// a challenge takes minutes (Decision E).
pub fn runtime_floor(runtime: JsRuntime) -> &'static str {
    match runtime {
        JsRuntime::Deno => pin_of(Tool::JsRuntime).floor,
        JsRuntime::Node => "22.0.0",
        JsRuntime::Quickjs => "0.12.0",
    }
}

/// The hosts the program fetches from, and asks about a newer release: the projects' own, on
/// GitHub. An address of a pin is one of these and nothing else.
pub const RELEASE_HOSTS: &[&str] = &[
    "https://github.com/yt-dlp/yt-dlp/releases/",
    "https://github.com/denoland/deno/releases/",
    "https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/",
];

/// The project's `latest` address, which answers with a redirect to the latest release's tag
/// page (`tools.check`; docs/phase-8-plan.md, section 4.4). `None` for a tool the program does
/// not fetch.
pub fn latest_address(tool: Tool) -> Option<&'static str> {
    match tool {
        Tool::YtDlp => Some("https://github.com/yt-dlp/yt-dlp/releases/latest"),
        Tool::JsRuntime => Some("https://github.com/denoland/deno/releases/latest"),
        Tool::Ffmpeg | Tool::Ffprobe => None,
    }
}

/// The path, on the project's host, under which its release pages stand: what the `latest`
/// address redirects to, with the tag after it.
pub fn release_tag_prefix(tool: Tool) -> Option<&'static str> {
    match tool {
        Tool::YtDlp => Some("https://github.com/yt-dlp/yt-dlp/releases/tag/"),
        Tool::JsRuntime => Some("https://github.com/denoland/deno/releases/tag/"),
        Tool::Ffmpeg | Tool::Ffprobe => None,
    }
}

/// Whether `tag` has the form of the project's release tags: for yt-dlp a date, `YYYY.MM.DD`
/// with an optional fourth number; for Deno `vMAJOR.MINOR.PATCH`. Anything else is no tag of
/// the project's, whatever a redirect says.
pub fn is_release_tag(tool: Tool, tag: &str) -> bool {
    let numbers =
        |part: &str, digits: usize| part.len() == digits && part.bytes().all(|byte| byte.is_ascii_digit());
    let plain_number =
        |part: &str| !part.is_empty() && part.len() <= 9 && part.bytes().all(|byte| byte.is_ascii_digit());
    match tool {
        Tool::YtDlp => {
            let parts: Vec<&str> = tag.split('.').collect();
            (parts.len() == 3 || parts.len() == 4)
                && numbers(parts[0], 4)
                && numbers(parts[1], 2)
                && numbers(parts[2], 2)
                && parts.get(3).is_none_or(|revision| plain_number(revision))
        }
        Tool::JsRuntime => {
            let Some(rest) = tag.strip_prefix('v') else {
                return false;
            };
            let parts: Vec<&str> = rest.split('.').collect();
            parts.len() == 3 && parts.iter().all(|part| plain_number(part))
        }
        Tool::Ffmpeg | Tool::Ffprobe => false,
    }
}

/// The version a release tag names: the tag itself for yt-dlp, the tag without its `v` for Deno.
pub fn version_of_tag(tool: Tool, tag: &str) -> String {
    match tool {
        Tool::JsRuntime => tag.strip_prefix('v').unwrap_or(tag).to_owned(),
        Tool::YtDlp | Tool::Ffmpeg | Tool::Ffprobe => tag.to_owned(),
    }
}

/// The tag of a version: the version itself for yt-dlp, `v` and the version for Deno.
pub fn tag_of_version(tool: Tool, version: &str) -> String {
    match tool {
        Tool::JsRuntime => format!("v{version}"),
        Tool::YtDlp | Tool::Ffmpeg | Tool::Ffprobe => version.to_owned(),
    }
}

/// The address of the asset of a release the program fetches other than the pin: the same
/// asset of the same project, under the release's tag.
pub fn asset_address(tool: Tool, version: &str) -> Option<String> {
    let pin = pin_of(tool);
    let tag = tag_of_version(tool, version);
    match tool {
        Tool::YtDlp => Some(format!(
            "https://github.com/yt-dlp/yt-dlp/releases/download/{tag}/{}",
            pin.asset
        )),
        Tool::JsRuntime => Some(format!(
            "https://github.com/denoland/deno/releases/download/{tag}/{}",
            pin.asset
        )),
        Tool::Ffmpeg | Tool::Ffprobe => None,
    }
}

/// The address of the file in which the project publishes the digests of a release's assets:
/// yt-dlp's `SHA2-256SUMS`, one line per asset; Deno's `.sha256sum` of the one asset.
pub fn checksums_address(tool: Tool, version: &str) -> Option<String> {
    let tag = tag_of_version(tool, version);
    match tool {
        Tool::YtDlp => Some(format!(
            "https://github.com/yt-dlp/yt-dlp/releases/download/{tag}/SHA2-256SUMS"
        )),
        Tool::JsRuntime => Some(format!(
            "https://github.com/denoland/deno/releases/download/{tag}/{}.sha256sum",
            pin_of(tool).asset
        )),
        Tool::Ffmpeg | Tool::Ffprobe => None,
    }
}

/// The digest of the asset, read from the project's checksum file: yt-dlp writes
/// `<hex>  <name>` lines; Deno writes what PowerShell's `Get-FileHash` prints, a `Hash` line
/// with the digest in capitals. `None` where the file names no digest for the asset.
pub fn digest_in_checksums(tool: Tool, text: &str) -> Option<String> {
    let asset = pin_of(tool).asset;
    let is_hex = |word: &str| word.len() == 64 && word.bytes().all(|byte| byte.is_ascii_hexdigit());
    match tool {
        Tool::YtDlp => text.lines().find_map(|line| {
            let mut words = line.split_whitespace();
            let digest = words.next()?;
            let name = words.next()?;
            (name == asset && is_hex(digest)).then(|| digest.to_ascii_lowercase())
        }),
        Tool::JsRuntime => text.lines().find_map(|line| {
            let (label, value) = line.split_once(':')?;
            let value = value.trim();
            (label.trim() == "Hash" && is_hex(value)).then(|| value.to_ascii_lowercase())
        }),
        Tool::Ffmpeg | Tool::Ffprobe => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pin_names_a_digest_of_sixty_four_hexadecimal_digits_and_an_address_of_its_project() {
        for pin in PINS {
            assert_eq!(pin.sha256.len(), 64, "{:?}", pin.tool);
            assert!(
                pin.sha256
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase()),
                "{:?}",
                pin.tool
            );
            assert!(
                RELEASE_HOSTS.iter().any(|host| pin.address.starts_with(host)),
                "{}",
                pin.address
            );
            assert!(pin.address.ends_with(pin.asset), "{}", pin.address);
            assert!(pin.address.contains(&format!("/download/{}/", pin.tag)));
            assert!(pin.size > 1024 * 1024, "{:?}", pin.tool);
            assert!(!pin.version.is_empty() && !pin.program.is_empty() && !pin.floor.is_empty());
            assert!(pin.asset.ends_with(".zip") == !pin.keep.is_empty() || !pin.fetchable);
            assert_eq!(pin.asset.ends_with(".zip"), pin.unpacked > 0, "{:?}", pin.tool);
        }
        assert_eq!(pin_of(Tool::YtDlp).asset, "yt-dlp.exe");
        assert_eq!(pin_of(Tool::JsRuntime).keep, ["deno.exe"]);
        // FFmpeg and FFprobe share one asset, one folder and one list of kept entries, fetched
        // since Phase 9 (subphase 9A); its release is a month's last build, which the project
        // keeps, and never `latest`.
        assert_eq!(pin_of(Tool::Ffmpeg).address, pin_of(Tool::Ffprobe).address);
        assert!(pin_of(Tool::Ffmpeg).fetchable && pin_of(Tool::Ffprobe).fetchable);
        assert_eq!(pin_of(Tool::Ffmpeg).keep, FFMPEG_KEEP);
        assert_eq!(pin_of(Tool::Ffprobe).keep, FFMPEG_KEEP);
        assert_eq!(pin_of(Tool::Ffprobe).shares_the_folder_of, Some(Tool::Ffmpeg));
        assert_eq!(home_of(Tool::Ffprobe), Tool::Ffmpeg);
        assert!(
            PINS.iter()
                .filter(|pin| pin.tool != Tool::Ffprobe)
                .all(|pin| pin.shares_the_folder_of.is_none())
        );
        // The kept entries: the two programs, the seven libraries, the licence; each a name
        // and no path, each once, the programs' names those of the pins.
        assert_eq!(FFMPEG_KEEP.len(), 10);
        assert!(
            FFMPEG_KEEP
                .iter()
                .all(|name| !name.contains(['/', '\\']) && !name.starts_with('.'))
        );
        let mut once = FFMPEG_KEEP.to_vec();
        once.sort_unstable();
        once.dedup();
        assert_eq!(once.len(), FFMPEG_KEEP.len());
        assert!(FFMPEG_KEEP.contains(&pin_of(Tool::Ffmpeg).program));
        assert!(FFMPEG_KEEP.contains(&pin_of(Tool::Ffprobe).program));
        assert_eq!(
            FFMPEG_KEEP.iter().filter(|name| name.ends_with(".dll")).count(),
            7
        );
        assert!(!FFMPEG_KEEP.contains(&"ffplay.exe"));
        assert!(pin_of(Tool::Ffmpeg).tag.starts_with("autobuild-20"));
        assert!(pin_of(Tool::Ffmpeg).asset.contains("-win64-lgpl-shared-"));
        assert!(
            !pin_of(Tool::Ffmpeg).asset.contains("gpl-shared-")
                || pin_of(Tool::Ffmpeg).asset.contains("lgpl")
        );
    }

    #[test]
    fn a_release_tag_has_the_form_of_the_projects_tags_and_nothing_else_is_one() {
        for good in ["2026.12.12", "2027.01.05", "2026.12.12.232815"] {
            assert!(is_release_tag(Tool::YtDlp, good), "{good}");
        }
        for bad in [
            "",
            "2026.12",
            "2026.12.12.",
            "latest",
            "2026.12.12/../",
            "v2026.12.12",
            "2026.1.5",
            "2026.12.12.x",
            "2026.12.12.1234567890",
        ] {
            assert!(!is_release_tag(Tool::YtDlp, bad), "{bad}");
        }
        for good in ["v2.9.10", "v3.0.0", "v2.9.8"] {
            assert!(is_release_tag(Tool::JsRuntime, good), "{good}");
        }
        for bad in [
            "2.9.10",
            "v2.9",
            "v2.9.10-rc.1",
            "latest",
            "v2.9.10/",
            "v..",
            "v2.9.10.1",
        ] {
            assert!(!is_release_tag(Tool::JsRuntime, bad), "{bad}");
        }
        assert!(!is_release_tag(Tool::Ffmpeg, "autobuild-2026-11-30-12-45"));
        assert_eq!(version_of_tag(Tool::JsRuntime, "v2.9.10"), "2.9.10");
        assert_eq!(tag_of_version(Tool::JsRuntime, "2.9.10"), "v2.9.10");
        assert_eq!(version_of_tag(Tool::YtDlp, "2026.12.12"), "2026.12.12");
    }

    #[test]
    fn the_addresses_of_another_release_stay_on_the_projects_host() {
        let asset = asset_address(Tool::YtDlp, "2027.01.05").unwrap();
        assert_eq!(
            asset,
            "https://github.com/yt-dlp/yt-dlp/releases/download/2027.01.05/yt-dlp.exe"
        );
        assert_eq!(
            checksums_address(Tool::YtDlp, "2027.01.05").unwrap(),
            "https://github.com/yt-dlp/yt-dlp/releases/download/2027.01.05/SHA2-256SUMS"
        );
        assert_eq!(
            asset_address(Tool::JsRuntime, "2.9.11").unwrap(),
            "https://github.com/denoland/deno/releases/download/v2.9.11/deno-x86_64-pc-windows-msvc.zip"
        );
        assert_eq!(
            checksums_address(Tool::JsRuntime, "2.9.11").unwrap(),
            "https://github.com/denoland/deno/releases/download/v2.9.11/deno-x86_64-pc-windows-msvc.zip.sha256sum"
        );
        assert_eq!(asset_address(Tool::Ffmpeg, "9.1"), None);
        assert_eq!(latest_address(Tool::Ffprobe), None);
    }

    #[test]
    fn the_digest_of_the_asset_is_read_from_each_projects_checksum_file_and_from_nothing_else() {
        let sums = "64dc23fcd1838b1c085d20b4e60c63add7d8847f93348f58f28dc91ddf9a07cf  yt-dlp\n\
                    4ECF269CF8D492DF9A1E5C8B52658A2B531BB18CB7739045229707FA3D8C76B6  yt-dlp.exe\n\
                    8376e3b29d340851a8e17fe1d061dc78c9e9ff137f0e3bc21581105039acec25  yt-dlp.tar.gz\n";
        assert_eq!(
            digest_in_checksums(Tool::YtDlp, sums).as_deref(),
            Some("4ecf269cf8d492df9a1e5c8b52658a2b531bb18cb7739045229707fa3d8c76b6")
        );
        assert_eq!(digest_in_checksums(Tool::YtDlp, "nothing here\n"), None);
        assert_eq!(digest_in_checksums(Tool::YtDlp, "short  yt-dlp.exe\n"), None);
        let deno = "\r\nAlgorithm : SHA256\r\nHash      : A450F28DE01BCAD49005EB4A1963883E871C19A0A1F642292882E5D079F3482D\r\n\
                    Path      : C:\\a\\deno\\deno\\target\\release\\deno-x86_64-pc-windows-msvc.zip\r\n\r\n";
        assert_eq!(
            digest_in_checksums(Tool::JsRuntime, deno).as_deref(),
            Some("a450f28de01bcad49005eb4a1963883e871c19a0a1f642292882e5d079f3482d")
        );
        assert_eq!(digest_in_checksums(Tool::JsRuntime, "Hash : nope\n"), None);
        assert_eq!(digest_in_checksums(Tool::Ffmpeg, sums), None);
    }
}
