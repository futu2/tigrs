use std::{collections::BTreeMap, fs, process::Command, time::Duration};

use anyhow::{Context as _, Result, anyhow, bail};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64_STANDARD};
use reqwest::blocking::Client;
use serde_json::Value;
use url::form_urlencoded;

use crate::{
    logger,
    model::{AppConfig, ConnectionCheckOutput, ExecutionOutput, RequestForm},
};

use super::crypto::{
    SignMaterial, build_signed_form, load_sign_material, validate_response_msg_id,
    verify_response_signature,
};

#[derive(Clone, Copy)]
enum TlsBackend {
    Rustls,
    Native,
}

impl TlsBackend {
    fn label(self) -> &'static str {
        match self {
            Self::Rustls => "rustls",
            Self::Native => "native-tls",
        }
    }
}

#[derive(Clone, Copy)]
enum ClientAuthMode {
    WithIdentity,
    WithoutIdentity,
}

impl ClientAuthMode {
    fn label(self) -> &'static str {
        match self {
            Self::WithIdentity => "with-client-cert",
            Self::WithoutIdentity => "without-client-cert",
        }
    }
}

#[derive(Clone, Copy)]
enum TlsProfile {
    Default,
    Tls12Only,
}

impl TlsProfile {
    fn label(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Tls12Only => "tls1.2-only",
        }
    }
}

#[derive(Clone, Copy)]
enum CurlProfile {
    Default,
    Tls12Only,
    Http11Only,
    Tls12AndHttp11,
}

impl CurlProfile {
    fn label(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Tls12Only => "tls1.2-only",
            Self::Http11Only => "http1.1-only",
            Self::Tls12AndHttp11 => "tls1.2-http1.1",
        }
    }
}

#[derive(Debug)]
struct TransportResponse {
    status_line: String,
    headers: String,
    body: String,
}

pub(crate) fn test_server_connection(
    config: AppConfig,
    timeout_ms: u64,
) -> Result<ConnectionCheckOutput> {
    let base_url_raw = config.base_url.trim().to_string();
    logger::info(format!(
        "connection check start base_url={} timeout_ms={}",
        base_url_raw, timeout_ms
    ));

    let result = (|| -> Result<ConnectionCheckOutput> {
        let probe_url = normalize_base_url_for_probe(&config.base_url)?;
        let (transport_label, response) =
            send_connection_probe_with_transport_fallback(timeout_ms, &probe_url)?;

        let status_line = response.status_line;
        let response_headers = response.headers;
        let details = format!("Probe URL: {probe_url}\nTransport: {transport_label}");

        Ok(ConnectionCheckOutput {
            status_line,
            response_headers,
            details,
        })
    })();

    match &result {
        Ok(output) => logger::info(format!(
            "connection check completed base_url={} status={}",
            base_url_raw, output.status_line
        )),
        Err(err) => logger::error(format!(
            "connection check failed base_url={} error={:#}",
            base_url_raw, err
        )),
    }

    result
}

