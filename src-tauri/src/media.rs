use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};

const MAX_IMAGE_BYTES: usize = 5 * 1024 * 1024;

pub fn validate_image(image: &str) -> Result<(), String> {
    let Some((kind, payload)) = image.split_once(',') else {
        return Err("Attach a PNG, JPEG or WebP image.".into());
    };
    if payload.len() > MAX_IMAGE_BYTES.div_ceil(3) * 4 {
        return Err("Attach an image no larger than 5 MB.".into());
    }
    let bytes = STANDARD
        .decode(payload)
        .map_err(|_| "Could not read that image.")?;
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err("Attach an image no larger than 5 MB.".into());
    }
    let valid = match kind {
        "data:image/png;base64" => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "data:image/jpeg;base64" => bytes.starts_with(&[0xff, 0xd8, 0xff]),
        "data:image/webp;base64" => bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP"),
        _ => false,
    };
    if valid {
        Ok(())
    } else {
        Err("Attach a PNG, JPEG or WebP image.".into())
    }
}

pub fn image_input(prompt: &str, image: &str) -> Value {
    json!({ "role": "user", "content": [
        { "type": "input_text", "text": prompt },
        { "type": "input_image", "image_url": image, "detail": "auto" }
    ] })
}

pub fn png_url(bytes: &[u8]) -> String {
    format!("data:image/png;base64,{}", STANDARD.encode(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_inline_images_with_matching_file_signatures_are_accepted() {
        let png = png_url(b"\x89PNG\r\n\x1a\n");
        assert!(validate_image(&png).is_ok());
        assert!(validate_image(&png.replace("image/png", "image/jpeg")).is_err());
        assert!(validate_image("https://example.test/image.png").is_err());
        assert_eq!(
            image_input("What do you see?", &png)["content"][1]["image_url"],
            png
        );
    }
}
