use serde::{Deserialize, Serialize};

pub const DEFAULT_CONFIG_PATH: &str = "./config/config.toml";
pub const DEFAULT_ENDPOINT: &str = "/api/mybank/enterprise/account/qaccbal/V1";
pub const DEFAULT_TIMEOUT_MS: u64 = 10_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub base_url: String,
    pub app_id: String,
    pub sign_type: String,
    pub customer_cert_path: String,
    pub gateway_cert_path: String,
    pub private_key_hex: String,
    pub customer_cis: String,
    pub customer_bank_code: String,
    pub customer_login_id: String,
    pub default_account_no: String,
    pub default_currency: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            base_url: "https://apipcs3.dccnet.com.cn".to_string(),
            app_id: "11000000000000027851".to_string(),
            sign_type: "CA-SM-ICBC".to_string(),
            customer_cert_path: "res/config1/sm20266991.y.1202.cer".to_string(),
            gateway_cert_path: "res/config1/API_GATEWAY_ICBC_SM.cer".to_string(),
            private_key_hex: String::new(),
            customer_cis: String::new(),
            customer_bank_code: "102".to_string(),
            customer_login_id: String::new(),
            default_account_no: String::new(),
            default_currency: "CNY".to_string(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct RequestForm {
    pub endpoint: String,
    pub biz_content_json: String,
}

#[derive(Debug)]
pub struct ExecutionOutput {
    pub status_line: String,
    pub response_headers: String,
    pub response_body: String,
    pub request_preview: String,
    pub signature_feedback: String,
    pub friendly_error: String,
}

#[derive(Debug, Clone)]
pub struct ConnectionCheckOutput {
    pub status_line: String,
    pub response_headers: String,
    pub details: String,
}
