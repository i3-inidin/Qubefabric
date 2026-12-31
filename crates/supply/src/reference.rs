//! The name under which an image can be fetched.

use qf_types::{Digest, ErrorCode, Failure};

/// Longest name that is accepted.
const LONGEST: usize = 300;
/// Who is meant if a name does not say it.
const USUAL: &str = "docker.io";

/// Name of an image at a registry, for example `docker.io/library/nginx:1.29`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reference {
    /// Name of the registry.
    pub registry: String,
    /// Name of the image there.
    pub name: String,
    /// Its version. If there is a digest as well, only that counts.
    pub tag: String,
    /// Exactly this content.
    pub digest: Option<Digest>,
}

impl Reference {
    /// Reads a name as people write it. What is missing is completed as other
    /// tools do.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be the name of an image.
    pub fn parse(text: &str) -> Result<Self, Failure> {
        let invalid = || {
            let text = "this is no name of an image. For example: docker.io/library/nginx:1.29";
            Failure::new(ErrorCode::Invalid, text)
        };
        let text = text.trim();
        let text = text.strip_prefix("docker://").unwrap_or(text);
        if text.is_empty() || text.len() > LONGEST {
            return Err(invalid());
        }
        let (rest, digest) = match text.split_once('@') {
            Some((rest, digest)) => (rest, Some(Digest::parse(digest).map_err(|_| invalid())?)),
            None => (text, None),
        };
        let (registry, rest) = match rest.split_once('/') {
            Some((first, rest)) if first.contains(['.', ':']) || first == "localhost" => {
                (first, rest)
            }
            _ => (USUAL, rest),
        };
        let (name, tag) = rest.split_once(':').unwrap_or((rest, "latest"));
        let name = if registry == USUAL && !name.contains('/') {
            format!("library/{name}")
        } else {
            name.to_owned()
        };
        let small = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
        let is_part = |part: &str| {
            let bytes = part.as_bytes();
            let inner = |byte: &u8| small(*byte) || matches!(byte, b'.' | b'_' | b'-');
            bytes.first().is_some_and(|byte| small(*byte)) && bytes.iter().all(inner)
        };
        let is_tag = !tag.is_empty()
            && tag.len() <= 128
            && !tag.starts_with(['.', '-'])
            && tag
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'));
        let (host, port) = registry.split_once(':').unwrap_or((registry, "443"));
        let is_host = is_part(host) && !host.contains('_') && !host.contains("..");
        if !is_host || port.parse::<u16>().is_err() || !name.split('/').all(is_part) || !is_tag {
            return Err(invalid());
        }
        Ok(Self {
            registry: registry.to_owned(),
            name,
            tag: tag.to_owned(),
            digest,
        })
    }
}

impl std::fmt::Display for Reference {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}", self.registry, self.name)?;
        match &self.digest {
            // Nobody has asked for the latest one.
            Some(digest) if self.tag == "latest" => write!(f, "@{digest}"),
            Some(digest) => write!(f, ":{}@{digest}", self.tag),
            None => write!(f, ":{}", self.tag),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_names_are_completed() {
        for (text, whole) in [
            ("nginx", "docker.io/library/nginx:latest"),
            ("postgres:18", "docker.io/library/postgres:18"),
            ("acme/app:1", "docker.io/acme/app:1"),
            ("docker://ghcr.io/acme/app", "ghcr.io/acme/app:latest"),
            ("example.org:5000/app:v1.2_3", "example.org:5000/app:v1.2_3"),
        ] {
            assert_eq!(Reference::parse(text).unwrap().to_string(), whole);
        }
        let digest = format!("sha256:{}", "a".repeat(64));
        let exact = Reference::parse(&format!("nginx@{digest}")).unwrap();
        assert_eq!(
            exact.to_string(),
            format!("docker.io/library/nginx@{digest}")
        );
        assert_eq!(exact.digest.unwrap().to_string(), digest);
        assert_eq!(Reference::parse(&exact.to_string()).unwrap(), exact);
    }

    #[test]
    fn nothing_else_gets_into_an_address() {
        for text in [
            "",
            "nginx:",
            "Nginx",
            "a b",
            "../nginx",
            "ghcr.io/../x",
            "ghcr.io//x",
            "ghcr.io/x?y",
            "user@example.org/x",
            "example.org:port/x",
            "nginx:1 2",
            "nginx@sha256:abc",
        ] {
            assert!(Reference::parse(text).is_err(), "{text:?}");
        }
    }
}
