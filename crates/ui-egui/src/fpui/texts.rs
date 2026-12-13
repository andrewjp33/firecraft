//! The English texts of FirePixel's UI pieces FireCraft uses (FirePixel's `fp-i18n` en locale).

pub fn t(key: &str) -> String {
    match key {
        "btn-apply" => tl!("Apply"),
        "btn-cancel" => tl!("Cancel"),
        "pi-color-copy-hex" => tl!("Copy HEX value"),
        "pi-color-copy-rgb" => tl!("Copy RGB value"),
        "pi-color-dialog-title" => tl!("Color"),
        "pi-color-hex" => tl!("HEX:"),
        "pi-color-opacity" => tl!("Opacity"),
        "pi-color-rgb" => tl!("RGB:"),
        "pi-color-system" => tl!("System color picker"),
        "pi-fill-dither" => tl!("Web Dither"),
        "pi-fill-gradient" => tl!("Gradient"),
        "pi-fill-none" => tl!("No Fill"),
        "pi-fill-pattern" => tl!("Pattern"),
        "pi-fill-solid" => tl!("Solid"),
        "pi-stroke-inside" => tl!("Align stroke inside"),
        "pi-stroke-center" => tl!("Center stroke on path"),
        "pi-stroke-outside" => tl!("Align stroke outside"),
        other => other,
    }
    .to_owned()
}
