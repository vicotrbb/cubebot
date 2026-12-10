//! read_file on an image: the model sees it the way it sees a screenshot.
use super::Sandbox;
use base64::Engine;
use cubebot_protocol::terminal::Outcome;
use image::{DynamicImage, ImageFormat, ImageReader, Limits, imageops::FilterType};
use std::{io::Cursor, process::Stdio};
use tokio::io::AsyncReadExt;

const EXTENSIONS: [&str; 5] = ["png", "jpg", "jpeg", "gif", "webp"];
const LARGEST_FILE: u64 = 20 * 1024 * 1024;
/// Anthropic refuses an edge over 2000 pixels once a request holds many images.
const LONGEST_EDGE: u32 = 2000;
/// Anthropic's 5 MB per image, counted after base64.
const LARGEST_IMAGE: usize = 3_750_000;
const DECODE_MEMORY: u64 = 256 * 1024 * 1024;

pub(super) fn is_image(path: &str) -> bool {
    path.rsplit_once('.')
        .is_some_and(|(_, extension)| EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str()))
}

pub(super) async fn view(sandbox: &Sandbox, path: String) -> Outcome {
    let shown = match bytes(sandbox, &path).await {
        Ok(bytes) => tokio::task::spawn_blocking(move || shrunk(&bytes))
            .await
            .unwrap_or_else(|_| Err("the image could not be decoded".into())),
        Err(message) => Err(message),
    };
    match shown {
        Ok((png, width, height)) => Outcome::Screenshot {
            output: format!("{path}, shown as a {width}x{height} PNG."),
            image: base64::engine::general_purpose::STANDARD.encode(png),
        },
        Err(message) => Outcome::Exited {
            code: Some(1),
            output: format!("{path}: {message}"),
        },
    }
}

/// Read as the tool user, so the image is only what bash could read.
async fn bytes(sandbox: &Sandbox, path: &str) -> Result<Vec<u8>, String> {
    let unreadable = || {
        if path.starts_with('/') {
            return "does not exist or cannot be read.".to_owned();
        }
        format!(
            "does not exist or cannot be read. Relative paths start at the home directory, {}.",
            sandbox.workspace.display()
        )
    };
    let mut cat = sandbox
        .command("cat")
        .args(["--", path])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| unreadable())?;
    let mut bytes = Vec::new();
    let stdout = cat.stdout.take().ok_or_else(unreadable)?;
    stdout
        .take(LARGEST_FILE + 1)
        .read_to_end(&mut bytes)
        .await
        .map_err(|_| unreadable())?;
    if bytes.len() as u64 > LARGEST_FILE {
        return Err("larger than 20 MB, too large to view; view a smaller copy instead.".into());
    }
    match cat.wait().await {
        Ok(status) if status.success() => Ok(bytes),
        _ => Err(unreadable()),
    }
}

/// A PNG within the provider limits, scaled down as far as it needs.
fn shrunk(bytes: &[u8]) -> Result<(Vec<u8>, u32, u32), String> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| "could not be read.".to_owned())?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(DECODE_MEMORY);
    reader.limits(limits);
    let mut image = reader
        .decode()
        .map_err(|_| "is not a PNG, JPEG, GIF or WebP image that can be decoded.".to_owned())?;
    let mut edge = LONGEST_EDGE;
    loop {
        if image.width().max(image.height()) > edge {
            image = image.resize(edge, edge, FilterType::Triangle);
        }
        let png = encoded(&image)?;
        if png.len() <= LARGEST_IMAGE {
            return Ok((png, image.width(), image.height()));
        }
        edge = image.width().max(image.height()) * 3 / 4;
    }
}

fn encoded(image: &DynamicImage) -> Result<Vec<u8>, String> {
    let mut png = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
        .map_err(|_| "could not be shown as a PNG.".to_owned())?;
    Ok(png)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_image_extensions_are_viewed() {
        assert!(is_image("shots/home.PNG") && is_image("a.jpeg") && is_image("b.webp"));
        assert!(!is_image("notes.txt") && !is_image("png") && !is_image("src/png/main.rs"));
    }

    #[test]
    fn a_large_image_is_scaled_within_the_provider_limits() {
        let noisy = image::RgbImage::from_fn(3000, 1500, |x, y| {
            image::Rgb([(x * 7 + y) as u8, (x ^ y) as u8, (x * y) as u8])
        });
        let (png, width, height) = shrunk(&encoded(&DynamicImage::from(noisy)).unwrap()).unwrap();
        assert!(
            width <= LONGEST_EDGE && height <= LONGEST_EDGE,
            "{width}x{height}"
        );
        assert_eq!(width, height * 2, "the shape is kept");
        assert!(png.len() <= LARGEST_IMAGE);
    }
}
