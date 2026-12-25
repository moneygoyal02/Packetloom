//! The reader of a probe against recorded and written fixtures (Phase 8, subphase 8D;
//! docs/phase-8-plan.md, sections 4.7 and 5): what the pinned release printed of a direct link
//! on the loopback server (`direct-link.json`, recorded on 2026-12-23 with the port rewritten);
//! what it printed in the live checks of subphase 8H (Decision K, 2026-12-24) of a file of
//! Wikimedia Commons under CC BY-SA 3.0 (`recorded-wikimedia.json`, as printed but for the
//! value of the GeoIP cookie the site sets, which named a country, and the epoch) and of a
//! video of YouTube (`recorded-youtube.json`: the formats as printed, with the signed and
//! address-bearing parameters of their addresses, the node's name, the automatic captions
//! (11.2 MB of 11.6 MB), the heatmap and the subtitles left out, and the video, its channel
//! and its words made anonymous, the licence of the video being unstated) and of an item of the
//! Internet Archive under a public-domain dedication (`recorded-internet-archive.json`, as
//! printed but for the values of the three identifying cookies the site set and the epoch,
//! 2026-12-25); and, in the form of the tool's output, a video whose streams come apart, an
//! audio item, a playlist and a mix with chapters, written for these tests. Nothing here
//! reaches a network.

// Test helpers outside `#[test]` functions may unwrap: a failure there should fail the test.
#![allow(clippy::unwrap_used)]

use ipc_protocol::{FormatShape, MediaKind, TransferWay};
use media_manager::media::{CHAPTERS_MOST, FORMATS_MOST, Probed, ReadError, TITLE_BYTES, read};

const DIRECT_LINK: &[u8] = include_bytes!("fixtures/probe/direct-link.json");
const RECORDED_WIKIMEDIA: &[u8] = include_bytes!("fixtures/probe/recorded-wikimedia.json");
const RECORDED_YOUTUBE: &[u8] = include_bytes!("fixtures/probe/recorded-youtube.json");
const RECORDED_INTERNET_ARCHIVE: &[u8] = include_bytes!("fixtures/probe/recorded-internet-archive.json");
const VIDEO: &[u8] = include_bytes!("fixtures/probe/video.json");
const AUDIO: &[u8] = include_bytes!("fixtures/probe/audio.json");
const PLAYLIST: &[u8] = include_bytes!("fixtures/probe/playlist.json");
const MIX: &[u8] = include_bytes!("fixtures/probe/mix-with-chapters.json");
const NOT_JSON: &[u8] = include_bytes!("fixtures/probe/not-json.txt");

fn single(printed: &[u8], asked: &str) -> media_manager::media::ProbedItem {
    match read(printed, asked).unwrap() {
        Probed::Single(item) => *item,
        Probed::Playlist(playlist) => panic!("a playlist: {playlist:?}"),
    }
}

#[test]
fn the_recorded_direct_link_of_the_pinned_release_is_one_native_file() {
    let probed = single(DIRECT_LINK, "http://127.0.0.1:8080/clip.mp4");
    let item = &probed.item;
    assert_eq!(item.title.as_deref(), Some("clip"));
    assert_eq!(item.url, "http://127.0.0.1:8080/clip.mp4");
    assert_eq!(item.extractor.as_deref(), Some("generic"));
    assert_eq!(item.extractor_id.as_deref(), Some("clip"));
    assert_eq!(item.creator, None);
    assert_eq!(item.duration, None);
    assert_eq!(item.kind, MediaKind::Video);
    assert!(!item.has_thumbnail);
    assert_eq!(item.chapters, 0);
    assert_eq!(item.formats.len(), 1);
    let format = &item.formats[0];
    assert_eq!(format.id, "mp4");
    assert_eq!(format.shape, FormatShape::File);
    assert_eq!(format.container.as_deref(), Some("mp4"));
    assert_eq!(format.resolution, None);
    assert_eq!(format.size, None);
    assert!(!format.size_is_estimate);
    assert_eq!(format.transfer, TransferWay::Native);
    let record = &probed.records[0];
    assert_eq!(record.url.as_deref(), Some("http://127.0.0.1:8080/clip.mp4"));
    assert_eq!(record.protocol, "http");
    assert!(!record.has_fragments);
    assert_eq!(record.headers.len(), 4);
    assert!(record.headers.iter().any(|(name, _)| name == "Sec-Fetch-Mode"));
}

