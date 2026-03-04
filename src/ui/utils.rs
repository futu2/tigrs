use chrono::NaiveDate;
use gpui::{AnyElement, App, Context, IntoElement, ParentElement, Styled, Window, div, px};
use gpui_component::{ActiveTheme, calendar::Date as CalendarDate, scroll::ScrollableElement};
use rust_i18n::t;
use serde_json::{Map, Value};

use super::{
    ApiFormField, ApiWorkbench, CustomerProfile, FieldControl, HistoryRecord, TInfoNewParts,
};

pub(super) fn summarize_items(items: &[String], max_items: usize) -> String {
    if items.is_empty() {
        return String::new();
    }

    let shown = items
        .iter()
        .take(max_items)
        .cloned()
        .collect::<Vec<_>>()
        .join("; ");
    if items.len() > max_items {
        format!(
            "{shown}; {}",
            t!("+%{count} more", count = items.len() - max_items)
        )
    } else {
        shown
    }
}

pub(super) fn render_readonly_text_block(text: &str, height_px: f32, cx: &App) -> AnyElement {
    let sanitized = sanitize_for_display(text);
    let total_lines = sanitized.lines().count();
    let max_lines = 800usize;

    let mut block = div()
        .w_full()
        .h(px(height_px))
        .min_h(px(height_px))
        .overflow_y_scrollbar()
        .p_2()
        .border_1()
        .border_color(cx.theme().border)
        .rounded_md()
        .bg(cx.theme().secondary.opacity(0.02))
        .text_xs();

    if sanitized.trim().is_empty() {
        return block
            .child(
                div()
                    .text_color(cx.theme().muted_foreground)
                    .child(t!("(empty response body)").to_string()),
            )
            .into_any_element();
    }

    block = block.children(
        sanitized
            .lines()
            .take(max_lines)
            .map(|line| div().child(line.to_string()).into_any_element()),
    );

    if total_lines > max_lines {
        block = block.child(
            div().text_color(cx.theme().muted_foreground).child(
                t!(
                    "... truncated: showing first %{shown} of %{total} lines ...",
                    shown = max_lines,
                    total = total_lines
                )
                .to_string(),
            ),
        );
    }

    block.into_any_element()
}

pub(super) fn is_json_text(raw: &str) -> bool {
    let trimmed = raw.trim();
    !trimmed.is_empty() && serde_json::from_str::<Value>(trimmed).is_ok()
}

fn sanitize_for_display(raw: &str) -> String {
    let mut output = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch == '\n' || ch == '\r' || ch == '\t' || !ch.is_control() {
            output.push(ch);
        } else {
            output.push_str(&format!("\\x{:02X}", ch as u32));
        }
    }
    output
}

pub(super) fn to_prefixed_lines(items: &[String], prefix: &str) -> String {
    items
        .iter()
        .map(|item| format!("{prefix}{item}"))
        .collect::<Vec<_>>()
        .join("\n")
}

pub(super) fn insert_biz_value(root: &mut Map<String, Value>, path: &str, value: Value) {
    let parts = path.split('/').collect::<Vec<_>>();
    if parts.is_empty() {
        return;
    }

    if parts[0] == "rd" && parts.len() > 1 {
        let entry = root
            .entry("rd".to_string())
            .or_insert_with(|| Value::Array(vec![Value::Object(Map::new())]));

        if !entry.is_array() {
            *entry = Value::Array(vec![Value::Object(Map::new())]);
        }

        if let Some(array) = entry.as_array_mut() {
            if array.is_empty() {
                array.push(Value::Object(Map::new()));
            }

            if let Some(first) = array.get_mut(0).and_then(Value::as_object_mut) {
                insert_nested_value(first, &parts[1..], value);
            }
        }

        return;
    }

    insert_nested_value(root, &parts, value);
}

fn insert_nested_value(root: &mut Map<String, Value>, parts: &[&str], value: Value) {
    if parts.is_empty() {
        return;
    }

    if parts.len() == 1 {
        root.insert(parts[0].to_string(), value);
        return;
    }

    let head = parts[0].to_string();
    let tail = &parts[1..];

    let child = root
        .entry(head)
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut();

    if let Some(child_map) = child {
        insert_nested_value(child_map, tail, value);
    }
}

