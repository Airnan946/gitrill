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
    cpui::i18n::set_language(system_tag(&cpui::preferred_languages()));
}

#[cfg(test)]
pub(crate) fn install_for_tests() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        crate::translations::install();
        cpui::i18n::set_language("en-US");
    });
}

pub(crate) fn supported_tag(tag: &str) -> Option<&'static str> {
    let tag = tag.to_ascii_lowercase();
    let mut parts = tag.split(['-', '_', '.']);
    match parts.next()? {
        "en" => Some("en-US"),
        "zh" => Some(match parts.next() {
            Some("hant" | "tw" | "hk" | "mo") => "zh-TW",
            _ => "zh-CN",
        }),
        _ => None,
    }
}

pub(crate) fn system_tag(preferred: &[impl AsRef<str>]) -> &'static str {
    preferred
        .iter()
        .find_map(|s| supported_tag(s.as_ref()))
        .unwrap_or("en-US")
}

#[test]
fn system_language_respects_priority_script_and_region() {
    assert_eq!(system_tag(&["ja-JP", "zh-Hans-HK", "en"]), "zh-CN");
    for tag in ["zh-Hant-CN", "zh_TW.UTF-8", "zh-HK", "zh-MO"] {
        assert_eq!(system_tag(&[tag]), "zh-TW");
    }
    assert_eq!(system_tag(&["en-GB", "zh-CN"]), "en-US");
    assert_eq!(system_tag(&["de-DE"]), "en-US");
    assert_eq!(system_tag(&["zh-SG"]), "zh-CN");
}