pub(crate) fn execute_signed_request(
    config: AppConfig,
    request_form: RequestForm,
    timeout_ms: u64,
) -> Result<ExecutionOutput> {
    let endpoint_raw = request_form.endpoint.trim().to_string();
    logger::info(format!(
        "api test start endpoint_raw={} base_url={} timeout_ms={}",
        endpoint_raw,
        config.base_url.trim(),
        timeout_ms
    ));

    let result = (|| -> Result<ExecutionOutput> {
        let endpoint = normalize_endpoint(&request_form.endpoint)?;
        logger::info(format!("endpoint normalized endpoint={endpoint}"));

        let biz_content: Value = serde_json::from_str(request_form.biz_content_json.trim())
            .context("biz_content must be valid JSON")?;
        logger::info("biz_content parsed");

        let sign_material = load_sign_material(&config)?;
        let signed_payload = build_signed_form(&config, &sign_material, &endpoint, &biz_content)?;
        let request_msg_id = signed_payload.msg_id.clone();
        logger::info(format!("request signed msg_id={request_msg_id}"));

        let encoded_body = encode_form_body(&signed_payload.signed_form);
        let request_url = build_request_url(&config.base_url, &endpoint);
        let request_preview = format!(
            "POST {request_url}\n\nmsg_id:\n{request_msg_id}\n\nmessage_to_sign:\n{}\n\nencoded_form_body:\n{encoded_body}",
            signed_payload.message_to_sign
        );

        logger::info(format!(
            "sending request msg_id={} url={} body_size_bytes={}",
            request_msg_id,
            request_url,
            encoded_body.len()
        ));

        let response = match send_request_with_transport_fallback(
            &sign_material,
            &request_url,
            &encoded_body,
            &request_msg_id,
            timeout_ms,
        ) {
            Ok(response) => response,
            Err(err) => {
                logger::error(format!(
                    "request transport failed msg_id={} error={:#}",
                    request_msg_id, err
                ));
                return Ok(ExecutionOutput {
                    status_line: "Request failed".to_string(),
                    response_headers: String::new(),
                    response_body: String::new(),
                    request_preview,
                    signature_feedback: "not checked".to_string(),
                    friendly_error: format!("Failed to send request after signing: {err:#}"),
                });
            }
        };

        let status_line = response.status_line;
        logger::info(format!(
            "response received msg_id={} status={}",
            request_msg_id, status_line
        ));

        let response_headers = response.headers;
        let raw_body = response.body;

        let response_msg_id_warning = match validate_response_msg_id(&raw_body, &request_msg_id) {
            Ok(()) => {
                logger::info(format!("response msg_id matched msg_id={request_msg_id}"));
                None
            }
            Err(err) => {
                logger::warn(format!(
                    "response msg_id validation failed expected_msg_id={} error={:#}",
                    request_msg_id, err
                ));
                Some(format!(
                    "Response msg_id validation failed: {err:#}. Signed request preview is still available for troubleshooting."
                ))
            }
        };

        let response_body = prettify_json(&raw_body);
        let mut friendly_error = detect_api_error(&raw_body);
        if let Some(msg_id_warning) = response_msg_id_warning {
            if friendly_error.is_empty() {
                friendly_error = msg_id_warning;
            } else {
                friendly_error = format!("{friendly_error}\n{msg_id_warning}");
            }
        }
        if !friendly_error.is_empty() {
            logger::warn(format!(
                "api business error msg_id={} detail={}",
                request_msg_id, friendly_error
            ));
        }

        let signature_feedback =
            match verify_response_signature(&raw_body, sign_material.gateway_public_key.as_ref()) {
                Ok(Some(true)) => {
                    logger::info(format!(
                        "response signature verified msg_id={} result=valid",
                        request_msg_id
                    ));
                    "valid".to_string()
                }
                Ok(Some(false)) => {
                    logger::warn(format!(
                        "response signature verified msg_id={} result=invalid",
                        request_msg_id
                    ));
                    "invalid".to_string()
                }
                Ok(None) => {
                    logger::warn(format!(
                        "response signature not checked msg_id={} reason=no sign or gateway cert",
                        request_msg_id
                    ));
                    "not checked".to_string()
                }
                Err(err) => {
                    logger::error(format!(
                        "response signature verification failed msg_id={} error={:#}",
                        request_msg_id, err
                    ));
                    format!("verify failed: {err:#}")
                }
            };

        Ok(ExecutionOutput {
            status_line,
            response_headers,
            response_body,
            request_preview,
            signature_feedback,
            friendly_error,
        })
    })();

    match &result {
        Ok(output) => logger::info(format!(
            "api test completed endpoint_raw={} status={}",
            endpoint_raw, output.status_line
        )),
        Err(err) => logger::error(format!(
            "api test failed endpoint_raw={} error={:#}",
            endpoint_raw, err
        )),
    }

    result
}

fn send_connection_probe_with_transport_fallback(
    timeout_ms: u64,
    probe_url: &str,
) -> Result<(String, TransportResponse)> {
    match send_connection_probe_with_curl_fallback(timeout_ms, probe_url) {
        Ok(response) => Ok(response),
        Err(curl_err) => {
            let curl_error_text = format!("{curl_err:#}");
            logger::warn(format!(
                "connection check curl transport failed url={} error={} fallback=reqwest",
                probe_url, curl_error_text
            ));

            send_connection_probe_with_reqwest_fallback(timeout_ms, probe_url).map_err(
                |reqwest_err| {
                    anyhow!(
                        "failed to probe {probe_url}: curl failed ({curl_error_text}); reqwest failed ({reqwest_err:#})"
                    )
                },
            )
        }
    }
}

