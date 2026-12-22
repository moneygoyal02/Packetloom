//! The cipher that seals the secrets of the database: AES-256-GCM as `ring` provides it, the
//! library that does the cryptography of TLS in this program (docs/phase-5a-plan.md, section
//! 4.6; docs/security.md, section 8).
//!
//! - **The key** is 256 bits from the system's generator. Whoever keeps it (docs/roadmap.md,
//!   D50) hands it to the database; it is never in the database. The value that holds it does
//!   not print and is wiped when it is let go of.
//! - **Every sealing has a nonce of its own,** 96 bits from the system's generator.
//! - **The row a secret belongs to is authenticated with it:** the table and the key of the
//!   row, as `secrets.rs` names them. A sealed value that is moved to another row does not
//!   open.
//! - **What is sealed** is a byte that says which form this is, and the user and the password,
//!   each with its length in front of it (the first form, of Phase 5A); or, since Phase 8, the
//!   same and then the browser's session: whether a user agent is there and the user agent, how
//!   many cookies there are, and for each its two flags and its four texts, each text with its
//!   length in front of it (the second form). A secret without a session is written in the
//!   first form still, so that a row this build writes without one is a row of Phase 5A. It is
//!   held in memory that is wiped.
//!
//! A limit that is ring's: the key as the cipher has prepared it for use lies in ring's own
//! value for as long as the database has the key, and ring does not wipe it.

use ipc_protocol::CookieRecord;
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use ring::rand::{SecureRandom, SystemRandom};
use zeroize::{Zeroize, Zeroizing};

use crate::StorageError;
use crate::secrets::{Credentials, SECRET_FIELD_LIMIT, Seal, Sealed, Secret, Session};

/// The form of a user and a password alone, as Phase 5A wrote it.
const FORM_CREDENTIALS: u8 = 1;

/// The form of a user and a password with the browser's session (Phase 8).
const FORM_WITH_SESSION: u8 = 2;

/// The most bytes that are sealed: what a row of sealed bytes takes, less the tag of sixteen
/// bytes the cipher adds (docs/database.md, section 3.1).
const SEALED_PLAIN_LIMIT: usize = 64 * 1024 - 16;

/// The key the secrets are sealed under: 256 bits.
pub struct SecretKey {
    bytes: [u8; Self::LENGTH],
}

impl SecretKey {
    /// How many bytes a key has.
    pub const LENGTH: usize = 32;

    /// A new key, from the generator of the operating system.
    ///
    /// # Errors
    ///
    /// If the system gives no random numbers.
    pub fn generate() -> Result<Self, StorageError> {
        let mut bytes = [0_u8; Self::LENGTH];
        SystemRandom::new()
            .fill(&mut bytes)
            .map_err(|_| StorageError::Sealing("the system gave no random numbers for a key"))?;
        Ok(Self { bytes })
    }

    /// The key that was kept as these bytes.
    ///
    /// # Errors
    ///
    /// If they are not as many as a key has.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, StorageError> {
        let bytes = <[u8; Self::LENGTH]>::try_from(bytes)
            .map_err(|_| StorageError::Sealing("a key of the secrets has 32 bytes"))?;
        Ok(Self { bytes })
    }

    /// The bytes of the key, for whoever keeps it to seal them for the user of this machine.
    /// They are written nowhere as they are.
    pub const fn expose(&self) -> &[u8; Self::LENGTH] {
        &self.bytes
    }
}

impl Drop for SecretKey {
    fn drop(&mut self) {
        self.bytes.zeroize();
    }
}

impl std::fmt::Debug for SecretKey {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("SecretKey(..)")
    }
}

/// The cipher under one key.
pub(crate) struct Sealer {
    key: LessSafeKey,
    random: SystemRandom,
}

