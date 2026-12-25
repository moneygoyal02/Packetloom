//! The check for a newer release (docs/phase-8-plan.md, Decision D, point 4, and section 4.4):
//! one `GET` of the project's `releases/latest` address with no redirect followed, the version
//! read from the `Location` it answers with, once that is seen to be the project's own
//! release-tag path on its host with a tag of the release's form, and refused otherwise before
//! any address is built from it. On the user's click only; no check runs by itself.

use ipc_protocol::Tool;

use super::fetch::{FetchError, Fetcher};
use super::find::Version;
use super::pins::{is_release_tag, latest_address, pin_of, release_tag_prefix, version_of_tag};

/// The latest release the project names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Latest {
    pub tool: Tool,
    /// The version, as the project writes it.
    pub version: String,
    /// The release's tag.
    pub tag: String,
}

impl Latest {
    /// Whether this release is newer than `version`, by the numbers of the two: a version that
    /// cannot be read as numbers is never older.
    pub fn is_newer_than(&self, version: &str) -> bool {
        match (Version::parse(&self.version), Version::parse(version)) {
            (Some(latest), Some(known)) => latest > known,
            _ => false,
        }
    }
}

/// Why no release was named.
#[derive(Debug, thiserror::Error)]
pub enum CheckError {
    #[error("this build does not check that tool for releases")]
    NotCheckable,
    /// FFmpeg and FFprobe (Phase 9, Decision D): the project's tags are rolling autobuilds,
    /// which the check's rule of a release tag does not fit; the release is pinned, and a
    /// newer one is a change of the program.
    #[error("the release of that tool is pinned; a newer one is a change of the program")]
    Pinned,
    #[error(transparent)]
    Fetch(FetchError),
    #[error("the release page answered without a redirect")]
    NoRedirect,
    #[error("the release page redirected somewhere that is not a release of the project")]
    NotAReleasePage,
    #[error("the release page redirected to a tag that is not of the release's form")]
    NotATag,
}

/// The release `location` names, where `location` is what the `latest` address of `tool`
/// redirected to: it must be the project's release-tag path on its host, whole, followed by
/// one tag of the release's form and nothing else (no further path, query or fragment).
///
/// # Errors
///
/// [`CheckError::NotAReleasePage`], [`CheckError::NotATag`].
pub fn release_of_location(tool: Tool, location: &str) -> Result<Latest, CheckError> {
    let prefix = release_tag_prefix(tool).ok_or(CheckError::NotCheckable)?;
    let tag = location.strip_prefix(prefix).ok_or(CheckError::NotAReleasePage)?;
    if tag.is_empty()
        || tag.len() > 64
        || tag.contains(['/', '?', '#', '%', '\\'])
        || tag.chars().any(|character| !character.is_ascii_graphic())
    {
        return Err(CheckError::NotATag);
    }
    if !is_release_tag(tool, tag) {
        return Err(CheckError::NotATag);
    }
    Ok(Latest {
        tool,
        version: version_of_tag(tool, tag),
        tag: tag.to_owned(),
    })
}

/// Asks the project's release page, once, which release is the latest.
///
/// # Errors
///
/// [`CheckError`].
pub async fn check(fetcher: &dyn Fetcher, tool: Tool) -> Result<Latest, CheckError> {
    let address = latest_address(tool).ok_or(if pin_of(tool).fetchable {
        CheckError::Pinned
    } else {
        CheckError::NotCheckable
    })?;
    let location = fetcher
        .redirect_target(address)
        .await
        .map_err(CheckError::Fetch)?
        .ok_or(CheckError::NoRedirect)?;
    release_of_location(tool, &location)
}

#[cfg(test)]
mod tests {
    use super::super::fetch::tests::TableFetcher;
    use super::*;