pub(super) fn field_value_is_empty(field: &ApiFormField, cx: &App) -> bool {
    match &field.control {
        FieldControl::Text(state) | FieldControl::Number(state) => {
            state.read(cx).value().trim().is_empty()
        }
        FieldControl::Date(state) => match state.read(cx).date() {
            CalendarDate::Single(Some(_)) => false,
            _ => true,
        },
    }
}

pub(super) fn set_field_value(
    field: &ApiFormField,
    value: &str,
    window: &mut Window,
    cx: &mut Context<ApiWorkbench>,
) {
    match &field.control {
        FieldControl::Text(state) | FieldControl::Number(state) => {
            state.update(cx, |input, cx| {
                input.set_value(value.to_string(), window, cx);
            });
        }
        FieldControl::Date(state) => {
            if let Some(date) = parse_yyyymmdd(value) {
                state.update(cx, |picker, cx| {
                    picker.set_date(date, window, cx);
                });
            }
        }
    }
}

pub(super) fn suggest_field_value(
    field_name: &str,
    trans_code: &str,
    profile: &CustomerProfile,
    last_submitted_payment_f_seq_no: Option<&str>,
    now_date: &str,
    now_time: &str,
) -> Option<String> {
    let key = field_name.trim().to_lowercase();
    match key.as_str() {
        "trans_code" => Some(trans_code.to_string()),
        "cis" if !profile.cis.is_empty() => Some(profile.cis.clone()),
        "bank_code" if !profile.bank_code.is_empty() => Some(profile.bank_code.clone()),
        "login_id" if !profile.login_id.is_empty() => Some(profile.login_id.clone()),
        "account_no" | "rd/account_no" | "payer_account" | "pay_acc_no" | "acct_no"
            if !profile.account_no.is_empty() =>
        {
            Some(profile.account_no.clone())
        }
        "currency" | "rd/currency" | "curr_type" | "currency_type"
            if !profile.currency.is_empty() =>
        {
            Some(profile.currency.clone())
        }
        "bank_type" | "rd/bank_type" if !profile.bank_code.is_empty() => {
            Some(profile.bank_code.clone())
        }
        "language" => Some("zh_CN".to_string()),
        "tran_date" | "work_date" => Some(now_date.to_string()),
        "tran_time" => Some(now_time.to_string()),
        "signtime" | "sign_time" => Some(format!("{now_date}{now_time}")),
        "qryf_seqno" => last_submitted_payment_f_seq_no
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_string),
        _ => None,
    }
}

pub(super) fn extract_json_top_level_text(raw_json: &str, key: &str) -> Option<String> {
    let value: Value = serde_json::from_str(raw_json).ok()?;
    let obj = value.as_object()?;
    obj.get(key).and_then(json_scalar_to_string)
}

pub(super) fn extract_history_next_tag(response_json: &str) -> Option<String> {
    let value: Value = serde_json::from_str(response_json).ok()?;

    if let Some(response_biz_content) = value.get("response_biz_content") {
        if let Some(next_tag) = find_first_non_empty_text_by_key(response_biz_content, "next_tag") {
            return Some(next_tag);
        }

        if let Value::String(raw_json) = response_biz_content {
            if let Ok(inner) = serde_json::from_str::<Value>(raw_json) {
                if let Some(next_tag) = find_first_non_empty_text_by_key(&inner, "next_tag") {
                    return Some(next_tag);
                }
            }
        }
    }

    find_first_non_empty_text_by_key(&value, "next_tag")
}

