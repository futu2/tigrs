mod backend;
mod logger;
mod model;
mod ui;

rust_i18n::i18n!("locales", fallback = "en");

fn main() {
    logger::init();
    ui::run();
}