fn send_connection_probe_with_curl_fallback(
    timeout_ms: u64,
    probe_url: &str,
) -> Result<(String, TransportResponse)> {
    let mut attempt_errors = Vec::new();

    for profile in [
        CurlProfile::Default,
        CurlProfile::Tls12Only,
        CurlProfile::Http11Only,
        CurlProfile::Tls12AndHttp11,
    ] {
        logger::info(format!(
            "connection check attempt backend=curl tls_profile={} url={}",
            profile.label(),
            probe_url
        ));

        match send_connection_probe_with_curl_profile(timeout_ms, probe_url, profile) {
            Ok(response) => return Ok((format!("curl {}", profile.label()), response)),
            Err(err) => {
                let err_text = format!("{err:#}");
                logger::warn(format!(
                    "connection check attempt failed backend=curl tls_profile={} url={} error={}",
                    profile.label(),
                    probe_url,
                    err_text
                ));
                attempt_errors.push(format!("curl {}: {}", profile.label(), err_text));
            }
        }
    }

    Err(anyhow!(
        "all curl probe profiles failed; {}",
        attempt_errors.join(" | ")
    ))
}

fn send_connection_probe_with_curl_profile(
    timeout_ms: u64,
    probe_url: &str,
    profile: CurlProfile,
) -> Result<TransportResponse> {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let headers_path = std::env::temp_dir().join(format!(
        "tigrs-curl-probe-headers-{}-{}-{}.txt",
        std::process::id(),
        nonce,
        profile.label()
    ));
    let body_path = std::env::temp_dir().join(format!(
        "tigrs-curl-probe-body-{}-{}-{}.txt",
        std::process::id(),
        nonce,
        profile.label()
    ));
    let timeout_seconds = format!("{:.3}", timeout_ms as f64 / 1_000.0);

    let mut command = Command::new("curl");
    command
        .arg("--silent")
        .arg("--show-error")
        .arg("--location")
        .arg("--request")
        .arg("GET")
        .arg("--connect-timeout")
        .arg(&timeout_seconds)
        .arg("--max-time")
        .arg(&timeout_seconds)
        .arg("--dump-header")
        .arg(&headers_path)
        .arg("--output")
        .arg(&body_path);

    match profile {
        CurlProfile::Default => {}
        CurlProfile::Tls12Only => {
            command.arg("--tlsv1.2");
        }
        CurlProfile::Http11Only => {
            command.arg("--http1.1");
        }
        CurlProfile::Tls12AndHttp11 => {
            command.arg("--tlsv1.2").arg("--http1.1");
        }
    }

    command.arg(probe_url);

    let output = command.output().context("failed to execute curl command")?;

    let headers_raw = fs::read_to_string(&headers_path).unwrap_or_default();
    let _ = fs::remove_file(&headers_path);
    let _ = fs::remove_file(&body_path);

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!(
            "curl exited with status {:?}: {}",
            output.status.code(),
            stderr.trim()
        );
    }

    let final_header_block = extract_final_header_block(&headers_raw);
    let status_line = parse_status_line(&final_header_block);

    Ok(TransportResponse {
        status_line,
        headers: final_header_block,
        body: String::new(),
    })
}

