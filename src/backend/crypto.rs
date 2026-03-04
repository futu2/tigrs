use std::{collections::BTreeMap, fs, os::raw::c_int};

use anyhow::{Context as _, Result, anyhow, bail};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64_STANDARD};
use chrono::Local;
use foreign_types_shared::ForeignTypeRef;
use openssl::error::ErrorStack;
use openssl::{
    bn::{BigNum, BigNumContext},
    ec::{EcGroup, EcKey, EcPoint, PointConversionForm},
    md::Md,
    md_ctx::MdCtx,
    nid::Nid,
    pkey::{Id, PKey, Private, Public},
    x509::{X509, X509NameRef},
};
use serde_json::Value;
use uuid::Uuid;

use crate::model::AppConfig;

const SM2_DEFAULT_ID: &[u8] = b"1234567812345678";

unsafe extern "C" {
    fn EVP_PKEY_set_type(pkey: *mut openssl_sys::EVP_PKEY, type_: c_int) -> c_int;
    fn EVP_PKEY_CTX_set1_id(
        ctx: *mut openssl_sys::EVP_PKEY_CTX,
        id: *const std::ffi::c_void,
        len: c_int,
    ) -> c_int;
}

#[derive(Debug)]
pub(super) struct SignMaterial {
    pub customer_cert_der: Vec<u8>,
    pub customer_cert_pem: Vec<u8>,
    pub customer_key_pem: Vec<u8>,
    pub customer_public_key: PKey<Public>,
    pub gateway_public_key: Option<PKey<Public>>,
    pub private_key: PKey<Private>,
}

#[derive(Debug)]
pub(super) struct SignedRequestPayload {
    pub signed_form: BTreeMap<String, String>,
    pub message_to_sign: String,
    pub msg_id: String,
}

#[derive(Debug, Clone, Copy)]
enum CertFileEncoding {
    PemText,
    DerBinary,
}

impl CertFileEncoding {
    fn label(self) -> &'static str {
        match self {
            Self::PemText => "PEM/TXT (text certificate block)",
            Self::DerBinary => "DER (binary ASN.1)",
        }
    }
}

pub(crate) fn inspect_certificate_summary(cert_path: &str, cert_label: &str) -> Result<String> {
    let trimmed_path = cert_path.trim();
    if trimmed_path.is_empty() {
        bail!("{cert_label} path is empty");
    }

    let cert_bytes = fs::read(trimmed_path)
        .with_context(|| format!("failed to read {cert_label}: {trimmed_path}"))?;
    let detected_encoding = detect_cert_file_encoding(&cert_bytes);
    let cert = parse_x509_cert_with_detected_encoding(&cert_bytes, cert_label, detected_encoding)?;
    let public_key = cert
        .public_key()
        .with_context(|| format!("failed to extract public key from {cert_label}"))?;
    let public_key_pem = public_key
        .public_key_to_pem()
        .context("failed to encode certificate public key as PEM")?;
    let public_key_pem = String::from_utf8(public_key_pem)
        .context("certificate public key PEM contained non-UTF8 bytes")?;

    let serial_hex = cert
        .serial_number()
        .to_bn()
        .context("failed to convert serial number to big number")?
        .to_hex_str()
        .context("failed to encode serial number as hex")?
        .to_string();
    let subject = x509_name_to_compact_text(cert.subject_name());
    let issuer = x509_name_to_compact_text(cert.issuer_name());
    let public_key_alg = match public_key.id() {
        Id::SM2 => "SM2".to_string(),
        Id::EC => "EC".to_string(),
        Id::RSA => "RSA".to_string(),
        other => format!("OpenSSL id {}", other.as_raw()),
    };
    let public_key_ec_hex = extract_ec_public_key_hex(&public_key)?;

    let mut lines = vec![
        format!("Path: {trimmed_path}"),
        format!("Detected Format: {}", detected_encoding.label()),
        format!("Subject: {subject}"),
        format!("Issuer: {issuer}"),
        format!("Serial Number (hex): {serial_hex}"),
        format!("Valid Not Before: {}", cert.not_before()),
        format!("Valid Not After: {}", cert.not_after()),
        format!("Public Key Algorithm: {public_key_alg}"),
    ];
    if let Some(ec_hex) = public_key_ec_hex {
        lines.push(format!("Public Key Point (uncompressed hex): {ec_hex}"));
    }
    lines.push("Public Key (PEM):".to_string());
    lines.push(public_key_pem.trim().to_string());

    Ok(lines.join("\n"))
}

