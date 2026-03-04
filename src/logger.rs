use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::Path,
    sync::{Mutex, OnceLock},
};

use chrono::Local;

const API_TEST_LOG_PATH: &str = "res/logs/api_test.log";
static LOG_FILE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

pub(crate) fn init() {
    info(format!("logger initialized, output={API_TEST_LOG_PATH}"));
}

pub(crate) fn info(message: impl AsRef<str>) {
    write_log("INFO", message.as_ref());
}

pub(crate) fn warn(message: impl AsRef<str>) {
    write_log("WARN", message.as_ref());
}

pub(crate) fn error(message: impl AsRef<str>) {
    write_log("ERROR", message.as_ref());
}

fn write_log(level: &str, message: &str) {
    let timestamp = Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
    let line = format!("{timestamp} [{level}] {message}\n");

    eprint!("{line}");

    let lock = LOG_FILE_LOCK.get_or_init(|| Mutex::new(()));
    if let Ok(_guard) = lock.lock() {
        if let Err(err) = append_line(API_TEST_LOG_PATH, &line) {
            eprintln!(
                "{} [ERROR] failed to write log file {}: {}",
                Local::now().format("%Y-%m-%d %H:%M:%S%.3f"),
                API_TEST_LOG_PATH,
                err
            );
        }
    }
}

fn append_line(path: &str, line: &str) -> std::io::Result<()> {
    if let Some(parent) = Path::new(path).parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }

    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    file.write_all(line.as_bytes())
}