/// The file of Wikimedia Commons as the pinned release printed it in the live check of 8H:
/// three plain files of `upload.wikimedia.org`, every one native, the two transcoded ones with
/// the source's estimate of their size and the original with its exact size; the uploader as
/// the creator; no thumbnail; the cookie the site set is not read, so that the engine's own
/// transfer sends none (it fetched the file without one).
#[test]
fn the_recorded_file_of_wikimedia_commons_is_three_native_files_with_the_creator_named() {
    let asked = "https://commons.wikimedia.org/wiki/File:Insolacao_Terra_Solsticios_Equinocios_Segundo-Semestre-2013.ogv";
    let probed = single(RECORDED_WIKIMEDIA, asked);
    let item = &probed.item;
    assert_eq!(
        item.title.as_deref(),
        Some("Insolacao Terra Solsticios Equinocios Segundo-Semestre-2013")
    );
    assert_eq!(item.url, asked);
    assert_eq!(item.extractor.as_deref(), Some("wikimedia.org"));
    assert_eq!(item.extractor_id.as_deref(), Some("26120745"));
    assert_eq!(item.creator.as_deref(), Some("Lauro Chieza de Carvalho"));
    assert_eq!(item.duration, Some(23));
    assert_eq!(item.kind, MediaKind::Video);
    assert!(!item.has_thumbnail);
    assert_eq!(probed.thumbnail, None);
    assert_eq!(item.chapters, 0);
    let ids: Vec<&str> = item.formats.iter().map(|format| format.id.as_str()).collect();
    assert_eq!(ids, ["0", "1", "source"]);
    for (format, record) in item.formats.iter().zip(&probed.records) {
        assert_eq!(format.shape, FormatShape::File);
        assert_eq!(format.transfer, TransferWay::Native);
        assert_eq!(record.protocol, "https");
        assert!(!record.has_fragments);
        assert!(
            record
                .url
                .as_deref()
                .is_some_and(|url| url.starts_with("https://upload.wikimedia.org/wikipedia/commons/")),
            "{record:?}"
        );
        assert!(
            record
                .headers
                .iter()
                .all(|(name, _)| !name.eq_ignore_ascii_case("cookie")),
            "{record:?}"
        );
    }
    assert_eq!(item.formats[0].size, Some(898_012));
    assert!(item.formats[0].size_is_estimate);
    assert_eq!(item.formats[0].resolution.as_deref(), Some("426x232"));
    assert_eq!(item.formats[0].container.as_deref(), Some("webm"));
    assert_eq!(item.formats[0].video_codec.as_deref(), Some("vp9"));
    assert_eq!(item.formats[0].audio_codec.as_deref(), Some("opus"));
    assert_eq!(item.formats[2].size, Some(84_032_535));
    assert!(!item.formats[2].size_is_estimate);
    assert_eq!(item.formats[2].container.as_deref(), Some("ogv"));
    assert_eq!(item.formats[2].resolution.as_deref(), Some("1680x915"));
}