impl Sealer {
    pub(crate) fn new(key: &SecretKey) -> Result<Self, StorageError> {
        let unbound = UnboundKey::new(&AES_256_GCM, key.expose())
            .map_err(|_| StorageError::Sealing("the cipher did not take the key"))?;
        Ok(Self {
            key: LessSafeKey::new(unbound),
            random: SystemRandom::new(),
        })
    }

    /// Seals `secret` for the row that `bound_to` names, with this nonce. A nonce is used once
    /// under a key: [`Seal::seal`] takes a fresh one from the system each time.
    fn seal_with(
        &self,
        bound_to: &[u8],
        secret: &Secret,
        nonce: [u8; NONCE_LEN],
    ) -> Result<Sealed, StorageError> {
        let mut data = plain_of(secret)?;
        let tag = self
            .key
            .seal_in_place_separate_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(bound_to),
                &mut data,
            )
            .map_err(|_| StorageError::Sealing("the cipher could not seal"))?;
        // Sealed in place: what `data` holds now is no secret.
        let mut ciphertext = Vec::with_capacity(data.len() + tag.as_ref().len());
        ciphertext.extend_from_slice(&data);
        ciphertext.extend_from_slice(tag.as_ref());
        Ok(Sealed {
            nonce: nonce.to_vec(),
            ciphertext,
        })
    }
}

impl Seal for Sealer {
    fn seal(&self, bound_to: &[u8], secret: &Secret) -> Result<Sealed, StorageError> {
        let mut nonce = [0_u8; NONCE_LEN];
        self.random
            .fill(&mut nonce)
            .map_err(|_| StorageError::Sealing("the system gave no random numbers for a nonce"))?;
        self.seal_with(bound_to, secret, nonce)
    }

    fn open(&self, bound_to: &[u8], sealed: &Sealed) -> Option<Secret> {
        let nonce = <[u8; NONCE_LEN]>::try_from(sealed.nonce.as_slice()).ok()?;
        // Opened in place, in memory that is wiped.
        let mut data = Zeroizing::new(sealed.ciphertext.clone());
        let plain = self
            .key
            .open_in_place(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(bound_to),
                &mut data,
            )
            .ok()?;
        secret_of(plain)
    }
}

/// Writes one text field: its length before it as two bytes, the higher first.
fn push_field(plain: &mut Vec<u8>, column: &'static str, field: &[u8]) -> Result<(), StorageError> {
    let length = u16::try_from(field.len())
        .ok()
        .filter(|length| usize::from(*length) <= SECRET_FIELD_LIMIT)
        .ok_or(StorageError::TooLong {
            column,
            limit: SECRET_FIELD_LIMIT,
            length: field.len(),
        })?;
    plain.extend_from_slice(&length.to_be_bytes());
    plain.extend_from_slice(field);
    Ok(())
}

/// What is sealed: the form, the user and the password, each with its length before it as two
/// bytes, the higher first; and in the second form the session after them. The whole is held
/// to what a row takes.
fn plain_of(secret: &Secret) -> Result<Zeroizing<Vec<u8>>, StorageError> {
    let mut plain = Zeroizing::new(Vec::with_capacity(64));
    let session = secret.session.as_ref();
    plain.push(if session.is_some() {
        FORM_WITH_SESSION
    } else {
        FORM_CREDENTIALS
    });
    push_field(&mut plain, "user", secret.credentials.user.as_bytes())?;
    push_field(&mut plain, "password", secret.credentials.password.as_bytes())?;
    if let Some(session) = session {
        match &session.user_agent {
            Some(agent) => {
                plain.push(1);
                push_field(&mut plain, "user_agent", agent.as_bytes())?;
            }
            None => plain.push(0),
        }
        let count = u16::try_from(session.cookies.len()).map_err(|_| StorageError::OutOfRange {
            column: "cookies",
            value: session.cookies.len() as u64,
        })?;
        plain.extend_from_slice(&count.to_be_bytes());
        for record in &session.cookies {
            plain.push(u8::from(record.host_only) | (u8::from(record.secure) << 1));
            push_field(&mut plain, "cookie_name", record.name.as_bytes())?;
            push_field(&mut plain, "cookie_value", record.value.as_bytes())?;
            push_field(&mut plain, "cookie_domain", record.domain.as_bytes())?;
            push_field(&mut plain, "cookie_path", record.path.as_bytes())?;
        }
    }
    if plain.len() > SEALED_PLAIN_LIMIT {
        return Err(StorageError::TooLong {
            column: "ciphertext",
            limit: SEALED_PLAIN_LIMIT,
            length: plain.len(),
        });
    }
    Ok(plain)
}

