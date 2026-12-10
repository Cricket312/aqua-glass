//! Public keys allowed to sign Aqua Glass updates (Ed25519, base64 of the raw 32 bytes).
//!
//! * `release` — its private key is the `AQUA_UPDATE_SIGNING_KEY` GitHub Actions secret
//!   and signs every release.
//! * `recovery` — kept offline by the maintainer, never in CI. If the release key is
//!   lost or leaked, a release signed with the recovery key (which replaces the
//!   release key in this list) still installs on existing copies.
//!
//! See RELEASING.md › "Signing keys" for generation, backup, rotation and recovery.
pub const TRUSTED_KEYS: &[(&str, &str)] = &[
    ("release ae20628368e5ed3a", "nmDUytYR5TAc/43YVc9QU+y1eUdD6NU3Qj2tu3VtqrQ="),
    ("recovery 900e9925fbcd9737", "g2rQVON4a55JW6V/JspyqQHx+4YrNIrG0w+/ntvTNQ0="),
];

#[cfg(test)]
mod tests {
    #[test]
    fn trusted_keys_decode() {
        let keys = super::super::manifest::decode_keys(super::TRUSTED_KEYS);
        assert_eq!(keys.len(), super::TRUSTED_KEYS.len(), "every trusted key is a valid 32-byte Ed25519 key");
        for ((label, _), k) in super::TRUSTED_KEYS.iter().zip(&keys) {
            assert!(label.ends_with(&super::super::manifest::key_id(k)), "label {label} names its key id");
        }
    }
}