/// The video of YouTube as the pinned release printed it in the live check of 8H, read in
/// full: 138 formats printed, of which 134 are read (the four storyboards are neither picture
/// nor sound), every one delegated, since the source serves by rules of its own; one is a file
/// with picture and sound (`18`, 360p, its exact size), 28 are pictures alone and 105 sound
/// alone, among them the streams of the source's dubbing; the thumbnail is the smallest of at
/// least 160 pixels on a side over `https`. The fixture holds nothing of the machine that
/// recorded it, which this test holds it to.
#[test]
fn the_recorded_video_of_youtube_is_read_whole_and_every_format_is_delegated() {
    let fixture = std::str::from_utf8(RECORDED_YOUTUBE).unwrap();
    for sign in [
        "ip=",
        "ipbits=",
        "sig=",
        "lsig=",
        "pot=",
        "ei=",
        "&n=",
        "?n=",
        "initcwndbps",
        "automatic_captions",
        "---sn-j",
    ] {
        assert!(!fixture.contains(sign), "the fixture carries {sign}");
    }
    let asked = "https://www.youtube.com/watch?v=aaaaaaaaaaa";
    let probed = single(RECORDED_YOUTUBE, asked);
    let item = &probed.item;
    assert_eq!(
        item.title.as_deref(),
        Some("A video of one minute, recorded for the tests")
    );
    assert_eq!(item.extractor.as_deref(), Some("youtube"));
    assert_eq!(item.extractor_id.as_deref(), Some("aaaaaaaaaaa"));
    assert_eq!(item.creator.as_deref(), Some("A channel"));
    assert_eq!(item.duration, Some(59));
    assert_eq!(item.kind, MediaKind::Video);
    assert!(item.has_thumbnail);
    assert!(
        probed
            .thumbnail
            .as_deref()
            .is_some_and(|url| url.starts_with("https://i.ytimg.com/")),
        "{:?}",
        probed.thumbnail
    );
    assert_eq!(item.chapters, 0);
    assert_eq!(item.formats.len(), 134);
    assert_eq!(probed.records.len(), 134);
    assert!(
        item.formats
            .iter()
            .all(|format| format.transfer == TransferWay::Delegated)
    );
    let shapes = |shape: FormatShape| item.formats.iter().filter(|format| format.shape == shape).count();
    assert_eq!(shapes(FormatShape::File), 1);
    assert_eq!(shapes(FormatShape::VideoOnly), 28);
    assert_eq!(shapes(FormatShape::AudioOnly), 105);
    assert_eq!(
        shapes(FormatShape::Pair),
        0,
        "the tool named no pair for this video"
    );
    let file = item
        .formats
        .iter()
        .find(|format| format.shape == FormatShape::File)
        .unwrap();
    assert_eq!(file.id, "18");
    assert_eq!(file.container.as_deref(), Some("mp4"));
    assert_eq!(file.resolution.as_deref(), Some("640x360"));
    assert_eq!(file.size, Some(2_047_568));
    assert!(!file.size_is_estimate);
    assert_eq!(file.note.as_deref(), Some("360p"));
    // The streams are served whole over https (78) or as HLS the tool joins (56), and every
    // address is the source's.
    let served = |protocol: &str| {
        probed
            .records
            .iter()
            .filter(|record| record.protocol == protocol)
            .count()
    };
    assert_eq!(served("https"), 78);
    assert_eq!(served("m3u8_native"), 56);
    assert!(probed.records.iter().all(|record| {
        record
            .url
            .as_deref()
            .is_none_or(|url| url.contains(".googlevideo.com/"))
    }));
}

