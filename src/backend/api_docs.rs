use std::{fs, path::Path};

use anyhow::{Context as _, Result, bail};

const API_DOC_DIR: &str = "res/api_doc";
const EBILL_DOWNLOAD_ENDPOINT: &str =
    "/api/mybank/enterprise/account/tradeinfo/meatebillreceive/V1";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ApiFieldKind {
    Text,
    Number,
    MoneyFen,
    DateYmd,
}

#[derive(Debug, Clone)]
pub(crate) struct ApiField {
    pub name: String,
    pub raw_type: String,
    pub required: bool,
    pub max_len: String,
    pub description: String,
    pub example: String,
    pub kind: ApiFieldKind,
}

#[derive(Debug, Clone)]
pub(crate) struct ApiDoc {
    pub title: String,
    pub endpoint: String,
    pub source_path: String,
    pub fields: Vec<ApiField>,
}

pub(crate) fn load_api_docs() -> Result<Vec<ApiDoc>> {
    let dir = Path::new(API_DOC_DIR);
    if !dir.exists() {
        bail!("API doc directory does not exist: {}", dir.display());
    }

    let mut entries = fs::read_dir(dir)
        .with_context(|| format!("failed to read API doc directory: {}", dir.display()))?
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.path().is_file())
        .filter(|entry| {
            entry
                .path()
                .extension()
                .and_then(|ext| ext.to_str())
                .map(|ext| ext.eq_ignore_ascii_case("md"))
                .unwrap_or(false)
        })
        .collect::<Vec<_>>();

    entries.sort_by_key(|entry| entry.path());

    let mut docs = entries
        .iter()
        .map(|entry| parse_api_doc_file(entry.path().as_path()))
        .collect::<Result<Vec<_>>>()?;

    for doc in &mut docs {
        ensure_ebill_sign_time_field(doc);
    }

    let docs = docs
        .into_iter()
        .filter(|doc| !doc.endpoint.is_empty() && !doc.fields.is_empty())
        .collect::<Vec<_>>();

    if docs.is_empty() {
        bail!(
            "no API docs parsed from {}. ensure markdown files contain request path and request fields",
            dir.display()
        );
    }

    Ok(docs)
}

fn ensure_ebill_sign_time_field(doc: &mut ApiDoc) {
    if doc.endpoint != EBILL_DOWNLOAD_ENDPOINT {
        return;
    }

    let has_sign_time = doc
        .fields
        .iter()
        .any(|field| field.name.eq_ignore_ascii_case("signTime"));
    if has_sign_time {
        return;
    }

    doc.fields.push(ApiField {
        name: "signTime".to_string(),
        raw_type: "str".to_string(),
        required: true,
        max_len: "17".to_string(),
        description: "Signature timestamp, format yyyyMMddHHmmssSSS".to_string(),
        example: "20190917010101111".to_string(),
        kind: ApiFieldKind::Text,
    });
}

fn parse_api_doc_file(path: &Path) -> Result<ApiDoc> {
    let raw = fs::read_to_string(path)
        .with_context(|| format!("failed to read API doc file: {}", path.display()))?;
    let lines = raw.lines().map(str::to_string).collect::<Vec<_>>();

    let title = parse_title(&lines).unwrap_or_else(|| {
        path.file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("unknown")
            .to_string()
    });
    let endpoint = parse_endpoint(&lines).unwrap_or_default();
    let fields = parse_request_fields(&lines);

    Ok(ApiDoc {
        title,
        endpoint,
        source_path: path.display().to_string(),
        fields,
    })
}

fn parse_title(lines: &[String]) -> Option<String> {
    lines
        .iter()
        .map(|line| line.trim())
        .find(|line| line.starts_with("###"))
        .map(|line| line.trim_start_matches('#').trim().to_string())
        .filter(|title| !title.is_empty())
}

fn parse_endpoint(lines: &[String]) -> Option<String> {
    lines
        .iter()
        .find_map(|line| extract_api_path(line))
        .map(|endpoint| {
            if endpoint.starts_with('/') {
                endpoint
            } else {
                format!("/{endpoint}")
            }
        })
}

fn extract_api_path(line: &str) -> Option<String> {
    let marker = "/api/";
    let start = line.find(marker)?;
    let tail = &line[start..];

    let endpoint = tail
        .chars()
        .take_while(|ch| !ch.is_whitespace() && *ch != ')' && *ch != ']' && *ch != '|')
        .collect::<String>()
        .trim_end_matches('?')
        .trim_end_matches(',')
        .to_string();

    (!endpoint.is_empty()).then_some(endpoint)
}