pub(super) fn extract_history_records(response_json: &str) -> Vec<HistoryRecord> {
    let Ok(value) = serde_json::from_str::<Value>(response_json) else {
        return Vec::new();
    };

    let Some(records) = find_first_array_by_key(&value, "rd") else {
        return Vec::new();
    };

    records
        .iter()
        .filter_map(|item| {
            let obj = item.as_object()?;
            let work_date = obj
                .get("date")
                .and_then(json_scalar_to_string)
                .or_else(|| obj.get("work_date").and_then(json_scalar_to_string))
                .unwrap_or_default();
            let mut tran_serial_no = obj
                .get("tran_serial_no")
                .and_then(json_scalar_to_string)
                .unwrap_or_default();
            let mut teller_no = obj
                .get("tel_no")
                .and_then(json_scalar_to_string)
                .or_else(|| obj.get("teller_no").and_then(json_scalar_to_string))
                .or_else(|| obj.get("trans_tellno").and_then(json_scalar_to_string))
                .unwrap_or_default();
            let mut teller_code = obj
                .get("teller_code")
                .and_then(json_scalar_to_string)
                .or_else(|| obj.get("teller_no").and_then(json_scalar_to_string))
                .or_else(|| obj.get("tel_no").and_then(json_scalar_to_string))
                .or_else(|| obj.get("trans_tellno").and_then(json_scalar_to_string))
                .unwrap_or_default();
            let mut area_code = obj
                .get("area_code")
                .and_then(json_scalar_to_string)
                .unwrap_or_default();
            let mut net_code = obj
                .get("net_code")
                .and_then(json_scalar_to_string)
                .unwrap_or_default();
            let t_info_new = obj
                .get("t_info_new")
                .and_then(json_scalar_to_string)
                .unwrap_or_default();

            if let Some(parts) = parse_t_info_new(&t_info_new) {
                area_code = parts.area_code;
                net_code = parts.net_code;
                teller_code = parts.teller_code.clone();
                teller_no = parts.teller_code;
                tran_serial_no = parts.tran_serial_no;
            }

            let summary = obj
                .get("summary")
                .and_then(json_scalar_to_string)
                .or_else(|| obj.get("post_script").and_then(json_scalar_to_string))
                .unwrap_or_default();
            let recip_account_no = obj
                .get("recip_account_no")
                .and_then(json_scalar_to_string)
                .or_else(|| obj.get("rec_acc_no").and_then(json_scalar_to_string))
                .unwrap_or_default();
            let debit_amount = obj
                .get("debit_amount")
                .and_then(json_scalar_to_string)
                .unwrap_or_default();
            let credit_amount = obj
                .get("credit_amount")
                .and_then(json_scalar_to_string)
                .unwrap_or_default();

            if tran_serial_no.is_empty()
                && work_date.is_empty()
                && area_code.is_empty()
                && net_code.is_empty()
                && teller_code.is_empty()
            {
                return None;
            }

            Some(HistoryRecord {
                work_date,
                tran_serial_no,
                teller_no,
                teller_code,
                area_code,
                net_code,
                t_info_new,
                summary,
                recip_account_no,
                debit_amount,
                credit_amount,
            })
        })
        .collect::<Vec<_>>()
}

fn parse_t_info_new(raw: &str) -> Option<TInfoNewParts> {
    let text = raw.trim();
    if text.is_empty() {
        return None;
    }

    let mut parts = text.split('|').map(str::trim);
    let area_code = parts.next().unwrap_or_default().to_string();
    let net_code = parts.next().unwrap_or_default().to_string();
    let teller_code = parts.next().unwrap_or_default().to_string();
    let tran_serial_no = parts.next().unwrap_or_default().to_string();

    if area_code.is_empty()
        || net_code.is_empty()
        || teller_code.is_empty()
        || tran_serial_no.is_empty()
    {
        return None;
    }

    Some(TInfoNewParts {
        area_code,
        net_code,
        teller_code,
        tran_serial_no,
    })
}

fn find_first_array_by_key<'a>(value: &'a Value, target_key: &str) -> Option<&'a Vec<Value>> {
    match value {
        Value::Object(map) => {
            if let Some(Value::Array(array)) = map.get(target_key) {
                return Some(array);
            }

            map.values()
                .find_map(|child| find_first_array_by_key(child, target_key))
        }
        Value::Array(array) => array
            .iter()
            .find_map(|child| find_first_array_by_key(child, target_key)),
        _ => None,
    }
}

fn find_first_non_empty_text_by_key(value: &Value, target_key: &str) -> Option<String> {
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                if key.eq_ignore_ascii_case(target_key) {
                    let text = json_scalar_to_string(child)?;
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        return Some(trimmed.to_string());
                    }
                }

                if let Some(found) = find_first_non_empty_text_by_key(child, target_key) {
                    return Some(found);
                }
            }
            None
        }
        Value::Array(items) => items
            .iter()
            .find_map(|child| find_first_non_empty_text_by_key(child, target_key)),
        _ => None,
    }
}

fn json_scalar_to_string(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(flag.to_string()),
        _ => Some(value.to_string()),
    }
}

pub(super) fn parse_yyyymmdd(raw: &str) -> Option<NaiveDate> {
    let text = raw.trim();
    if text.len() != 8 || !text.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    NaiveDate::parse_from_str(text, "%Y%m%d").ok()
}

