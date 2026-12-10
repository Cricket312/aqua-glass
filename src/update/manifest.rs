//! The signed update manifest (`latest.json`) attached to every GitHub Release,
//! its Ed25519 signatures, and version comparison.
//!
//! Trust model: the app only installs an installer whose SHA-256, size, name and
//! version are listed in a manifest signed by one of [`super::keys::TRUSTED_KEYS`].
//! The installer additionally carries its own detached signature (also listed in the
//! manifest and attached to the release as `<installer>.sig`), so the artifact can be
//! verified on its own. Signing contexts are domain-separated so a signature over one
//! kind of message can never be replayed as the other.

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use sha2::Digest;

pub const MANIFEST_NAME: &str = "latest.json";
pub const SIGNATURE_SUFFIX: &str = ".sig";
pub const APP_ID: &str = "aqua-glass";
pub const SCHEMA: u32 = 1;
/// Prefix of every signed manifest message.
pub const MANIFEST_CONTEXT: &[u8] = b"aqua-glass update manifest v1\n";
/// Prefix of every signed installer message.
pub const INSTALLER_CONTEXT: &[u8] = b"aqua-glass installer v1\n";
/// Upper bounds: anything larger is rejected before parsing/downloading.
pub const MAX_MANIFEST_BYTES: usize = 256 * 1024;
pub const MAX_INSTALLER_BYTES: u64 = 300 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Manifest {
    pub schema: u32,
    pub app: String,
    /// Semantic version without a leading `v` (e.g. `1.2.0`).
    pub version: String,
    /// The release tag (`v` + version).
    pub tag: String,
    /// RFC 3339 time the release was built.
    pub published_at: String,
    /// Release notes (Markdown, from CHANGELOG.md).
    pub notes: String,
    pub installer: Artifact,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Artifact {
    /// `AquaGlass-Setup-<version>-x64.exe`
    pub name: String,
    pub url: String,
    pub size: u64,
    /// Lower-case hex SHA-256 of the file.
    pub sha256: String,
    /// Detached signature of the installer (same content as `<name>.sig`).
    pub signature: Signature,
}

/// A detached Ed25519 signature: which key (see [`key_id`]) and the signature bytes.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Signature {
    pub key: String,
    pub sig: String,
}

#[derive(Debug, PartialEq)]
pub enum Invalid {
    TooLarge,
    BadSignatureFile,
    UnknownKey(String),
    BadSignature,
    Malformed(String),
    WrongApp,
    UnsupportedSchema(u32),
    BadVersion(String),
    Prerelease(String),
    TagMismatch,
    BadInstaller(String),
    InsecureUrl(String),
}

impl std::fmt::Display for Invalid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Invalid::TooLarge => write!(f, "update information is too large"),
            Invalid::BadSignatureFile => write!(f, "the signature file is malformed"),
            Invalid::UnknownKey(k) => write!(f, "signed with an unknown key ({k})"),
            Invalid::BadSignature => write!(f, "the signature does not match (corrupted or tampered with)"),
            Invalid::Malformed(e) => write!(f, "update information is malformed ({e})"),
            Invalid::WrongApp => write!(f, "update information is for a different application"),
            Invalid::UnsupportedSchema(s) => write!(f, "update information uses an unsupported format ({s})"),
            Invalid::BadVersion(v) => write!(f, "invalid version \"{v}\""),
            Invalid::Prerelease(v) => write!(f, "{v} is a pre-release"),
            Invalid::TagMismatch => write!(f, "release tag and version disagree"),
            Invalid::BadInstaller(e) => write!(f, "installer entry is invalid ({e})"),
            Invalid::InsecureUrl(u) => write!(f, "refusing a non-HTTPS download ({u})"),
        }
    }
}