fn send_connection_probe_with_reqwest_fallback(
    timeout_ms: u64,
    probe_url: &str,
) -> Result<(String, TransportResponse)> {
    let mut attempt_errors = Vec::new();

    for backend in [TlsBackend::Rustls, TlsBackend::Native] {
        for tls_profile in [TlsProfile::Default, TlsProfile::Tls12Only] {
            logger::info(format!(
                "connection check attempt backend={} tls_profile={} url={}",
                backend.label(),
                tls_profile.label(),
                probe_url
            ));

            let client =
                match build_probe_client(timeout_ms, backend, tls_profile).with_context(|| {
                    format!(
                        "failed to build probe client (backend={}, tls_profile={})",
                        backend.label(),
                        tls_profile.label()
                    )
                }) {
                    Ok(client) => client,
                    Err(err) => {
                        let err_text = format!("{err:#}");
                        attempt_errors.push(format!(
                            "{} {} build-client: {}",
                            backend.label(),
                            tls_profile.label(),
                            err_text
                        ));
                        continue;
                    }
                };

            for method in [reqwest::Method::HEAD, reqwest::Method::GET] {
                match client.request(method.clone(), probe_url).send() {
                    Ok(response) => {
                        let status = response.status();
                        let status_line = format!(
                            "{} {}",
                            status.as_u16(),
                            status.canonical_reason().unwrap_or("Unknown Status")
                        );
                        let headers = format_headers(response.headers());

                        return Ok((
                            format!(
                                "reqwest {} {} {}",
                                backend.label(),
                                tls_profile.label(),
                                method.as_str()
                            ),
                            TransportResponse {
                                status_line,
                                headers,
                                body: String::new(),
                            },
                        ));
                    }
                    Err(err) => {
                        let err_text = format!("{err:#}");
                        attempt_errors.push(format!(
                            "{} {} {}: {}",
                            backend.label(),
                            tls_profile.label(),
                            method.as_str(),
                            err_text
                        ));
                    }
                }
            }
        }
    }

    Err(anyhow!(
        "all reqwest probe attempts failed; {}",
        attempt_errors.join(" | ")
    ))
}

fn send_request_with_transport_fallback(
    sign_material: &SignMaterial,
    request_url: &str,
    encoded_body: &str,
    msg_id: &str,
    timeout_ms: u64,
) -> Result<TransportResponse> {
    match send_request_with_curl_fallback(timeout_ms, request_url, encoded_body, msg_id) {
        Ok(response) => Ok(response),
        Err(curl_err) => {
            let curl_error_text = format!("{curl_err:#}");
            logger::warn(format!(
                "curl transport failed msg_id={} error={} fallback=reqwest",
                msg_id, curl_error_text
            ));

            send_request_with_reqwest_fallback(
                timeout_ms,
                sign_material,
                request_url,
                encoded_body,
                msg_id,
            )
            .map_err(|reqwest_err| {
                anyhow!(
                    "failed to send request to {request_url}: curl failed ({curl_error_text}); reqwest failed ({reqwest_err:#})"
                )
            })
        }
    }
}

fn send_request_with_reqwest_fallback(
    timeout_ms: u64,
    sign_material: &SignMaterial,
    request_url: &str,
    encoded_body: &str,
    msg_id: &str,
) -> Result<TransportResponse> {
    let mut attempt_errors = Vec::new();

    for backend in [TlsBackend::Rustls, TlsBackend::Native] {
        for auth_mode in [
            ClientAuthMode::WithIdentity,
            ClientAuthMode::WithoutIdentity,
        ] {
            for tls_profile in [TlsProfile::Default, TlsProfile::Tls12Only] {
                logger::info(format!(
                    "request attempt msg_id={} backend={} auth_mode={} tls_profile={}",
                    msg_id,
                    backend.label(),
                    auth_mode.label(),
                    tls_profile.label()
                ));

                let client = match build_client(
                    timeout_ms,
                    backend,
                    sign_material,
                    auth_mode,
                    tls_profile,
                )
                .with_context(|| {
                    format!(
                        "failed to build HTTP client (backend={}, auth_mode={}, tls_profile={})",
                        backend.label(),
                        auth_mode.label(),
                        tls_profile.label()
                    )
                }) {
                    Ok(client) => client,
                    Err(err) => {
                        let err_text = format!("{err:#}");
                        logger::warn(format!(
                            "request attempt failed msg_id={} backend={} auth_mode={} tls_profile={} phase=build-client error={}",
                            msg_id,
                            backend.label(),
                            auth_mode.label(),
                            tls_profile.label(),
                            err_text
                        ));
                        attempt_errors.push(format!(
                            "{} {} {} build-client: {}",
                            backend.label(),
                            auth_mode.label(),
                            tls_profile.label(),
                            err_text
                        ));
                        continue;
                    }
                };

                match client
                    .post(request_url)
                    .header(
                        reqwest::header::CONTENT_TYPE,
                        "application/x-www-form-urlencoded; charset=UTF-8",
                    )
                    .body(encoded_body.to_string())
                    .send()
                {
                    Ok(response) => {
                        let status = response.status();
                        let status_line = format!(
                            "{} {}",
                            status.as_u16(),
                            status.canonical_reason().unwrap_or("Unknown Status")
                        );
                        let headers = format_headers(response.headers());
                        let body_bytes = response
                            .bytes()
                            .context("failed to read response body bytes")?;
                        let body =
                            normalize_response_body_for_display(body_bytes.as_ref(), &headers);

                        logger::info(format!(
                            "request attempt success msg_id={} backend={} auth_mode={} tls_profile={}",
                            msg_id,
                            backend.label(),
                            auth_mode.label(),
                            tls_profile.label()
                        ));

                        return Ok(TransportResponse {
                            status_line,
                            headers,
                            body,
                        });
                    }
                    Err(err) => {
                        let err_text = format!("{err:#}");
                        let err_debug = format!("{err:?}");
                        logger::warn(format!(
                            "request attempt failed msg_id={} backend={} auth_mode={} tls_profile={} error={} debug={}",
                            msg_id,
                            backend.label(),
                            auth_mode.label(),
                            tls_profile.label(),
                            err_text,
                            err_debug
                        ));
                        attempt_errors.push(format!(
                            "{} {} {}: {}",
                            backend.label(),
                            auth_mode.label(),
                            tls_profile.label(),
                            err_text
                        ));
                    }
                }
            }
        }
    }

    Err(anyhow!(
        "failed to send request to {request_url}: all TLS backends failed; {}",
        attempt_errors.join(" | ")
    ))
}