pub(crate) fn check_customer_cert_private_key_match(
    customer_cert_path: &str,
    private_key_hex: &str,
) -> Result<()> {
    let cert_path = customer_cert_path.trim();
    if cert_path.is_empty() {
        bail!("customer certificate path is empty");
    }

    let cert_bytes = fs::read(cert_path)
        .with_context(|| format!("failed to read customer cert: {cert_path}"))?;
    let customer_cert = parse_x509_cert(&cert_bytes, "customer certificate")?;
    let customer_public_key = customer_cert
        .public_key()
        .context("failed to extract public key from customer certificate")?;
    let private_key = build_sm2_private_key(private_key_hex)
        .context("invalid SM2 private key hex for key pair check")?;

    validate_private_key_matches_customer_cert(&private_key, &customer_public_key)
        .context("customer cert public key does not match private key")
}

pub(super) fn load_sign_material(config: &AppConfig) -> Result<SignMaterial> {
    let customer_cert_path = config.customer_cert_path.trim();
    if customer_cert_path.is_empty() {
        bail!("customer_cert_path is empty");
    }

    let customer_cert_der = fs::read(customer_cert_path)
        .with_context(|| format!("failed to read customer cert: {customer_cert_path}"))?;
    let customer_cert = parse_x509_cert(&customer_cert_der, "customer certificate")?;
    let customer_public_key = customer_cert
        .public_key()
        .context("failed to extract public key from customer certificate")?;
    let customer_cert_pem = customer_cert
        .to_pem()
        .context("failed to encode customer certificate as PEM")?;

    let private_key = build_sm2_private_key(config.private_key_hex.trim())
        .context("invalid SM2 private key hex")?;
    let customer_key_pem = private_key
        .private_key_to_pem_pkcs8()
        .context("failed to encode customer private key as PKCS8 PEM")?;

    validate_private_key_matches_customer_cert(&private_key, &customer_public_key)
        .context("private key does not match customer certificate public key")?;

    let gateway_public_key = (!config.gateway_cert_path.trim().is_empty())
        .then(|| {
            let gateway_cert_path = config.gateway_cert_path.trim();
            let gateway_cert_der = fs::read(gateway_cert_path)
                .with_context(|| format!("failed to read gateway cert: {gateway_cert_path}"))?;
            let cert = parse_x509_cert(
                &gateway_cert_der,
                &format!("gateway cert: {gateway_cert_path}"),
            )?;
            cert.public_key()
                .context("failed to extract public key from gateway cert")
        })
        .transpose()?;

    Ok(SignMaterial {
        customer_cert_der,
        customer_cert_pem,
        customer_key_pem,
        customer_public_key,
        gateway_public_key,
        private_key,
    })
}