fn parse_request_fields(lines: &[String]) -> Vec<ApiField> {
    let start = lines
        .iter()
        .position(|line| line.contains("###### 4 请求参数"));
    let end = lines
        .iter()
        .position(|line| line.contains("###### 5 通用响应参数"));

    let (start, end) = match (start, end) {
        (Some(s), Some(e)) if e > s => (s + 1, e),
        _ => return Vec::new(),
    };

    let mut fields = Vec::new();
    let mut current_prefix = String::new();

    for line in lines.iter().take(end).skip(start) {
        let trimmed = line.trim();
        if trimmed.starts_with("######") && trimmed.contains("--->") {
            current_prefix = trimmed
                .split("--->")
                .nth(1)
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(|v| format!("{v}/"))
                .unwrap_or_default();
            continue;
        }

        if !trimmed.starts_with('|') {
            continue;
        }

        let cells = split_markdown_row(trimmed);
        if cells.len() < 5 {
            continue;
        }

        let name = normalize_cell(&cells[0]);
        if name.is_empty() || name == "参数名" || is_separator_row(&cells) {
            continue;
        }

        let raw_type = normalize_cell(&cells[1]);
        let required_text = normalize_cell(&cells[2]);
        let max_len = normalize_cell(&cells[3]);
        let description = cells[4..cells.len().saturating_sub(1)]
            .iter()
            .map(|v| normalize_cell(v))
            .collect::<Vec<_>>()
            .join(" | ");
        let example = cells.last().map(|v| normalize_cell(v)).unwrap_or_default();

        if name == "rd" && raw_type.eq_ignore_ascii_case("array") {
            continue;
        }

        let full_name = if !name.contains('/') && !current_prefix.is_empty() {
            format!("{current_prefix}{name}")
        } else {
            name
        };

        if fields.iter().any(|f: &ApiField| f.name == full_name) {
            continue;
        }

        let kind = infer_field_kind(&full_name, &raw_type, &description, &example);
        fields.push(ApiField {
            name: full_name,
            raw_type,
            required: is_required(&required_text),
            max_len,
            description,
            example,
            kind,
        });
    }

    fields
}

fn split_markdown_row(row: &str) -> Vec<String> {
    row.trim()
        .trim_matches('|')
        .split('|')
        .map(|cell| cell.trim().to_string())
        .collect::<Vec<_>>()
}

fn normalize_cell(value: &str) -> String {
    value
        .trim()
        .trim_matches('`')
        .replace("&nbsp;", " ")
        .replace("<br/>", " ")
        .replace("<br>", " ")
        .replace('\t', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn is_separator_row(cells: &[String]) -> bool {
    cells.iter().all(|cell| {
        let stripped = cell.trim().trim_matches('-').trim_matches(':').trim();
        stripped.is_empty()
    })
}

fn is_required(value: &str) -> bool {
    let v = value.trim().to_lowercase();
    v == "true" || v == "yes" || v == "y" || v == "是" || v.contains("必输")
}

fn infer_field_kind(name: &str, raw_type: &str, description: &str, example: &str) -> ApiFieldKind {
    let lowered_name = name.to_lowercase();
    let lowered_desc = description.to_lowercase();
    let lowered_type = raw_type.to_lowercase();
    let lowered_example = example.to_lowercase();
    let is_numeric_type = lowered_type == "int" || lowered_type == "long";

    let is_money = [
        "amount",
        "amt",
        "balance",
        "fee",
        "money",
        "pay_amt",
        "total_amount",
    ]
    .iter()
    .any(|keyword| lowered_name.contains(keyword));

    // Amount-like numeric fields (e.g. max_amount=10000000) should not be inferred as DateYmd
    // just because the example has 8 digits.
    if is_numeric_type && is_money {
        return ApiFieldKind::MoneyFen;
    }

    let is_date = lowered_name.contains("date")
        || lowered_desc.contains("yyyymmdd")
        || lowered_example.chars().all(|ch| ch.is_ascii_digit()) && lowered_example.len() == 8;

    if is_date {
        return ApiFieldKind::DateYmd;
    }

    if !is_numeric_type {
        return ApiFieldKind::Text;
    }

    ApiFieldKind::Number
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{API_DOC_DIR, ApiFieldKind, EBILL_DOWNLOAD_ENDPOINT, load_api_docs};

    #[test]
    fn api_docs_can_be_parsed() {
        let docs = load_api_docs().expect("API docs should be parsed");
        assert!(!docs.is_empty());
        assert!(docs.iter().any(|doc| doc.endpoint.contains("/api/")));
        assert!(docs.iter().all(|doc| !doc.fields.is_empty()));
    }

    #[test]
    fn all_markdown_docs_are_loaded() {
        let expected = fs::read_dir(API_DOC_DIR)
            .expect("API docs directory should exist")
            .filter_map(|entry| entry.ok())
            .filter(|entry| {
                entry
                    .path()
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .map(|ext| ext.eq_ignore_ascii_case("md"))
                    .unwrap_or(false)
            })
            .count();

        let docs = load_api_docs().expect("API docs should be parsed");
        assert_eq!(
            docs.len(),
            expected,
            "every markdown API doc should be available in the dynamic form catalog"
        );
    }

    #[test]
    fn ebill_doc_includes_sign_time_field() {
        let docs = load_api_docs().expect("API docs should be parsed");
        let ebill_doc = docs
            .iter()
            .find(|doc| doc.endpoint == EBILL_DOWNLOAD_ENDPOINT)
            .expect("e-bill endpoint doc should exist");

        let sign_time_field = ebill_doc
            .fields
            .iter()
            .find(|field| field.name == "signTime")
            .expect("e-bill doc should include signTime");

        assert!(sign_time_field.required, "signTime should be required");
        assert_eq!(sign_time_field.max_len, "17");
    }

    #[test]
    fn qhisd_amount_fields_are_money_fen_not_date() {
        let docs = load_api_docs().expect("API docs should be parsed");
        let qhisd_doc = docs
            .iter()
            .find(|doc| doc.endpoint == "/api/mybank/enterprise/trade/qhisd/V1")
            .expect("transaction history endpoint doc should exist");

        let min_amount = qhisd_doc
            .fields
            .iter()
            .find(|field| field.name == "min_amount")
            .expect("qhisd doc should include min_amount");
        let max_amount = qhisd_doc
            .fields
            .iter()
            .find(|field| field.name == "max_amount")
            .expect("qhisd doc should include max_amount");

        assert_eq!(min_amount.kind, ApiFieldKind::MoneyFen);
        assert_eq!(max_amount.kind, ApiFieldKind::MoneyFen);
    }
}