fn send_request_with_curl_fallback(
    timeout_ms: u64,
    request_url: &str,
    encoded_body: &str,
    msg_id: &str,
) -> Result<TransportResponse> {
    let mut attempt_errors = Vec::new();

    for profile in [
        CurlProfile::Default,
        CurlProfile::Tls12Only,
        CurlProfile::Http11Only,
        CurlProfile::Tls12AndHttp11,
    ] {
        logger::info(format!(
            "request attempt msg_id={} backend=curl auth_mode=without-client-cert tls_profile={}",
            msg_id,
            profile.label()
        ));

        match send_request_with_curl_profile(timeout_ms, request_url, encoded_body, msg_id, profile)
        {
            Ok(response) => {
                logger::info(format!(
                    "request attempt success msg_id={} backend=curl auth_mode=without-client-cert tls_profile={}",
                    msg_id,
                    profile.label()
                ));
                return Ok(response);
            }
            Err(err) => {
                let err_text = format!("{err:#}");
                logger::warn(format!(
                    "request attempt failed msg_id={} backend=curl auth_mode=without-client-cert tls_profile={} error={}",
                    msg_id,
                    profile.label(),
                    err_text
                ));
                attempt_errors.push(format!("curl {}: {}", profile.label(), err_text));
            }
        }
    }

    Err(anyhow!(
        "all curl profiles failed; {}",
        attempt_errors.join(" | ")
    ))
}

fn send_request_with_curl_profile(
    timeout_ms: u64,
    request_url: &str,
    encoded_body: &str,
    msg_id: &str,
    profile: CurlProfile,
) -> Result<TransportResponse> {
    let headers_path = std::env::temp_dir().join(format!(
        "tigrs-curl-headers-{}-{}.txt",
        msg_id,
        profile.label()
    ));
    let timeout_seconds = format!("{:.3}", timeout_ms as f64 / 1_000.0);

    let mut command = Command::new("curl");
    command
        .arg("--silent")
        .arg("--show-error")
        .arg("--request")
        .arg("POST")
        .arg("--header")
        .arg("Content-Type: application/x-www-form-urlencoded; charset=UTF-8")
        .arg("--data-raw")
        .arg(encoded_body)
        .arg("--connect-timeout")
        .arg(&timeout_seconds)
        .arg("--max-time")
        .arg(&timeout_seconds)
        .arg("--dump-header")
        .arg(&headers_path)
        .arg("--output")
        .arg("-");

    match profile {
        CurlProfile::Default => {}
        CurlProfile::Tls12Only => {
            command.arg("--tlsv1.2");
        }
        CurlProfile::Http11Only => {
            command.arg("--http1.1");
        }
        CurlProfile::Tls12AndHttp11 => {
            command.arg("--tlsv1.2").arg("--http1.1");
        }
    }

    command.arg(request_url);

    let output = command.output().context("failed to execute curl command")?;

    let headers_raw = fs::read_to_string(&headers_path).unwrap_or_default();
    let _ = fs::remove_file(&headers_path);

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!(
            "curl exited with status {:?}: {}",
            output.status.code(),
            stderr.trim()
        );
    }

    let final_header_block = extract_final_header_block(&headers_raw);
    let body = normalize_response_body_for_display(&output.stdout, &final_header_block);
    let status_line = parse_status_line(&final_header_block);

    Ok(TransportResponse {
        status_line,
        headers: final_header_block,
        body,
    })
}