/// The item of the Internet Archive as the pinned release printed it in the live check of 8H
/// (D152's day): four plain files of `archive.org`, every one native, each with its exact
/// size, an MP3 among them, which is a file of sound alone by its container; no creator, since
/// the item names no uploader; the licence the document carries is not read (the program
/// shows none). The cookies the site set are in the document and are not read either.
#[test]
fn the_recorded_item_of_the_internet_archive_is_four_native_files_with_their_exact_sizes() {
    let asked = "https://archive.org/details/Countdow1960";
    let probed = single(RECORDED_INTERNET_ARCHIVE, asked);
    let item = &probed.item;
    assert_eq!(
        item.title.as_deref(),
        Some("[Countdown Leader: Technicolor Corporation]")
    );
    assert_eq!(item.extractor.as_deref(), Some("archive.org"));
    assert_eq!(item.extractor_id.as_deref(), Some("Countdow1960"));
    assert_eq!(item.creator, None);
    assert_eq!(item.duration, Some(14));
    assert_eq!(item.chapters, 0);
    let ids: Vec<&str> = item.formats.iter().map(|format| format.id.as_str()).collect();
    assert_eq!(ids, ["0", "1", "2", "3"]);
    for (format, record) in item.formats.iter().zip(&probed.records) {
        assert_eq!(format.transfer, TransferWay::Native);
        assert!(!format.size_is_estimate);
        assert_eq!(record.protocol, "https");
        assert!(
            record
                .url
                .as_deref()
                .is_some_and(|url| url.starts_with("https://archive.org/download/Countdow1960/")),
            "{record:?}"
        );
        assert!(
            record
                .headers
                .iter()
                .all(|(name, _)| !name.eq_ignore_ascii_case("cookie")),
            "{record:?}"
        );
    }
    assert_eq!(item.formats[0].container.as_deref(), Some("mp3"));
    assert_eq!(item.formats[0].size, Some(114_688));
    assert_eq!(item.formats[1].container.as_deref(), Some("mp4"));
    assert_eq!(item.formats[1].resolution.as_deref(), Some("321x240"));
    assert_eq!(item.formats[1].size, Some(1_060_032));
    assert_eq!(item.formats[3].resolution.as_deref(), Some("643x480"));
    assert_eq!(item.formats[3].size, Some(1_471_490));
}

#[test]
fn a_video_whose_streams_come_apart_shows_every_format_the_pair_first_and_is_delegated() {
    let probed = single(VIDEO, "https://media.example/watch?v=a1b2c3d4e5f");
    let item = &probed.item;
    // The control character of the title is gone, and the rest is as the source said it.
    assert_eq!(item.title.as_deref(), Some("A walk through the old town (4K)"));
    assert_eq!(item.creator.as_deref(), Some("Town Archive"));
    assert_eq!(item.duration, Some(754));
    assert_eq!(item.kind, MediaKind::Video);
    assert_eq!(item.extractor.as_deref(), Some("youtube"));
    assert!(item.has_thumbnail);
    // The smallest picture of at least 160 pixels on a side, over https.
    assert_eq!(
        probed.thumbnail.as_deref(),
        Some("https://i.example/vi/a1b2c3d4e5f/mqdefault.jpg")
    );
    let ids: Vec<&str> = item.formats.iter().map(|format| format.id.as_str()).collect();
    // The pair the tool would merge comes first; the name that is an option and the storyboard
    // that is neither picture nor sound are left out.
    assert_eq!(ids, ["137+140", "139", "140", "18", "136", "137", "hls-2176"]);
    let pair = &item.formats[0];
    assert_eq!(pair.shape, FormatShape::Pair);
    assert_eq!(pair.resolution.as_deref(), Some("1920x1080"));
    assert_eq!(pair.video_codec.as_deref(), Some("avc1.640028"));
    assert_eq!(pair.audio_codec.as_deref(), Some("mp4a.40.2"));
    assert_eq!(pair.size, Some(198_765_432 + 12_218_834));
    assert!(!pair.size_is_estimate);
    assert_eq!(pair.note.as_deref(), Some("merged by FFmpeg after the transfer"));
    assert_eq!(pair.transfer, TransferWay::Delegated);
    let low = &item.formats[1];
    assert_eq!(low.shape, FormatShape::AudioOnly);
    assert_eq!(low.resolution, None);
    assert_eq!(low.bitrate, Some(48_900));
    assert_eq!(low.size, Some(4_612_345));
    assert_eq!(low.note.as_deref(), Some("low"));
    let muxed = &item.formats[3];
    assert_eq!(muxed.shape, FormatShape::File);
    assert_eq!(muxed.resolution.as_deref(), Some("640x360"));
    let estimated = &item.formats[4];
    assert_eq!(estimated.shape, FormatShape::VideoOnly);
    assert_eq!(estimated.size, Some(98_765_432));
    assert!(estimated.size_is_estimate);
    // Everything of this source is the tool's to transfer, whatever the format's record says.
    assert!(
        item.formats
            .iter()
            .all(|format| format.transfer == TransferWay::Delegated)
    );
    assert_eq!(probed.records.len(), item.formats.len());
    assert!(
        probed.records[6]
            .url
            .as_deref()
            .unwrap()
            .ends_with("playlist.m3u8")
    );
    assert_eq!(probed.records[0].url, None);
}

