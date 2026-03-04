use super::*;
use rust_i18n::t;

#[derive(Clone, Copy)]
enum CertPathField {
    Config,
    Customer,
    Gateway,
}

impl CertPathField {
    fn prompt_text(self) -> String {
        match self {
            Self::Config => t!("Select config file path").to_string(),
            Self::Customer => t!("Select customer certificate file").to_string(),
            Self::Gateway => t!("Select gateway certificate file").to_string(),
        }
    }

    fn display_name(self) -> String {
        match self {
            Self::Config => t!("config file path").to_string(),
            Self::Customer => t!("customer cert path").to_string(),
            Self::Gateway => t!("gateway cert path").to_string(),
        }
    }
}

impl ApiWorkbench {
    pub(super) fn build_api_forms(
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Vec<ApiForm>, String) {
        let docs = match load_api_docs() {
            Ok(docs) => docs,
            Err(err) => {
                return (
                    Vec::new(),
                    format!("{} {err:#}", t!("Failed to parse API docs in res/api_doc:")),
                );
            }
        };

        let forms = docs
            .into_iter()
            .map(|doc| {
                let fields = doc
                    .fields
                    .iter()
                    .map(|field| ApiFormField {
                        spec: field.clone(),
                        control: Self::build_field_control(field, window, cx),
                    })
                    .collect::<Vec<_>>();

                ApiForm { doc, fields }
            })
            .collect::<Vec<_>>();

        let feedback = t!(
            "Loaded %{count} APIs from res/api_doc with dynamic typed form support.",
            count = forms.len()
        )
        .to_string();
        (forms, feedback)
    }