pub(super) fn build_signed_form(
    config: &AppConfig,
    sign_material: &SignMaterial,
    endpoint: &str,
    biz_content: &Value,
) -> Result<SignedRequestPayload> {
    let msg_id = format!("msg{}", Uuid::new_v4().simple());
    let msg = [
        ("app_id", config.app_id.trim().to_string()),
        ("msg_id", msg_id.clone()),
        ("format", "json".to_string()),
        ("charset", "UTF-8".to_string()),
        ("sign_type", config.sign_type.trim().to_string()),
        ("biz_content", serde_json::to_string(biz_content)?),
        (
            "timestamp",
            Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        ),
        (
            "ca",
            BASE64_STANDARD.encode(&sign_material.customer_cert_der),
        ),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect::<BTreeMap<_, _>>();

    if msg
        .get("app_id")
        .map(|s| s.trim().is_empty())
        .unwrap_or(true)
    {
        bail!("app_id is empty");
    }

    let message_to_sign = build_message_to_sign(endpoint, &msg);
    let signature_der = sign_sm2_sm3_der(&sign_material.private_key, message_to_sign.as_bytes())
        .context("SM2 signing failed")?;
    let outbound_signature_valid = verify_sm2_sm3_signature(
        &sign_material.customer_public_key,
        message_to_sign.as_bytes(),
        &signature_der,
    )
    .context("failed to verify outbound signature with customer certificate public key")?;
    if !outbound_signature_valid {
        bail!("outbound signature self-check failed with customer certificate public key");
    }
    let signature = BASE64_STANDARD.encode(&signature_der);

    let signed = msg
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .chain(std::iter::once(("sign".to_string(), signature)))
        .collect::<BTreeMap<_, _>>();

    Ok(SignedRequestPayload {
        signed_form: signed,
        message_to_sign,
        msg_id,
    })
}

pub(super) fn verify_response_signature(
    raw_response_json: &str,
    gateway_public_key: Option<&PKey<Public>>,
) -> Result<Option<bool>> {
    let gateway_public_key = match gateway_public_key {
        Some(key) => key,
        None => return Ok(None),
    };

    let parsed: Value =
        serde_json::from_str(raw_response_json).context("response is not valid JSON")?;
    let sign = match parsed.get("sign").and_then(Value::as_str) {
        Some(sign) => sign,
        None => return Ok(None),
    };
    let response_biz_content = match parsed.get("response_biz_content") {
        Some(content) => content,
        None => return Ok(None),
    };

    let message = serde_json::to_string(response_biz_content)
        .context("failed to serialize response_biz_content for signature verification")?;
    let signature = BASE64_STANDARD
        .decode(sign)
        .context("response signature is not valid base64")?;

    let is_valid = verify_sm2_sm3_signature(gateway_public_key, message.as_bytes(), &signature)
        .context("OpenSSL verify operation failed")?;

    Ok(Some(is_valid))
}

pub(super) fn validate_response_msg_id(
    raw_response_json: &str,
    expected_msg_id: &str,
) -> Result<()> {
    let parsed: Value =
        serde_json::from_str(raw_response_json).context("response is not valid JSON")?;

    let actual_msg_id = parsed
        .get("response_biz_content")
        .and_then(|content| match content {
            Value::Object(map) => map
                .get("msg_id")
                .and_then(Value::as_str)
                .map(ToString::to_string),
            Value::String(raw) => serde_json::from_str::<Value>(raw).ok().and_then(|inner| {
                inner
                    .get("msg_id")
                    .and_then(Value::as_str)
                    .map(ToString::to_string)
            }),
            _ => None,
        })
        .ok_or_else(|| anyhow!("response_biz_content.msg_id is missing"))?;

    if actual_msg_id != expected_msg_id {
        bail!(
            "response msg_id mismatch: expected {}, got {}",
            expected_msg_id,
            actual_msg_id
        );
    }

    Ok(())
}

fn build_message_to_sign(endpoint: &str, params: &BTreeMap<String, String>) -> String {
    let joined = params
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("&");
    format!("{endpoint}?{joined}")
}

fn sign_sm2_sm3_der(private_key: &PKey<Private>, message: &[u8]) -> Result<Vec<u8>> {
    let mut md_ctx = MdCtx::new().context("failed to allocate digest context")?;
    let pkey_ctx = md_ctx
        .digest_sign_init(Some(Md::sm3()), private_key)
        .context("failed to initialize SM2 sign context")?;
    set_sm2_id(pkey_ctx, SM2_DEFAULT_ID).context("failed to set SM2 signer ID")?;
    md_ctx
        .digest_sign_update(message)
        .context("failed to feed message to signer")?;

    let mut signature_der = Vec::new();
    md_ctx
        .digest_sign_final_to_vec(&mut signature_der)
        .context("failed to finalize signature")?;

    Ok(signature_der)
}

fn build_sm2_private_key(private_key_hex: &str) -> Result<PKey<Private>> {
    let normalized = private_key_hex.trim().trim_start_matches("0x");
    if normalized.is_empty() {
        bail!("private key is empty");
    }

    let private_key_bytes = hex::decode(normalized).context("private key must be hex")?;
    if private_key_bytes.len() != 32 {
        bail!(
            "private key must be 32 bytes (64 hex chars), got {} bytes",
            private_key_bytes.len()
        );
    }

    let group =
        EcGroup::from_curve_name(Nid::SM2).context("SM2 curve is unavailable in OpenSSL")?;
    let private_bn =
        BigNum::from_slice(&private_key_bytes).context("failed to parse private key bigint")?;
    let bn_ctx = BigNumContext::new().context("failed to allocate BN context")?;

    let mut public_point = EcPoint::new(&group).context("failed to allocate EC point")?;
    public_point
        .mul_generator(&group, &private_bn, &bn_ctx)
        .context("failed to derive SM2 public key from private key")?;

    let ec_key = EcKey::from_private_components(&group, &private_bn, &public_point)
        .context("failed to create EC key from private components")?;
    ec_key.check_key().context("SM2 private key check failed")?;

    let pkey = PKey::from_ec_key(ec_key).context("failed to convert EC key into OpenSSL PKey")?;
    ensure_sm2_key_type(pkey).context("failed to convert private key type to SM2")
}

fn validate_private_key_matches_customer_cert(
    private_key: &PKey<Private>,
    customer_public_key: &PKey<Public>,
) -> Result<()> {
    // Validate keypair by SM2 sign+verify to avoid provider-specific key-type conversion issues.
    let probe_message = b"tigrs-sm2-keypair-validation";
    let probe_signature = sign_sm2_sm3_der(private_key, probe_message)
        .context("failed to create probe signature for keypair validation")?;
    let matched = verify_sm2_sm3_signature(customer_public_key, probe_message, &probe_signature)
        .context("failed to verify probe signature with customer certificate public key")?;

    if !matched {
        bail!("private key does not match customer certificate public key");
    }

    Ok(())
}

fn verify_sm2_sm3_signature(
    public_key: &PKey<Public>,
    message: &[u8],
    signature_der: &[u8],
) -> Result<bool> {
    let mut md_ctx = MdCtx::new().context("failed to allocate digest context")?;
    let pkey_ctx = md_ctx
        .digest_verify_init(Some(Md::sm3()), public_key)
        .context("failed to initialize SM2 verify context")?;
    set_sm2_id(pkey_ctx, SM2_DEFAULT_ID).context("failed to set SM2 verifier ID")?;
    md_ctx
        .digest_verify_update(message)
        .context("failed to feed message to verifier")?;
    md_ctx
        .digest_verify_final(signature_der)
        .context("OpenSSL verify operation failed")
}

fn parse_x509_cert(cert_bytes: &[u8], cert_label: &str) -> Result<X509> {
    X509::from_der(cert_bytes)
        .or_else(|_| X509::from_pem(cert_bytes))
        .with_context(|| format!("{cert_label} is not valid DER or PEM"))
}

fn parse_x509_cert_with_detected_encoding(
    cert_bytes: &[u8],
    cert_label: &str,
    detected_encoding: CertFileEncoding,
) -> Result<X509> {
    let parsed = match detected_encoding {
        CertFileEncoding::PemText => {
            X509::from_pem(cert_bytes).or_else(|_| X509::from_der(cert_bytes))
        }
        CertFileEncoding::DerBinary => {
            X509::from_der(cert_bytes).or_else(|_| X509::from_pem(cert_bytes))
        }
    };
    parsed.with_context(|| {
        format!(
            "{cert_label} is not valid {}, and fallback parse also failed",
            detected_encoding.label()
        )
    })
}

fn detect_cert_file_encoding(cert_bytes: &[u8]) -> CertFileEncoding {
    if let Ok(text) = std::str::from_utf8(cert_bytes) {
        if text.contains("-----BEGIN CERTIFICATE-----") {
            return CertFileEncoding::PemText;
        }
    }

    CertFileEncoding::DerBinary
}

fn x509_name_to_compact_text(name: &X509NameRef) -> String {
    let pairs = name
        .entries()
        .map(|entry| {
            let key = entry.object().nid().short_name().unwrap_or("UNKNOWN");
            let value = entry
                .data()
                .as_utf8()
                .map(|txt| txt.trim().to_string())
                .unwrap_or_else(|_| BASE64_STANDARD.encode(entry.data().as_slice()));
            format!("{key}={value}")
        })
        .collect::<Vec<_>>();

    if pairs.is_empty() {
        "(empty)".to_string()
    } else {
        pairs.join(", ")
    }
}

fn extract_ec_public_key_hex(public_key: &PKey<Public>) -> Result<Option<String>> {
    if !matches!(public_key.id(), Id::SM2 | Id::EC) {
        return Ok(None);
    }

    let ec_key = public_key
        .ec_key()
        .context("failed to interpret certificate public key as EC/SM2 key")?;
    let mut bn_ctx =
        BigNumContext::new().context("failed to allocate BN context for public key")?;
    let point_bytes = ec_key
        .public_key()
        .to_bytes(
            ec_key.group(),
            PointConversionForm::UNCOMPRESSED,
            &mut bn_ctx,
        )
        .context("failed to convert EC/SM2 public key to uncompressed point bytes")?;

    Ok(Some(hex::encode_upper(point_bytes)))
}

fn set_sm2_id<T>(pkey_ctx: &mut openssl::pkey_ctx::PkeyCtxRef<T>, sm2_id: &[u8]) -> Result<()> {
    let rc = unsafe {
        EVP_PKEY_CTX_set1_id(
            pkey_ctx.as_ptr(),
            sm2_id.as_ptr() as *const std::ffi::c_void,
            sm2_id.len() as c_int,
        )
    };

    if rc <= 0 {
        let err = ErrorStack::get();
        bail!("OpenSSL EVP_PKEY_CTX_set1_id failed: {err}");
    }

    Ok(())
}

fn ensure_sm2_key_type(pkey: PKey<Private>) -> Result<PKey<Private>> {
    if pkey.id() == openssl::pkey::Id::SM2 {
        return Ok(pkey);
    }

    let rc = unsafe { EVP_PKEY_set_type(pkey.as_ptr(), openssl_sys::EVP_PKEY_SM2) };
    if rc <= 0 {
        let err = ErrorStack::get();
        bail!("OpenSSL EVP_PKEY_set_type(SM2) failed: {err}");
    }

    if pkey.id() != openssl::pkey::Id::SM2 {
        bail!(
            "private key type remained {} after SM2 conversion",
            pkey.id().as_raw()
        );
    }

    Ok(pkey)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{
        check_customer_cert_private_key_match, inspect_certificate_summary, load_sign_material,
    };
    use crate::{backend::config::load_config, model::DEFAULT_CONFIG_PATH};

    #[test]
    fn default_config_sign_material_loads() {
        let config =
            load_config(Path::new(DEFAULT_CONFIG_PATH)).expect("failed to load default app config");

        let material = load_sign_material(&config).expect("load_sign_material should succeed");
        assert!(!material.customer_cert_der.is_empty());
    }

    #[test]
    fn inspect_certificate_summary_reports_format_and_public_key() {
        let summary = inspect_certificate_summary(
            "res/config1/sm20266991.y.1202.cer",
            "customer certificate",
        )
        .expect("certificate summary should parse");

        assert!(summary.contains("Detected Format:"));
        assert!(summary.contains("Public Key (PEM):"));
    }

    #[test]
    fn customer_cert_and_private_key_match_for_default_config() {
        let config =
            load_config(Path::new(DEFAULT_CONFIG_PATH)).expect("failed to load default app config");

        check_customer_cert_private_key_match(&config.customer_cert_path, &config.private_key_hex)
            .expect("default customer cert/private key should match");
    }
}