#[test]
fn an_audio_item_is_sound_alone_with_its_plain_format_native_and_its_stream_delegated() {
    let probed = single(AUDIO, "https://sounds.example/tracks/77");
    let item = &probed.item;
    assert_eq!(item.kind, MediaKind::Audio);
    assert_eq!(item.creator.as_deref(), Some("Open Sounds"));
    assert_eq!(item.duration, Some(183));
    assert_eq!(
        probed.thumbnail.as_deref(),
        Some("https://sounds.example/art/77-large.png")
    );
    assert_eq!(item.formats.len(), 2);
    let plain = &item.formats[0];
    assert_eq!(plain.id, "http_mp3_128");
    assert_eq!(plain.shape, FormatShape::AudioOnly);
    assert_eq!(plain.container.as_deref(), Some("mp3"));
    assert_eq!(plain.audio_codec.as_deref(), Some("mp3"));
    assert_eq!(plain.video_codec, None);
    assert_eq!(plain.resolution, None);
    assert_eq!(plain.bitrate, Some(128_000));
    assert_eq!(plain.transfer, TransferWay::Native);
    let stream = &item.formats[1];
    assert_eq!(stream.transfer, TransferWay::Delegated);
    assert_eq!(probed.records[0].headers.len(), 4);
}

#[test]
fn a_playlist_is_answered_as_one_to_import_with_what_the_source_says_of_it() {
    let Probed::Playlist(playlist) =
        read(PLAYLIST, "https://media.example/playlist?list=PL-town-walks").unwrap()
    else {
        panic!("an item");
    };
    assert_eq!(playlist.preview.title.as_deref(), Some("Town walks"));
    assert_eq!(playlist.preview.creator.as_deref(), Some("Town Archive"));
    assert_eq!(playlist.preview.count, Some(3));
    assert_eq!(
        playlist.url.as_deref(),
        Some("https://media.example/playlist?list=PL-town-walks")
    );
    assert_eq!(playlist.extractor.as_deref(), Some("youtube:tab"));
    assert_eq!(playlist.extractor_id.as_deref(), Some("PL-town-walks"));
    // The entries as the source lists them, in its order, for the import (subphase 8F).
    assert_eq!(playlist.entries.len(), 3);
    assert_eq!(
        playlist.entries[0].url,
        "https://media.example/watch?v=a1b2c3d4e5f"
    );
    assert_eq!(
        playlist.entries[0].title.as_deref(),
        Some("A walk through the old town (4K)")
    );
    assert_eq!(playlist.entries[0].duration, Some(754));
    assert_eq!(playlist.entries[1].title.as_deref(), Some("The harbour at dawn"));
    assert!(playlist.thumbnail.is_none());
}