pub(super) fn parse_money_to_fen(raw: &str) -> Option<i64> {
    let text = raw.trim().replace(',', "");
    if text.is_empty() {
        return None;
    }

    if !text.contains('.') {
        return text.parse::<i64>().ok();
    }

    let (sign, body) = if let Some(rest) = text.strip_prefix('-') {
        (-1_i64, rest)
    } else if let Some(rest) = text.strip_prefix('+') {
        (1_i64, rest)
    } else {
        (1_i64, text.as_str())
    };

    let mut parts = body.split('.');
    let int_part = parts.next()?;
    let frac_part = parts.next().unwrap_or("");
    if parts.next().is_some() {
        return None;
    }
    if !int_part.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    if !frac_part.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }

    let whole = int_part.parse::<i64>().ok()?;
    let mut frac = frac_part.chars().take(2).collect::<String>();
    while frac.len() < 2 {
        frac.push('0');
    }
    let cents = frac.parse::<i64>().ok()?;
    let total = whole.checked_mul(100)?.checked_add(cents)?;
    Some(total.checked_mul(sign)?)
}

pub(super) fn is_valid_cny_amount_input(raw: &str) -> bool {
    let text = raw.trim();
    if text.is_empty() {
        return true;
    }

    if text.starts_with('+') || text.starts_with('-') {
        return false;
    }

    let mut parts = text.split('.');
    let int_part = parts.next().unwrap_or_default();
    let frac_part = parts.next().unwrap_or_default();
    if parts.next().is_some() {
        return false;
    }
    if int_part.is_empty() || !int_part.chars().all(|ch| ch.is_ascii_digit()) {
        return false;
    }
    if frac_part.len() > 2 || !frac_part.chars().all(|ch| ch.is_ascii_digit()) {
        return false;
    }

    true
}

pub(super) fn parse_cny_yuan_to_fen_strict(raw: &str) -> Option<i64> {
    let text = raw.trim().replace(',', "");
    if text.is_empty() {
        return None;
    }
    if text.starts_with('+') || text.starts_with('-') {
        return None;
    }

    let mut parts = text.split('.');
    let int_part = parts.next()?;
    let frac_part = parts.next().unwrap_or("");
    if parts.next().is_some() {
        return None;
    }
    if int_part.is_empty() || !int_part.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    if frac_part.len() > 2 || !frac_part.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }

    let whole = int_part.parse::<i64>().ok()?;
    let mut frac = frac_part.to_string();
    while frac.len() < 2 {
        frac.push('0');
    }
    let cents = frac.parse::<i64>().ok()?;
    whole.checked_mul(100)?.checked_add(cents)
}

#[cfg(test)]
mod tests {
    use super::{
        extract_history_next_tag, is_valid_cny_amount_input, parse_cny_yuan_to_fen_strict,
        parse_t_info_new,
    };

    #[test]
    fn parse_t_info_new_splits_segments_by_pipe() {
        let parsed = parse_t_info_new("1202|0227|26031|000002").expect("should parse t_info_new");
        assert_eq!(parsed.area_code, "1202");
        assert_eq!(parsed.net_code, "0227");
        assert_eq!(parsed.teller_code, "26031");
        assert_eq!(parsed.tran_serial_no, "000002");
    }

    #[test]
    fn transaction_history_amount_uses_cny_with_two_decimals_max() {
        assert!(is_valid_cny_amount_input("123"));
        assert!(is_valid_cny_amount_input("123.4"));
        assert!(is_valid_cny_amount_input("123.45"));
        assert!(!is_valid_cny_amount_input("123.456"));
        assert_eq!(parse_cny_yuan_to_fen_strict("12.34"), Some(1234));
        assert_eq!(parse_cny_yuan_to_fen_strict("12"), Some(1200));
        assert_eq!(parse_cny_yuan_to_fen_strict("12.345"), None);
    }

    #[test]
    fn extract_history_next_tag_from_response_biz_content() {
        let body = r#"{
            "response_biz_content": {
                "return_code": 0,
                "next_tag": "PAGE_TOKEN_002"
            }
        }"#;
        assert_eq!(
            extract_history_next_tag(body),
            Some("PAGE_TOKEN_002".to_string())
        );
    }

    #[test]
    fn extract_history_next_tag_from_stringified_response_biz_content() {
        let body = r#"{
            "response_biz_content": "{\"return_code\":0,\"next_tag\":\"PAGE_TOKEN_003\"}"
        }"#;
        assert_eq!(
            extract_history_next_tag(body),
            Some("PAGE_TOKEN_003".to_string())
        );
    }
}
