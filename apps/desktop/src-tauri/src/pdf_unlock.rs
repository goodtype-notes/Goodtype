//! Password-protected PDFs. A notebook only ever stores an unlocked copy, because page rendering,
//! search and export all have to read the reference later without asking again. The password is
//! used once and never stored.

use std::sync::Mutex;

pub const PASSWORD_REQUIRED: &str = "pdf.passwordRequired";
pub const WRONG_PASSWORD: &str = "pdf.wrongPassword";
pub const UNLOCK_FAILED: &str = "pdf.unlockFailed";

/// The one picked PDF that waits for its password. Nothing reaches the notebook until it opens.
#[derive(Default)]
pub struct LockedPick(pub Mutex<Option<Pick>>);

pub struct Pick {
    pub root: String,
    pub filename: String,
    pub bytes: Vec<u8>,
}

/// True only when the PDF cannot be read without a password. A PDF that merely restricts printing
/// or copying opens with an empty password and is imported as it is.
pub fn needs_password(bytes: &[u8]) -> bool {
    // Spares every ordinary PDF a second parse: encryption is declared by name in the trailer.
    bytes.windows(8).any(|window| window == b"/Encrypt")
        && lopdf::Document::load_mem(bytes)
            .is_ok_and(|document| document.is_encrypted() && !document.was_encrypted())
}

/// The same document, decrypted.
pub fn unlock(bytes: &[u8], password: &str) -> Result<Vec<u8>, &'static str> {
    let options = lopdf::LoadOptions::with_password(password);
    let mut document =
        lopdf::Document::load_mem_with_options(bytes, options).map_err(|error| match error {
            lopdf::Error::InvalidPassword => WRONG_PASSWORD,
            _ => UNLOCK_FAILED,
        })?;
    // A document whose pages did not survive decryption must not replace the original.
    if document.get_pages().is_empty() {
        return Err(UNLOCK_FAILED);
    }
    document.trailer.remove(b"Encrypt");
    document.encryption_state = None;
    let mut unlocked = Vec::new();
    document.save_to(&mut unlocked).map_err(|_| UNLOCK_FAILED)?;
    Ok(unlocked)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use lopdf::{Document, EncryptionState, EncryptionVersion, Object, Permissions, Stream};
    use lopdf::{StringFormat, dictionary};

    fn plain() -> Document {
        let mut document = Document::with_version("1.7");
        let pages = document.new_object_id();
        let content = document.add_object(Stream::new(dictionary! {}, b"0 0 10 10 re f".to_vec()));
        let page = document.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages, "Contents" => content,
            "MediaBox" => vec![0.into(), 0.into(), 100.into(), 100.into()],
        });
        document.objects.insert(
            pages,
            dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 }.into(),
        );
        let catalog = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        document.trailer.set("Root", catalog);
        let id = Object::String(vec![7; 16], StringFormat::Literal);
        document.trailer.set("ID", vec![id.clone(), id]);
        document
    }

    pub(crate) fn locked(user_password: &str) -> Vec<u8> {
        let mut document = plain();
        let state = EncryptionState::try_from(EncryptionVersion::V2 {
            document: &document,
            owner_password: "owner",
            user_password,
            key_length: 128,
            permissions: Permissions::all(),
        })
        .unwrap();
        document.encrypt(&state).unwrap();
        let mut bytes = Vec::new();
        document.save_to(&mut bytes).unwrap();
        bytes
    }

    #[test]
    fn only_a_user_password_locks_a_pdf() {
        let mut bytes = Vec::new();
        plain().save_to(&mut bytes).unwrap();
        assert!(!needs_password(&bytes));
        assert!(!needs_password(&locked("")));
        assert!(needs_password(&locked("secret")));
        assert!(!needs_password(b"%PDF-1.7 /Encrypt but not a document"));
    }

    #[test]
    fn unlocking_keeps_the_pages_and_drops_the_encryption() {
        let bytes = locked("secret");
        assert_eq!(unlock(&bytes, "guess"), Err(WRONG_PASSWORD));
        let unlocked = unlock(&bytes, "secret").unwrap();
        assert!(!needs_password(&unlocked));
        let document = Document::load_mem(&unlocked).unwrap();
        assert!(!document.is_encrypted() && !document.was_encrypted());
        let page = *document.get_pages().get(&1).unwrap();
        assert_eq!(
            document.get_page_content(page).trim_ascii(),
            b"0 0 10 10 re f"
        );
    }
}
