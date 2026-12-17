//! Categories: where a file goes by what it is, and what it is called (docs/phase-6-plan.md,
//! sections 4.6 and 4.7; docs/roadmap.md, D100). A category names the endings of the files
//! that belong to it and the kinds a server may state for them, a folder or none, a rule for
//! the name or none, and a policy of its own for a file that is there already, or none.
//!
//! A category is decided when a download is added, and nothing is moved after the first byte.

use serde::{Deserialize, Serialize};

use crate::downloads::vocabulary;
use crate::{ConflictPolicy, ErrorBody, limits};

/// The fields a rule for a name may use, in braces: `{name}` the name the download would have
/// had, `{stem}` and `{ext}` its two parts, `{host}` the host of the address, `{date}` the day
/// the download was added, as `YYYY-MM-DD`.
pub const NAME_RULE_FIELDS: &[&str] = &["name", "stem", "ext", "host", "date"];

/// A category as the engine says it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
pub struct Category {
    pub id: u64,
    pub name: String,
    /// Where the files of this category go. Left out: the folder of the settings, or the one
    /// the download names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// The endings of the names of its files, in lowercase and without the dot.
    pub extensions: Vec<String>,
    /// The kinds a server states for its files, each a whole kind or the beginning of one up
    /// to its slash: `video/`, `application/pdf`.
    pub mime_prefixes: Vec<String>,
    /// The rule for the name of a file of this category. Left out: the name as it would be.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_rule: Option<String>,
    /// What a download of this category does when a file of its name is there already, where
    /// the download names no policy of its own. Left out: what the download would do anyway.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conflict_policy: Option<ConflictPolicy>,
    /// Whether the category came with the program. Such a category is not removed.
    pub is_builtin: bool,
    /// Where the category stands among the others, as the settings show them.
    pub sort_order: u32,
}

/// What `categories.list` answers with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct CategoriesResult {
    /// Every category, in their order.
    pub categories: Vec<Category>,
}

/// The parameters of `categories.create`. Everything but the name may be left out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
#[serde(deny_unknown_fields)]
pub struct CreateCategoryParams {
    /// A name no other category has, of 1 to 64 characters.
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// At most 64, each 1 to 32 bytes, in lowercase, without a dot and without a separator of
    /// paths. An ending that another category has is refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extensions: Option<Vec<String>>,
    /// At most 32, each 1 to 128 bytes, in lowercase, without a space.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_prefixes: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_rule: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conflict_policy: Option<ConflictPolicy>,
    /// Left out: after every category there is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort_order: Option<u32>,
}

impl CreateCategoryParams {
    /// Checks the limits that the types cannot express.
    ///
    /// # Errors
    ///
    /// If the name is empty or too long, the folder is empty or too long, an ending or a kind
    /// is not in its form, or the rule names a field it has not got.
    pub fn validate(&self) -> Result<(), ErrorBody> {
        limits::name("name", &self.name)?;
        limits::optional_text("folder", self.folder.as_deref(), limits::FOLDER_BYTES)?;
        if let Some(extensions) = &self.extensions {
            check_extensions(extensions)?;
        }
        if let Some(prefixes) = &self.mime_prefixes {
            check_mime_prefixes(prefixes)?;
        }
        if let Some(rule) = &self.name_rule {
            check_name_rule(rule)?;
        }
        Ok(())
    }
}

vocabulary! {
    /// What `categories.update` can take away from a category.
    pub enum CategoryClear {
        /// The folder: its files go where the settings or the download say.
        Folder => "folder",
        /// The rule for a name: a file is called what it would be called anyway.
        NameRule => "name_rule",
        /// The policy for a file that is there already.
        ConflictPolicy => "conflict_policy",
    }
}

/// The parameters of `categories.update`: what is to change of one category. A field that is
/// left out stays as it is; a list of endings or of kinds replaces the list as a whole.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export, optional_fields))]
#[serde(deny_unknown_fields)]
pub struct UpdateCategoryParams {
    pub id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extensions: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_prefixes: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_rule: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conflict_policy: Option<ConflictPolicy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort_order: Option<u32>,
    /// What the category is to have none of any more. Taking a value away is said here, by
    /// name: a field that is left out, or `null`, says nothing in any request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clear: Option<Vec<CategoryClear>>,
}