/// The thousand-item playlist of the plan, as the stand-in prints one: every entry read in its
/// order; an entry without an address is left out; the first five thousand of more are kept.
#[test]
fn a_thousand_entries_are_read_in_their_order_and_more_than_five_thousand_are_cut() {
    let document = test_support::fake_tool::playlist_document(
        "A thousand walks",
        "https://media.example/watch?v=w",
        1_000,
    );
    let Probed::Playlist(playlist) =
        read(document.as_bytes(), "https://media.example/playlist?list=PL-1000").unwrap()
    else {
        panic!("an item");
    };
    assert_eq!(playlist.preview.count, Some(1_000));
    assert_eq!(playlist.entries.len(), 1_000);
    assert_eq!(playlist.entries[0].url, "https://media.example/watch?v=w1");
    assert_eq!(playlist.entries[999].url, "https://media.example/watch?v=w1000");
    assert_eq!(playlist.entries[999].title.as_deref(), Some("Item 1000"));
    assert_eq!(playlist.entries[999].duration, Some(1_060));

    let mut without_an_address =
        document.replace(r#""url": "https://media.example/watch?v=w7""#, r#""url": 7"#);
    without_an_address =
        without_an_address.replace(r#""url": "https://media.example/watch?v=w8""#, r#""nothing": 8"#);
    let Probed::Playlist(playlist) =
        read(without_an_address.as_bytes(), "https://media.example/playlist").unwrap()
    else {
        panic!("an item");
    };
    assert_eq!(playlist.entries.len(), 998);
    assert_eq!(playlist.entries[6].url, "https://media.example/watch?v=w9");

    let beyond =
        test_support::fake_tool::playlist_document("Beyond", "https://media.example/watch?v=b", 5_200);
    let Probed::Playlist(playlist) = read(beyond.as_bytes(), "https://media.example/playlist").unwrap()
    else {
        panic!("an item");
    };
    assert_eq!(playlist.entries.len(), 5_000);
    assert_eq!(playlist.preview.count, Some(5_200));
}

#[test]
fn a_mix_keeps_its_chapters_in_whole_seconds_and_what_is_no_chapter_is_left_out() {
    let probed = single(MIX, "https://sounds.example/mixes/2026");
    let item = &probed.item;
    assert_eq!(item.kind, MediaKind::Audio);
    assert_eq!(item.duration, Some(10_801));
    assert_eq!(item.chapters, 3);
    assert_eq!(probed.chapters.len(), 3);
    assert_eq!(probed.chapters[0].start, 0);
    assert_eq!(probed.chapters[0].end, Some(3_600));
    assert_eq!(probed.chapters[0].title.as_deref(), Some("Drizzle"));
    assert_eq!(probed.chapters[1].start, 3_600);
    assert_eq!(
        probed.chapters[1].title.as_deref(),
        Some("Downpour (with thunder)")
    );
    assert_eq!(probed.chapters[2].end, Some(10_801));
    // No picture of a stated size: the source's own choice, which is secure.
    assert_eq!(
        probed.thumbnail.as_deref(),
        Some("https://sounds.example/art/mix-2026.jpg")
    );
    assert_eq!(item.formats[0].transfer, TransferWay::Native);
}

#[test]
fn five_hundred_formats_are_kept_of_ten_thousand_and_a_title_of_a_mebibyte_is_cut() {
    let mut document = String::from("{\"_type\":\"video\",\"id\":\"many\",\"title\":\"");
    document.push_str(&"t".repeat(1024 * 1024));
    document.push_str("\",\"chapters\":[");
    for index in 0..1_000 {
        if index > 0 {
            document.push(',');
        }
        document.push_str(&format!("{{\"start_time\":{index},\"end_time\":{}}}", index + 1));
    }
    document.push_str("],\"formats\":[");
    for index in 0..10_000 {
        if index > 0 {
            document.push(',');
        }
        document.push_str(&format!(
            "{{\"format_id\":\"f{index}\",\"ext\":\"mp4\",\"protocol\":\"https\",\"url\":\"https://cdn.example/{index}.mp4\"}}"
        ));
    }
    document.push_str("]}");
    let probed = single(document.as_bytes(), "https://cdn.example/many");
    assert_eq!(probed.item.formats.len(), FORMATS_MOST);
    assert_eq!(probed.item.formats[499].id, "f499");
    assert_eq!(probed.item.title.as_deref().map(str::len), Some(TITLE_BYTES));
    assert_eq!(probed.chapters.len(), CHAPTERS_MOST);
    assert_eq!(probed.item.chapters, 500);
}

#[test]
fn what_the_tool_prints_when_it_fails_is_no_json_and_is_refused_as_such() {
    assert!(matches!(
        read(NOT_JSON, "https://media.example/nothing"),
        Err(ReadError::NotJson(_))
    ));
}