    pub(super) fn build_field_control(
        field: &ApiField,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> FieldControl {
        let seed = Self::field_seed(field);
        match field.kind {
            ApiFieldKind::DateYmd => {
                let state = cx.new(|cx| DatePickerState::new(window, cx).date_format("%Y%m%d"));
                if let Some(date) = parse_yyyymmdd(&seed) {
                    state.update(cx, |picker, cx| {
                        picker.set_date(date, window, cx);
                    });
                }
                FieldControl::Date(state)
            }
            ApiFieldKind::Number | ApiFieldKind::MoneyFen => {
                let placeholder = match field.kind {
                    ApiFieldKind::MoneyFen
                        if Self::is_transaction_history_cny_amount_field(&field.name) =>
                    {
                        t!("CNY amount (yuan), 0.01 precision").to_string()
                    }
                    ApiFieldKind::MoneyFen => {
                        t!("Amount (supports 12.34 yuan or fen integer)").to_string()
                    }
                    _ => t!("Numeric input").to_string(),
                };
                let state = if field.kind == ApiFieldKind::MoneyFen
                    && Self::is_transaction_history_cny_amount_field(&field.name)
                {
                    cx.new(|cx| {
                        InputState::new(window, cx)
                            .placeholder(placeholder)
                            .validate(|text, _| is_valid_cny_amount_input(text))
                    })
                } else {
                    cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
                };
                if !seed.is_empty() {
                    state.update(cx, |input, cx| {
                        input.set_value(seed.clone(), window, cx);
                    });
                }
                FieldControl::Number(state)
            }
            ApiFieldKind::Text => {
                let state = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Text input")));
                if !seed.is_empty() {
                    state.update(cx, |input, cx| {
                        input.set_value(seed.clone(), window, cx);
                    });
                }
                FieldControl::Text(state)
            }
        }
    }

    pub(super) fn field_seed(field: &ApiField) -> String {
        let now = Local::now();
        let name = field.name.to_lowercase();

        if name == "language" {
            return "zh_CN".to_string();
        }
        if name == "signtime" || name == "sign_time" {
            return now.format("%Y%m%d%H%M%S%3f").to_string();
        }
        if name.ends_with("date") || name.contains("_date") {
            return now.format("%Y%m%d").to_string();
        }
        if name.ends_with("time") || name.contains("_time") {
            return format!(
                "{:02}{:02}{:02}{:03}",
                now.hour(),
                now.minute(),
                now.second(),
                now.timestamp_subsec_millis()
            );
        }
        if name == "f_seq_no" {
            return format!("AUTO{}", now.format("%Y%m%d%H%M%S%3f"));
        }
        if name.ends_with("i_seq_no") || name == "rd/i_seq_no" {
            return "1".to_string();
        }
        if name == "instr_count" || name == "total_num" {
            return "1".to_string();
        }
        if name == "settle_mode" {
            return "0".to_string();
        }
        if name == "confirm_flag" {
            return "1".to_string();
        }

        String::new()
    }

    pub(super) fn selected_api(&self) -> Option<&ApiForm> {
        self.api_forms.get(self.selected_api_ix)
    }

    pub(super) fn selected_api_mut(&mut self) -> Option<&mut ApiForm> {
        self.api_forms.get_mut(self.selected_api_ix)
    }

    pub(super) fn operation_spec(op: BankOperation) -> Option<OperationSpec> {
        OPERATION_SPECS.iter().copied().find(|spec| spec.op == op)
    }

    pub(super) fn active_operation_spec(&self) -> Option<OperationSpec> {
        Self::operation_spec(self.selected_operation)
    }

    pub(super) fn ui_text(&self, en_us: &str) -> String {
        t!(en_us).to_string()
    }

    pub(super) fn operation_label(&self, op: BankOperation) -> String {
        match op {
            BankOperation::Balance => self.ui_text("1) Check Account Balance"),
            BankOperation::PaySubmit => self.ui_text("2) Submit Payment"),
            BankOperation::PayStatus => self.ui_text("3) Query Payment Status"),
            BankOperation::HistoricalBalance => self.ui_text("4) Historical Balance"),
            BankOperation::TransactionHistory => self.ui_text("5) Transaction History"),
            BankOperation::EBillDownload => self.ui_text("6) Download EBill"),
        }
    }

    pub(super) fn operation_description(&self, op: BankOperation) -> String {
        match op {
            BankOperation::Balance => self.ui_text("Query current balance for configured account."),
            BankOperation::PaySubmit => {
                self.ui_text("Submit a transfer from your configured account.")
            }
            BankOperation::PayStatus => {
                self.ui_text("Check status of payment by package serial or platform serial.")
            }
            BankOperation::HistoricalBalance => {
                self.ui_text("Query historical daily balance range for account.")
            }
            BankOperation::TransactionHistory => {
                self.ui_text("Query account transfer records and extract e-bill keys.")
            }
            BankOperation::EBillDownload => {
                self.ui_text("Download e-bill using record-level fields from history.")
            }
        }
    }

    pub(super) fn localize_runtime_text(&self, text: &str) -> String {
        if let Some(rest) = text.strip_prefix("Reachable (") {
            if let Some(status) = rest.strip_suffix(')') {
                return t!("Reachable (%{status})", status = status).to_string();
            }
        }
        t!(text).to_string()
    }

    pub(super) fn field_name_matches(field_name: &str, expected: &str) -> bool {
        let trimmed = field_name.trim();
        if trimmed.eq_ignore_ascii_case(expected) {
            return true;
        }

        trimmed
            .rsplit('/')
            .next()
            .map(|leaf| leaf.eq_ignore_ascii_case(expected))
            .unwrap_or(false)
    }

    pub(super) fn set_selected_field_value_by_name(
        &mut self,
        field_name: &str,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(api) = self.selected_api_mut() else {
            return false;
        };

        for field in &mut api.fields {
            if Self::field_name_matches(&field.spec.name, field_name) {
                set_field_value(field, value, window, cx);
                return true;
            }
        }

        false
    }

    pub(super) fn is_relaxed_ebill_field(field_name: &str) -> bool {
        let key = field_name
            .trim()
            .rsplit('/')
            .next()
            .unwrap_or(field_name)
            .to_ascii_lowercase();
        matches!(
            key.as_str(),
            "area_code" | "net_code" | "teller_no" | "teller_code"
        )
    }

    pub(super) fn is_transaction_history_cny_amount_field(field_name: &str) -> bool {
        let key = field_name
            .trim()
            .rsplit('/')
            .next()
            .unwrap_or(field_name)
            .to_ascii_lowercase();
        matches!(key.as_str(), "min_amount" | "max_amount")
    }

    pub(super) fn is_field_effectively_required(&self, field: &ApiFormField) -> bool {
        if !field.spec.required {
            return false;
        }

        if self.selected_operation == BankOperation::EBillDownload
            && Self::is_relaxed_ebill_field(&field.spec.name)
        {
            return false;
        }

        true
    }

    pub(super) fn read_customer_profile(&self, cx: &App) -> CustomerProfile {
        CustomerProfile {
            cis: self.customer_cis_input.read(cx).value().trim().to_string(),
            bank_code: self
                .customer_bank_code_input
                .read(cx)
                .value()
                .trim()
                .to_string(),
            login_id: self
                .customer_login_id_input
                .read(cx)
                .value()
                .trim()
                .to_string(),
            account_no: self
                .default_account_no_input
                .read(cx)
                .value()
                .trim()
                .to_string(),
            currency: self
                .default_currency_input
                .read(cx)
                .value()
                .trim()
                .to_string(),
        }
    }

    pub(super) fn select_operation(
        &mut self,
        op: BankOperation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected_operation = op;
        let Some(spec) = Self::operation_spec(op) else {
            self.form_feedback = self.ui_text("unknown operation selected").to_string();
            return;
        };

        let Some(api_ix) = self
            .api_forms
            .iter()
            .position(|api| api.doc.endpoint == spec.endpoint)
        else {
            self.form_feedback = format!(
                "{} {}",
                self.ui_text("Workflow API is missing in res/api_doc for endpoint"),
                spec.endpoint
            );
            return;
        };

        self.selected_api_ix = api_ix;
        self.sync_endpoint_with_selected_api(window, cx);
        self.apply_customer_defaults_for_selected_operation(window, cx);
        self.refresh_generated_biz_content(window, cx);
        self.form_feedback = format!(
            "{} {} ({})",
            self.ui_text("Selected workflow step:"),
            self.operation_label(op),
            spec.endpoint
        );
    }

    pub(super) fn apply_customer_defaults_for_selected_operation(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(spec) = self.active_operation_spec() else {
            return;
        };

        let profile = self.read_customer_profile(cx);
        let last_payment_f_seq_no = self.last_submitted_payment_f_seq_no.clone();
        let now = Local::now();
        let auto_query_seq = if last_payment_f_seq_no.is_empty() {
            None
        } else {
            Some(last_payment_f_seq_no)
        };

        if let Some(api) = self.selected_api_mut() {
            for field in &mut api.fields {
                if !field_value_is_empty(field, cx) {
                    continue;
                }

                let suggested = suggest_field_value(
                    &field.spec.name,
                    spec.trans_code,
                    &profile,
                    auto_query_seq.as_deref(),
                    &now.format("%Y%m%d").to_string(),
                    &now.format("%H%M%S%3f").to_string(),
                );

                if let Some(value) = suggested {
                    set_field_value(field, &value, window, cx);
                }
            }
        }
    }

    pub(super) fn sync_endpoint_with_selected_api(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let endpoint = self
            .selected_api()
            .map(|api| api.doc.endpoint.clone())
            .unwrap_or_else(|| DEFAULT_ENDPOINT.to_string());

        self.endpoint_input.update(cx, |input, cx| {
            input.set_value(endpoint, window, cx);
        });
    }

    pub(super) fn connection_blockers(&self, cx: &App) -> Vec<String> {
        let mut blockers = Vec::new();

        let base_url = self.base_url_input.read(cx).value().trim().to_string();
        if base_url.is_empty() {
            blockers.push(
                self.ui_text("Base URL is required for connection test.")
                    .to_string(),
            );
        } else if !base_url.starts_with("https://") && !base_url.starts_with("http://") {
            blockers.push(
                self.ui_text("Base URL must start with http:// or https://.")
                    .to_string(),
            );
        }

        let timeout_raw = self.timeout_ms_input.read(cx).value().trim().to_string();
        match timeout_raw.parse::<u64>() {
            Ok(0) => blockers.push(
                self.ui_text("Timeout must be greater than 0 ms.")
                    .to_string(),
            ),
            Ok(_) => {}
            Err(_) => blockers.push(
                self.ui_text("Timeout must be an unsigned integer in milliseconds.")
                    .to_string(),
            ),
        }

        blockers
    }

    pub(super) fn config_blockers(&self, cx: &App) -> Vec<String> {
        let mut blockers = Vec::new();

        let base_url = self.base_url_input.read(cx).value().trim().to_string();
        if base_url.is_empty() {
            blockers.push(self.ui_text("Base URL is required.").to_string());
        } else if !base_url.starts_with("https://") && !base_url.starts_with("http://") {
            blockers.push(
                self.ui_text("Base URL must start with http:// or https://.")
                    .to_string(),
            );
        }

        let app_id = self.app_id_input.read(cx).value().trim().to_string();
        if app_id.is_empty() {
            blockers.push(self.ui_text("App ID is required.").to_string());
        }

        let sign_type = self.sign_type_input.read(cx).value().trim().to_string();
        if sign_type.is_empty() {
            blockers.push(self.ui_text("Sign Type is required.").to_string());
        }

        let timeout_raw = self.timeout_ms_input.read(cx).value().trim().to_string();
        match timeout_raw.parse::<u64>() {
            Ok(0) => blockers.push(
                self.ui_text("Timeout must be greater than 0 ms.")
                    .to_string(),
            ),
            Ok(_) => {}
            Err(_) => blockers.push(
                self.ui_text("Timeout must be an unsigned integer in milliseconds.")
                    .to_string(),
            ),
        }

        let customer_cert_path = self
            .customer_cert_path_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        if customer_cert_path.is_empty() {
            blockers.push(self.ui_text("Customer Cert Path is required.").to_string());
        } else if !Path::new(&customer_cert_path).exists() {
            blockers.push(format!(
                "{} {}",
                self.ui_text("Customer cert file does not exist:"),
                customer_cert_path
            ));
        }

        let gateway_cert_path = self
            .gateway_cert_path_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        if gateway_cert_path.is_empty() {
            blockers.push(self.ui_text("Gateway Cert Path is required.").to_string());
        } else if !Path::new(&gateway_cert_path).exists() {
            blockers.push(format!(
                "{} {}",
                self.ui_text("Gateway cert file does not exist:"),
                gateway_cert_path
            ));
        }

        let private_key_hex = self
            .private_key_hex_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        if private_key_hex.is_empty() {
            blockers.push(self.ui_text("Private Key Hex is required.").to_string());
        } else if private_key_hex.len() % 2 != 0
            || !private_key_hex.chars().all(|ch| ch.is_ascii_hexdigit())
        {
            blockers.push(
                self.ui_text("Private Key Hex must be a valid even-length hex string.")
                    .to_string(),
            );
        }

        blockers
    }

    pub(super) fn config_recommendations(&self, cx: &App) -> Vec<String> {
        let mut notes = Vec::new();

        if self.customer_cis_input.read(cx).value().trim().is_empty() {
            notes.push(
                self.ui_text("Customer CIS is empty; auto-fill will be limited for payment flows.")
                    .to_string(),
            );
        }
        if self
            .customer_login_id_input
            .read(cx)
            .value()
            .trim()
            .is_empty()
        {
            notes.push(
                self.ui_text("Login ID is empty; some workflow steps may require manual entry.")
                    .to_string(),
            );
        }
        if self
            .default_account_no_input
            .read(cx)
            .value()
            .trim()
            .is_empty()
        {
            notes.push(
                self.ui_text("Default Account Number is empty; account fields will not auto-fill.")
                    .to_string(),
            );
        }
        if self
            .default_currency_input
            .read(cx)
            .value()
            .trim()
            .is_empty()
        {
            notes.push(
                self.ui_text(
                    "Default Currency is empty; currency fields may require manual input.",
                )
                .to_string(),
            );
        }

        notes
    }

    pub(super) fn required_fields_missing_manual_input(&self, cx: &App) -> Vec<String> {
        let Some(api) = self.selected_api() else {
            return Vec::new();
        };

        api.fields
            .iter()
            .filter_map(|field| {
                if !self.is_field_effectively_required(field) {
                    return None;
                }

                let raw = self.read_field_raw_value(field, cx);
                if !raw.trim().is_empty() {
                    return None;
                }

                let seeded = Self::field_seed(&field.spec);
                if seeded.trim().is_empty() {
                    Some(field.spec.name.clone())
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
    }

    pub(super) fn request_blockers(&self, cx: &App) -> Vec<String> {
        let mut blockers = self.config_blockers(cx);

        if self.api_forms.is_empty() {
            blockers.push(
                self.ui_text(
                    "No API docs are loaded from res/api_doc. Check markdown definitions first.",
                )
                .to_string(),
            );
        }

        let endpoint = self.endpoint_input.read(cx).value().trim().to_string();
        if endpoint.is_empty() {
            blockers.push(self.ui_text("Endpoint is required.").to_string());
        } else if !endpoint.starts_with('/') {
            blockers.push(self.ui_text("Endpoint should start with '/'.").to_string());
        }

        let missing_required = self.required_fields_missing_manual_input(cx);
        if !missing_required.is_empty() {
            blockers.push(format!(
                "{} {}",
                self.ui_text("Required fields still need values:"),
                summarize_items(&missing_required, 8)
            ));
        }

        let invalid_cny_amounts = self.invalid_transaction_history_cny_amount_fields(cx);
        if !invalid_cny_amounts.is_empty() {
            blockers.push(format!(
                "{} {}",
                self.ui_text(
                    "CNY amount fields must be in yuan with at most 2 decimals (0.01 precision):"
                ),
                summarize_items(&invalid_cny_amounts, 4)
            ));
        }

        blockers
    }

    pub(super) fn invalid_transaction_history_cny_amount_fields(&self, cx: &App) -> Vec<String> {
        let Some(api) = self.selected_api() else {
            return Vec::new();
        };

        api.fields
            .iter()
            .filter_map(|field| {
                if !Self::is_transaction_history_cny_amount_field(&field.spec.name) {
                    return None;
                }

                let raw = self.read_field_raw_value(field, cx);
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    return None;
                }

                parse_cny_yuan_to_fen_strict(trimmed)
                    .is_none()
                    .then(|| format!("{}={}", field.spec.name, trimmed))
            })
            .collect::<Vec<_>>()
    }

    pub(super) fn read_timeout_ms_from_form(&self, cx: &App) -> Result<u64> {
        let timeout_text = self.timeout_ms_input.read(cx).value().trim().to_string();
        timeout_text
            .parse::<u64>()
            .context(self.ui_text("timeout_ms must be an unsigned integer"))
    }

    pub(super) fn read_config_path_from_form(&self, cx: &App) -> Result<PathBuf> {
        let config_path_text = self.config_path_input.read(cx).value().trim().to_string();
        if config_path_text.is_empty() {
            return Err(anyhow!(self.ui_text("config file path is empty")));
        }

        Ok(PathBuf::from(config_path_text))
    }

    pub(super) fn read_config_from_form(&self, cx: &App) -> Result<AppConfig> {
        Ok(AppConfig {
            base_url: self.base_url_input.read(cx).value().to_string(),
            app_id: self.app_id_input.read(cx).value().to_string(),
            sign_type: self.sign_type_input.read(cx).value().to_string(),
            customer_cert_path: self.customer_cert_path_input.read(cx).value().to_string(),
            gateway_cert_path: self.gateway_cert_path_input.read(cx).value().to_string(),
            private_key_hex: self.private_key_hex_input.read(cx).value().to_string(),
            customer_cis: self.customer_cis_input.read(cx).value().to_string(),
            customer_bank_code: self.customer_bank_code_input.read(cx).value().to_string(),
            customer_login_id: self.customer_login_id_input.read(cx).value().to_string(),
            default_account_no: self.default_account_no_input.read(cx).value().to_string(),
            default_currency: self.default_currency_input.read(cx).value().to_string(),
        })
    }

    pub(super) fn build_biz_content_value(&self, cx: &App) -> Result<Value> {
        let api = self
            .selected_api()
            .ok_or_else(|| anyhow!(self.ui_text("no API selected; cannot build biz_content")))?;
        let mut root = Map::new();

        for field in &api.fields {
            let raw = self.read_field_raw_value(field, cx).trim().to_string();
            let normalized = self.normalize_field_value(field, &raw);

            if let Some(value) = normalized {
                insert_biz_value(&mut root, &field.spec.name, value);
            }
        }

        if root.is_empty() {
            return Err(anyhow!(self.ui_text("generated biz_content is empty")));
        }

        Ok(Value::Object(root))
    }

    pub(super) fn build_biz_content_json(&self, cx: &App) -> Result<String> {
        let value = self.build_biz_content_value(cx)?;
        serde_json::to_string_pretty(&value)
            .context(self.ui_text("failed to serialize generated biz_content"))
    }

    pub(super) fn read_field_raw_value(&self, field: &ApiFormField, cx: &App) -> String {
        match &field.control {
            FieldControl::Text(state) | FieldControl::Number(state) => {
                state.read(cx).value().to_string()
            }
            FieldControl::Date(state) => match state.read(cx).date() {
                CalendarDate::Single(Some(date)) => date.format("%Y%m%d").to_string(),
                _ => String::new(),
            },
        }
    }

    pub(super) fn normalize_field_value(&self, field: &ApiFormField, raw: &str) -> Option<Value> {
        let is_required = self.is_field_effectively_required(field);
        let value_text = if raw.is_empty() && is_required {
            Self::field_seed(&field.spec)
        } else {
            raw.to_string()
        };

        if value_text.trim().is_empty() && !is_required {
            return None;
        }

        let text = value_text.trim();
        match field.spec.kind {
            ApiFieldKind::Text | ApiFieldKind::DateYmd => Some(Value::String(text.to_string())),
            ApiFieldKind::Number => text
                .parse::<i64>()
                .ok()
                .map(|n| Value::Number(n.into()))
                .or_else(|| Some(Value::String(text.to_string()))),
            ApiFieldKind::MoneyFen => {
                if Self::is_transaction_history_cny_amount_field(&field.spec.name) {
                    parse_cny_yuan_to_fen_strict(text).map(|n| Value::Number(n.into()))
                } else {
                    parse_money_to_fen(text)
                        .map(|n| Value::Number(n.into()))
                        .or_else(|| {
                            text.parse::<i64>()
                                .ok()
                                .map(|n| Value::Number(n.into()))
                                .or_else(|| Some(Value::String(text.to_string())))
                        })
                }
            }
        }
    }

    pub(super) fn refresh_generated_biz_content(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.build_biz_content_json(cx) {
            Ok(json) => {
                self.generated_biz_content_input.update(cx, |input, cx| {
                    input.set_value(json, window, cx);
                });
            }
            Err(err) => {
                self.generated_biz_content_input.update(cx, |input, cx| {
                    input.set_value("", window, cx);
                });
                self.form_feedback =
                    format!("{} {err:#}", self.ui_text("Generated form JSON warning:"));
            }
        }
    }

    pub(super) fn read_request_form(&self, cx: &App) -> Result<RequestForm> {
        let endpoint = self.endpoint_input.read(cx).value().to_string();
        let biz_content_json = self.build_biz_content_json(cx)?;

        Ok(RequestForm {
            endpoint,
            biz_content_json,
        })
    }

    pub(super) fn set_request_preview(
        &self,
        text: impl Into<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = text.into();
        self.request_preview_input.update(cx, |input, cx| {
            input.set_value(text, window, cx);
        });
    }

    pub(super) fn set_response_body(
        &self,
        text: impl Into<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = text.into();
        self.response_body_input.update(cx, |input, cx| {
            input.set_value(text, window, cx);
        });
    }

    pub(super) fn refresh_certificate_info(&mut self, cx: &App) {
        let customer_cert_path = self
            .customer_cert_path_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        let gateway_cert_path = self
            .gateway_cert_path_input
            .read(cx)
            .value()
            .trim()
            .to_string();
        let private_key_hex = self
            .private_key_hex_input
            .read(cx)
            .value()
            .trim()
            .to_string();

        self.customer_cert_info = if customer_cert_path.is_empty() {
            self.ui_text("Customer certificate path is empty.")
                .to_string()
        } else {
            match backend::inspect_certificate_summary(&customer_cert_path, "customer certificate")
            {
                Ok(summary) => summary,
                Err(err) => format!(
                    "{} {}:\n{err:#}",
                    self.ui_text("Failed to load customer certificate info from"),
                    customer_cert_path
                ),
            }
        };

        self.gateway_cert_info = if gateway_cert_path.is_empty() {
            self.ui_text("Gateway certificate path is empty.")
                .to_string()
        } else {
            match backend::inspect_certificate_summary(&gateway_cert_path, "gateway certificate") {
                Ok(summary) => summary,
                Err(err) => format!(
                    "{} {}:\n{err:#}",
                    self.ui_text("Failed to load gateway certificate info from"),
                    gateway_cert_path
                ),
            }
        };

        self.customer_key_pair_status = if customer_cert_path.is_empty() {
            format!(
                "INFO: {}",
                self.ui_text("Set customer cert path to run cert/private key check.")
            )
        } else if private_key_hex.is_empty() {
            format!(
                "INFO: {}",
                self.ui_text("Set private key hex to run cert/private key check.")
            )
        } else {
            match backend::check_customer_cert_private_key_match(
                &customer_cert_path,
                &private_key_hex,
            ) {
                Ok(()) => format!(
                    "OK: {}",
                    self.ui_text("Customer cert public key matches configured private key.")
                ),
                Err(err) => format!(
                    "ERROR: {}:\n{err:#}",
                    self.ui_text("Customer cert/private key mismatch or parse failure")
                ),
            }
        };
    }

    fn pick_cert_path(
        &mut self,
        target: CertPathField,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pending = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(target.prompt_text().into()),
        });

        cx.spawn_in(window, async move |this, cx| {
            let prompt_result = match pending.await {
                Ok(result) => result,
                Err(_) => return,
            };

            let _ = this.update_in(cx, |this, window, cx| match prompt_result {
                Ok(Some(paths)) => {
                    if let Some(path) = paths.first() {
                        let selected = path.to_string_lossy().into_owned();
                        match target {
                            CertPathField::Config => {
                                this.config_path_input.update(cx, |input, cx| {
                                    input.set_value(selected.clone(), window, cx);
                                });
                            }
                            CertPathField::Customer => {
                                this.customer_cert_path_input.update(cx, |input, cx| {
                                    input.set_value(selected.clone(), window, cx);
                                });
                            }
                            CertPathField::Gateway => {
                                this.gateway_cert_path_input.update(cx, |input, cx| {
                                    input.set_value(selected.clone(), window, cx);
                                });
                            }
                        }
                        this.config_feedback =
                            t!("Updated %{name}.", name = target.display_name()).to_string();
                        this.refresh_certificate_info(cx);
                        cx.notify();
                    }
                }
                Ok(None) => {}
                Err(err) => {
                    this.config_feedback = format!(
                        "{} {err:#}",
                        t!(
                            "Failed to open file picker for %{name}:",
                            name = target.display_name()
                        )
                    );
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn on_pick_customer_cert_path(
        &mut self,
        _: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pick_cert_path(CertPathField::Customer, window, cx);
    }

    pub(super) fn on_pick_config_path(
        &mut self,
        _: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pick_cert_path(CertPathField::Config, window, cx);
    }

    pub(super) fn on_pick_gateway_cert_path(
        &mut self,
        _: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pick_cert_path(CertPathField::Gateway, window, cx);
    }

    pub(super) fn on_refresh_certificate_info(
        &mut self,
        _: &ClickEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.refresh_certificate_info(cx);
        self.config_feedback = self
            .ui_text("Certificate info refreshed (format auto-detected and key pair re-checked).")
            .to_string();
        cx.notify();
    }

    pub(super) fn on_reload_config(
        &mut self,
        _: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let config_path = match self.read_config_path_from_form(cx) {
            Ok(path) => path,
            Err(err) => {
                self.config_feedback = format!("{} {err:#}", self.ui_text("Cannot reload config:"));
                cx.notify();
                return;
            }
        };

        match load_config(&config_path) {
            Ok(config) => {
                self.base_url_input.update(cx, |input, cx| {
                    input.set_value(config.base_url, window, cx);
                });
                self.app_id_input.update(cx, |input, cx| {
                    input.set_value(config.app_id, window, cx);
                });
                self.sign_type_input.update(cx, |input, cx| {
                    input.set_value(config.sign_type, window, cx);
                });
                self.customer_cert_path_input.update(cx, |input, cx| {
                    input.set_value(config.customer_cert_path, window, cx);
                });
                self.gateway_cert_path_input.update(cx, |input, cx| {
                    input.set_value(config.gateway_cert_path, window, cx);
                });
                self.private_key_hex_input.update(cx, |input, cx| {
                    input.set_value(config.private_key_hex, window, cx);
                });
                self.timeout_ms_input.update(cx, |input, cx| {
                    input.set_value(DEFAULT_TIMEOUT_MS.to_string(), window, cx);
                });
                self.customer_cis_input.update(cx, |input, cx| {
                    input.set_value(config.customer_cis, window, cx);
                });
                self.customer_bank_code_input.update(cx, |input, cx| {
                    input.set_value(config.customer_bank_code, window, cx);
                });
                self.customer_login_id_input.update(cx, |input, cx| {
                    input.set_value(config.customer_login_id, window, cx);
                });
                self.default_account_no_input.update(cx, |input, cx| {
                    input.set_value(config.default_account_no, window, cx);
                });
                self.default_currency_input.update(cx, |input, cx| {
                    input.set_value(config.default_currency, window, cx);
                });

                self.config_feedback = format!(
                    "{} {}",
                    self.ui_text("Config reloaded successfully from"),
                    config_path.display()
                );
            }
            Err(err) => {
                self.config_feedback =
                    format!("{} {err:#}", self.ui_text("Failed to reload config:"));
            }
        }

        self.refresh_certificate_info(cx);

        if self.screen != WorkbenchScreen::ConfigSetup {
            self.apply_customer_defaults_for_selected_operation(window, cx);
            self.refresh_generated_biz_content(window, cx);
        }

        cx.notify();
    }

    pub(super) fn on_test_connection(
        &mut self,
        _: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.connection_test_in_flight {
            return;
        }

        self.refresh_certificate_info(cx);

        let blockers = self.connection_blockers(cx);
        if !blockers.is_empty() {
            self.connection_status = "Connection test blocked".to_string();
            self.connection_details = to_prefixed_lines(&blockers, "- ");
            self.config_feedback = format!(
                "{} {}",
                self.ui_text("Cannot test connection yet:"),
                summarize_items(&blockers, 3)
            );
            cx.notify();
            return;
        }

        let config = match self.read_config_from_form(cx) {
            Ok(config) => config,
            Err(err) => {
                self.connection_status = "Connection test blocked".to_string();
                self.connection_details = format!("{err:#}");
                self.config_feedback =
                    format!("{} {err:#}", self.ui_text("Cannot test connection:"));
                cx.notify();
                return;
            }
        };
        let timeout_ms = match self.read_timeout_ms_from_form(cx) {
            Ok(timeout_ms) => timeout_ms,
            Err(err) => {
                self.connection_status = "Connection test blocked".to_string();
                self.connection_details = format!("{err:#}");
                self.config_feedback =
                    format!("{} {err:#}", self.ui_text("Cannot test connection:"));
                cx.notify();
                return;
            }
        };

        self.connection_test_in_flight = true;
        self.connection_status = "Testing connectivity...".to_string();
        self.connection_details = format!("{} {}", self.ui_text("Probing"), config.base_url.trim());
        self.config_feedback = self
            .ui_text("Running server connection test...")
            .to_string();
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            let probe_result =
                cx.background_spawn(async move {
                    backend::test_server_connection(config, timeout_ms)
                })
                .await;

            let _ = this.update_in(cx, |this, _window, cx| {
                this.connection_test_in_flight = false;

                match probe_result {
                    Ok(output) => {
                        let status_code = output
                            .status_line
                            .split_whitespace()
                            .next()
                            .and_then(|raw| raw.parse::<u16>().ok());
                        this.connection_status = format!("Reachable ({})", output.status_line);
                        this.connection_details = if output.response_headers.trim().is_empty() {
                            output.details
                        } else {
                            format!(
                                "{}\n{}:\n{}",
                                output.details,
                                this.ui_text("Headers"),
                                output.response_headers
                            )
                        };
                        this.config_feedback = if status_code
                            .map(|code| code >= 500)
                            .unwrap_or(false)
                        {
                            this.ui_text("Connection succeeded, but server returned 5xx. Service may be unhealthy.")
                            .to_string()
                        } else {
                            this.ui_text("Connection test succeeded. Server is reachable.")
                            .to_string()
                        };
                    }
                    Err(err) => {
                        this.connection_status = "Unreachable".to_string();
                        this.connection_details = format!("{err:#}");
                        this.config_feedback = this
                            .ui_text("Connection test failed. Check base URL, network, proxy, and TLS setup.")
                            .to_string();
                    }
                }

                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn on_save_config(
        &mut self,
        _: &ClickEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.refresh_certificate_info(cx);

        let config_path = match self.read_config_path_from_form(cx) {
            Ok(path) => path,
            Err(err) => {
                self.config_feedback = format!("{} {err:#}", self.ui_text("Cannot save config:"));
                cx.notify();
                return;
            }
        };

        let blockers = self.config_blockers(cx);
        if !blockers.is_empty() {
            self.config_feedback = format!(
                "{} {}",
                self.ui_text("Cannot save config yet. Please fix:"),
                summarize_items(&blockers, 5)
            );
            cx.notify();
            return;
        }

        match self.read_config_from_form(cx) {
            Ok(config) => match save_config(&config_path, &config) {
                Ok(()) => {
                    let recommendations = self.config_recommendations(cx);
                    self.config_feedback = if recommendations.is_empty() {
                        format!(
                            "{} {}",
                            self.ui_text("Config saved successfully to"),
                            config_path.display()
                        )
                    } else {
                        format!(
                            "{} {}. {} {}",
                            self.ui_text("Config saved to"),
                            config_path.display(),
                            self.ui_text("Optional improvements:"),
                            summarize_items(&recommendations, 3)
                        )
                    };
                }
                Err(err) => {
                    self.config_feedback =
                        format!("{} {err:#}", self.ui_text("Failed to save config:"));
                }
            },
            Err(err) => {
                self.config_feedback =
                    format!("{} {err:#}", self.ui_text("Invalid config form values:"));
            }
        }

        cx.notify();
    }

    pub(super) fn on_start_api_test(
        &mut self,
        _: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.refresh_certificate_info(cx);

        let blockers = self.config_blockers(cx);
        if !blockers.is_empty() {
            self.config_feedback = format!(
                "{} {}",
                self.ui_text("Cannot start API test yet. Please fix:"),
                summarize_items(&blockers, 5)
            );
            cx.notify();
            return;
        }

        if self.customer_key_pair_status.starts_with("ERROR:") {
            self.config_feedback = self
                .ui_text("Cannot start API test: customer cert/private key check failed.")
                .to_string();
            cx.notify();
            return;
        }

        match self.read_config_from_form(cx) {
            Ok(_) => {
                if self.api_forms.is_empty() {
                    self.config_feedback = self
                        .ui_text(
                            "No API docs loaded from res/api_doc. Please check markdown files.",
                        )
                        .to_string();
                } else {
                    self.screen = WorkbenchScreen::ApiSelect;
                    let recommendations = self.config_recommendations(cx);
                    self.config_feedback = if recommendations.is_empty() {
                        self.ui_text("Configuration looks good. Choose an API to execute.")
                            .to_string()
                    } else {
                        format!(
                            "{} {}",
                            self.ui_text("Configuration is valid. Choose an API to execute. Optional improvements:"),
                            summarize_items(&recommendations, 3)
                        )
                    };
                    self.select_operation(BankOperation::Balance, window, cx);
                }
            }
            Err(err) => {
                self.config_feedback =
                    format!("{} {err:#}", self.ui_text("Invalid config form values:"));
            }
        }

        cx.notify();
    }

    pub(super) fn on_back_to_config(
        &mut self,
        _: &ClickEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.screen = WorkbenchScreen::ConfigSetup;
        cx.notify();
    }

    pub(super) fn on_back_to_api_selection(
        &mut self,
        _: &ClickEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.screen = WorkbenchScreen::ApiSelect;
        cx.notify();
    }

    pub(super) fn on_set_language_zh_cn(
        &mut self,
        _: &ClickEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ui_language = UiLanguage::ZhCn;
        rust_i18n::set_locale("zh-CN");
        self.form_feedback = t!("language.switched.zh_cn").to_string();
        cx.notify();
    }

    pub(super) fn on_set_language_en_us(
        &mut self,
        _: &ClickEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ui_language = UiLanguage::EnUs;
        rust_i18n::set_locale("en");
        self.form_feedback = t!("language.switched.en_us").to_string();
        cx.notify();
    }

    pub(super) fn on_toggle_theme(
        &mut self,
        _: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let next_mode = if cx.theme().is_dark() {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        };
        Theme::change(next_mode, Some(window), cx);
        cx.notify();
    }

    pub(super) fn on_open_operation_execution(
        &mut self,
        op: BankOperation,
        _: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_operation(op, window, cx);
        self.screen = WorkbenchScreen::ApiExecute;
        cx.notify();
    }

    pub(super) fn on_generate_json(
        &mut self,
        _: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.refresh_generated_biz_content(window, cx);
        cx.notify();
    }

    pub(super) fn on_apply_customer_defaults(
        &mut self,
        _: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.apply_customer_defaults_for_selected_operation(window, cx);
        self.refresh_generated_biz_content(window, cx);
        cx.notify();
    }

    pub(super) fn on_reset_selected_form(
        &mut self,
        _: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(api) = self.selected_api_mut() {
            for field in &mut api.fields {
                field.control = Self::build_field_control(&field.spec, window, cx);
            }
        }

        if self.selected_operation == BankOperation::TransactionHistory {
            self.history_next_tag.clear();
            self.history_loaded_pages = 0;
        }

        self.apply_customer_defaults_for_selected_operation(window, cx);
        self.refresh_generated_biz_content(window, cx);
        self.form_feedback = self
            .ui_text("Reset current form fields to defaults for this workflow step.")
            .to_string();
        cx.notify();
    }

    pub(super) fn on_apply_history_next_tag(
        &mut self,
        _: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let next_tag = self.history_next_tag.trim().to_string();
        if next_tag.is_empty() {
            self.form_feedback = self
                .ui_text("No next_tag available from transaction history response yet.")
                .to_string();
            cx.notify();
            return;
        }

        self.select_operation(BankOperation::TransactionHistory, window, cx);
        if self.set_selected_field_value_by_name("next_tag", &next_tag, window, cx) {
            self.refresh_generated_biz_content(window, cx);
            self.form_feedback = format!(
                "{} {}",
                self.ui_text(
                    "Applied next_tag to Transaction History form. Ready to send next page request:"
                ),
                next_tag
            );
        } else {
            self.form_feedback = self
                .ui_text("Could not find next_tag field in Transaction History form.")
                .to_string();
        }
        cx.notify();
    }

    pub(super) fn on_load_next_history_page(
        &mut self,
        evt: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.request_in_flight {
            return;
        }

        let next_tag = self.history_next_tag.trim().to_string();
        if next_tag.is_empty() {
            self.form_feedback = self
                .ui_text("No next_tag available from transaction history response yet.")
                .to_string();
            cx.notify();
            return;
        }

        self.select_operation(BankOperation::TransactionHistory, window, cx);
        if !self.set_selected_field_value_by_name("next_tag", &next_tag, window, cx) {
            self.form_feedback = self
                .ui_text("Could not find next_tag field in Transaction History form.")
                .to_string();
            cx.notify();
            return;
        }

        self.refresh_generated_biz_content(window, cx);
        self.on_send_request(evt, window, cx);
    }

    pub(super) fn on_reset_history_paging(
        &mut self,
        _: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.history_next_tag.clear();
        self.history_loaded_pages = 0;

        self.select_operation(BankOperation::TransactionHistory, window, cx);
        let _ = self.set_selected_field_value_by_name("next_tag", "", window, cx);
        self.refresh_generated_biz_content(window, cx);
        self.form_feedback = self
            .ui_text("Transaction history paging reset. next_tag cleared for first page query.")
            .to_string();
        cx.notify();
    }

    pub(super) fn on_convert_money_field(
        &mut self,
        field_ix: usize,
        _: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(form) = self.api_forms.get(self.selected_api_ix) else {
            return;
        };
        let Some(field) = form.fields.get(field_ix) else {
            return;
        };

        if field.spec.kind != ApiFieldKind::MoneyFen {
            return;
        }

        let FieldControl::Number(state) = &field.control else {
            return;
        };
        let current = state.read(cx).value().to_string();
        if let Some(fen) = parse_money_to_fen(current.trim()) {
            state.update(cx, |input, cx| {
                input.set_value(fen.to_string(), window, cx);
            });
            self.form_feedback = format!(
                "{} {} {} {}",
                self.ui_text("Converted money field"),
                field.spec.name,
                fen,
                self.ui_text("to fen integer.")
            );
            self.refresh_generated_biz_content(window, cx);
        }

        cx.notify();
    }

    pub(super) fn on_use_history_record_for_ebill(
        &mut self,
        record_ix: usize,
        _: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(record) = self.history_records.get(record_ix).cloned() else {
            return;
        };

        self.select_operation(BankOperation::EBillDownload, window, cx);
        let sign_time_value = Local::now().format("%Y%m%d%H%M%S%3f").to_string();

        let teller_prefill = if record.teller_code.trim().is_empty() {
            record.teller_no.clone()
        } else {
            record.teller_code.clone()
        };

        if let Some(api) = self.selected_api_mut() {
            for field in &mut api.fields {
                match field.spec.name.as_str() {
                    "work_date" => set_field_value(field, &record.work_date, window, cx),
                    "tran_serial_no" => set_field_value(field, &record.tran_serial_no, window, cx),
                    "teller_no" | "teller_code" => {
                        set_field_value(field, &teller_prefill, window, cx)
                    }
                    "area_code" => set_field_value(field, &record.area_code, window, cx),
                    "net_code" => set_field_value(field, &record.net_code, window, cx),
                    "signTime" | "sign_time" => {
                        set_field_value(field, &sign_time_value, window, cx)
                    }
                    _ => {}
                }
            }
        }

        self.refresh_generated_biz_content(window, cx);
        self.form_feedback = format!(
            "{} work_date={} area_code={} net_code={} teller_code={} tran_serial_no={} {}",
            self.ui_text("Prefilled EBill from history:"),
            record.work_date,
            record.area_code,
            record.net_code,
            teller_prefill,
            record.tran_serial_no,
            self.ui_text("(split from t_info_new when available).")
        );
        cx.notify();
    }

    pub(super) fn on_send_request(
        &mut self,
        _: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.request_in_flight {
            return;
        }

        let blockers = self.request_blockers(cx);
        if !blockers.is_empty() {
            self.response.status_line = "Preflight check failed".to_string();
            self.response.friendly_error = format!(
                "{}\n{}",
                self.ui_text("Please resolve before sending:"),
                to_prefixed_lines(&blockers, "- ")
            );
            self.response.signature_feedback.clear();
            self.response.response_headers.clear();
            self.response.request_preview.clear();
            self.response.response_body.clear();
            self.form_feedback = format!(
                "{} {}",
                self.ui_text("Cannot send request:"),
                summarize_items(&blockers, 3)
            );
            self.set_request_preview("", window, cx);
            self.set_response_body("", window, cx);
            cx.notify();
            return;
        }

        let config = match self.read_config_from_form(cx) {
            Ok(config) => config,
            Err(err) => {
                self.response.status_line = "Invalid config".to_string();
                self.response.friendly_error = format!("{err:#}");
                self.response.signature_feedback.clear();
                self.response.response_headers.clear();
                self.response.request_preview.clear();
                self.response.response_body.clear();
                self.set_request_preview("", window, cx);
                self.set_response_body("", window, cx);
                cx.notify();
                return;
            }
        };
        let timeout_ms = match self.read_timeout_ms_from_form(cx) {
            Ok(timeout_ms) => timeout_ms,
            Err(err) => {
                self.response.status_line = "Invalid config".to_string();
                self.response.friendly_error = format!("{err:#}");
                self.response.signature_feedback.clear();
                self.response.response_headers.clear();
                self.response.request_preview.clear();
                self.response.response_body.clear();
                self.set_request_preview("", window, cx);
                self.set_response_body("", window, cx);
                cx.notify();
                return;
            }
        };

        let request_form = match self.read_request_form(cx) {
            Ok(form) => {
                self.generated_biz_content_input.update(cx, |input, cx| {
                    input.set_value(form.biz_content_json.clone(), window, cx);
                });
                form
            }
            Err(err) => {
                self.response.status_line = "Invalid request form".to_string();
                self.response.friendly_error = format!("{err:#}");
                self.response.signature_feedback.clear();
                self.response.response_headers.clear();
                self.response.request_preview.clear();
                self.response.response_body.clear();
                self.set_request_preview("", window, cx);
                self.set_response_body("", window, cx);
                self.form_feedback = format!(
                    "{} {err:#}",
                    self.ui_text("Failed to build request from form:")
                );
                cx.notify();
                return;
            }
        };

        let selected_operation = self.selected_operation;
        let pending_f_seq_no =
            extract_json_top_level_text(&request_form.biz_content_json, "f_seq_no");
        let pending_history_next_tag = if selected_operation == BankOperation::TransactionHistory {
            extract_json_top_level_text(&request_form.biz_content_json, "next_tag")
                .map(|token| token.trim().to_string())
                .filter(|token| !token.is_empty())
        } else {
            None
        };

        self.request_in_flight = true;
        self.response.status_line = "Sending request...".to_string();
        self.response.friendly_error.clear();
        self.response.signature_feedback.clear();
        self.response.response_headers.clear();
        self.response.request_preview.clear();
        self.response.response_body.clear();
        self.set_request_preview(self.ui_text("Preparing signed request..."), window, cx);
        self.set_response_body("", window, cx);
        cx.notify();

        cx.spawn_in(window, async move |this, cx| {
            let execution_result = cx
                .background_spawn(async move {
                    backend::execute_signed_request(config, request_form, timeout_ms)
                })
                .await;

            let _ = this.update_in(cx, |this, window, cx| {
                this.request_in_flight = false;

                match execution_result {
                    Ok(output) => {
                        this.response.status_line = output.status_line;
                        this.response.response_headers = output.response_headers;
                        this.response.response_body = output.response_body.clone();
                        this.response.request_preview = output.request_preview.clone();
                        this.response.signature_feedback = output.signature_feedback;
                        this.response.friendly_error = output.friendly_error;
                        this.set_request_preview(output.request_preview, window, cx);
                        this.set_response_body(output.response_body.clone(), window, cx);

                        if selected_operation == BankOperation::PaySubmit {
                            if let Some(f_seq_no) = pending_f_seq_no.clone() {
                                if !f_seq_no.is_empty() {
                                    this.last_submitted_payment_f_seq_no = f_seq_no.clone();
                                    this.form_feedback = format!(
                                        "{} {f_seq_no}",
                                        this.ui_text(
                                            "Payment submitted. Saved f_seq_no for status query:"
                                        )
                                    );
                                }
                            }
                        }

                        if selected_operation == BankOperation::TransactionHistory {
                            let page_records = extract_history_records(&output.response_body);
                            let page_record_count = page_records.len();
                            let is_next_page_request = pending_history_next_tag.is_some();
                            if is_next_page_request {
                                this.history_records.extend(page_records);
                                if this.history_loaded_pages == 0 {
                                    this.history_loaded_pages = 1;
                                }
                                this.history_loaded_pages += 1;
                            } else {
                                this.history_records = page_records;
                                this.history_loaded_pages = 1;
                            }

                            let next_tag =
                                extract_history_next_tag(&output.response_body).unwrap_or_default();
                            this.history_next_tag = next_tag.clone();
                            if this.selected_operation == BankOperation::TransactionHistory {
                                let _ = this.set_selected_field_value_by_name(
                                    "next_tag", &next_tag, window, cx,
                                );
                                this.refresh_generated_biz_content(window, cx);
                            }

                            let paging_hint = if next_tag.is_empty() {
                                this.ui_text("no next page token").to_string()
                            } else {
                                this.ui_text("next page available").to_string()
                            };
                            if is_next_page_request {
                                this.form_feedback = format!(
                                    "{} {}: +{} ({} {}). {}.",
                                    this.ui_text("Transaction history page"),
                                    this.history_loaded_pages,
                                    page_record_count,
                                    this.ui_text("total"),
                                    this.history_records.len(),
                                    paging_hint
                                );
                            } else {
                                this.form_feedback = format!(
                                    "{} {} {} {}.",
                                    this.ui_text("Transaction history page 1 loaded:"),
                                    this.history_records.len(),
                                    this.ui_text("records."),
                                    paging_hint
                                );
                            }
                        }
                    }
                    Err(err) => {
                        this.response.status_line = "Request failed".to_string();
                        this.response.response_headers.clear();
                        this.response.response_body.clear();
                        this.response.request_preview.clear();
                        this.response.signature_feedback.clear();
                        this.response.friendly_error = format!("{err:#}");
                        this.set_request_preview("", window, cx);
                        this.set_response_body("", window, cx);
                    }
                }

                cx.notify();
            });
        })
        .detach();
    }
}
