use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, anyhow};
use chrono::{Local, Timelike};
use gpui::{
    AnyElement, App, AppContext, Application, ClickEvent, Context, Entity, IntoElement,
    ParentElement, PathPromptOptions, Render, Styled, Window, WindowOptions, div,
    prelude::FluentBuilder as _, px, relative,
};
use gpui_component::{
    ActiveTheme, Sizable,
    alert::Alert,
    button::{Button, ButtonVariants as _},
    calendar::Date as CalendarDate,
    date_picker::{DatePicker, DatePickerState},
    form::{Field, field, v_form},
    h_flex,
    input::{Input, InputState, NumberInput},
    scroll::ScrollableElement,
    theme::{Theme, ThemeMode},
    v_flex,
};
use rust_i18n::t;
use serde_json::{Map, Value};

use crate::{
    backend::{
        self,
        api_docs::{ApiField, ApiFieldKind, load_api_docs},
        config::{load_config, save_config},
    },
    model::{AppConfig, DEFAULT_CONFIG_PATH, DEFAULT_ENDPOINT, DEFAULT_TIMEOUT_MS, RequestForm},
};

mod logic;
mod render;
mod types;
mod utils;

use types::*;
use utils::*;

struct ApiWorkbench {
    screen: WorkbenchScreen,
    ui_language: UiLanguage,

    config_path_input: Entity<InputState>,
    base_url_input: Entity<InputState>,
    app_id_input: Entity<InputState>,
    sign_type_input: Entity<InputState>,
    customer_cert_path_input: Entity<InputState>,
    gateway_cert_path_input: Entity<InputState>,
    private_key_hex_input: Entity<InputState>,
    timeout_ms_input: Entity<InputState>,
    customer_cis_input: Entity<InputState>,
    customer_bank_code_input: Entity<InputState>,
    customer_login_id_input: Entity<InputState>,
    default_account_no_input: Entity<InputState>,
    default_currency_input: Entity<InputState>,

    endpoint_input: Entity<InputState>,
    generated_biz_content_input: Entity<InputState>,

    request_preview_input: Entity<InputState>,
    response_body_input: Entity<InputState>,

    api_forms: Vec<ApiForm>,
    selected_api_ix: usize,
    selected_operation: BankOperation,
    last_submitted_payment_f_seq_no: String,
    history_records: Vec<HistoryRecord>,
    history_next_tag: String,
    history_loaded_pages: usize,

    config_feedback: String,
    connection_status: String,
    connection_details: String,
    customer_cert_info: String,
    gateway_cert_info: String,
    customer_key_pair_status: String,
    form_feedback: String,
    response: ResponseView,
    connection_test_in_flight: bool,
    request_in_flight: bool,
}

impl ApiWorkbench {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let config_path = PathBuf::from(DEFAULT_CONFIG_PATH);
        let config = load_config(&config_path).unwrap_or_default();

