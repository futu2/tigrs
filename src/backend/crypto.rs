use std::{collections::BTreeMap, fs, sync::OnceLock};

use anyhow::{Context as _, Result, anyhow, bail};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64_STANDARD};
use chrono::Local;
use num_bigint::{BigInt, BigUint, Sign};
use num_traits::{One, Signed as _, Zero};
use serde_json::Value;
use uuid::Uuid;

use crate::model::AppConfig;

const SM2_DEFAULT_ID: &[u8] = b"1234567812345678";
const OID_EC_PUBLIC_KEY: &str = "1.2.840.10045.2.1";
const OID_RSA_ENCRYPTION: &str = "1.2.840.113549.1.1.1";
const OID_SM2P256V1: &str = "1.2.156.10197.1.301";
const OID_COMMON_NAME: &str = "2.5.4.3";

#[derive(Debug, Clone)]
pub(super) struct SignMaterial {
    pub customer_cert_der: Vec<u8>,
    pub customer_public_key: Sm2PublicKey,
    pub gateway_public_key: Option<Sm2PublicKey>,
    pub private_key: Sm2PrivateKey,
}

#[derive(Debug)]
pub(super) struct SignedRequestPayload {
    pub signed_form: BTreeMap<String, String>,
    pub message_to_sign: String,
    pub msg_id: String,
}

#[derive(Debug, Clone)]
pub(super) struct Sm2PrivateKey {
    d: BigUint,
    public_key: Sm2PublicKey,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Sm2PublicKey {
    x: BigUint,
    y: BigUint,
}

impl Sm2PublicKey {
    fn to_uncompressed_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(65);
        out.push(0x04);
        out.extend_from_slice(&to_fixed_32_be(&self.x));
        out.extend_from_slice(&to_fixed_32_be(&self.y));
        out
    }

    fn to_uncompressed_hex(&self) -> String {
        hex::encode_upper(self.to_uncompressed_bytes())
    }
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

#[derive(Debug, Clone)]
struct NameEntry {
    oid: String,
    short_name: String,
    value: String,
}

#[derive(Debug, Clone)]
enum PublicKeyAlgorithm {
    Sm2,
    Ec,
    Rsa,
    Unknown(String),
}

impl PublicKeyAlgorithm {
    fn display_label(&self) -> String {
        match self {
            Self::Sm2 => "SM2".to_string(),
            Self::Ec => "EC".to_string(),
            Self::Rsa => "RSA".to_string(),
            Self::Unknown(oid) => format!("OID {oid}"),
        }
    }
}

#[derive(Debug, Clone)]
struct ParsedCertificate {
    der: Vec<u8>,
    subject: Vec<NameEntry>,
    issuer: Vec<NameEntry>,
    serial_hex: String,
    not_before: String,
    not_after: String,
    public_key_algorithm: PublicKeyAlgorithm,
    public_key_spki_der: Vec<u8>,
    public_key: Option<Sm2PublicKey>,
}

#[derive(Debug, Clone)]
struct Sm2Curve {
    p: BigUint,
    a: BigUint,
    b: BigUint,
    n: BigUint,
    gx: BigUint,
    gy: BigUint,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct EcPoint {
    x: BigUint,
    y: BigUint,
}

#[derive(Debug, Clone, Copy)]
struct DerElement<'a> {
    tag: u8,
    content: &'a [u8],
    full: &'a [u8],
}

struct DerReader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> DerReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn is_end(&self) -> bool {
        self.pos >= self.data.len()
    }

    fn peek_tag(&self) -> Result<u8> {
        self.data
            .get(self.pos)
            .copied()
            .ok_or_else(|| anyhow!("unexpected end of DER while peeking tag"))
    }

    fn read_element(&mut self) -> Result<DerElement<'a>> {
        let start = self.pos;
        let tag = *self
            .data
            .get(self.pos)
            .ok_or_else(|| anyhow!("unexpected end of DER while reading tag"))?;
        self.pos += 1;

        let len = self.read_len()?;
        let end = self
            .pos
            .checked_add(len)
            .ok_or_else(|| anyhow!("DER length overflow"))?;
        if end > self.data.len() {
            bail!("DER length exceeds input size");
        }

        let content = &self.data[self.pos..end];
        self.pos = end;