/// Reads the fields of what was sealed, one at a time, and says where the end is.
struct Fields<'a> {
    rest: &'a [u8],
}

impl Fields<'_> {
    fn byte(&mut self) -> Option<u8> {
        let (first, after) = self.rest.split_first()?;
        self.rest = after;
        Some(*first)
    }

    fn count(&mut self) -> Option<usize> {
        let (length, after) = self.rest.split_first_chunk::<2>()?;
        self.rest = after;
        Some(usize::from(u16::from_be_bytes(*length)))
    }

    fn text(&mut self) -> Option<String> {
        let length = self.count()?;
        if length > SECRET_FIELD_LIMIT || length > self.rest.len() {
            return None;
        }
        let (field, after) = self.rest.split_at(length);
        self.rest = after;
        std::str::from_utf8(field).ok().map(str::to_owned)
    }
}

/// What was sealed, read back. `None` if it is not of a form this build writes: another form,
/// a length that reaches beyond the end, bytes left over, or a field that is no text.
fn secret_of(plain: &[u8]) -> Option<Secret> {
    let mut fields = Fields { rest: plain };
    let form = fields.byte()?;
    if form != FORM_CREDENTIALS && form != FORM_WITH_SESSION {
        return None;
    }
    // The first field is in a value that wipes it from the moment it is read: if the rest
    // turns out to be no secret of this form, nothing of it is left behind.
    let mut secret = Secret {
        credentials: Credentials {
            user: fields.text()?,
            password: String::new(),
        },
        session: None,
    };
    secret.credentials.password = fields.text()?;
    if form == FORM_WITH_SESSION {
        let mut session = Session {
            user_agent: None,
            cookies: Vec::new(),
        };
        match fields.byte()? {
            0 => {}
            1 => session.user_agent = Some(fields.text()?),
            _ => return None,
        }
        let count = fields.count()?;
        if count > ipc_protocol::limits::COOKIES_MOST {
            return None;
        }
        for _ in 0..count {
            let flags = fields.byte()?;
            if flags > 0b11 {
                return None;
            }
            let mut record = CookieRecord {
                name: String::new(),
                value: String::new(),
                domain: String::new(),
                host_only: flags & 1 == 1,
                path: String::new(),
                secure: flags & 2 == 2,
            };
            record.name = fields.text()?;
            record.value = fields.text()?;
            record.domain = fields.text()?;
            record.path = fields.text()?;
            session.cookies.push(record);
        }
        secret.session = Some(session);
    }
    fields.rest.is_empty().then_some(secret)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::secrets::{EngineSecret, Place};

    fn key(first: u8) -> SecretKey {
        let mut bytes = [0_u8; SecretKey::LENGTH];
        for (place, byte) in bytes.iter_mut().enumerate() {
            *byte = first.wrapping_add(place as u8);
        }
        SecretKey::from_bytes(&bytes).unwrap()
    }

    fn carol() -> Secret {
        Secret::of_credentials(Credentials::new("carol", "pa55word-7f3a"))
    }

    fn a_session() -> Session {
        Session {
            user_agent: Some("Mozilla/5.0 Edge/159".to_owned()),
            cookies: vec![
                CookieRecord {
                    name: "sid".to_owned(),
                    value: "s3cr3t".to_owned(),
                    domain: "files.example.org".to_owned(),
                    host_only: true,
                    path: "/".to_owned(),
                    secure: true,
                },
                CookieRecord {
                    name: "theme".to_owned(),
                    value: "".to_owned(),
                    domain: "example.org".to_owned(),
                    host_only: false,
                    path: "/files".to_owned(),
                    secure: false,
                },
            ],
        }
    }

    #[test]
    fn a_key_has_32_bytes_and_does_not_print() {
        let made = SecretKey::generate().unwrap();
        assert_eq!(format!("{made:?}"), "SecretKey(..)");
        // Two keys from the system are two keys.
        assert_ne!(made.expose(), SecretKey::generate().unwrap().expose());
        let kept = SecretKey::from_bytes(made.expose()).unwrap();
        assert_eq!(kept.expose(), made.expose());
        for length in [0, 16, 31, 33, 64] {
            assert!(SecretKey::from_bytes(&vec![7; length]).is_err(), "{length} bytes");
        }
    }

    #[test]
    fn what_is_sealed_opens_under_its_key_for_its_row_and_nowhere_else() {
        let sealer = Sealer::new(&key(1)).unwrap();
        let place = &Place::Download(17).bound_to();
        let sealed = sealer.seal(place, &carol()).unwrap();
        assert_eq!(sealed.nonce.len(), 12);
        // The form, two lengths, the two fields, and the tag of sixteen bytes.
        assert_eq!(sealed.ciphertext.len(), 1 + 2 + 5 + 2 + 13 + 16);
        for secret in [&b"carol"[..], b"pa55word-7f3a"] {
            assert!(
                !sealed
                    .ciphertext
                    .windows(secret.len())
                    .any(|window| window == secret)
            );
        }
        assert_eq!(sealer.open(place, &sealed), Some(carol()));

        // Another key; another download; the other table.
        assert_eq!(Sealer::new(&key(2)).unwrap().open(place, &sealed), None);
        assert_eq!(sealer.open(&Place::Download(18).bound_to(), &sealed), None);
        assert_eq!(
            sealer.open(&Place::Engine(EngineSecret::Proxy).bound_to(), &sealed),
            None
        );
        // No row at all, and a row that only begins as this one does.
        assert_eq!(sealer.open(b"", &sealed), None);
        assert_eq!(sealer.open(&Place::Download(170).bound_to(), &sealed), None);

        // One bit of the sealed bytes, of the tag, or of the nonce.
        for at in [0, sealed.ciphertext.len() / 2, sealed.ciphertext.len() - 1] {
            let mut changed = sealed.clone();
            changed.ciphertext[at] ^= 0x01;
            assert_eq!(sealer.open(place, &changed), None, "byte {at}");
        }
        let mut changed = sealed.clone();
        changed.nonce[0] ^= 0x80;
        assert_eq!(sealer.open(place, &changed), None);
        // A nonce of another length, and sealed bytes that are cut short or longer.
        for nonce in [Vec::new(), vec![0; 11], vec![0; 13], vec![0; 32]] {
            let odd = Sealed {
                nonce,
                ciphertext: sealed.ciphertext.clone(),
            };
            assert_eq!(sealer.open(place, &odd), None);
        }
        for length in [0, 15, 16, sealed.ciphertext.len() - 1] {
            let cut = Sealed {
                nonce: sealed.nonce.clone(),
                ciphertext: sealed.ciphertext[..length].to_vec(),
            };
            assert_eq!(sealer.open(place, &cut), None, "{length} bytes");
        }
        let mut longer = sealed.clone();
        longer.ciphertext.push(0);
        assert_eq!(sealer.open(place, &longer), None);
    }

    #[test]
    fn every_sealing_has_a_nonce_of_its_own() {
        let sealer = Sealer::new(&key(1)).unwrap();
        let mut nonces = std::collections::BTreeSet::new();
        let mut sealings = std::collections::BTreeSet::new();
        for _ in 0..64 {
            let sealed = sealer.seal(&Place::Download(1).bound_to(), &carol()).unwrap();
            nonces.insert(sealed.nonce);
            sealings.insert(sealed.ciphertext);
        }
        // The same secret for the same row, sixty-four times: no nonce twice, and so no two
        // sealings alike.
        assert_eq!((nonces.len(), sealings.len()), (64, 64));
    }

    /// The form of a sealed secret, held to what the documents say of it by sealing the same
    /// bytes with the library directly: AES-256-GCM under the key, the nonce as given, the
    /// table and the row as what is authenticated beside it, and the tag behind the sealed
    /// bytes (docs/database.md, section 3.4).
    #[test]
    fn a_sealed_secret_is_what_the_documents_say_it_is() {
        let key = key(0x40);
        let nonce = [9_u8; NONCE_LEN];
        let sealed = Sealer::new(&key)
            .unwrap()
            .seal_with(
                &Place::Download(17).bound_to(),
                &Secret::of_credentials(Credentials::new("me", "secret")),
                nonce,
            )
            .unwrap();

        let mut expected = b"\x01\x00\x02me\x00\x06secret".to_vec();
        let by_hand = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, key.expose()).unwrap());
        by_hand
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(&b"download_secrets\x0017"[..]),
                &mut expected,
            )
            .unwrap();
        assert_eq!(sealed.nonce, nonce);
        assert_eq!(sealed.ciphertext, expected);

        // And the secret of the engine, under its name.
        let sealed = Sealer::new(&key)
            .unwrap()
            .seal_with(
                &Place::Engine(EngineSecret::Proxy).bound_to(),
                &Secret::of_credentials(Credentials::new("", "only a password")),
                nonce,
            )
            .unwrap();
        let mut expected = b"\x01\x00\x00\x00\x0fonly a password".to_vec();
        by_hand
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(&b"engine_secrets\x00proxy"[..]),
                &mut expected,
            )
            .unwrap();
        assert_eq!(sealed.ciphertext, expected);

        // The second form (Phase 8): the two fields, then whether a user agent is there and
        // the user agent, the count of the cookies, and each cookie as its flags and its four
        // texts (docs/database.md, section 3.4).
        let sealed = Sealer::new(&key)
            .unwrap()
            .seal_with(
                &Place::Download(17).bound_to(),
                &Secret {
                    credentials: Credentials::new("", ""),
                    session: Some(Session {
                        user_agent: Some("UA".to_owned()),
                        cookies: vec![CookieRecord {
                            name: "a".to_owned(),
                            value: "b".to_owned(),
                            domain: "x.test".to_owned(),
                            host_only: true,
                            path: "/".to_owned(),
                            secure: true,
                        }],
                    }),
                },
                nonce,
            )
            .unwrap();
        let mut expected =
            b"\x02\x00\x00\x00\x00\x01\x00\x02UA\x00\x01\x03\x00\x01a\x00\x01b\x00\x06x.test\x00\x01/"
                .to_vec();
        by_hand
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(&b"download_secrets\x0017"[..]),
                &mut expected,
            )
            .unwrap();
        assert_eq!(sealed.ciphertext, expected);
    }

    #[test]
    fn a_session_is_sealed_in_the_second_form_and_opens_as_it_was() {
        let sealer = Sealer::new(&key(3)).unwrap();
        let place = &Place::Download(17).bound_to();
        let with_a_session = Secret {
            credentials: Credentials::new("carol", "pa55word-7f3a"),
            session: Some(a_session()),
        };
        let sealed = sealer.seal(place, &with_a_session).unwrap();
        for secret in [
            &b"carol"[..],
            b"pa55word-7f3a",
            b"s3cr3t",
            b"Edge/159",
            b"files.example.org",
        ] {
            assert!(
                !sealed
                    .ciphertext
                    .windows(secret.len())
                    .any(|window| window == secret)
            );
        }
        assert_eq!(sealer.open(place, &sealed), Some(with_a_session));

        // A session alone, with no user agent and no cookies, is a session still.
        let bare = Secret::of_session(Session {
            user_agent: None,
            cookies: vec![],
        });
        let sealed = sealer.seal(place, &bare).unwrap();
        assert_eq!(sealed.ciphertext.len(), 1 + 2 + 2 + 1 + 2 + 16);
        assert_eq!(sealer.open(place, &sealed), Some(bare));

        // What is sealed without a session is a row of the first form: what Phase 5A wrote.
        let sealed = sealer.seal(place, &carol()).unwrap();
        assert_eq!(sealed.ciphertext.len(), 1 + 2 + 5 + 2 + 13 + 16);
    }

    #[test]
    fn a_field_that_is_too_long_is_refused_and_one_at_the_limit_is_taken() {
        let sealer = Sealer::new(&key(1)).unwrap();
        let place = &Place::Download(1).bound_to();
        let at_the_limit = Secret::of_credentials(Credentials::new(
            "u".repeat(SECRET_FIELD_LIMIT),
            "p".repeat(SECRET_FIELD_LIMIT),
        ));
        let sealed = sealer.seal(place, &at_the_limit).unwrap();
        // Within what a row takes (docs/database.md, section 3.1).
        assert!(sealed.ciphertext.len() <= 64 * 1024);
        assert_eq!(sealer.open(place, &sealed), Some(at_the_limit));

        for (credentials, column) in [
            (Credentials::new("u".repeat(SECRET_FIELD_LIMIT + 1), ""), "user"),
            (
                Credentials::new("", "p".repeat(SECRET_FIELD_LIMIT + 1)),
                "password",
            ),
            (Credentials::new("", "p".repeat(70_000)), "password"),
        ] {
            match sealer.seal(place, &Secret::of_credentials(credentials)) {
                Err(StorageError::TooLong {
                    column: named, limit, ..
                }) => assert_eq!((named, limit), (column, SECRET_FIELD_LIMIT)),
                other => panic!("{other:?}"),
            }
        }

        // A session that would not fit a row with the user and the password beside it is
        // refused whole, and named as the sealed bytes: the two hundred cookies the protocol
        // allows, each with a domain and a path as long as it allows, are more than a row
        // takes (docs/phase-8-plan.md, section 4.2; D145).
        let heavy = Session {
            user_agent: None,
            cookies: (0..200)
                .map(|index| CookieRecord {
                    name: format!("c{index}"),
                    value: "v".to_owned(),
                    domain: "d".repeat(253),
                    host_only: true,
                    path: format!("/{}", "p".repeat(1023)),
                    secure: false,
                })
                .collect(),
        };
        match sealer.seal(place, &Secret::of_session(heavy)) {
            Err(StorageError::TooLong { column, limit, .. }) => {
                assert_eq!((column, limit), ("ciphertext", SEALED_PLAIN_LIMIT));
            }
            other => panic!("{other:?}"),
        }
        // Two hundred cookies of an ordinary size fit easily.
        let ordinary = Session {
            user_agent: Some("Mozilla/5.0 (Windows NT 10.0; Win64; x64) Edge/159".to_owned()),
            cookies: (0..200)
                .map(|index| CookieRecord {
                    name: format!("cookie_{index}"),
                    value: "v".repeat(60),
                    domain: "files.example.org".to_owned(),
                    host_only: false,
                    path: "/".to_owned(),
                    secure: true,
                })
                .collect(),
        };
        let sealed = sealer.seal(place, &Secret::of_session(ordinary.clone())).unwrap();
        assert!(sealed.ciphertext.len() < 32 * 1024, "{}", sealed.ciphertext.len());
        assert_eq!(sealer.open(place, &sealed), Some(Secret::of_session(ordinary)));
    }

    #[test]
    fn what_was_sealed_in_another_form_does_not_open_as_something_else() {
        // What each of these opens to under the cipher is not what this build writes.
        for plain in [
            &b""[..],
            b"\x03\x00\x02me\x00\x06secret",
            b"\x01\x00\x02me\x00\x06secre",
            b"\x01\x00\x02me\x00\x06secret!",
            b"\x01\x00\x02me",
            b"\x01\x00",
            b"\x01\x00\x02\xff\xfe\x00\x00",
            b"\x01\xff\xff",
            // The second form cut short, with a flag that is none, and with a cookie too many.
            b"\x02\x00\x02me\x00\x06secret",
            b"\x02\x00\x02me\x00\x06secret\x02",
            b"\x02\x00\x02me\x00\x06secret\x00\x00\x01",
            b"\x02\x00\x02me\x00\x06secret\x00\x00\x01\x04\x00\x01a\x00\x01b\x00\x01c\x00\x01/",
            b"\x02\x00\x02me\x00\x06secret\x00\x00\x01\x01\x00\x01a\x00\x01b\x00\x01c\x00\x01/!",
            b"\x02\x00\x00\x00\x00\x00\xff\xff",
        ] {
            assert_eq!(secret_of(plain), None, "{plain:?}");
        }
        assert_eq!(
            secret_of(b"\x01\x00\x02me\x00\x06secret"),
            Some(Secret::of_credentials(Credentials::new("me", "secret")))
        );
        assert_eq!(
            secret_of(b"\x01\x00\x00\x00\x00"),
            Some(Secret::of_credentials(Credentials::new("", "")))
        );
        assert_eq!(
            secret_of(b"\x02\x00\x02me\x00\x06secret\x00\x00\x01\x01\x00\x01a\x00\x01b\x00\x01c\x00\x01/"),
            Some(Secret {
                credentials: Credentials::new("me", "secret"),
                session: Some(Session {
                    user_agent: None,
                    cookies: vec![CookieRecord {
                        name: "a".to_owned(),
                        value: "b".to_owned(),
                        domain: "c".to_owned(),
                        host_only: true,
                        path: "/".to_owned(),
                        secure: false,
                    }],
                }),
            })
        );
    }

    proptest! {
        /// Any user and any password, of any characters, open as what was sealed.
        #[test]
        fn any_user_and_password_open_as_they_were_sealed(
            user in ".{0,40}",
            password in ".{0,80}",
            id in any::<i64>(),
            first in any::<u8>(),
        ) {
            let sealer = Sealer::new(&key(first)).unwrap();
            let secret = Secret::of_credentials(Credentials::new(user, password));
            let place = Place::Download(id).bound_to();
            let sealed = sealer.seal(&place, &secret).unwrap();
            prop_assert_eq!(sealer.open(&place, &sealed), Some(secret));
        }

        /// Any session, of any texts and any flags, opens as what was sealed.
        #[test]
        fn any_session_opens_as_it_was_sealed(
            user in ".{0,20}",
            agent in proptest::option::of(".{0,60}"),
            cookies in proptest::collection::vec((".{0,16}", ".{0,32}", ".{0,24}", any::<bool>(), ".{0,24}", any::<bool>()), 0..12),
            first in any::<u8>(),
        ) {
            let sealer = Sealer::new(&key(first)).unwrap();
            let secret = Secret {
                credentials: Credentials::new(user, ""),
                session: Some(Session {
                    user_agent: agent,
                    cookies: cookies
                        .into_iter()
                        .map(|(name, value, domain, host_only, path, secure)| CookieRecord {
                            name,
                            value,
                            domain,
                            host_only,
                            path,
                            secure,
                        })
                        .collect(),
                }),
            };
            let place = Place::Download(3).bound_to();
            let sealed = sealer.seal(&place, &secret).unwrap();
            prop_assert_eq!(sealer.open(&place, &sealed), Some(secret));
        }
    }
}