        let config_path_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("./config/config.toml"));
        let base_url_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("https://apipcs3.dccnet.com.cn"));
        let app_id_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("11000000000000027851"));
        let sign_type_input = cx.new(|cx| InputState::new(window, cx).placeholder("CA-SM-ICBC"));
        let customer_cert_path_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("res/config1/customer.cer"));
        let gateway_cert_path_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("res/config1/gateway.cer"));
        let private_key_hex_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(t!("SM2 private key hex")));
        let timeout_ms_input = cx.new(|cx| InputState::new(window, cx).placeholder("10000"));
        let customer_cis_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(t!("Group ID / customer cis")));
        let customer_bank_code_input = cx.new(|cx| InputState::new(window, cx).placeholder("102"));
        let customer_login_id_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(t!("Certificate ID / login_id")));
        let default_account_no_input =
            cx.new(|cx| InputState::new(window, cx).placeholder(t!("Default account_no")));
        let default_currency_input = cx.new(|cx| InputState::new(window, cx).placeholder("CNY"));

        let endpoint_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("/api/.../V1")
                .clean_on_escape()
        });

        let generated_biz_content_input = cx.new(|cx| {
            InputState::new(window, cx)
                .code_editor("json")
                .line_number(false)
                .rows(14)
                .soft_wrap(true)
                .placeholder(t!("Generated biz_content JSON from dynamic form"))
        });

        let request_preview_input = cx.new(|cx| {
            InputState::new(window, cx)
                .multi_line(true)
                .rows(10)
                .soft_wrap(true)
                .placeholder(t!("Signed request preview"))
        });
        let response_body_input = cx.new(|cx| {
            InputState::new(window, cx)
                .code_editor("json")
                .line_number(false)
                .rows(12)
                .soft_wrap(true)
                .placeholder(t!("Response body"))
        });

        config_path_input.update(cx, |input, cx| {
            input.set_value(DEFAULT_CONFIG_PATH, window, cx);
        });
        base_url_input.update(cx, |input, cx| {
            input.set_value(config.base_url.clone(), window, cx);
        });
        app_id_input.update(cx, |input, cx| {
            input.set_value(config.app_id.clone(), window, cx);
        });
        sign_type_input.update(cx, |input, cx| {
            input.set_value(config.sign_type.clone(), window, cx);
        });
        customer_cert_path_input.update(cx, |input, cx| {
            input.set_value(config.customer_cert_path.clone(), window, cx);
        });
        gateway_cert_path_input.update(cx, |input, cx| {
            input.set_value(config.gateway_cert_path.clone(), window, cx);
        });
        private_key_hex_input.update(cx, |input, cx| {
            input.set_value(config.private_key_hex.clone(), window, cx);
        });
        timeout_ms_input.update(cx, |input, cx| {
            input.set_value(DEFAULT_TIMEOUT_MS.to_string(), window, cx);
        });
        customer_cis_input.update(cx, |input, cx| {
            input.set_value(config.customer_cis.clone(), window, cx);
        });
        customer_bank_code_input.update(cx, |input, cx| {
            input.set_value(config.customer_bank_code.clone(), window, cx);
        });
        customer_login_id_input.update(cx, |input, cx| {
            input.set_value(config.customer_login_id.clone(), window, cx);
        });
        default_account_no_input.update(cx, |input, cx| {
            input.set_value(config.default_account_no.clone(), window, cx);
        });
        default_currency_input.update(cx, |input, cx| {
            input.set_value(config.default_currency.clone(), window, cx);
        });

        let (api_forms, api_feedback) = Self::build_api_forms(window, cx);
        let selected_api_ix = api_forms
            .iter()
            .position(|api| api.doc.endpoint == DEFAULT_ENDPOINT)
            .unwrap_or(0);

        let mut this = Self {
            screen: WorkbenchScreen::ConfigSetup,
            ui_language: UiLanguage::ZhCn,
            config_path_input,
            base_url_input,
            app_id_input,
            sign_type_input,
            customer_cert_path_input,
            gateway_cert_path_input,
            private_key_hex_input,
            timeout_ms_input,
            customer_cis_input,
            customer_bank_code_input,
            customer_login_id_input,
            default_account_no_input,
            default_currency_input,
            endpoint_input,
            generated_biz_content_input,
            request_preview_input,
            response_body_input,
            api_forms,
            selected_api_ix,
            selected_operation: BankOperation::Balance,
            last_submitted_payment_f_seq_no: String::new(),
            history_records: Vec::new(),
            history_next_tag: String::new(),
            history_loaded_pages: 0,
            config_feedback: t!(
                "Loaded configuration from %{path} (or default values).",
                path = DEFAULT_CONFIG_PATH
            )
            .to_string(),
            connection_status: "Connection not tested yet.".to_string(),
            connection_details: String::new(),
            customer_cert_info: t!("Customer certificate info not loaded yet.").to_string(),
            gateway_cert_info: t!("Gateway certificate info not loaded yet.").to_string(),
            customer_key_pair_status: t!("INFO: Customer cert/private key check has not run yet.")
                .to_string(),
            form_feedback: api_feedback,
            response: ResponseView::empty(),
            connection_test_in_flight: false,
            request_in_flight: false,
        };

        this.select_operation(BankOperation::Balance, window, cx);
        this.refresh_generated_biz_content(window, cx);
        this.refresh_certificate_info(cx);

        this
    }
}

pub fn run() {
    Application::new().run(|cx| {
        rust_i18n::set_locale("zh-CN");
        gpui_component::init(cx);

        cx.open_window(WindowOptions::default(), |window, cx| {
            let content = cx.new(|cx| ApiWorkbench::new(window, cx));
            cx.new(|cx| gpui_component::Root::new(content, window, cx))
        })
        .expect("failed to open gpui window");
    });
}
