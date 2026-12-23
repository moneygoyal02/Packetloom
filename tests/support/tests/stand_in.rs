//! The stand-in for the tools, as it knows its own name (`test_support::fake_tool`).
//!
//! The pinned assets are Windows programs (`yt-dlp.exe`, `deno.exe`), which a test fetches and
//! starts under that name on every system; a copy of a test program that did not know the name
//! would go on to its checks and run them again as the tool, each check fetching and starting a
//! copy of its own, until the wrapper's limit ended it (the eighty-fourth run of Phase 8).

use test_support::fake_tool::{TOOL_STEMS, tool_stem_of, usual_version_line};

#[test]
fn a_tools_name_is_known_with_or_without_the_windows_suffix_on_every_system() {
    for stem in TOOL_STEMS {
        assert_eq!(tool_stem_of(stem).as_deref(), Some(*stem), "{stem}");
        assert_eq!(
            tool_stem_of(&format!("{stem}.exe")).as_deref(),
            Some(*stem),
            "{stem}.exe"
        );
        assert_eq!(
            tool_stem_of(&format!("{}.EXE", stem.to_ascii_uppercase())).as_deref(),
            Some(*stem),
            "{stem} in capitals"
        );
        assert!(!usual_version_line(stem).is_empty(), "{stem} has a version line");
    }
}

#[test]
fn a_test_programs_own_name_is_not_a_tools() {
    for name in [
        "tools-1a2b3c4d5e6f",
        "tools-1a2b3c4d5e6f.exe",
        "wrapper",
        "yt-dlp.exe.part",
        "yt_dlp",
    ] {
        assert_eq!(tool_stem_of(name), None, "{name}");
    }
    assert_eq!(usual_version_line("tools-1a2b3c"), "");
}