fn extract_final_header_block(headers_raw: &str) -> String {
    let normalized = headers_raw.replace("\r\n", "\n");
    let blocks = normalized.split("\n\n").map(str::trim).collect::<Vec<_>>();
    blocks
        .iter()
        .rev()
        .find(|block| !block.is_empty() && block.starts_with("HTTP/"))
        .map(|block| (*block).to_string())
        .unwrap_or_else(|| headers_raw.trim().to_string())
}

fn parse_status_line(header_block: &str) -> String {
    header_block
        .lines()
        .next()
        .map(|line| {
            let mut parts = line.split_whitespace();
            let _ = parts.next();
            let rest = parts.collect::<Vec<_>>().join(" ");
            if rest.is_empty() {
                "Unknown Status".to_string()
            } else {
                rest
            }
        })
        .unwrap_or_else(|| "Unknown Status".to_string())
}

fn build_probe_client(
    timeout_ms: u64,
    backend: TlsBackend,
    tls_profile: TlsProfile,
) -> Result<Client> {
    let timeout = Duration::from_millis(timeout_ms);
    let base = Client::builder()
        .timeout(timeout)
        .connect_timeout(timeout)
        .http1_only();
    let base = match tls_profile {
        TlsProfile::Default => base,
        TlsProfile::Tls12Only => base
            .tls_version_min(reqwest::tls::Version::TLS_1_2)
            .tls_version_max(reqwest::tls::Version::TLS_1_2),
    };

    let backend_builder = match backend {
        TlsBackend::Rustls => base.tls_backend_rustls(),
        TlsBackend::Native => base.tls_backend_native(),
    };

    backend_builder
        .build()
        .context("failed to build probe HTTP client")
}

fn build_client(
    timeout_ms: u64,
    backend: TlsBackend,
    sign_material: &SignMaterial,
    auth_mode: ClientAuthMode,
    tls_profile: TlsProfile,
) -> Result<Client> {
    let timeout = Duration::from_millis(timeout_ms);
    let base = Client::builder()
        .timeout(timeout)
        .connect_timeout(timeout)
        .http1_only();
    let base = match tls_profile {
        TlsProfile::Default => base,
        TlsProfile::Tls12Only => base
            .tls_version_min(reqwest::tls::Version::TLS_1_2)
            .tls_version_max(reqwest::tls::Version::TLS_1_2),
    };

    let backend_builder = match (backend, auth_mode) {
        (TlsBackend::Rustls, ClientAuthMode::WithIdentity) => {
            let mut identity_pem = Vec::new();
            identity_pem.extend_from_slice(&sign_material.customer_key_pem);
            identity_pem.extend_from_slice(&sign_material.customer_cert_pem);
            let identity = reqwest::Identity::from_pem(&identity_pem)
                .context("failed to build rustls identity from customer cert/key")?;
            base.tls_backend_rustls().identity(identity)
        }
        (TlsBackend::Native, ClientAuthMode::WithIdentity) => {
            let identity = reqwest::Identity::from_pkcs8_pem(
                &sign_material.customer_cert_pem,
                &sign_material.customer_key_pem,
            )
            .context("failed to build native-tls identity from customer cert/key")?;
            base.tls_backend_native().identity(identity)
        }
        (TlsBackend::Rustls, ClientAuthMode::WithoutIdentity) => base.tls_backend_rustls(),
        (TlsBackend::Native, ClientAuthMode::WithoutIdentity) => base.tls_backend_native(),
    };

    backend_builder
        .build()
        .context("failed to build HTTP client")
}