/// Short, stable identifier of a public key: the first 8 bytes of its SHA-256, hex.
pub fn key_id(public_key: &[u8]) -> String {
    hex(&sha2::Sha256::digest(public_key)[..8])
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn b64() -> base64::engine::GeneralPurpose {
    base64::engine::general_purpose::STANDARD
}

/// Decode `(label, base64 public key)` pairs; invalid entries are skipped.
pub fn decode_keys(keys: &[(&str, &str)]) -> Vec<Vec<u8>> {
    keys.iter().filter_map(|(_, k)| b64().decode(k).ok()).filter(|k| k.len() == 32).collect()
}

fn verify_with(keys: &[Vec<u8>], message: &[u8], sig: &Signature) -> Result<(), Invalid> {
    let key = keys.iter().find(|k| key_id(k) == sig.key).ok_or_else(|| Invalid::UnknownKey(sig.key.clone()))?;
    let raw = b64().decode(sig.sig.trim()).map_err(|_| Invalid::BadSignatureFile)?;
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, key).verify(message, &raw).map_err(|_| Invalid::BadSignature)
}

/// The exact bytes a manifest signature covers.
pub fn manifest_message(manifest_bytes: &[u8]) -> Vec<u8> {
    [MANIFEST_CONTEXT, manifest_bytes].concat()
}

/// The exact bytes an installer signature covers: name, size and SHA-256.
pub fn installer_message(name: &str, size: u64, sha256_hex: &str) -> Vec<u8> {
    let mut m = INSTALLER_CONTEXT.to_vec();
    m.extend_from_slice(format!("{name}\n{size}\n{sha256_hex}\n").as_bytes());
    m
}

pub fn parse_signature(text: &str) -> Result<Signature, Invalid> {
    serde_json::from_str(text.trim()).map_err(|_| Invalid::BadSignatureFile)
}

/// Verify the signature over the raw manifest bytes, then parse and validate it.
pub fn verify_manifest(keys: &[Vec<u8>], manifest_bytes: &[u8], signature_text: &str) -> Result<Manifest, Invalid> {
    if manifest_bytes.len() > MAX_MANIFEST_BYTES {
        return Err(Invalid::TooLarge);
    }
    let sig = parse_signature(signature_text)?;
    verify_with(keys, &manifest_message(manifest_bytes), &sig)?;
    let m: Manifest = serde_json::from_slice(manifest_bytes).map_err(|e| Invalid::Malformed(e.to_string()))?;
    validate(&m)?;
    // the installer's own signature must be valid too
    verify_with(keys, &installer_message(&m.installer.name, m.installer.size, &m.installer.sha256), &m.installer.signature)?;
    Ok(m)
}

/// Check a downloaded installer's size and hash against the (already verified) manifest.
pub fn verify_installer_digest(m: &Manifest, size: u64, sha256_hex: &str) -> bool {
    size == m.installer.size && sha256_hex.eq_ignore_ascii_case(&m.installer.sha256)
}

pub fn installer_name(version: &str) -> String {
    format!("AquaGlass-Setup-{version}-x64.exe")
}

/// Stable release versions only: `MAJOR.MINOR.PATCH`, no pre-release part.
pub fn parse_stable(v: &str) -> Result<semver::Version, Invalid> {
    let p = semver::Version::parse(v.trim()).map_err(|_| Invalid::BadVersion(v.into()))?;
    if !p.pre.is_empty() {
        return Err(Invalid::Prerelease(v.into()));
    }
    Ok(p)
}

/// `https://…`, or plain `http://` to a loopback address (local test servers only).
pub fn url_allowed(u: &str) -> bool {
    match url::Url::parse(u) {
        Ok(p) if p.scheme() == "https" => p.host_str().is_some(),
        Ok(p) if p.scheme() == "http" => matches!(p.host_str(), Some("127.0.0.1") | Some("localhost") | Some("[::1]")),
        _ => false,
    }
}