    #[test]
    fn the_location_must_be_the_projects_release_tag_path_with_a_tag_of_the_releases_form() {
        let latest = release_of_location(
            Tool::YtDlp,
            "https://github.com/yt-dlp/yt-dlp/releases/tag/2027.01.05",
        )
        .unwrap();
        assert_eq!(latest.version, "2027.01.05");
        assert_eq!(latest.tag, "2027.01.05");
        assert!(latest.is_newer_than("2026.12.12"));
        assert!(!latest.is_newer_than("2027.01.05"));
        assert!(!latest.is_newer_than("2027.01.05.1"));
        assert!(!latest.is_newer_than("not a version"));
        let deno = release_of_location(
            Tool::JsRuntime,
            "https://github.com/denoland/deno/releases/tag/v2.9.11",
        )
        .unwrap();
        assert_eq!(deno.version, "2.9.11");
        assert_eq!(deno.tag, "v2.9.11");
        for (tool, bad) in [
            (
                Tool::YtDlp,
                "https://github.com/yt-dlp/yt-dlp/releases/tag/2027.01.05/",
            ),
            (
                Tool::YtDlp,
                "https://github.com/yt-dlp/yt-dlp/releases/tag/2027.01.05?x=1",
            ),
            (
                Tool::YtDlp,
                "https://github.com/yt-dlp/yt-dlp/releases/tag/2027.01.05#top",
            ),
            (
                Tool::YtDlp,
                "https://github.com/yt-dlp/yt-dlp/releases/tag/latest",
            ),
            (
                Tool::YtDlp,
                "https://github.com/yt-dlp/yt-dlp/releases/tag/..%2F..%2Fx",
            ),
            (Tool::YtDlp, "https://github.com/yt-dlp/yt-dlp/releases/tag/"),
            (
                Tool::JsRuntime,
                "https://github.com/denoland/deno/releases/tag/2.9.11",
            ),
        ] {
            assert!(
                matches!(release_of_location(tool, bad), Err(CheckError::NotATag)),
                "{bad}"
            );
        }
        for (tool, bad) in [
            (
                Tool::YtDlp,
                "https://github.com/yt-dlp/yt-dlp/releases/2027.01.05",
            ),
            (
                Tool::YtDlp,
                "https://github.com/evil/yt-dlp/releases/tag/2027.01.05",
            ),
            (
                Tool::YtDlp,
                "http://github.com/yt-dlp/yt-dlp/releases/tag/2027.01.05",
            ),
            (
                Tool::YtDlp,
                "https://github.com.evil.example/yt-dlp/yt-dlp/releases/tag/2027.01.05",
            ),
            (
                Tool::YtDlp,
                "https://github.com/denoland/deno/releases/tag/v2.9.11",
            ),
            (
                Tool::JsRuntime,
                "https://github.com/yt-dlp/yt-dlp/releases/tag/2027.01.05",
            ),
            (Tool::YtDlp, "/yt-dlp/yt-dlp/releases/tag/2027.01.05"),
            (Tool::YtDlp, ""),
        ] {
            assert!(
                matches!(release_of_location(tool, bad), Err(CheckError::NotAReleasePage)),
                "{bad}"
            );
        }
        assert!(matches!(
            release_of_location(
                Tool::Ffmpeg,
                "https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/tag/latest"
            ),
            Err(CheckError::NotCheckable)
        ));
    }

    #[tokio::test]
    async fn the_check_asks_the_latest_address_once_and_follows_nothing() {
        let fetcher = TableFetcher::default()
            .with_redirect(
                "https://github.com/yt-dlp/yt-dlp/releases/latest",
                Some("https://github.com/yt-dlp/yt-dlp/releases/tag/2027.01.05"),
            )
            .with_redirect("https://github.com/denoland/deno/releases/latest", None);
        let latest = check(&fetcher, Tool::YtDlp).await.unwrap();
        assert_eq!(latest.version, "2027.01.05");
        assert!(matches!(
            check(&fetcher, Tool::JsRuntime).await,
            Err(CheckError::NoRedirect)
        ));
        // FFmpeg and FFprobe are fetched since Phase 9 and never checked: the release is
        // pinned (docs/phase-9-plan.md, Decision D).
        assert!(matches!(
            check(&fetcher, Tool::Ffprobe).await,
            Err(CheckError::Pinned)
        ));
        assert!(matches!(
            check(&fetcher, Tool::Ffmpeg).await,
            Err(CheckError::Pinned)
        ));
        assert!(
            fetcher
                .fetched
                .lock()
                .unwrap()
                .iter()
                .all(|address| !address.contains("FFmpeg"))
        );
        assert_eq!(
            *fetcher.fetched.lock().unwrap(),
            [
                "https://github.com/yt-dlp/yt-dlp/releases/latest",
                "https://github.com/denoland/deno/releases/latest"
            ]
        );
    }
}
