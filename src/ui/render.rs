use super::*;

impl ApiWorkbench {
    fn render_start_screen(&self, cx: &mut Context<Self>) -> AnyElement {
        let blockers = self.config_blockers(cx);
        let connection_blockers = self.connection_blockers(cx);
        let recommendations = self.config_recommendations(cx);
        let theme_toggle_label = if cx.theme().is_dark() {
            self.ui_text("Use Light Theme")
        } else {
            self.ui_text("Use Dark Theme")
        };
        let checklist_message = if blockers.is_empty() {
            self.ui_text("Ready to continue: required configuration looks complete.")
                .to_string()
        } else {
            format!(
                "{} {}",
                self.ui_text("Please fix before continuing to API selection:"),
                summarize_items(&blockers, 4)
            )
        };
        let connection_check_message = if connection_blockers.is_empty() {
            self.ui_text("Connection check is available. Run it before continuing.")
                .to_string()
        } else {
            format!(
                "{} {}",
                self.ui_text("Connection test pre-check:"),
                summarize_items(&connection_blockers, 3)
            )
        };

        div()
            .size_full()
            .overflow_y_scrollbar()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(
                v_flex()
                    .w_full()
                    .gap_y_3()
                    .p_4()
                    .child(
                        h_flex()
                            .w_full()
                            .justify_between()
                            .items_center()
                            .flex_wrap()
                            .gap_y_2()
                            .gap_x_2()
                            .child(
                                v_flex()
                                    .gap_y_1()
                                    .child(div().text_lg().child(self.ui_text("ICBC API Workbench")))
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(cx.theme().muted_foreground)
                                            .child(self.ui_text("Step 1: Configuration")),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .flex_wrap()
                                    .gap_x_2()
                                    .gap_y_2()
                                    .child(
                                        Button::new("switch-lang-zh-from-config")
                                            .label("简体中文")
                                            .small()
                                            .when(self.ui_language == UiLanguage::ZhCn, |this| {
                                                this.primary()
                                            })
                                            .when(self.ui_language != UiLanguage::ZhCn, |this| {
                                                this.outline()
                                            })
                                            .on_click(cx.listener(Self::on_set_language_zh_cn)),
                                    )
                                    .child(
                                        Button::new("switch-lang-en-from-config")
                                            .label("English")
                                            .small()
                                            .when(self.ui_language == UiLanguage::EnUs, |this| {
                                                this.primary()
                                            })
                                            .when(self.ui_language != UiLanguage::EnUs, |this| {
                                                this.outline()
                                            })
                                            .on_click(cx.listener(Self::on_set_language_en_us)),
                                    )
                                    .child(
                                        Button::new("toggle-theme-from-config")
                                            .label(theme_toggle_label)
                                            .small()
                                            .outline()
                                            .on_click(cx.listener(Self::on_toggle_theme)),
                                    ),
                            ),
                    )
                    .child(
                        v_flex()
                            .gap_y_2()
                            .p_3()
                            .border_1()
                            .border_color(cx.theme().border)
                            .rounded_lg()
                            .child(div().text_sm().child(self.ui_text("Configuration Checklist")))
                            .child(if blockers.is_empty() {
                                Alert::success("config-check-ok", checklist_message).small()
                            } else {
                                Alert::warning("config-check-warn", checklist_message).small()
                            })
                            .when(!recommendations.is_empty(), |this| {
                                this.child(div().text_xs().child(format!(
                                    "{} {}",
                                    self.ui_text("Optional improvements:"),
                                    summarize_items(&recommendations, 3)
                                )))
                            }),
                    )
                    .child(
                        v_flex()
                            .gap_y_2()
                            .p_3()
                            .border_1()
                            .border_color(cx.theme().border)
                            .rounded_lg()
                            .bg(cx.theme().secondary.opacity(0.05))
                            .child(div().text_sm().child(self.ui_text("Connection & Signing")))
                            .child(
                                v_form()
                                    .small()
                                    .label_width(px(COMPACT_CONFIG_LABEL_WIDTH_PX))
                                    .columns(2)
                                    .child(
                                        field()
                                            .label(self.ui_text("Config File Path"))
                                            .required(true)
                                            .description(self.ui_text("Default: ./config/config.toml"))
                                            .col_span(2)
                                            .child(
                                                h_flex()
                                                    .w_full()
                                                    .items_center()
                                                    .gap_x_2()
                                                    .child(
                                                        div().flex_grow().child(
                                                            Input::new(&self.config_path_input)
                                                                .small(),
                                                        ),
                                                    )
                                                    .child(
                                                        Button::new("browse-config-path")
                                                            .label(self.ui_text("Browse"))
                                                            .small()
                                                            .outline()
                                                            .on_click(cx.listener(
                                                                Self::on_pick_config_path,
                                                            )),
                                                    ),
                                            ),
                                    )
                                    .child(
                                        field()
                                            .label(self.ui_text("Base URL"))
                                            .required(true)
                                            .col_span(2)
                                            .child(Input::new(&self.base_url_input).small()),
                                    )
                                    .child(
                                        field()
                                            .label(self.ui_text("App ID"))
                                            .required(true)
                                            .child(Input::new(&self.app_id_input).small()),
                                    )
                                    .child(
                                        field()
                                            .label(self.ui_text("Sign Type"))
                                            .required(true)
                                            .child(Input::new(&self.sign_type_input).small()),
                                    )
                                    .child(
                                        field()
                                            .label(self.ui_text("Customer Cert Path"))
                                            .required(true)
                                            .col_span(2)
                                            .child(
                                                h_flex()
                                                    .w_full()
                                                    .items_center()
                                                    .gap_x_2()
                                                    .child(
                                                        div().flex_grow().child(
                                                            Input::new(&self.customer_cert_path_input)
                                                                .small(),
                                                        ),
                                                    )
                                                    .child(
                                                        Button::new("browse-customer-cert-path")
                                                            .label(self.ui_text("Browse"))
                                                            .small()
                                                            .outline()
                                                            .on_click(cx.listener(
                                                                Self::on_pick_customer_cert_path,
                                                            )),
                                                    ),
                                            ),
                                    )
                                    .child(
                                        field()
                                            .label(self.ui_text("Gateway Cert Path"))
                                            .required(true)
                                            .description(self.ui_text("Used for response signature verify."))
                                            .col_span(2)
                                            .child(
                                                h_flex()
                                                    .w_full()
                                                    .items_center()
                                                    .gap_x_2()
                                                    .child(
                                                        div().flex_grow().child(
                                                            Input::new(&self.gateway_cert_path_input)
                                                                .small(),
                                                        ),
                                                    )
                                                    .child(
                                                        Button::new("browse-gateway-cert-path")
                                                            .label(self.ui_text("Browse"))
                                                            .small()
                                                            .outline()
                                                            .on_click(cx.listener(
                                                                Self::on_pick_gateway_cert_path,
                                                            )),
                                                    ),
                                            ),
                                    )
                                    .child(
                                        field()
                                            .label(self.ui_text("Private Key Hex"))
                                            .required(true)
                                            .description(self.ui_text("Used for SM2 signing. Keep it local and protected."))
                                            .col_span(2)
                                            .child(Input::new(&self.private_key_hex_input).small()),
                                    ),
                            )
                            .child(div().text_sm().child(self.ui_text("Customer Identity Profile")))
                            .child(
                                v_form()
                                    .small()
                                    .label_width(px(COMPACT_CONFIG_LABEL_WIDTH_PX))
                                    .columns(2)
                                    .child(
                                        field()
                                            .label(self.ui_text("Customer CIS"))
                                            .child(Input::new(&self.customer_cis_input).small()),
                                    )
                                    .child(
                                        field()
                                            .label(self.ui_text("Bank Code"))
                                            .child(Input::new(&self.customer_bank_code_input).small()),
                                    )
                                    .child(
                                        field()
                                            .label(self.ui_text("Login ID"))
                                            .description(self.ui_text("Auto-derived from certificate ASN.1 CN when empty."))
                                            .child(Input::new(&self.customer_login_id_input).small()),
                                    )
                                    .child(
                                        field()
                                            .label(self.ui_text("Default Account Number"))
                                            .child(Input::new(&self.default_account_no_input).small()),
                                    )
                                    .child(
                                        field()
                                            .label(self.ui_text("Default Currency"))
                                            .child(Input::new(&self.default_currency_input).small()),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .gap_y_2()
                                    .p_3()
                                    .border_1()
                                    .border_color(cx.theme().border)
                                    .rounded_lg()
                                    .bg(cx.theme().secondary.opacity(0.03))
                                    .child(div().text_sm().child(self.ui_text("Runtime Settings")))
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(cx.theme().muted_foreground)
                                            .child(self.ui_text("Applies to connection probe and API requests. Not persisted in the config file.")),
                                    )
                                    .child(
                                        v_form()
                                            .small()
                                            .label_width(px(COMPACT_CONFIG_LABEL_WIDTH_PX))
                                            .columns(2)
                                            .child(
                                                field()
                                                    .label(self.ui_text("Timeout (ms)"))
                                                    .required(true)
                                                    .child(Input::new(&self.timeout_ms_input).small()),
                                            ),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .gap_y_2()
                                    .p_3()
                                    .border_1()
                                    .border_color(cx.theme().border)
                                    .rounded_lg()
                                    .bg(cx.theme().secondary.opacity(0.04))
                                    .child(
                                        h_flex()
                                            .w_full()
                                            .items_center()
                                            .justify_between()
                                            .flex_wrap()
                                            .gap_x_2()
                                            .gap_y_2()
                                            .child(div().text_sm().child(self.ui_text("Certificate Diagnostics")))
                                            .child(
                                                Button::new("refresh-certificate-info")
                                                    .label(self.ui_text("Refresh Cert Info"))
                                                    .small()
                                                    .outline()
                                                    .on_click(cx.listener(
                                                        Self::on_refresh_certificate_info,
                                                    )),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(cx.theme().muted_foreground)
                                            .child(self.ui_text("Auto-detects PEM/TXT vs DER, shows parsed cert/public key info, and verifies customer cert against private key.")),
                                    )
                                    .child(div().text_xs().child(self.ui_text("Customer Certificate")))
                                    .child(render_readonly_text_block(
                                        &self.customer_cert_info,
                                        190.,
                                        cx,
                                    ))
                                    .child(div().text_xs().child(self.ui_text("Gateway Certificate")))
                                    .child(render_readonly_text_block(
                                        &self.gateway_cert_info,
                                        160.,
                                        cx,
                                    ))
                                    .child(if self.customer_key_pair_status.starts_with("OK:") {
                                        Alert::success(
                                            "customer-keypair-status-ok",
                                            self.localize_runtime_text(&self.customer_key_pair_status),
                                        )
                                        .small()
                                    } else if self
                                        .customer_key_pair_status
                                        .starts_with("ERROR:")
                                    {
                                        Alert::error(
                                            "customer-keypair-status-error",
                                            self.localize_runtime_text(&self.customer_key_pair_status),
                                        )
                                        .small()
                                    } else {
                                        Alert::info(
                                            "customer-keypair-status-info",
                                            self.localize_runtime_text(&self.customer_key_pair_status),
                                        )
                                        .small()
                                    }),
                            )
                            .child(
                                h_flex()
                                    .gap_x_2()
                                    .gap_y_2()
                                    .flex_wrap()
                                    .child(
                                        Button::new("reload-config")
                                            .label(self.ui_text("Reload Config"))
                                            .small()
                                            .on_click(cx.listener(Self::on_reload_config)),
                                    )
                                    .child(
                                        Button::new("save-config")
                                            .label(self.ui_text("Save Config"))
                                            .small()
                                            .on_click(cx.listener(Self::on_save_config)),
                                    )
                                    .child(
                                        Button::new("test-server-connection")
                                            .label(self.ui_text("Test Connection"))
                                            .small()
                                            .outline()
                                            .loading(self.connection_test_in_flight)
                                            .on_click(cx.listener(Self::on_test_connection)),
                                    )
                                    .child(
                                        Button::new("start-api-test")
                                            .small()
                                            .label(self.ui_text("Next: Choose API"))
                                            .on_click(cx.listener(Self::on_start_api_test)),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .gap_y_2()
                                    .p_3()
                                    .border_1()
                                    .border_color(cx.theme().border)
                                    .rounded_lg()
                                    .child(div().text_sm().child(self.ui_text("Server Connection")))
                                    .child(div().text_xs().text_color(cx.theme().muted_foreground).child(connection_check_message))
                                    .child(if self.connection_test_in_flight {
                                        Alert::info(
                                            "connection-status-loading",
                                            self.localize_runtime_text(&self.connection_status),
                                        )
                                        .small()
                                    } else if self.connection_status.starts_with("Reachable") {
                                        Alert::success(
                                            "connection-status-success",
                                            self.localize_runtime_text(&self.connection_status),
                                        )
                                        .small()
                                    } else if self.connection_status == "Unreachable" {
                                        Alert::error(
                                            "connection-status-error",
                                            self.localize_runtime_text(&self.connection_status),
                                        )
                                        .small()
                                    } else {
                                        Alert::warning(
                                            "connection-status-idle",
                                            self.localize_runtime_text(&self.connection_status),
                                        )
                                        .small()
                                    })
                                    .when(!self.connection_details.trim().is_empty(), |this| {
                                        this.child(div().text_xs().child(self.connection_details.clone()))
                                    }),
                            )
                            .when(!self.config_feedback.trim().is_empty(), |this| {
                                this.child(
                                    Alert::info(
                                        "config-feedback-alert",
                                        self.localize_runtime_text(&self.config_feedback),
                                    )
                                    .small(),
                                )
                            })
                            .when(!self.form_feedback.trim().is_empty(), |this| {
                                this.child(
                                    Alert::info(
                                        "form-feedback-on-start",
                                        self.localize_runtime_text(&self.form_feedback),
                                    )
                                    .small(),
                                )
                            }),
                    ),
            )
            .into_any_element()
    }

    fn render_field_row(
        &self,
        field_ix: usize,
        form_field: &ApiFormField,
        cx: &mut Context<Self>,
    ) -> Field {
        let label = form_field.spec.name.clone();
        let mut helper_parts = vec![
            format!("{} {}", self.ui_text("type"), form_field.spec.raw_type),
            format!("{} {}", self.ui_text("len<="), form_field.spec.max_len),
        ];
        let example = form_field.spec.example.trim();
        if !example.is_empty() {
            helper_parts.push(format!("{} {}", self.ui_text("ex"), example));
        }
        let description = form_field.spec.description.trim();
        if !description.is_empty() {
            helper_parts.push(description.to_string());
        }
        if Self::is_transaction_history_cny_amount_field(&form_field.spec.name) {
            helper_parts.push(
                self.ui_text(
                    "Enter CNY yuan amount with 0.01 precision; request sends Fen integer.",
                )
                .to_string(),
            );
        }
        let helper = helper_parts.join(" | ");

        let control = match &form_field.control {
            FieldControl::Text(state) => Input::new(state).small().into_any_element(),
            FieldControl::Number(state) => {
                let number_input = NumberInput::new(state).small().when(
                    Self::is_transaction_history_cny_amount_field(&form_field.spec.name),
                    |this| {
                        this.suffix(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(self.ui_text("CNY")),
                        )
                    },
                );
                number_input.into_any_element()
            }
            FieldControl::Date(state) => DatePicker::new(state)
                .small()
                .cleanable(true)
                .number_of_months(1)
                .into_any_element(),
        };

        field()
            .label(label)
            .required(self.is_field_effectively_required(form_field))
            .description(helper)
            .child(h_flex().w_full().gap_x_2().child(control).when(
                form_field.spec.kind == ApiFieldKind::MoneyFen
                    && !Self::is_transaction_history_cny_amount_field(&form_field.spec.name),
                |this| {
                    this.child(
                        Button::new(("money-fen", field_ix))
                            .label(self.ui_text("Yuan -> Fen"))
                            .small()
                            .ghost()
                            .on_click(cx.listener(move |this, evt, window, cx| {
                                this.on_convert_money_field(field_ix, evt, window, cx);
                            })),
                    )
                },
            ))
    }

    fn render_api_selection_screen(&self, cx: &mut Context<Self>) -> AnyElement {
        let base_url = self.base_url_input.read(cx).value().to_string();
        let app_id = self.app_id_input.read(cx).value().to_string();
        let theme_toggle_label = if cx.theme().is_dark() {
            self.ui_text("Use Light Theme")
        } else {
            self.ui_text("Use Dark Theme")
        };

        div()
            .size_full()
            .overflow_y_scrollbar()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(
                v_flex()
                    .w_full()
                    .gap_y_3()
                    .p_4()
                    .child(
                        h_flex()
                            .w_full()
                            .justify_between()
                            .items_center()
                            .flex_wrap()
                            .gap_y_2()
                            .gap_x_2()
                            .child(
                                v_flex()
                                    .gap_y_1()
                                    .child(
                                        div().text_lg().child(self.ui_text("ICBC API Workbench")),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(cx.theme().muted_foreground)
                                            .child(self.ui_text("Step 2: Choose API")),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(cx.theme().muted_foreground)
                                            .child(format!(
                                                "{} base_url={base_url}, app_id={app_id}",
                                                self.ui_text("Connected config:")
                                            )),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .flex_wrap()
                                    .gap_y_2()
                                    .gap_x_2()
                                    .child(
                                        Button::new("back-to-config-from-selection")
                                            .label(self.ui_text("Back To Config"))
                                            .small()
                                            .on_click(cx.listener(Self::on_back_to_config)),
                                    )
                                    .child(
                                        Button::new("save-config-from-selection")
                                            .label(self.ui_text("Save Config"))
                                            .small()
                                            .on_click(cx.listener(Self::on_save_config)),
                                    )
                                    .child(
                                        Button::new("test-connection-from-selection")
                                            .label(self.ui_text("Test Connection"))
                                            .small()
                                            .outline()
                                            .loading(self.connection_test_in_flight)
                                            .on_click(cx.listener(Self::on_test_connection)),
                                    )
                                    .child(
                                        Button::new("switch-lang-zh-from-selection")
                                            .label("简体中文")
                                            .small()
                                            .when(self.ui_language == UiLanguage::ZhCn, |this| {
                                                this.primary()
                                            })
                                            .when(self.ui_language != UiLanguage::ZhCn, |this| {
                                                this.outline()
                                            })
                                            .on_click(cx.listener(Self::on_set_language_zh_cn)),
                                    )
                                    .child(
                                        Button::new("switch-lang-en-from-selection")
                                            .label("English")
                                            .small()
                                            .when(self.ui_language == UiLanguage::EnUs, |this| {
                                                this.primary()
                                            })
                                            .when(self.ui_language != UiLanguage::EnUs, |this| {
                                                this.outline()
                                            })
                                            .on_click(cx.listener(Self::on_set_language_en_us)),
                                    )
                                    .child(
                                        Button::new("toggle-theme-from-selection")
                                            .label(theme_toggle_label)
                                            .small()
                                            .outline()
                                            .on_click(cx.listener(Self::on_toggle_theme)),
                                    ),
                            ),
                    )
                    .child(
                        v_flex()
                            .gap_y_2()
                            .p_3()
                            .border_1()
                            .border_color(cx.theme().border)
                            .rounded_lg()
                            .bg(cx.theme().secondary.opacity(0.05))
                            .child(
                                div()
                                    .text_sm()
                                    .child(self.ui_text("API Workflow Selection")),
                            )
                            .child(div().text_xs().child(
                                self.ui_text("Pick one API to enter its dedicated execution page."),
                            ))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(format!(
                                        "{} {} {}",
                                        self.ui_text("Loaded"),
                                        self.api_forms.len(),
                                        self.ui_text("API definitions from res/api_doc.")
                                    )),
                            )
                            .children(OPERATION_SPECS.iter().enumerate().map(|(ix, spec)| {
                                let selected = self.selected_operation == spec.op;
                                h_flex()
                                    .w_full()
                                    .items_start()
                                    .justify_between()
                                    .flex_wrap()
                                    .gap_x_3()
                                    .gap_y_2()
                                    .p_3()
                                    .border_1()
                                    .border_color(cx.theme().border)
                                    .rounded_md()
                                    .when(selected, |this| {
                                        this.bg(cx.theme().secondary.opacity(0.08))
                                    })
                                    .child(
                                        v_flex()
                                            .gap_y_1()
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .child(self.operation_label(spec.op)),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(cx.theme().muted_foreground)
                                                    .child(self.operation_description(spec.op)),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(cx.theme().muted_foreground)
                                                    .child(format!(
                                                        "{}={} | {}={}",
                                                        self.ui_text("endpoint"),
                                                        spec.endpoint,
                                                        self.ui_text("trans_code"),
                                                        spec.trans_code
                                                    )),
                                            ),
                                    )
                                    .child(
                                        Button::new(("open-operation-execution", ix))
                                            .label(if selected {
                                                self.ui_text("Continue")
                                            } else {
                                                self.ui_text("Open API")
                                            })
                                            .small()
                                            .when(selected, |this| this.primary())
                                            .when(!selected, |this| this.outline())
                                            .on_click(cx.listener(move |this, evt, window, cx| {
                                                this.on_open_operation_execution(
                                                    spec.op, evt, window, cx,
                                                );
                                            })),
                                    )
                                    .into_any_element()
                            })),
                    )
                    .when(!self.config_feedback.trim().is_empty(), |this| {
                        this.child(
                            Alert::info(
                                "config-feedback-on-selection",
                                self.localize_runtime_text(&self.config_feedback),
                            )
                            .small(),
                        )
                    })
                    .when(!self.form_feedback.trim().is_empty(), |this| {
                        this.child(
                            Alert::info(
                                "form-feedback-on-selection",
                                self.localize_runtime_text(&self.form_feedback),
                            )
                            .small(),
                        )
                    }),
            )
            .into_any_element()
    }

    fn render_api_execution_screen(&self, cx: &mut Context<Self>) -> AnyElement {
        let base_url = self.base_url_input.read(cx).value().to_string();
        let app_id = self.app_id_input.read(cx).value().to_string();
        let selected_endpoint = self.endpoint_input.read(cx).value().to_string();
        let preflight_blockers = self.request_blockers(cx);
        let missing_manual_fields = self.required_fields_missing_manual_input(cx);
        let theme_toggle_label = if cx.theme().is_dark() {
            self.ui_text("Use Light Theme")
        } else {
            self.ui_text("Use Dark Theme")
        };
        let preflight_message = if preflight_blockers.is_empty() {
            self.ui_text("Preflight ready: request can be sent.")
                .to_string()
        } else {
            format!(
                "{} {}",
                self.ui_text("Resolve before sending:"),
                summarize_items(&preflight_blockers, 4)
            )
        };
        let response_body_is_json = is_json_text(&self.response.response_body);
        let response_raw_view_height = if response_body_is_json { 180. } else { 220. };

        div()
            .size_full()
            .overflow_y_scrollbar()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(
                v_flex()
                    .w_full()
                    .gap_y_3()
                    .p_4()
                    .child(
                        h_flex()
                            .w_full()
                            .justify_between()
                            .items_center()
                            .flex_wrap()
                            .gap_y_2()
                            .gap_x_2()
                            .child(
                                v_flex()
                                    .gap_y_1()
                                    .child(div().text_lg().child(self.ui_text("ICBC API Workbench")))
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(cx.theme().muted_foreground)
                                            .child(self.ui_text("Step 3: Execute API")),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(cx.theme().muted_foreground)
                                            .child(format!(
                                                "{} base_url={base_url}, app_id={app_id}",
                                                self.ui_text("Connected config:")
                                            )),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .flex_wrap()
                                    .gap_y_2()
                                    .gap_x_2()
                                    .child(
                                        Button::new("back-to-config")
                                            .label(self.ui_text("Back To Config"))
                                            .small()
                                            .on_click(cx.listener(Self::on_back_to_config)),
                                    )
                                    .child(
                                        Button::new("back-to-api-selection")
                                            .label(self.ui_text("Choose API"))
                                            .small()
                                            .outline()
                                            .on_click(cx.listener(Self::on_back_to_api_selection)),
                                    )
                                    .child(
                                        Button::new("save-config-from-test")
                                            .label(self.ui_text("Save Config"))
                                            .small()
                                            .on_click(cx.listener(Self::on_save_config)),
                                    )
                                    .child(
                                        Button::new("test-connection-from-test")
                                            .label(self.ui_text("Test Connection"))
                                            .small()
                                            .outline()
                                            .loading(self.connection_test_in_flight)
                                            .on_click(cx.listener(Self::on_test_connection)),
                                    )
                                    .child(
                                        Button::new("switch-lang-zh-from-test")
                                            .label("简体中文")
                                            .small()
                                            .when(self.ui_language == UiLanguage::ZhCn, |this| {
                                                this.primary()
                                            })
                                            .when(self.ui_language != UiLanguage::ZhCn, |this| {
                                                this.outline()
                                            })
                                            .on_click(cx.listener(Self::on_set_language_zh_cn)),
                                    )
                                    .child(
                                        Button::new("switch-lang-en-from-test")
                                            .label("English")
                                            .small()
                                            .when(self.ui_language == UiLanguage::EnUs, |this| {
                                                this.primary()
                                            })
                                            .when(self.ui_language != UiLanguage::EnUs, |this| {
                                                this.outline()
                                            })
                                            .on_click(cx.listener(Self::on_set_language_en_us)),
                                    )
                                    .child(
                                        Button::new("toggle-theme-from-test")
                                            .label(theme_toggle_label)
                                            .small()
                                            .outline()
                                            .on_click(cx.listener(Self::on_toggle_theme)),
                                    ),
                            )
                    )
                    .when(!self.config_feedback.trim().is_empty(), |this| {
                        this.child(
                            Alert::info(
                                "config-feedback-on-test",
                                self.localize_runtime_text(&self.config_feedback),
                            )
                            .small(),
                        )
                    })
                    .child(
                        v_flex()
                            .gap_y_2()
                            .p_3()
                            .border_1()
                            .border_color(cx.theme().border)
                            .rounded_lg()
                            .bg(cx.theme().secondary.opacity(0.05))
                            .child(
                                div()
                                    .text_sm()
                                    .child(self.ui_text("Selected API")),
                            )
                            .child(
                                self.active_operation_spec()
                                    .map(|spec| {
                                        v_flex()
                                            .gap_y_1()
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .child(self.operation_label(spec.op)),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(cx.theme().muted_foreground)
                                                    .child(self.operation_description(spec.op)),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(cx.theme().muted_foreground)
                                                    .child(format!(
                                                        "{}={} | {}={}",
                                                        self.ui_text("endpoint"),
                                                        spec.endpoint,
                                                        self.ui_text("trans_code"),
                                                        spec.trans_code
                                                    )),
                                            )
                                    })
                                    .unwrap_or_else(|| {
                                        div()
                                            .text_xs()
                                            .text_color(cx.theme().muted_foreground)
                                            .child(self.ui_text("Current step endpoint: unavailable"))
                                    }),
                            )
                            .child(div().text_xs().text_color(cx.theme().muted_foreground).child(
                                format!(
                                    "{} {} {}",
                                    self.ui_text("Loaded from res/api_doc"),
                                    self.api_forms.len(),
                                    self.ui_text("API definitions from res/api_doc. Use 'Choose API' to switch.")
                                ),
                            )),
                    )
                    .child(
                        v_flex()
                            .gap_y_2()
                            .p_3()
                            .border_1()
                            .border_color(cx.theme().border)
                            .rounded_lg()
                            .child(
                                div()
                                    .text_sm()
                                    .child(self.ui_text("Preflight Checklist")),
                            )
                            .child(if preflight_blockers.is_empty() {
                                Alert::success("request-preflight-ok", preflight_message).small()
                            } else {
                                Alert::warning("request-preflight-warning", preflight_message)
                                    .small()
                            })
                            .when(!missing_manual_fields.is_empty(), |this| {
                                this.child(div().text_xs().child(format!(
                                    "{} {}",
                                    self.ui_text("Fields that still need manual input:"),
                                    summarize_items(&missing_manual_fields, 8)
                                )))
                            }),
                    )
                    .child(
                        h_flex()
                            .w_full()
                            .items_start()
                            .flex_wrap()
                            .gap_x_3()
                            .gap_y_3()
                            .child(
                                v_flex()
                                    .flex_grow()
                                    .flex_shrink()
                                    .flex_basis(relative(TESTER_LEFT_PANEL_RATIO))
                                    .min_w(px(TESTER_PANEL_MIN_WIDTH_PX))
                                    .gap_y_2()
                                    .p_3()
                                    .border_1()
                                    .border_color(cx.theme().border)
                                    .rounded_lg()
                                    .bg(cx.theme().secondary.opacity(0.04))
                                    .child(div().text_sm().child(self.ui_text("Request")))
                                    .child(
                                        v_form()
                                            .small()
                                            .label_width(px(COMPACT_REQUEST_LABEL_WIDTH_PX))
                                            .columns(1)
                                            .child(
                                                field()
                                                    .label(self.ui_text("Endpoint"))
                                                    .required(true)
                                                    .child(Input::new(&self.endpoint_input).small()),
                                            )
                                            .child(
                                                field().label(self.ui_text("Current Endpoint")).child(
                                                    div()
                                                        .text_xs()
                                                        .child(selected_endpoint.clone()),
                                                ),
                                            ),
                                    )
                                    .when(!self.form_feedback.trim().is_empty(), |this| {
                                        this.child(
                                            Alert::info(
                                                "form-feedback-on-test",
                                                self.localize_runtime_text(&self.form_feedback),
                                            )
                                            .small(),
                                        )
                                    })
                                    .when_some(self.selected_api(), |this, api| {
                                        this.child(
                                            v_flex()
                                                .gap_y_1()
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .child(format!(
                                                            "{}: {}",
                                                            self.ui_text("API Name"),
                                                            api.doc.title
                                                        )),
                                                )
                                                .child(
                                                    div().text_xs().text_color(cx.theme().muted_foreground).child(format!(
                                                        "{}: {}",
                                                        self.ui_text("API Source"),
                                                        api.doc.source_path
                                                    )),
                                                ),
                                        )
                                        .child(
                                            v_form()
                                                .small()
                                                .label_width(px(COMPACT_REQUEST_LABEL_WIDTH_PX))
                                                .columns(1)
                                                .children(api.fields.iter().enumerate().map(
                                                    |(field_ix, field)| {
                                                        self.render_field_row(field_ix, field, cx)
                                                    },
                                                )),
                                        )
                                    })
                                    .child(
                                        h_flex()
                                            .flex_wrap()
                                            .gap_x_2()
                                            .gap_y_2()
                                            .child(
                                                Button::new("apply-customer-defaults")
                                                    .label(self.ui_text("Apply Customer Defaults"))
                                                    .small()
                                                    .ghost()
                                                    .on_click(cx.listener(
                                                        Self::on_apply_customer_defaults,
                                                    )),
                                            )
                                            .child(
                                                Button::new("generate-form-json")
                                                    .label(self.ui_text("Generate JSON"))
                                                    .small()
                                                    .on_click(cx.listener(Self::on_generate_json)),
                                            )
                                            .child(
                                                Button::new("reset-step-form")
                                                    .label(self.ui_text("Reset Step"))
                                                    .small()
                                                    .ghost()
                                                    .on_click(cx.listener(Self::on_reset_selected_form)),
                                            )
                                            .child(
                                                Button::new("send-request")
                                                    .label(self.ui_text("Send API Test"))
                                                    .loading(self.request_in_flight)
                                                    .on_click(cx.listener(Self::on_send_request)),
                                            ),
                                    )
                                    .when(
                                        !self.last_submitted_payment_f_seq_no.is_empty(),
                                        |this| {
                                            this.child(div().text_xs().child(format!(
                                                "{} {} {}",
                                                self.ui_text("Last submitted payment f_seq_no:"),
                                                self.last_submitted_payment_f_seq_no
                                                ,
                                                self.ui_text("(auto-used in step 3)")
                                            )))
                                        },
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .child(self.ui_text("Generated Biz Content JSON")),
                                    )
                                    .child(
                                        Input::new(&self.generated_biz_content_input)
                                            .w_full()
                                            .h(px(220.)),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .flex_grow()
                                    .flex_shrink()
                                    .flex_basis(relative(TESTER_RIGHT_PANEL_RATIO))
                                    .min_w(px(TESTER_PANEL_MIN_WIDTH_PX))
                                    .gap_y_2()
                                    .p_3()
                                    .border_1()
                                    .border_color(cx.theme().border)
                                    .rounded_lg()
                                    .child(div().text_sm().child(self.ui_text("Response")))
                                    .child(if self.response.status_line.starts_with('2') {
                                        Alert::success(
                                            "response-status-success",
                                            self.localize_runtime_text(&self.response.status_line),
                                        )
                                        .small()
                                    } else if self.response.status_line == "Sending request..." {
                                        Alert::info(
                                            "response-status-sending",
                                            self.localize_runtime_text(&self.response.status_line),
                                        )
                                        .small()
                                    } else if self.response.status_line.is_empty()
                                        || self.response.status_line == "No request sent yet"
                                    {
                                        Alert::warning(
                                            "response-status-idle",
                                            self.localize_runtime_text(&self.response.status_line),
                                        )
                                        .small()
                                    } else {
                                        Alert::error(
                                            "response-status-error",
                                            self.localize_runtime_text(&self.response.status_line),
                                        )
                                        .small()
                                    })
                                    .when(!self.response.signature_feedback.trim().is_empty(), |this| {
                                        this.child(
                                            Alert::info(
                                                "response-signature-feedback",
                                                format!(
                                                    "{}: {}",
                                                    self.ui_text("Response Signature Verify"),
                                                    self.response.signature_feedback
                                                ),
                                            )
                                            .small(),
                                        )
                                    })
                                    .when(!self.response.friendly_error.trim().is_empty(), |this| {
                                        this.child(
                                            Alert::warning(
                                                "response-friendly-error",
                                                self.localize_runtime_text(
                                                    &self.response.friendly_error,
                                                ),
                                            )
                                            .small(),
                                        )
                                    })
                                    .child(
                                        div()
                                            .text_xs()
                                            .child(self.ui_text("Response Headers")),
                                    )
                                    .child(
                                        div()
                                            .p_2()
                                            .border_1()
                                            .border_color(cx.theme().border)
                                            .rounded_md()
                                            .text_xs()
                                            .child(self.response.response_headers.clone()),
                                    )
                                    .when(
                                        self.selected_operation
                                            == BankOperation::TransactionHistory,
                                        |this| {
                                            let has_next_tag = !self.history_next_tag.trim().is_empty();
                                            let next_tag_text = if has_next_tag {
                                                self.history_next_tag.clone()
                                            } else {
                                                self.ui_text("(empty)").to_string()
                                            };
                                            this.child(
                                                v_flex()
                                                    .gap_y_1()
                                                    .p_2()
                                                    .border_1()
                                                    .border_color(cx.theme().border)
                                                    .rounded_md()
                                                    .child(div().text_xs().child(format!(
                                                        "{}: {}={} {}={}",
                                                        self.ui_text("Transaction Paging"),
                                                        self.ui_text("loaded_pages"),
                                                        self.history_loaded_pages,
                                                        self.ui_text("total_records"),
                                                        self.history_records.len()
                                                    )))
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(cx.theme().muted_foreground)
                                                            .child(format!(
                                                                "{}: {}",
                                                                self.ui_text("next_tag for next request"),
                                                                next_tag_text
                                                            )),
                                                    )
                                                    .child(
                                                        h_flex()
                                                            .gap_x_2()
                                                            .gap_y_1()
                                                            .flex_wrap()
                                                            .child(
                                                                Button::new("history-apply-next-tag")
                                                                    .label(self.ui_text("Apply Next Tag"))
                                                                    .small()
                                                                    .outline()
                                                                    .on_click(cx.listener(
                                                                        Self::on_apply_history_next_tag,
                                                                    )),
                                                            )
                                                            .child(
                                                                Button::new("history-load-next-page")
                                                                    .label(self.ui_text("Load Next Page"))
                                                                    .small()
                                                                    .loading(self.request_in_flight)
                                                                    .when(!has_next_tag, |this| {
                                                                        this.outline()
                                                                    })
                                                                    .on_click(cx.listener(
                                                                        Self::on_load_next_history_page,
                                                                    )),
                                                            )
                                                            .child(
                                                                Button::new("history-reset-paging")
                                                                    .label(self.ui_text("Reset Paging"))
                                                                    .small()
                                                                    .ghost()
                                                                    .on_click(cx.listener(
                                                                        Self::on_reset_history_paging,
                                                                    )),
                                                            ),
                                                    ),
                                            )
                                        },
                                    )
                                    .when(
                                        self.selected_operation
                                            == BankOperation::TransactionHistory
                                            && !self.history_records.is_empty(),
                                        |this| {
                                        this.child(div().text_xs().child(format!(
                                            "{} ({})",
                                            self.ui_text("Parsed Transaction Records"),
                                            self.history_records.len()
                                        )))
                                        .children(
                                            self.history_records
                                                .iter()
                                                .take(20)
                                                .enumerate()
                                                .map(|(ix, record)| {
                                                    h_flex()
                                                        .w_full()
                                                        .gap_x_2()
                                                        .gap_y_1()
                                                        .flex_wrap()
                                                        .items_center()
                                                        .child(
                                                            Button::new(("history-to-ebill", ix))
                                                                .label(self.ui_text("Use For EBill"))
                                                                .small()
                                                                .outline()
                                                                .on_click(cx.listener(
                                                                    move |this, evt, window, cx| {
                                                                        this.on_use_history_record_for_ebill(
                                                                            ix, evt, window, cx,
                                                                        );
                                                                    },
                                                                )),
                                                        )
                                                        .child(div().text_xs().child(format!(
                                                            "{}={} {}={} {}={} {}={} {}={} {}={} {}={} {}={} {}={} {}={}",
                                                            self.ui_text("date"),
                                                            record.work_date,
                                                            self.ui_text("tran_serial_no"),
                                                            record.tran_serial_no,
                                                            self.ui_text("area"),
                                                            record.area_code,
                                                            self.ui_text("net"),
                                                            record.net_code,
                                                            self.ui_text("teller"),
                                                            if record.teller_code.is_empty() {
                                                                record.teller_no.clone()
                                                            } else {
                                                                record.teller_code.clone()
                                                            },
                                                            self.ui_text("recip"),
                                                            record.recip_account_no,
                                                            self.ui_text("debit"),
                                                            record.debit_amount,
                                                            self.ui_text("credit"),
                                                            record.credit_amount,
                                                            self.ui_text("summary"),
                                                            record.summary,
                                                            self.ui_text("t_info_new"),
                                                            record.t_info_new
                                                        )))
                                                        .into_any_element()
                                                }),
                                        )
                                    },
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .child(self.ui_text("Signed Request Preview")),
                                    )
                                    .child(
                                        Input::new(&self.request_preview_input)
                                            .w_full()
                                            .h(px(180.)),
                                    )
                                    .child(div().text_xs().child(format!(
                                        "{} ({} {})",
                                        self.ui_text("Response Body"),
                                        self.response.response_body.chars().count()
                                        ,
                                        self.ui_text("chars")
                                    )))
                                    .when(response_body_is_json, |this| {
                                        this.child(
                                            div()
                                                .text_xs()
                                                .text_color(cx.theme().muted_foreground)
                                                .child(self.ui_text("JSON Highlight View")),
                                        )
                                        .child(
                                            div().w_full().h(px(180.)).min_h(px(180.)).child(
                                                Input::new(&self.response_body_input)
                                                    .w_full()
                                                    .h_full(),
                                            ),
                                        )
                                    })
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(cx.theme().muted_foreground)
                                            .child(if response_body_is_json {
                                                self.ui_text("Raw Text View")
                                            } else {
                                                self.ui_text("Response Text View")
                                            }),
                                    )
                                    .child(
                                        render_readonly_text_block(
                                            &self.response.response_body,
                                            response_raw_view_height,
                                            cx,
                                        ),
                                    ),
                            ),
                    ),
            )
            .into_any_element()
    }
}

impl Render for ApiWorkbench {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match self.screen {
            WorkbenchScreen::ConfigSetup => self.render_start_screen(cx),
            WorkbenchScreen::ApiSelect => self.render_api_selection_screen(cx),
            WorkbenchScreen::ApiExecute => self.render_api_execution_screen(cx),
        }
    }
}
