//! Release signing tool for Aqua Glass updates (used by `.github/workflows/release.yml`).
//!
//! ```text
//! update_tool keygen <out-dir>                    new key pair: <out-dir>/aqua-update-<id>.key (private, base64
//!                                                 PKCS#8 — keep secret) and prints the public key for src/update/keys.rs
//! update_tool pubkey                              public key + id of $AQUA_UPDATE_SIGNING_KEY
//! update_tool release <version> <installer.exe> <base-url> <notes.md> <out-dir>
//!                                                 signs with $AQUA_UPDATE_SIGNING_KEY: writes <installer>.sig,
//!                                                 latest.json and latest.json.sig into <out-dir>, then verifies them
//!                                                 with the keys compiled into the app (fails if the secret doesn't match)
//! update_tool verify <dir> [installer.exe]        verify latest.json(.sig) (and an installer) like the app does
//! ```
use aqua_glass::update::{keys, manifest};
use std::path::Path;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let r = match a.first().map(String::as_str) {
        Some("keygen") if a.len() == 2 => keygen(Path::new(&a[1])),
        Some("pubkey") => signer().map(|s| println!("{}  (key id {})", manifest::encode_base64(&s.public_key()), s.key_id())),
        Some("release") if a.len() == 6 => release(&a[1], Path::new(&a[2]), &a[3], Path::new(&a[4]), Path::new(&a[5])),
        Some("verify") if a.len() >= 2 => verify(Path::new(&a[1]), a.get(2).map(Path::new)),
        _ => Err(anyhow::anyhow!("usage: update_tool keygen <dir> | pubkey | release <version> <installer> <base-url> <notes.md> <out-dir> | verify <dir> [installer]")),
    };
    if let Err(e) = r {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn signer() -> anyhow::Result<manifest::Signer> {
    let k = std::env::var("AQUA_UPDATE_SIGNING_KEY").map_err(|_| anyhow::anyhow!("AQUA_UPDATE_SIGNING_KEY is not set"))?;
    manifest::Signer::from_base64(&k)
}

fn keygen(dir: &Path) -> anyhow::Result<()> {
    let (sk, pk) = manifest::generate_key();
    let id = manifest::key_id(&pk);
    std::fs::create_dir_all(dir)?;
    let path = dir.join(format!("aqua-update-{id}.key"));
    if path.exists() {
        anyhow::bail!("{} exists", path.display());
    }
    std::fs::write(&path, manifest::encode_base64(&sk) + "\n")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    }
    println!("private key: {} (keep it secret; back it up offline)", path.display());
    println!("public key:  {}", manifest::encode_base64(&pk));
    println!("key id:      {id}");
    Ok(())
}

fn release(version: &str, installer: &Path, base: &str, notes: &Path, out: &Path) -> anyhow::Result<()> {
    let s = signer()?;
    let keys = manifest::decode_keys(keys::TRUSTED_KEYS);
    if !keys.iter().any(|k| manifest::key_id(k) == s.key_id()) {
        anyhow::bail!("the signing key (id {}) is not in src/update/keys.rs, so installed copies would reject this release", s.key_id());
    }
    let name = installer.file_name().and_then(|n| n.to_str()).ok_or_else(|| anyhow::anyhow!("bad installer path"))?.to_string();
    if name != manifest::installer_name(version) {
        anyhow::bail!("installer must be named {}", manifest::installer_name(version));
    }
    let (size, sha) = sha256(installer)?;
    let isig = s.sign_installer(&name, size, &sha);
    std::fs::create_dir_all(out)?;
    std::fs::write(out.join(format!("{name}.sig")), manifest::signature_text(&isig))?;
    let m = manifest::Manifest {
        schema: manifest::SCHEMA,
        app: manifest::APP_ID.into(),
        version: version.into(),
        tag: format!("v{version}"),
        published_at: now_rfc3339(),
        notes: std::fs::read_to_string(notes)?.trim().to_string(),
        installer: manifest::Artifact { url: format!("{}/{name}", base.trim_end_matches('/')), name: name.clone(), size, sha256: sha, signature: isig },
    };
    manifest::validate(&m).map_err(|e| anyhow::anyhow!("{e}"))?;
    let bytes = serde_json::to_vec_pretty(&m)?;
    std::fs::write(out.join(manifest::MANIFEST_NAME), &bytes)?;
    std::fs::write(out.join(format!("{}{}", manifest::MANIFEST_NAME, manifest::SIGNATURE_SUFFIX)), manifest::signature_text(&s.sign_manifest(&bytes)))?;
    verify(out, Some(installer))?;
    println!("signed {name} ({size} bytes) with key {}", s.key_id());
    Ok(())
}

fn verify(dir: &Path, installer: Option<&Path>) -> anyhow::Result<()> {
    let bytes = std::fs::read(dir.join(manifest::MANIFEST_NAME))?;
    let sig = std::fs::read_to_string(dir.join(format!("{}{}", manifest::MANIFEST_NAME, manifest::SIGNATURE_SUFFIX)))?;
    let keys = manifest::decode_keys(keys::TRUSTED_KEYS);
    let m = manifest::verify_manifest(&keys, &bytes, &sig).map_err(|e| anyhow::anyhow!("manifest: {e}"))?;
    if let Some(p) = installer {
        let (size, sha) = sha256(p)?;
        if !manifest::verify_installer_digest(&m, size, &sha) {
            anyhow::bail!("{} does not match the manifest", p.display());
        }
        let detached = manifest::parse_signature(&std::fs::read_to_string(dir.join(format!("{}.sig", m.installer.name)))?).map_err(|e| anyhow::anyhow!("{e}"))?;
        if detached != m.installer.signature {
            anyhow::bail!("{}.sig differs from the manifest", m.installer.name);
        }
    }
    println!("ok: Aqua Glass {} — {} ({} bytes, sha256 {})", m.version, m.installer.name, m.installer.size, m.installer.sha256);
    Ok(())
}

fn sha256(p: &Path) -> anyhow::Result<(u64, String)> {
    Ok(aqua_glass::update::download::sha256_file(p)?)
}

fn now_rfc3339() -> String {
    time::OffsetDateTime::now_utc().format(&time::format_description::well_known::Rfc3339).unwrap_or_default()
}
