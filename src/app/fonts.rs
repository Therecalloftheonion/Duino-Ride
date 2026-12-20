//! Bundled fonts (Open Sans for UI, JetBrains Mono for code), both OFL/Apache licensed.

use eframe::egui::{Context, FontData, FontDefinitions, FontFamily};
use std::sync::Arc;

pub fn install(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let mut insert = |name: &str, bytes: &'static [u8]| {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
    };
    insert(
        "opensans-regular",
        include_bytes!("../../assets/fonts/OpenSans-Regular.ttf"),
    );
    insert(
        "opensans-semibold",
        include_bytes!("../../assets/fonts/OpenSans-SemiBold.ttf"),
    );
    insert(
        "opensans-bold",
        include_bytes!("../../assets/fonts/OpenSans-Bold.ttf"),
    );
    insert(
        "jbmono-regular",
        include_bytes!("../../assets/fonts/JetBrainsMono-Regular.ttf"),
    );
    insert(
        "jbmono-bold",
        include_bytes!("../../assets/fonts/JetBrainsMono-Bold.ttf"),
    );

    let defaults_prop = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let defaults_mono = fonts
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();

    let mut prop = vec!["opensans-regular".to_owned()];
    prop.extend(defaults_prop.iter().cloned());
    fonts.families.insert(FontFamily::Proportional, prop);

    let mut mono = vec!["jbmono-regular".to_owned()];
    mono.extend(defaults_mono.iter().cloned());
    fonts.families.insert(FontFamily::Monospace, mono);

    let mut semibold = vec![
        "opensans-semibold".to_owned(),
        "opensans-regular".to_owned(),
    ];
    semibold.extend(defaults_prop.iter().cloned());
    fonts
        .families
        .insert(FontFamily::Name("semibold".into()), semibold);

    let mut bold = vec![
        "opensans-bold".to_owned(),
        "opensans-semibold".to_owned(),
        "opensans-regular".to_owned(),
    ];
    bold.extend(defaults_prop.iter().cloned());
    fonts.families.insert(FontFamily::Name("bold".into()), bold);

    ctx.set_fonts(fonts);
}
