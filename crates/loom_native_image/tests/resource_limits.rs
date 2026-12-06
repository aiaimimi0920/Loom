use std::collections::HashMap;

use image::DynamicImage;
use loom_native_image::process_image;

#[test]
fn oversized_surface_is_rejected() {
    let image = DynamicImage::new_rgba8(8193, 1);
    let error = process_image("core.image.invert", &image, &HashMap::new()).unwrap_err();
    assert_eq!(error, "native image surface limit exceeded");
}

#[test]
fn malformed_numeric_parameters_are_rejected() {
    let image = DynamicImage::new_rgba8(1, 1);
    for (art, name, field) in [
        ("core.image.blur", "radius", "radius"),
        ("core.image.pixelate", "blockSize", "pixel_size"),
    ] {
        for value in [
            serde_json::json!(-1),
            serde_json::json!(1.5),
            serde_json::json!("128"),
            serde_json::json!(u64::MAX),
        ] {
            let params = HashMap::from([(name.to_owned(), value.clone())]);
            let error = process_image(art, &image, &params).unwrap_err();
            assert!(
                error.starts_with(&format!("invalid {field}: expected integer")),
                "{art} accepted another failure for {value}: {error}"
            );
        }
    }
}

#[test]
fn cancellation_and_deadline_take_precedence_over_invalid_input() {
    use loom_native_image::process_art_controlled;
    use std::sync::atomic::AtomicBool;
    use std::time::Instant;
    let cancelled = AtomicBool::new(true);
    let result = process_art_controlled(
        "core.image.blur",
        "not base64",
        HashMap::new(),
        None,
        Some(&cancelled),
    );
    assert!(result.error.unwrap().contains("cancelled"));
    let result = process_art_controlled(
        "core.image.blur",
        "not base64",
        HashMap::new(),
        Some(Instant::now()),
        None,
    );
    assert!(result.error.unwrap().contains("deadline"));
}
