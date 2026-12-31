//! Application translations (Fluent files).

use cpui::i18n::Translations;

pub fn translations() -> Translations {
    Translations::new()
        .add("en-US", include_str!("../locales/en-US/app.ftl"))
        .add("zh-TW", include_str!("../locales/zh-TW/app.ftl"))
        .add("zh-CN", include_str!("../locales/zh-CN/app.ftl"))
}

pub fn install() {
    translations().install();
}

#[cfg(test)]
pub(crate) fn install_for_tests() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        crate::translations::install();
        cpui::i18n::set_language("en-US");
    });
}
