//! What is known about a fetched image before somebody accepts it.

use qf_crypto::{Purpose, SigningKey, digest};
use qf_types::{Digest, ErrorCode, Failure, OrFail};
use serde::{Deserialize, Serialize};
use std::path::Path;

use crate::acceptance::Acceptance;
use crate::hints::Hints;
use crate::places::Places;
use crate::trust::Approval;

/// Everything about one image, collected by a program without any rights.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Found {
    /// What would be signed.
    pub acceptance: Acceptance,
    /// Its list of packages.
    pub list: String,
    /// The program it wants to run.
    pub command: Vec<String>,
    /// How many of these words stay if somebody gives other arguments.
    #[serde(default)]
    pub entrypoint: usize,
    /// The user it wants to have.
    pub user: String,
    /// Folders in which it wants to store something.
    pub folders: Vec<String>,
    /// Where it can be reached, for example `8080/tcp`.
    pub ports: Vec<String>,
    /// What its files give away. Earlier versions did not look for that.
    #[serde(default)]
    pub hints: Option<Hints>,
    /// Bytes to fetch.
    pub size: u64,
}

impl Found {
    /// Signs the acceptance and stores it next to the image, which lies in this
    /// folder. The content of the image is compared with it at every start.
    ///
    /// # Errors
    ///
    /// Fails if something does not fit together or cannot be stored.
    pub fn sign(&self, images: &Path, key: &SigningKey) -> Result<Approval, Failure> {
        let image = self.image()?;
        let list = self.list.as_bytes();
        if digest(list).to_string() != self.acceptance.components {
            let text = "the list of packages does not belong to this image";
            return Err(Failure::new(ErrorCode::Denied, text));
        }
        store(images, &image, self.acceptance.clone(), list, key)
    }

    /// The image it is about.
    ///
    /// # Errors
    ///
    /// Fails if it contains a text that nobody should be shown.
    pub fn image(&self) -> Result<Digest, Failure> {
        self.acceptance.check()?;
        Digest::parse(&self.acceptance.image).or_fail(ErrorCode::Invalid, "image")
    }
}

/// Signs an acceptance and stores it with the component list next to the image.
pub(crate) fn store(
    images: &Path,
    image: &Digest,
    acceptance: Acceptance,
    list: &[u8],
    key: &SigningKey,
) -> Result<Approval, Failure> {
    let signer = key.public()?.fingerprint();
    let document = serde_json::to_vec_pretty(&acceptance);
    let document = document.or_fail(ErrorCode::Invalid, "acceptance")?;
    let signature = key.sign(Purpose::ImageApproval, &document)?;
    Places::new(images, image, &signer).store(list, &document, &signature)?;
    Ok(Approval::new(*image, signer, acceptance))
}