pub fn validate(m: &Manifest) -> Result<(), Invalid> {
    if m.app != APP_ID {
        return Err(Invalid::WrongApp);
    }
    if m.schema != SCHEMA {
        return Err(Invalid::UnsupportedSchema(m.schema));
    }
    parse_stable(&m.version)?;
    if m.tag != format!("v{}", m.version) {
        return Err(Invalid::TagMismatch);
    }
    let i = &m.installer;
    if i.name != installer_name(&m.version) {
        return Err(Invalid::BadInstaller(format!("unexpected file name {}", i.name)));
    }
    if i.size == 0 || i.size > MAX_INSTALLER_BYTES {
        return Err(Invalid::BadInstaller(format!("size {}", i.size)));
    }
    if i.sha256.len() != 64 || !i.sha256.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(Invalid::BadInstaller("bad SHA-256".into()));
    }
    if !url_allowed(&i.url) {
        return Err(Invalid::InsecureUrl(i.url.clone()));
    }
    Ok(())
}

/// What a verified manifest means for the running version.
#[derive(Debug, PartialEq)]
pub enum Verdict {
    /// A newer stable version is available.
    Newer,
    UpToDate,
    /// The published version is older than this build (a development build, or a
    /// release was withdrawn): never offered, so no downgrade can happen.
    Older,
}

pub fn compare(current: &str, m: &Manifest) -> Verdict {
    let (Ok(latest), Ok(cur)) = (parse_stable(&m.version), semver::Version::parse(current)) else {
        return Verdict::UpToDate;
    };
    // a pre-release build of the same core version (1.2.0-dev) is older than 1.2.0
    match latest.cmp(&cur) {
        std::cmp::Ordering::Greater => Verdict::Newer,
        std::cmp::Ordering::Equal => Verdict::UpToDate,
        std::cmp::Ordering::Less => Verdict::Older,
    }
}

// ---------------------------------------------------------------------------
// Signing (used by `examples/update_tool.rs` in the release workflow and by tests)

/// A new Ed25519 key pair: (PKCS#8 private key, raw 32-byte public key).
pub fn generate_key() -> (Vec<u8>, Vec<u8>) {
    use ring::signature::KeyPair;
    let rng = ring::rand::SystemRandom::new();
    let pkcs8 = ring::signature::Ed25519KeyPair::generate_pkcs8(&rng).expect("key generation");
    let pair = ring::signature::Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).expect("generated key");
    (pkcs8.as_ref().to_vec(), pair.public_key().as_ref().to_vec())
}

pub struct Signer {
    pair: ring::signature::Ed25519KeyPair,
    id: String,
}

impl Signer {
    /// From the base64 PKCS#8 private key (the `AQUA_UPDATE_SIGNING_KEY` secret).
    pub fn from_base64(private_key: &str) -> anyhow::Result<Self> {
        use ring::signature::KeyPair;
        let der = b64().decode(private_key.trim()).map_err(|_| anyhow::anyhow!("signing key is not valid base64"))?;
        let pair = ring::signature::Ed25519KeyPair::from_pkcs8(&der).map_err(|_| anyhow::anyhow!("signing key is not an Ed25519 PKCS#8 key"))?;
        let id = key_id(pair.public_key().as_ref());
        Ok(Signer { pair, id })
    }
    pub fn public_key(&self) -> Vec<u8> {
        use ring::signature::KeyPair;
        self.pair.public_key().as_ref().to_vec()
    }
    pub fn key_id(&self) -> &str {
        &self.id
    }
    pub fn sign(&self, message: &[u8]) -> Signature {
        Signature { key: self.id.clone(), sig: b64().encode(self.pair.sign(message).as_ref()) }
    }
    pub fn sign_installer(&self, name: &str, size: u64, sha256_hex: &str) -> Signature {
        self.sign(&installer_message(name, size, sha256_hex))
    }
    pub fn sign_manifest(&self, manifest_bytes: &[u8]) -> Signature {
        self.sign(&manifest_message(manifest_bytes))
    }
}

pub fn encode_base64(b: &[u8]) -> String {
    b64().encode(b)
}