fn normalize_base_url_for_probe(raw: &str) -> Result<String> {
    let base_url = raw.trim();
    if base_url.is_empty() {
        bail!("base_url is empty");
    }

    let mut parsed = url::Url::parse(base_url)
        .context("base_url must be a valid URL, for example https://host")?;
    match parsed.scheme() {
        "http" | "https" => {}
        _ => bail!("base_url must start with http:// or https://"),
    }

    if parsed
        .host_str()
        .map(str::trim)
        .filter(|host| !host.is_empty())
        .is_none()
    {
        bail!("base_url must include host");
    }

    if parsed.path().is_empty() {
        parsed.set_path("/");
    }

    Ok(parsed.to_string())
}

fn normalize_endpoint(raw: &str) -> Result<String> {
    let endpoint = raw.trim();
    if endpoint.is_empty() {
        bail!("endpoint is empty");
    }

    match endpoint.starts_with("http://") || endpoint.starts_with("https://") {
        true => {
            let parsed = url::Url::parse(endpoint).context("endpoint URL is invalid")?;
            let path = parsed.path().trim();
            if path.is_empty() || path == "/" {
                bail!("endpoint URL must include API path, for example /api/mybank/.../V1");
            }
            Ok(path.to_string())
        }
        false => Ok(endpoint
            .strip_prefix('/')
            .map_or_else(|| format!("/{endpoint}"), |_| endpoint.to_string())),
    }
}

fn build_request_url(base_url: &str, endpoint: &str) -> String {
    let left = base_url.trim_end_matches('/');
    let right = endpoint.trim_start_matches('/');
    format!("{left}/{right}")
}

fn encode_form_body(params: &BTreeMap<String, String>) -> String {
    let mut serializer = form_urlencoded::Serializer::new(String::new());
    for (key, value) in params {
        serializer.append_pair(key, value);
    }
    serializer.finish()
}

fn format_headers(headers: &reqwest::header::HeaderMap) -> String {
    headers
        .iter()
        .map(|(name, value)| {
            let value = value.to_str().unwrap_or("<binary>");
            format!("{name}: {value}")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn prettify_json(raw: &str) -> String {
    match serde_json::from_str::<Value>(raw) {
        Ok(value) => serde_json::to_string_pretty(&value).unwrap_or_else(|_| raw.to_string()),
        Err(_) => raw.to_string(),
    }
}

fn normalize_response_body_for_display(body_bytes: &[u8], headers: &str) -> String {
    if body_bytes.is_empty() {
        return String::new();
    }

    let headers_lower = headers.to_ascii_lowercase();
    let header_indicates_binary = headers_lower.contains("application/pdf")
        || headers_lower.contains("application/octet-stream")
        || headers_lower.contains("content-disposition: attachment");

    let text = String::from_utf8_lossy(body_bytes);
    let visible_chars = text
        .chars()
        .filter(|ch| !ch.is_control() || matches!(ch, '\n' | '\r' | '\t'))
        .count();
    let total_chars = text.chars().count().max(1);
    let visible_ratio = visible_chars as f32 / total_chars as f32;
    let looks_binary = header_indicates_binary || visible_ratio < 0.65;

    if looks_binary {
        let preview_len = body_bytes.len().min(512);
        let base64_preview = BASE64_STANDARD.encode(&body_bytes[..preview_len]);
        return format!(
            "Binary response body detected ({} bytes).\n\
             Base64 preview of first {} bytes:\n{}\n\n\
             Tip: EBill download may return file content instead of printable JSON text.",
            body_bytes.len(),
            preview_len,
            base64_preview
        );
    }

    text.into_owned()
}

fn detect_api_error(raw_body: &str) -> String {
    serde_json::from_str::<Value>(raw_body)
        .ok()
        .and_then(|parsed| {
            parsed
                .get("response_biz_content")
                .and_then(|content| {
                    let return_code = content
                        .get("return_code")
                        .and_then(Value::as_i64)
                        .unwrap_or(0);
                    (return_code != 0).then(|| {
                        let return_msg = content
                            .get("return_msg")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        format!("Bank API returned error code {return_code}: {return_msg}")
                    })
                })
                .or_else(|| {
                    parsed
                        .get("return_code")
                        .and_then(Value::as_i64)
                        .and_then(|return_code| {
                            (return_code != 0).then(|| {
                                let return_msg = parsed
                                    .get("return_msg")
                                    .and_then(Value::as_str)
                                    .unwrap_or("");
                                format!("API returned error code {return_code}: {return_msg}")
                            })
                        })
                })
        })
        .unwrap_or_default()
}
