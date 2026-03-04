use gpui::Entity;
use gpui_component::{date_picker::DatePickerState, input::InputState};

use crate::backend::api_docs::{ApiDoc, ApiField};

#[derive(Debug)]
pub(super) struct ResponseView {
    pub(super) status_line: String,
    pub(super) response_headers: String,
    pub(super) response_body: String,
    pub(super) request_preview: String,
    pub(super) signature_feedback: String,
    pub(super) friendly_error: String,
}

impl ResponseView {
    pub(super) fn empty() -> Self {
        Self {
            status_line: "No request sent yet".to_string(),
            response_headers: String::new(),
            response_body: String::new(),
            request_preview: String::new(),
            signature_feedback: String::new(),
            friendly_error: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum WorkbenchScreen {
    ConfigSetup,
    ApiSelect,
    ApiExecute,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum UiLanguage {
    ZhCn,
    EnUs,
}

#[derive(Clone)]
pub(super) enum FieldControl {
    Text(Entity<InputState>),
    Number(Entity<InputState>),
    Date(Entity<DatePickerState>),
}

#[derive(Clone)]
pub(super) struct ApiFormField {
    pub(super) spec: ApiField,
    pub(super) control: FieldControl,
}

#[derive(Clone)]
pub(super) struct ApiForm {
    pub(super) doc: ApiDoc,
    pub(super) fields: Vec<ApiFormField>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BankOperation {
    Balance,
    PaySubmit,
    PayStatus,
    HistoricalBalance,
    TransactionHistory,
    EBillDownload,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct OperationSpec {
    pub(super) op: BankOperation,
    pub(super) endpoint: &'static str,
    pub(super) trans_code: &'static str,
}

pub(super) const OPERATION_SPECS: [OperationSpec; 6] = [
    OperationSpec {
        op: BankOperation::Balance,
        endpoint: "/api/mybank/enterprise/account/qaccbal/V1",
        trans_code: "QACCBAL",
    },
    OperationSpec {
        op: BankOperation::PaySubmit,
        endpoint: "/api/mybank/enterprise/pay/payent/V2",
        trans_code: "PAYENT",
    },
    OperationSpec {
        op: BankOperation::PayStatus,
        endpoint: "/api/mybank/enterprise/pay/qpayent/V1",
        trans_code: "QPAYENT",
    },
    OperationSpec {
        op: BankOperation::HistoricalBalance,
        endpoint: "/api/mybank/enterprise/account/meahisbalqry/V1",
        trans_code: "QHISBAL",
    },
    OperationSpec {
        op: BankOperation::TransactionHistory,
        endpoint: "/api/mybank/enterprise/trade/qhisd/V1",
        trans_code: "QHISD",
    },
    OperationSpec {
        op: BankOperation::EBillDownload,
        endpoint: "/api/mybank/enterprise/account/tradeinfo/meatebillreceive/V1",
        trans_code: "DownEBill",
    },
];

pub(super) const TESTER_LEFT_PANEL_RATIO: f32 = 0.58;
pub(super) const TESTER_RIGHT_PANEL_RATIO: f32 = 0.42;
pub(super) const TESTER_PANEL_MIN_WIDTH_PX: f32 = 280.0;
pub(super) const COMPACT_CONFIG_LABEL_WIDTH_PX: f32 = 156.0;
pub(super) const COMPACT_REQUEST_LABEL_WIDTH_PX: f32 = 138.0;

#[derive(Debug, Clone)]
pub(super) struct HistoryRecord {
    pub(super) work_date: String,
    pub(super) tran_serial_no: String,
    pub(super) teller_no: String,
    pub(super) teller_code: String,
    pub(super) area_code: String,
    pub(super) net_code: String,
    pub(super) t_info_new: String,
    pub(super) summary: String,
    pub(super) recip_account_no: String,
    pub(super) debit_amount: String,
    pub(super) credit_amount: String,
}

#[derive(Debug, Clone)]
pub(super) struct TInfoNewParts {
    pub(super) area_code: String,
    pub(super) net_code: String,
    pub(super) teller_code: String,
    pub(super) tran_serial_no: String,
}

#[derive(Debug, Clone)]
pub(super) struct CustomerProfile {
    pub(super) cis: String,
    pub(super) bank_code: String,
    pub(super) login_id: String,
    pub(super) account_no: String,
    pub(super) currency: String,
}
