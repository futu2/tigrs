use std::{fs, path::Path};

use anyhow::{Context as _, Result, anyhow};
use openssl::{nid::Nid, x509::X509};

use crate::model::AppConfig;

pub fn load_config(path: &Path) -> Result<AppConfig> {
    let raw = fs::read_to_string(path)
        .with_context(|| format!("cannot read config file: {}", path.display()))?;
    let mut config: AppConfig = match toml::from_str(&raw) {
        Ok(config) => config,
        Err(toml_err) => match serde_json::from_str(&raw) {
            Ok(config) => config,
            Err(json_err) => {
                return Err(anyhow!(
                    "config file {} is not valid TOML or JSON (toml: {}; json: {})",
                    path.display(),
                    toml_err,
                    json_err
                ));
            }
        },
    };
    hydrate_profile_defaults(&mut config);
    Ok(config)
}

pub fn save_config(path: &Path, config: &AppConfig) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).with_context(|| {
            format!(
                "failed to create parent directory for config: {}",
                parent.display()
            )
        })?;
    }

    let extension = path
        .extension()
        .and_then(|raw| raw.to_str())
        .map(|raw| raw.to_ascii_lowercase())
        .unwrap_or_default();
    let data = if extension == "json" {
        serde_json::to_string_pretty(config).context("failed to serialize config as JSON")?
    } else {
        toml::to_string_pretty(config).context("failed to serialize config as TOML")?
    };
    fs::write(path, data).with_context(|| format!("cannot write config file: {}", path.display()))
}

fn hydrate_profile_defaults(config: &mut AppConfig) {
    if config.customer_login_id.trim().is_empty() {
        if let Some(login_id) = derive_login_id_from_customer_cert(&config.customer_cert_path) {
            config.customer_login_id = login_id;
        }
    }
}

fn derive_login_id_from_customer_cert(cert_path: &str) -> Option<String> {
    let cert = load_x509_from_path(cert_path)?;
    let cn_entry = cert.subject_name().entries_by_nid(Nid::COMMONNAME).next()?;
    let cn = cn_entry.data().as_utf8().ok()?.trim().to_string();
    if cn.is_empty() {
        return None;
    }

    Some(normalize_login_id_from_common_name(&cn))
}

fn load_x509_from_path(cert_path: &str) -> Option<X509> {
    let trimmed = cert_path.trim();
    if trimmed.is_empty() {
        return None;
    }

    let bytes = fs::read(trimmed).ok()?;
    X509::from_der(&bytes)
        .or_else(|_| X509::from_pem(&bytes))
        .ok()
}

fn normalize_login_id_from_common_name(common_name: &str) -> String {
    let trimmed = common_name.trim();
    if let Some((left, right)) = trimmed.rsplit_once('.') {
        // ICBC cert CN commonly ends with a 4-digit terminal segment like ".0201".
        // The login_id expected by API docs is typically the prefix before that segment.
        if right.len() == 4 && right.chars().all(|ch| ch.is_ascii_digit()) && left.contains('.') {
            return left.to_string();
        }
    }
    trimmed.to_string()
}

#[cfg(test)]
fn derive_login_id_from_subject_cn(common_name: &str) -> Option<String> {
    let login_id = normalize_login_id_from_common_name(common_name);
    if login_id.trim().is_empty() {
        None
    } else {
        Some(login_id)
    }
}

#[cfg(test)]
mod tests {
    use super::{derive_login_id_from_customer_cert, derive_login_id_from_subject_cn};

    #[test]
    fn derive_login_id_trims_terminal_cn_segment() {
        let login_id = derive_login_id_from_subject_cn("sm20266991.y.1202.0201").unwrap();
        assert_eq!(login_id, "sm20266991.y.1202");
    }

    #[test]
    fn derive_login_id_from_customer_cert_subject_cn() {
        let login_id =
            derive_login_id_from_customer_cert("res/config1/sm20266991.y.1202.cer").unwrap();
        assert_eq!(login_id, "sm20266991.y.1202");
    }
}