pub fn signature_text(s: &Signature) -> String {
    serde_json::to_string(s).expect("signature json") + "\n"
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn test_signer() -> (Signer, Vec<Vec<u8>>) {
        let (sk, pk) = generate_key();
        (Signer::from_base64(&encode_base64(&sk)).unwrap(), vec![pk])
    }

    pub fn manifest(version: &str, url: &str, data: &[u8], s: &Signer) -> Manifest {
        let name = installer_name(version);
        let sha = hex(&sha2::Sha256::digest(data));
        Manifest {
            schema: SCHEMA,
            app: APP_ID.into(),
            version: version.into(),
            tag: format!("v{version}"),
            published_at: "2026-12-10T12:00:00Z".into(),
            notes: "### Added\n- Things".into(),
            installer: Artifact { signature: s.sign_installer(&name, data.len() as u64, &sha), name, url: url.into(), size: data.len() as u64, sha256: sha },
        }
    }

    pub fn signed(m: &Manifest, s: &Signer) -> (Vec<u8>, String) {
        let bytes = serde_json::to_vec_pretty(m).unwrap();
        let sig = signature_text(&s.sign_manifest(&bytes));
        (bytes, sig)
    }

    #[test]
    fn valid_manifest_verifies() {
        let (s, keys) = test_signer();
        let m = manifest("1.2.0", "https://github.com/x/y/releases/download/v1.2.0/AquaGlass-Setup-1.2.0-x64.exe", b"installer", &s);
        let (bytes, sig) = signed(&m, &s);
        assert_eq!(verify_manifest(&keys, &bytes, &sig).unwrap(), m);
    }

    #[test]
    fn tampered_manifest_is_rejected() {
        let (s, keys) = test_signer();
        let m = manifest("1.2.0", "https://example.org/a.exe", b"installer", &s);
        let (bytes, sig) = signed(&m, &s);
        let tampered = String::from_utf8(bytes).unwrap().replace("1.2.0", "9.9.9");
        assert_eq!(verify_manifest(&keys, tampered.as_bytes(), &sig), Err(Invalid::BadSignature));
        // one flipped bit in the hash
        let mut evil = m.clone();
        evil.installer.sha256 = evil.installer.sha256.replacen('a', "b", 1).replacen('0', "1", 1);
        let (bytes, _) = signed(&evil, &s);
        assert_eq!(verify_manifest(&keys, &bytes, &sig), Err(Invalid::BadSignature), "old signature, new content");
    }

    #[test]
    fn unknown_key_and_garbage_signatures_are_rejected() {
        let (s, _) = test_signer();
        let (_, other_keys) = test_signer();
        let m = manifest("1.2.0", "https://example.org/a.exe", b"x", &s);
        let (bytes, sig) = signed(&m, &s);
        assert!(matches!(verify_manifest(&other_keys, &bytes, &sig), Err(Invalid::UnknownKey(_))));
        assert_eq!(verify_manifest(&other_keys, &bytes, "not json"), Err(Invalid::BadSignatureFile));
        assert_eq!(verify_manifest(&[], &bytes, ""), Err(Invalid::BadSignatureFile));
    }

    #[test]
    fn installer_signature_must_match_the_listed_file() {
        let (s, keys) = test_signer();
        let mut m = manifest("1.2.0", "https://example.org/a.exe", b"x", &s);
        m.installer.signature = s.sign_installer(&m.installer.name, m.installer.size + 1, &m.installer.sha256);
        let (bytes, sig) = signed(&m, &s); // the manifest itself is validly signed
        assert_eq!(verify_manifest(&keys, &bytes, &sig), Err(Invalid::BadSignature));
    }

    #[test]
    fn signing_contexts_are_separated() {
        let (s, keys) = test_signer();
        let m = manifest("1.2.0", "https://example.org/a.exe", b"x", &s);
        let (bytes, _) = signed(&m, &s);
        // a signature of the same bytes under the installer context must not pass as a manifest signature
        let wrong = Signature { key: s.key_id().into(), sig: s.sign(&[INSTALLER_CONTEXT, &bytes].concat()).sig };
        assert_eq!(verify_manifest(&keys, &bytes, &signature_text(&wrong)), Err(Invalid::BadSignature));
    }

    #[test]
    fn validation_rules() {
        let (s, keys) = test_signer();
        let check = |edit: &dyn Fn(&mut Manifest)| {
            let mut m = manifest("1.2.0", "https://example.org/a.exe", b"x", &s);
            edit(&mut m);
            let (bytes, sig) = signed(&m, &s);
            verify_manifest(&keys, &bytes, &sig)
        };
        assert_eq!(check(&|m| m.app = "other".into()), Err(Invalid::WrongApp));
        assert_eq!(check(&|m| m.schema = 2), Err(Invalid::UnsupportedSchema(2)));
        assert!(matches!(check(&|m| m.version = "1.2".into()), Err(Invalid::BadVersion(_))));
        assert!(matches!(check(&|m| { m.version = "1.3.0-rc.1".into(); m.tag = "v1.3.0-rc.1".into() }), Err(Invalid::Prerelease(_))));
        assert_eq!(check(&|m| m.tag = "v1.2.1".into()), Err(Invalid::TagMismatch));
        assert!(matches!(check(&|m| m.installer.url = "http://example.org/a.exe".into()), Err(Invalid::InsecureUrl(_))));
        assert!(matches!(check(&|m| m.installer.url = "ftp://example.org/a.exe".into()), Err(Invalid::InsecureUrl(_))));
        assert!(matches!(check(&|m| m.installer.name = "evil.exe".into()), Err(Invalid::BadInstaller(_))));
        assert!(check(&|m| m.installer.url = "http://127.0.0.1:9/a.exe".into()).is_ok(), "loopback http is allowed for local tests");
    }

    #[test]
    fn versions_compare_without_downgrades() {
        let (s, _) = test_signer();
        let m = |v: &str| manifest(v, "https://example.org/a.exe", b"x", &s);
        assert_eq!(compare("1.2.0", &m("1.2.1")), Verdict::Newer);
        assert_eq!(compare("1.2.0", &m("1.10.0")), Verdict::Newer, "numeric, not lexical");
        assert_eq!(compare("1.2.0", &m("1.2.0")), Verdict::UpToDate);
        assert_eq!(compare("1.3.0", &m("1.2.9")), Verdict::Older);
        assert_eq!(compare("1.2.0-dev", &m("1.2.0")), Verdict::Newer, "a pre-release build updates to its release");
        assert_eq!(compare("not a version", &m("9.0.0")), Verdict::UpToDate);
        let mut pre = m("2.0.0");
        pre.version = "2.0.0-beta.1".into();
        assert_eq!(compare("1.0.0", &pre), Verdict::UpToDate, "pre-releases are never offered");
    }

    #[test]
    fn signer_round_trip_and_key_ids() {
        let (sk, pk) = generate_key();
        let s = Signer::from_base64(&encode_base64(&sk)).unwrap();
        assert_eq!(s.public_key(), pk);
        assert_eq!(s.key_id(), key_id(&pk));
        assert_eq!(key_id(&pk).len(), 16);
        assert!(Signer::from_base64("bm90IGEga2V5").is_err());
        assert_eq!(decode_keys(&[("a", &encode_base64(&pk)), ("bad", "!!"), ("short", "AAAA")]), vec![pk]);
    }

    #[test]
    fn digest_check() {
        let (s, _) = test_signer();
        let m = manifest("1.0.0", "https://example.org/a.exe", b"abc", &s);
        assert!(verify_installer_digest(&m, 3, &m.installer.sha256.to_uppercase()));
        assert!(!verify_installer_digest(&m, 4, &m.installer.sha256));
        assert!(!verify_installer_digest(&m, 3, &"0".repeat(64)));
    }
}