impl UpdateCategoryParams {
    /// A request that changes nothing of category `id`, to be filled in.
    pub const fn of(id: u64) -> Self {
        Self {
            id,
            name: None,
            folder: None,
            extensions: None,
            mime_prefixes: None,
            name_rule: None,
            conflict_policy: None,
            sort_order: None,
            clear: None,
        }
    }

    /// Checks the limits that the types cannot express.
    ///
    /// # Errors
    ///
    /// As for `categories.create`, and if something is both given a value and taken away.
    pub fn validate(&self) -> Result<(), ErrorBody> {
        limits::id(self.id)?;
        if let Some(name) = &self.name {
            limits::name("name", name)?;
        }
        limits::optional_text("folder", self.folder.as_deref(), limits::FOLDER_BYTES)?;
        if let Some(extensions) = &self.extensions {
            check_extensions(extensions)?;
        }
        if let Some(prefixes) = &self.mime_prefixes {
            check_mime_prefixes(prefixes)?;
        }
        if let Some(rule) = &self.name_rule {
            check_name_rule(rule)?;
        }
        let cleared = self.clear.as_deref().unwrap_or_default();
        if cleared.len() > CategoryClear::ALL.len() {
            return Err(ErrorBody::bad_request("clear names something more than once"));
        }
        for what in cleared {
            let given_a_value = match what {
                CategoryClear::Folder => self.folder.is_some(),
                CategoryClear::NameRule => self.name_rule.is_some(),
                CategoryClear::ConflictPolicy => self.conflict_policy.is_some(),
            };
            if given_a_value {
                return Err(ErrorBody::bad_request(format!(
                    "{what} cannot be given a value and be cleared in one request"
                )));
            }
        }
        Ok(())
    }

    /// Whether the request takes `what` away from the category.
    pub fn clears(&self, what: CategoryClear) -> bool {
        self.clear.as_ref().is_some_and(|cleared| cleared.contains(&what))
    }

    /// True when applying the request would change nothing.
    pub fn is_empty(&self) -> bool {
        self.name.is_none()
            && self.folder.is_none()
            && self.extensions.is_none()
            && self.mime_prefixes.is_none()
            && self.name_rule.is_none()
            && self.conflict_policy.is_none()
            && self.sort_order.is_none()
            && self.clear.as_ref().is_none_or(Vec::is_empty)
    }
}

/// The fields a rule for a name uses, in their order, or why the rule cannot be used: a field
/// that is none of [`NAME_RULE_FIELDS`], a brace that is not closed, or no text at all.
///
/// # Errors
///
/// With the reason, which repeats nothing of the rule but the field it does not know.
pub fn fields_of_a_name_rule(rule: &str) -> Result<Vec<&str>, ErrorBody> {
    if rule.is_empty() {
        return Err(ErrorBody::bad_request(
            "name_rule must not be empty; leave it out instead",
        ));
    }
    let mut fields = Vec::new();
    let mut rest = rule;
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            return Err(ErrorBody::bad_request("name_rule has a brace that is not closed"));
        };
        let field = &after[..close];
        if !NAME_RULE_FIELDS.contains(&field) {
            let known = NAME_RULE_FIELDS.join("}, {");
            return Err(ErrorBody::bad_request(format!(
                "name_rule names a field that is none of {{{known}}}"
            )));
        }
        fields.push(field);
        rest = &after[close + 1..];
    }
    if rest.contains('}') {
        return Err(ErrorBody::bad_request("name_rule has a brace that is not opened"));
    }
    Ok(fields)
}

fn check_name_rule(rule: &str) -> Result<(), ErrorBody> {
    limits::text("name_rule", rule, limits::NAME_RULE_BYTES)?;
    fields_of_a_name_rule(rule).map(|_| ())
}

fn check_extensions(extensions: &[String]) -> Result<(), ErrorBody> {
    if extensions.len() > limits::EXTENSIONS_MOST {
        return Err(ErrorBody::bad_request(format!(
            "extensions must name at most {}",
            limits::EXTENSIONS_MOST
        )));
    }
    for (index, extension) in extensions.iter().enumerate() {
        limits::text("extensions", extension, limits::EXTENSION_BYTES)?;
        let plain = extension.chars().all(|character| {
            !character.is_control() && !character.is_whitespace() && !matches!(character, '.' | '/' | '\\')
        }) && extension.to_lowercase() == *extension;
        if !plain {
            return Err(ErrorBody::bad_request(
                "extensions are in lowercase, without a dot, a space or a separator of paths",
            ));
        }
        if extensions[..index].contains(extension) {
            return Err(ErrorBody::bad_request(
                "extensions names an ending more than once",
            ));
        }
    }
    Ok(())
}