        Ok(DerElement {
            tag,
            content,
            full: &self.data[start..end],
        })
    }

    fn read_expected(&mut self, expected_tag: u8, what: &str) -> Result<DerElement<'a>> {
        let element = self.read_element()?;
        if element.tag != expected_tag {
            bail!(
                "invalid DER for {what}: expected tag 0x{expected_tag:02X}, got 0x{:02X}",
                element.tag
            );
        }
        Ok(element)
    }

    fn read_len(&mut self) -> Result<usize> {
        let first = *self
            .data
            .get(self.pos)
            .ok_or_else(|| anyhow!("unexpected end of DER while reading length"))?;
        self.pos += 1;

        if first & 0x80 == 0 {
            return Ok(first as usize);
        }

        let count = (first & 0x7F) as usize;
        if count == 0 {
            bail!("indefinite DER length is unsupported");
        }
        if count > std::mem::size_of::<usize>() {
            bail!("DER length uses too many bytes");
        }

        let mut len = 0usize;
        for _ in 0..count {
            let byte = *self
                .data
                .get(self.pos)
                .ok_or_else(|| anyhow!("unexpected end of DER in length bytes"))?;
            self.pos += 1;
            len = (len << 8) | (byte as usize);
        }

        Ok(len)
    }
}

fn sm2_curve() -> &'static Sm2Curve {
    static CURVE: OnceLock<Sm2Curve> = OnceLock::new();
    CURVE.get_or_init(|| Sm2Curve {
        p: parse_hex_biguint("FFFFFFFEFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF00000000FFFFFFFFFFFFFFFF"),
        a: parse_hex_biguint("FFFFFFFEFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF00000000FFFFFFFFFFFFFFFC"),
        b: parse_hex_biguint("28E9FA9E9D9F5E344D5AEF9C3B4DDB9F4A7C0F9E162BCE33576B315ECECBB640"),
        n: parse_hex_biguint("FFFFFFFEFFFFFFFFFFFFFFFFFFFFFFFF7203DF6B21C6052B53BBF40939D54123"),
        gx: parse_hex_biguint("32C4AE2C1F1981195F9904466A39C9948FE30BBFF2660BE1715A4589334C74C7"),
        gy: parse_hex_biguint("BC3736A2F4F6779C59BDCEE36B692153D0A9877CC62A474002DF32E52139F0A0"),
    })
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

    let public_key_pem = pem_encode_block("PUBLIC KEY", &cert.public_key_spki_der);
    let subject = x509_name_to_compact_text(&cert.subject);
    let issuer = x509_name_to_compact_text(&cert.issuer);

    let mut lines = vec![
        format!("Path: {trimmed_path}"),
        format!("Detected Format: {}", detected_encoding.label()),
        format!("Subject: {subject}"),
        format!("Issuer: {issuer}"),
        format!("Serial Number (hex): {}", cert.serial_hex),
        format!("Valid Not Before: {}", cert.not_before),
        format!("Valid Not After: {}", cert.not_after),
        format!(
            "Public Key Algorithm: {}",
            cert.public_key_algorithm.display_label()
        ),
    ];

    if let Some(public_key) = &cert.public_key {
        lines.push(format!(
            "Public Key Point (uncompressed hex): {}",
            public_key.to_uncompressed_hex()
        ));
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
        .public_key
        .ok_or_else(|| anyhow!("customer certificate does not contain an EC/SM2 public key"))?;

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

    let customer_cert_bytes = fs::read(customer_cert_path)
        .with_context(|| format!("failed to read customer cert: {customer_cert_path}"))?;
    let customer_cert = parse_x509_cert(&customer_cert_bytes, "customer certificate")?;
    let customer_public_key = customer_cert
        .public_key
        .clone()
        .ok_or_else(|| anyhow!("customer certificate does not contain an EC/SM2 public key"))?;

    let private_key = build_sm2_private_key(config.private_key_hex.trim())
        .context("invalid SM2 private key hex")?;

    validate_private_key_matches_customer_cert(&private_key, &customer_public_key)
        .context("private key does not match customer certificate public key")?;

    let gateway_public_key = (!config.gateway_cert_path.trim().is_empty())
        .then(|| {
            let gateway_cert_path = config.gateway_cert_path.trim();
            let gateway_cert_bytes = fs::read(gateway_cert_path)
                .with_context(|| format!("failed to read gateway cert: {gateway_cert_path}"))?;
            let cert = parse_x509_cert(
                &gateway_cert_bytes,
                &format!("gateway cert: {gateway_cert_path}"),
            )?;
            cert.public_key
                .ok_or_else(|| anyhow!("gateway certificate does not contain an EC/SM2 public key"))
        })
        .transpose()?;

    Ok(SignMaterial {
        customer_cert_der: customer_cert.der,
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
    gateway_public_key: Option<&Sm2PublicKey>,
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
        .context("SM2/SM3 verify operation failed")?;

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

pub(crate) fn extract_subject_common_name_from_cert_path(cert_path: &str) -> Option<String> {
    let path = cert_path.trim();
    if path.is_empty() {
        return None;
    }

    let cert_bytes = fs::read(path).ok()?;
    let cert = parse_x509_cert(&cert_bytes, "customer certificate").ok()?;
    cert.subject
        .iter()
        .find(|entry| entry.oid == OID_COMMON_NAME)
        .map(|entry| entry.value.trim().to_string())
        .filter(|cn| !cn.is_empty())
}

fn build_message_to_sign(endpoint: &str, params: &BTreeMap<String, String>) -> String {
    let joined = params
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("&");
    format!("{endpoint}?{joined}")
}

fn sign_sm2_sm3_der(private_key: &Sm2PrivateKey, message: &[u8]) -> Result<Vec<u8>> {
    let curve = sm2_curve();
    let digest = sm2_message_digest(message, &private_key.public_key);
    let e = BigUint::from_bytes_be(&digest);

    let one = BigUint::one();
    let n = &curve.n;
    let d = &private_key.d;

    let d_plus_1_inv = mod_inv(&(d + &one), n)
        .ok_or_else(|| anyhow!("failed to compute modular inverse for SM2 signing"))?;

    for counter in 0u32..u32::MAX {
        let k = derive_deterministic_k(d, &e, counter, n);
        let point = scalar_mul(&k, &generator_point())
            .ok_or_else(|| anyhow!("SM2 signing produced point at infinity"))?;

        let r = (&e + &point.x) % n;
        if r.is_zero() || (&r + &k) == *n {
            continue;
        }

        let rd = mod_mul(&r, d, n);
        let k_minus_rd = mod_sub(&k, &rd, n);
        let s = mod_mul(&d_plus_1_inv, &k_minus_rd, n);
        if s.is_zero() {
            continue;
        }

        return Ok(encode_signature_der(&r, &s));
    }

    bail!("failed to derive a valid SM2 signature after exhaustive deterministic attempts")
}

fn verify_sm2_sm3_signature(
    public_key: &Sm2PublicKey,
    message: &[u8],
    signature_der: &[u8],
) -> Result<bool> {
    let curve = sm2_curve();
    let (r, s) = decode_signature_der(signature_der)?;

    if r.is_zero() || r >= curve.n || s.is_zero() || s >= curve.n {
        return Ok(false);
    }

    let digest = sm2_message_digest(message, public_key);
    let e = BigUint::from_bytes_be(&digest);

    let t = (&r + &s) % &curve.n;
    if t.is_zero() {
        return Ok(false);
    }

    let s_g = scalar_mul(&s, &generator_point());
    let t_p = scalar_mul(
        &t,
        &EcPoint {
            x: public_key.x.clone(),
            y: public_key.y.clone(),
        },
    );

    let point = point_add(s_g.as_ref(), t_p.as_ref())
        .ok_or_else(|| anyhow!("SM2 verification produced point at infinity"))?;

    let calculated_r = (&e + &point.x) % &curve.n;
    Ok(calculated_r == r)
}

fn build_sm2_private_key(private_key_hex: &str) -> Result<Sm2PrivateKey> {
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

    let d = BigUint::from_bytes_be(&private_key_bytes);
    let curve = sm2_curve();
    if d.is_zero() || d >= curve.n {
        bail!("private key must be in [1, n-1]");
    }

    let public_point = scalar_mul(&d, &generator_point())
        .ok_or_else(|| anyhow!("failed to derive SM2 public key point"))?;

    Ok(Sm2PrivateKey {
        d,
        public_key: Sm2PublicKey {
            x: public_point.x,
            y: public_point.y,
        },
    })
}

fn validate_private_key_matches_customer_cert(
    private_key: &Sm2PrivateKey,
    customer_public_key: &Sm2PublicKey,
) -> Result<()> {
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

fn parse_x509_cert(cert_bytes: &[u8], cert_label: &str) -> Result<ParsedCertificate> {
    parse_x509_cert_with_detected_encoding(
        cert_bytes,
        cert_label,
        detect_cert_file_encoding(cert_bytes),
    )
}

fn parse_x509_cert_with_detected_encoding(
    cert_bytes: &[u8],
    cert_label: &str,
    detected_encoding: CertFileEncoding,
) -> Result<ParsedCertificate> {
    let parsed = match detected_encoding {
        CertFileEncoding::PemText => {
            parse_pem_cert(cert_bytes).and_then(|der| parse_x509_der(&der))
        }
        CertFileEncoding::DerBinary => parse_x509_der(cert_bytes).or_else(|_| {
            parse_pem_cert(cert_bytes)
                .and_then(|der| parse_x509_der(&der))
                .context("fallback PEM parse failed")
        }),
    };

    parsed.with_context(|| {
        format!(
            "{cert_label} is not valid {}, and fallback parse also failed",
            detected_encoding.label()
        )
    })
}

fn parse_x509_der(der: &[u8]) -> Result<ParsedCertificate> {
    let mut cert_reader = DerReader::new(der);
    let cert_sequence = cert_reader.read_expected(0x30, "certificate SEQUENCE")?;
    if !cert_reader.is_end() {
        bail!("trailing bytes found after certificate SEQUENCE");
    }

    let mut outer = DerReader::new(cert_sequence.content);
    let tbs = outer.read_expected(0x30, "TBSCertificate")?;
    let _sig_alg = outer.read_expected(0x30, "signatureAlgorithm")?;
    let _sig_bits = outer.read_expected(0x03, "signatureValue")?;

    let mut tbs_reader = DerReader::new(tbs.content);
    if !tbs_reader.is_end() && tbs_reader.peek_tag()? == 0xA0 {
        let _version = tbs_reader.read_expected(0xA0, "version")?;
    }

    let serial = tbs_reader.read_expected(0x02, "serialNumber")?;
    let _signature = tbs_reader.read_expected(0x30, "tbs signatureAlgorithm")?;
    let issuer = tbs_reader.read_expected(0x30, "issuer")?;
    let validity = tbs_reader.read_expected(0x30, "validity")?;
    let subject = tbs_reader.read_expected(0x30, "subject")?;
    let subject_public_key_info = tbs_reader.read_expected(0x30, "subjectPublicKeyInfo")?;

    let serial_hex = normalize_hex_upper(serial.content);
    let issuer_name = parse_x509_name(issuer.content)?;
    let subject_name = parse_x509_name(subject.content)?;
    let (not_before, not_after) = parse_validity(validity.content)?;
    let (public_key_algorithm, public_key) =
        parse_subject_public_key(subject_public_key_info.content)?;

    Ok(ParsedCertificate {
        der: cert_sequence.full.to_vec(),
        subject: subject_name,
        issuer: issuer_name,
        serial_hex,
        not_before,
        not_after,
        public_key_algorithm,
        public_key_spki_der: subject_public_key_info.full.to_vec(),
        public_key,
    })
}

fn parse_pem_cert(cert_bytes: &[u8]) -> Result<Vec<u8>> {
    let text =
        std::str::from_utf8(cert_bytes).context("certificate PEM is not valid UTF-8 text")?;
    let begin_marker = "-----BEGIN CERTIFICATE-----";
    let end_marker = "-----END CERTIFICATE-----";

    let begin = text
        .find(begin_marker)
        .ok_or_else(|| anyhow!("PEM begin marker not found"))?;
    let after_begin = begin + begin_marker.len();
    let tail = &text[after_begin..];
    let end_rel = tail
        .find(end_marker)
        .ok_or_else(|| anyhow!("PEM end marker not found"))?;

    let body = &tail[..end_rel];
    let base64_body = body.lines().map(str::trim).collect::<String>();
    BASE64_STANDARD
        .decode(base64_body)
        .context("certificate PEM body is not valid base64")
}

fn parse_x509_name(content: &[u8]) -> Result<Vec<NameEntry>> {
    let mut reader = DerReader::new(content);
    let mut entries = Vec::new();

    while !reader.is_end() {
        let rdn_set = reader.read_expected(0x31, "RDN set")?;
        let mut set_reader = DerReader::new(rdn_set.content);

        while !set_reader.is_end() {
            let atv = set_reader.read_expected(0x30, "attribute")?;
            let mut atv_reader = DerReader::new(atv.content);
            let oid_el = atv_reader.read_expected(0x06, "attribute OID")?;
            let value_el = atv_reader.read_element()?;

            let oid = decode_oid(oid_el.content)?;
            let short_name = oid_short_name(&oid);
            let value = decode_asn1_string(value_el.tag, value_el.content);

            entries.push(NameEntry {
                oid,
                short_name: short_name.to_string(),
                value,
            });
        }
    }

    Ok(entries)
}

fn parse_validity(content: &[u8]) -> Result<(String, String)> {
    let mut reader = DerReader::new(content);
    let not_before = reader.read_element()?;
    let not_after = reader.read_element()?;

    let not_before_text = format_asn1_time(not_before.tag, not_before.content);
    let not_after_text = format_asn1_time(not_after.tag, not_after.content);

    Ok((not_before_text, not_after_text))
}

fn parse_subject_public_key(content: &[u8]) -> Result<(PublicKeyAlgorithm, Option<Sm2PublicKey>)> {
    let mut reader = DerReader::new(content);
    let algorithm = reader.read_expected(0x30, "AlgorithmIdentifier")?;
    let subject_public_key = reader.read_expected(0x03, "subjectPublicKey BIT STRING")?;

    let mut algorithm_reader = DerReader::new(algorithm.content);
    let algorithm_oid = decode_oid(
        algorithm_reader
            .read_expected(0x06, "algorithm OID")?
            .content,
    )?;

    let parameter_oid = if !algorithm_reader.is_end() {
        let parameter = algorithm_reader.read_element()?;
        if parameter.tag == 0x06 {
            Some(decode_oid(parameter.content)?)
        } else {
            None
        }
    } else {
        None
    };

    let public_key_algorithm = if algorithm_oid == OID_EC_PUBLIC_KEY {
        if parameter_oid.as_deref() == Some(OID_SM2P256V1) {
            PublicKeyAlgorithm::Sm2
        } else {
            PublicKeyAlgorithm::Ec
        }
    } else if algorithm_oid == OID_RSA_ENCRYPTION {
        PublicKeyAlgorithm::Rsa
    } else {
        PublicKeyAlgorithm::Unknown(algorithm_oid)
    };

    let public_key = parse_ec_public_key_point(subject_public_key.content)?;
    Ok((public_key_algorithm, public_key))
}

fn parse_ec_public_key_point(bit_string_content: &[u8]) -> Result<Option<Sm2PublicKey>> {
    if bit_string_content.is_empty() {
        return Ok(None);
    }

    let unused_bits = bit_string_content[0];
    if unused_bits != 0 {
        bail!("unsupported BIT STRING with non-zero unused bits");
    }

    let point = &bit_string_content[1..];
    if point.is_empty() {
        return Ok(None);
    }

    if point[0] != 0x04 {
        return Ok(None);
    }
    if point.len() != 65 {
        bail!("unsupported EC public key point length: {}", point.len());
    }

    let x = BigUint::from_bytes_be(&point[1..33]);
    let y = BigUint::from_bytes_be(&point[33..65]);
    Ok(Some(Sm2PublicKey { x, y }))
}

fn detect_cert_file_encoding(cert_bytes: &[u8]) -> CertFileEncoding {
    if let Ok(text) = std::str::from_utf8(cert_bytes) {
        if text.contains("-----BEGIN CERTIFICATE-----") {
            return CertFileEncoding::PemText;
        }
    }

    CertFileEncoding::DerBinary
}

fn x509_name_to_compact_text(name: &[NameEntry]) -> String {
    if name.is_empty() {
        return "(empty)".to_string();
    }

    name.iter()
        .map(|entry| format!("{}={}", entry.short_name, entry.value))
        .collect::<Vec<_>>()
        .join(", ")
}

fn oid_short_name(oid: &str) -> &'static str {
    match oid {
        "2.5.4.3" => "CN",
        "2.5.4.6" => "C",
        "2.5.4.7" => "L",
        "2.5.4.8" => "ST",
        "2.5.4.10" => "O",
        "2.5.4.11" => "OU",
        "2.5.4.5" => "SERIALNUMBER",
        "2.5.4.9" => "STREET",
        "1.2.840.113549.1.9.1" => "emailAddress",
        _ => "UNKNOWN",
    }
}

fn decode_oid(bytes: &[u8]) -> Result<String> {
    if bytes.is_empty() {
        bail!("OID content is empty");
    }

    let first = bytes[0];
    let mut components = vec![(first / 40) as u32, (first % 40) as u32];

    let mut value: u32 = 0;
    for byte in &bytes[1..] {
        value = (value << 7) | ((byte & 0x7F) as u32);
        if byte & 0x80 == 0 {
            components.push(value);
            value = 0;
        }
    }

    if value != 0 {
        bail!("malformed OID with unterminated base128 segment");
    }

    Ok(components
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join("."))
}

fn decode_asn1_string(tag: u8, bytes: &[u8]) -> String {
    let decoded = match tag {
        0x0C | 0x13 | 0x16 | 0x14 | 0x12 | 0x1A => std::str::from_utf8(bytes)
            .map(|s| s.trim().to_string())
            .ok(),
        0x1E => decode_bmp_string(bytes),
        0x1C => decode_universal_string(bytes),
        _ => None,
    };

    decoded.unwrap_or_else(|| BASE64_STANDARD.encode(bytes))
}

fn decode_bmp_string(bytes: &[u8]) -> Option<String> {
    if bytes.len() % 2 != 0 {
        return None;
    }

    let mut out = String::new();
    for chunk in bytes.chunks_exact(2) {
        let value = u16::from_be_bytes([chunk[0], chunk[1]]) as u32;
        out.push(char::from_u32(value)?);
    }
    Some(out.trim().to_string())
}

fn decode_universal_string(bytes: &[u8]) -> Option<String> {
    if bytes.len() % 4 != 0 {
        return None;
    }

    let mut out = String::new();
    for chunk in bytes.chunks_exact(4) {
        let value = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        out.push(char::from_u32(value)?);
    }
    Some(out.trim().to_string())
}

fn format_asn1_time(tag: u8, bytes: &[u8]) -> String {
    let raw = String::from_utf8_lossy(bytes).trim().to_string();

    match tag {
        0x17 => format_utctime(&raw),
        0x18 => format_generalized_time(&raw),
        _ => raw,
    }
}

fn format_utctime(raw: &str) -> String {
    if raw.len() < 13 || !raw.ends_with('Z') {
        return raw.to_string();
    }

    let yy = &raw[0..2];
    let year = match yy.parse::<u8>() {
        Ok(v) if v >= 50 => format!("19{yy}"),
        Ok(_) => format!("20{yy}"),
        Err(_) => return raw.to_string(),
    };

    format_time_parts(
        &year,
        &raw[2..4],
        &raw[4..6],
        &raw[6..8],
        &raw[8..10],
        &raw[10..12],
    )
    .unwrap_or_else(|| raw.to_string())
}

fn format_generalized_time(raw: &str) -> String {
    if raw.len() < 15 || !raw.ends_with('Z') {
        return raw.to_string();
    }

    format_time_parts(
        &raw[0..4],
        &raw[4..6],
        &raw[6..8],
        &raw[8..10],
        &raw[10..12],
        &raw[12..14],
    )
    .unwrap_or_else(|| raw.to_string())
}

fn format_time_parts(
    year: &str,
    month: &str,
    day: &str,
    hour: &str,
    minute: &str,
    second: &str,
) -> Option<String> {
    Some(format!("{year}-{month}-{day} {hour}:{minute}:{second} UTC"))
}

fn pem_encode_block(label: &str, der: &[u8]) -> String {
    let encoded = BASE64_STANDARD.encode(der);
    let mut out = String::new();
    out.push_str("-----BEGIN ");
    out.push_str(label);
    out.push_str("-----\n");

    for chunk in encoded.as_bytes().chunks(64) {
        out.push_str(&String::from_utf8_lossy(chunk));
        out.push('\n');
    }

    out.push_str("-----END ");
    out.push_str(label);
    out.push_str("-----\n");
    out
}

fn normalize_hex_upper(bytes: &[u8]) -> String {
    let mut trimmed = bytes;
    while trimmed.len() > 1 && trimmed[0] == 0 {
        trimmed = &trimmed[1..];
    }
    hex::encode_upper(trimmed)
}

fn generator_point() -> EcPoint {
    let curve = sm2_curve();
    EcPoint {
        x: curve.gx.clone(),
        y: curve.gy.clone(),
    }
}

fn point_add(p: Option<&EcPoint>, q: Option<&EcPoint>) -> Option<EcPoint> {
    match (p, q) {
        (None, None) => None,
        (Some(point), None) | (None, Some(point)) => Some(point.clone()),
        (Some(p), Some(q)) => {
            let curve = sm2_curve();
            let modulus = &curve.p;

            if p.x == q.x {
                let y_sum = mod_add(&p.y, &q.y, modulus);
                if y_sum.is_zero() {
                    return None;
                }
                return point_double(p);
            }

            let numerator = mod_sub(&q.y, &p.y, modulus);
            let denominator = mod_sub(&q.x, &p.x, modulus);
            let inv = mod_inv(&denominator, modulus)?;
            let lambda = mod_mul(&numerator, &inv, modulus);

            let lambda_sq = mod_mul(&lambda, &lambda, modulus);
            let x3 = mod_sub(&mod_sub(&lambda_sq, &p.x, modulus), &q.x, modulus);
            let y3 = mod_sub(
                &mod_mul(&lambda, &mod_sub(&p.x, &x3, modulus), modulus),
                &p.y,
                modulus,
            );

            Some(EcPoint { x: x3, y: y3 })
        }
    }
}

fn point_double(p: &EcPoint) -> Option<EcPoint> {
    let curve = sm2_curve();
    let modulus = &curve.p;

    if p.y.is_zero() {
        return None;
    }

    let three = BigUint::from(3u8);
    let two = BigUint::from(2u8);

    let x_sq = mod_mul(&p.x, &p.x, modulus);
    let numerator = mod_add(&mod_mul(&three, &x_sq, modulus), &curve.a, modulus);
    let denominator = mod_mul(&two, &p.y, modulus);
    let inv = mod_inv(&denominator, modulus)?;
    let lambda = mod_mul(&numerator, &inv, modulus);

    let lambda_sq = mod_mul(&lambda, &lambda, modulus);
    let x3 = mod_sub(&lambda_sq, &mod_mul(&two, &p.x, modulus), modulus);
    let y3 = mod_sub(
        &mod_mul(&lambda, &mod_sub(&p.x, &x3, modulus), modulus),
        &p.y,
        modulus,
    );

    Some(EcPoint { x: x3, y: y3 })
}

fn scalar_mul(k: &BigUint, point: &EcPoint) -> Option<EcPoint> {
    if k.is_zero() {
        return None;
    }

    let mut result: Option<EcPoint> = None;
    let mut addend = Some(point.clone());
    let mut scalar = k.clone();

    while !scalar.is_zero() {
        if (&scalar & BigUint::one()) == BigUint::one() {
            result = point_add(result.as_ref(), addend.as_ref());
        }
        addend = match addend.as_ref() {
            Some(current) => point_double(current),
            None => None,
        };
        scalar >>= 1;
    }

    result
}

fn mod_add(a: &BigUint, b: &BigUint, modulus: &BigUint) -> BigUint {
    (a + b) % modulus
}

fn mod_sub(a: &BigUint, b: &BigUint, modulus: &BigUint) -> BigUint {
    if a >= b {
        (a - b) % modulus
    } else {
        (modulus - ((b - a) % modulus)) % modulus
    }
}

fn mod_mul(a: &BigUint, b: &BigUint, modulus: &BigUint) -> BigUint {
    (a * b) % modulus
}

fn mod_inv(a: &BigUint, modulus: &BigUint) -> Option<BigUint> {
    let mut t = BigInt::zero();
    let mut new_t = BigInt::one();

    let mut r = BigInt::from_biguint(Sign::Plus, modulus.clone());
    let mut new_r = BigInt::from_biguint(Sign::Plus, a.clone() % modulus);

    while !new_r.is_zero() {
        let quotient = &r / &new_r;

        let temp_t = &t - &quotient * &new_t;
        t = new_t;
        new_t = temp_t;

        let temp_r = &r - &quotient * &new_r;
        r = new_r;
        new_r = temp_r;
    }

    if r != BigInt::one() {
        return None;
    }

    if t.is_negative() {
        t += BigInt::from_biguint(Sign::Plus, modulus.clone());
    }

    t.to_biguint()
}

fn derive_deterministic_k(d: &BigUint, e: &BigUint, counter: u32, n: &BigUint) -> BigUint {
    let mut input = Vec::with_capacity(32 + 32 + 4);
    input.extend_from_slice(&to_fixed_32_be(d));
    input.extend_from_slice(&to_fixed_32_be(e));
    input.extend_from_slice(&counter.to_be_bytes());

    let digest = sm3_hash(&input);
    let n_minus_one = n - BigUint::one();
    (BigUint::from_bytes_be(&digest) % n_minus_one) + BigUint::one()
}

fn sm2_message_digest(message: &[u8], public_key: &Sm2PublicKey) -> [u8; 32] {
    let za = sm2_za(public_key);
    let mut data = Vec::with_capacity(za.len() + message.len());
    data.extend_from_slice(&za);
    data.extend_from_slice(message);
    sm3_hash(&data)
}

fn sm2_za(public_key: &Sm2PublicKey) -> [u8; 32] {
    let curve = sm2_curve();
    let mut input = Vec::new();

    let entla_bits = (SM2_DEFAULT_ID.len() * 8) as u16;
    input.extend_from_slice(&entla_bits.to_be_bytes());
    input.extend_from_slice(SM2_DEFAULT_ID);

    input.extend_from_slice(&to_fixed_32_be(&curve.a));
    input.extend_from_slice(&to_fixed_32_be(&curve.b));
    input.extend_from_slice(&to_fixed_32_be(&curve.gx));
    input.extend_from_slice(&to_fixed_32_be(&curve.gy));
    input.extend_from_slice(&to_fixed_32_be(&public_key.x));
    input.extend_from_slice(&to_fixed_32_be(&public_key.y));

    sm3_hash(&input)
}

fn to_fixed_32_be(value: &BigUint) -> [u8; 32] {
    let bytes = value.to_bytes_be();
    let mut out = [0u8; 32];

    if bytes.len() >= 32 {
        out.copy_from_slice(&bytes[bytes.len() - 32..]);
    } else {
        out[32 - bytes.len()..].copy_from_slice(&bytes);
    }

    out
}

fn encode_signature_der(r: &BigUint, s: &BigUint) -> Vec<u8> {
    let r_der = encode_der_integer(r);
    let s_der = encode_der_integer(s);

    let mut sequence = Vec::with_capacity(2 + r_der.len() + s_der.len());
    sequence.push(0x30);
    sequence.extend_from_slice(&encode_der_length(r_der.len() + s_der.len()));
    sequence.extend_from_slice(&r_der);
    sequence.extend_from_slice(&s_der);
    sequence
}

fn decode_signature_der(signature_der: &[u8]) -> Result<(BigUint, BigUint)> {
    let mut reader = DerReader::new(signature_der);
    let seq = reader.read_expected(0x30, "signature sequence")?;
    if !reader.is_end() {
        bail!("trailing bytes found after signature DER sequence");
    }

    let mut seq_reader = DerReader::new(seq.content);
    let r = seq_reader.read_expected(0x02, "signature r")?;
    let s = seq_reader.read_expected(0x02, "signature s")?;

    let r = decode_der_integer(r.content)?;
    let s = decode_der_integer(s.content)?;

    Ok((r, s))
}

fn encode_der_integer(value: &BigUint) -> Vec<u8> {
    let mut bytes = value.to_bytes_be();
    if bytes.is_empty() {
        bytes.push(0);
    }
    while bytes.len() > 1 && bytes[0] == 0 {
        bytes.remove(0);
    }
    if bytes[0] & 0x80 != 0 {
        bytes.insert(0, 0);
    }

    let mut out = Vec::with_capacity(2 + bytes.len());
    out.push(0x02);
    out.extend_from_slice(&encode_der_length(bytes.len()));
    out.extend_from_slice(&bytes);
    out
}

fn decode_der_integer(content: &[u8]) -> Result<BigUint> {
    if content.is_empty() {
        bail!("DER INTEGER content is empty");
    }

    let bytes = if content.len() > 1 && content[0] == 0 {
        &content[1..]
    } else {
        content
    };

    Ok(BigUint::from_bytes_be(bytes))
}

fn encode_der_length(len: usize) -> Vec<u8> {
    if len < 0x80 {
        return vec![len as u8];
    }

    let mut bytes = Vec::new();
    let mut value = len;
    while value > 0 {
        bytes.push((value & 0xFF) as u8);
        value >>= 8;
    }
    bytes.reverse();

    let mut out = Vec::with_capacity(1 + bytes.len());
    out.push(0x80 | (bytes.len() as u8));
    out.extend_from_slice(&bytes);
    out
}

fn parse_hex_biguint(hex_value: &str) -> BigUint {
    BigUint::parse_bytes(hex_value.as_bytes(), 16)
        .expect("hardcoded SM2 curve parameter must be valid hex")
}

fn sm3_hash(data: &[u8]) -> [u8; 32] {
    const IV: [u32; 8] = [
        0x7380_166F,
        0x4914_B2B9,
        0x1724_42D7,
        0xDA8A_0600,
        0xA96F_30BC,
        0x1631_38AA,
        0xE38D_EE4D,
        0xB0FB_0E4E,
    ];

    let mut state = IV;
    let mut message = data.to_vec();
    let bit_len = (message.len() as u64).wrapping_mul(8);

    message.push(0x80);
    while (message.len() + 8) % 64 != 0 {
        message.push(0);
    }
    message.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in message.chunks_exact(64) {
        sm3_compress(&mut state, chunk);
    }

    let mut output = [0u8; 32];
    for (i, word) in state.iter().enumerate() {
        output[i * 4..(i + 1) * 4].copy_from_slice(&word.to_be_bytes());
    }
    output
}

fn sm3_compress(state: &mut [u32; 8], block: &[u8]) {
    let mut w = [0u32; 68];
    let mut w1 = [0u32; 64];

    for (i, chunk) in block.chunks_exact(4).enumerate().take(16) {
        w[i] = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
    }

    for j in 16..68 {
        let x = w[j - 16] ^ w[j - 9] ^ w[j - 3].rotate_left(15);
        w[j] = p1(x) ^ w[j - 13].rotate_left(7) ^ w[j - 6];
    }

    for j in 0..64 {
        w1[j] = w[j] ^ w[j + 4];
    }

    let mut a = state[0];
    let mut b = state[1];
    let mut c = state[2];
    let mut d = state[3];
    let mut e = state[4];
    let mut f = state[5];
    let mut g = state[6];
    let mut h = state[7];

    for j in 0..64 {
        let tj: u32 = if j < 16 { 0x79CC_4519 } else { 0x7A87_9D8A };
        let ss1 = a
            .rotate_left(12)
            .wrapping_add(e)
            .wrapping_add(tj.rotate_left(j as u32))
            .rotate_left(7);
        let ss2 = ss1 ^ a.rotate_left(12);

        let tt1 = ff(a, b, c, j)
            .wrapping_add(d)
            .wrapping_add(ss2)
            .wrapping_add(w1[j]);
        let tt2 = gg(e, f, g, j)
            .wrapping_add(h)
            .wrapping_add(ss1)
            .wrapping_add(w[j]);

        d = c;
        c = b.rotate_left(9);
        b = a;
        a = tt1;

        h = g;
        g = f.rotate_left(19);
        f = e;
        e = p0(tt2);
    }

    state[0] ^= a;
    state[1] ^= b;
    state[2] ^= c;
    state[3] ^= d;
    state[4] ^= e;
    state[5] ^= f;
    state[6] ^= g;
    state[7] ^= h;
}

fn ff(x: u32, y: u32, z: u32, j: usize) -> u32 {
    if j < 16 {
        x ^ y ^ z
    } else {
        (x & y) | (x & z) | (y & z)
    }
}

fn gg(x: u32, y: u32, z: u32, j: usize) -> u32 {
    if j < 16 {
        x ^ y ^ z
    } else {
        (x & y) | ((!x) & z)
    }
}

fn p0(x: u32) -> u32 {
    x ^ x.rotate_left(9) ^ x.rotate_left(17)
}

fn p1(x: u32) -> u32 {
    x ^ x.rotate_left(15) ^ x.rotate_left(23)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{
        check_customer_cert_private_key_match, inspect_certificate_summary, load_sign_material,
        sm3_hash,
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

    #[test]
    fn sm3_abc_vector() {
        let digest = sm3_hash(b"abc");
        assert_eq!(
            hex::encode(digest),
            "66c7f0f462eeedd9d1f2d46bdc10e4e24167c4875cf2f7a2297da02b8f4ba8e0"
        );
    }
}