fn check_mime_prefixes(prefixes: &[String]) -> Result<(), ErrorBody> {
    if prefixes.len() > limits::MIME_PREFIXES_MOST {
        return Err(ErrorBody::bad_request(format!(
            "mime_prefixes must name at most {}",
            limits::MIME_PREFIXES_MOST
        )));
    }
    for (index, prefix) in prefixes.iter().enumerate() {
        limits::text("mime_prefixes", prefix, limits::MIME_PREFIX_BYTES)?;
        let plain = prefix.chars().all(|character| character.is_ascii_graphic())
            && prefix.to_ascii_lowercase() == *prefix;
        if !plain {
            return Err(ErrorBody::bad_request(
                "mime_prefixes are in lowercase, without a space",
            ));
        }
        if prefixes[..index].contains(prefix) {
            return Err(ErrorBody::bad_request(
                "mime_prefixes names a kind more than once",
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ErrorCode;

    fn refused(error: ErrorBody) -> String {
        assert_eq!(error.code, ErrorCode::BadRequest);
        error.message
    }

    fn plain() -> CreateCategoryParams {
        CreateCategoryParams {
            name: "Video".to_owned(),
            folder: None,
            extensions: Some(vec!["mp4".to_owned(), "mkv".to_owned()]),
            mime_prefixes: Some(vec!["video/".to_owned()]),
            name_rule: None,
            conflict_policy: None,
            sort_order: None,
        }
    }

    #[test]
    fn endings_and_kinds_are_held_to_their_form() {
        assert!(plain().validate().is_ok());
        for (extensions, why) in [
            (
                vec!["MP4".to_owned()],
                "extensions are in lowercase, without a dot, a space or a separator of paths",
            ),
            (
                vec![".mp4".to_owned()],
                "extensions are in lowercase, without a dot, a space or a separator of paths",
            ),
            (
                vec!["a/b".to_owned()],
                "extensions are in lowercase, without a dot, a space or a separator of paths",
            ),
            (
                vec!["mp4".to_owned(), "mp4".to_owned()],
                "extensions names an ending more than once",
            ),
            (
                vec![String::new()],
                "extensions must not be empty; leave it out instead",
            ),
        ] {
            let params = CreateCategoryParams {
                extensions: Some(extensions),
                ..plain()
            };
            assert_eq!(refused(params.validate().unwrap_err()), why);
        }
        let kinds = CreateCategoryParams {
            mime_prefixes: Some(vec!["Video/".to_owned()]),
            ..plain()
        };
        assert_eq!(
            refused(kinds.validate().unwrap_err()),
            "mime_prefixes are in lowercase, without a space"
        );
    }

    #[test]
    fn a_rule_for_a_name_uses_the_five_fields_and_no_other() {
        assert_eq!(
            fields_of_a_name_rule("{date} {stem}.{ext}").unwrap(),
            ["date", "stem", "ext"]
        );
        assert_eq!(fields_of_a_name_rule("plain").unwrap(), Vec::<&str>::new());
        assert_eq!(
            refused(fields_of_a_name_rule("{name}-{size}").unwrap_err()),
            "name_rule names a field that is none of {name}, {stem}, {ext}, {host}, {date}"
        );
        assert_eq!(
            refused(fields_of_a_name_rule("{name").unwrap_err()),
            "name_rule has a brace that is not closed"
        );
        assert_eq!(
            refused(fields_of_a_name_rule("name}").unwrap_err()),
            "name_rule has a brace that is not opened"
        );
        let with_a_rule = CreateCategoryParams {
            name_rule: Some("{host}-{name}".to_owned()),
            ..plain()
        };
        assert!(with_a_rule.validate().is_ok());
    }

    #[test]
    fn what_is_cleared_cannot_be_given_a_value_in_the_same_request() {
        let mut update = UpdateCategoryParams::of(2);
        assert!(update.is_empty());
        update.clear = Some(vec![CategoryClear::Folder, CategoryClear::NameRule]);
        assert!(update.validate().is_ok());
        assert!(update.clears(CategoryClear::NameRule));
        assert!(!update.clears(CategoryClear::ConflictPolicy));
        update.folder = Some("C:\\videos".to_owned());
        assert_eq!(
            refused(update.validate().unwrap_err()),
            "folder cannot be given a value and be cleared in one request"
        );
    }
}
