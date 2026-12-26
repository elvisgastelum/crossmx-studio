//! Helpers shared by the offscreen image tests (`token_sample`, `gallery`).

use std::path::PathBuf;

use studio_design::Appearance;

/// The output of a task the executor already finished.
pub fn ready<T: 'static>(task: gpui_kit::Task<T>) -> T {
    use std::future::Future as _;
    let mut task = std::pin::pin!(task);
    match task
        .as_mut()
        .poll(&mut std::task::Context::from_waker(std::task::Waker::noop()))
    {
        std::task::Poll::Ready(output) => output,
        std::task::Poll::Pending => panic!("the task has not finished"),
    }
}

pub fn name(appearance: Appearance) -> &'static str {
    match appearance {
        Appearance::Light => "light",
        Appearance::Dark => "dark",
    }
}

/// The folder named by `STUDIO_DESIGN_IMAGE_OUT`, if set (the CI artifact).
pub fn out_dir() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("STUDIO_DESIGN_IMAGE_OUT")?);
    std::fs::create_dir_all(&dir).expect("create the image output folder");
    Some(dir)
}

/// Compares `img` with `tests/reference/<prefix>-<appearance>.png`: at most
/// 0.5 % of the pixels may differ by more than 8 in a channel. On failure it
/// saves a diff image to the output folder.
#[cfg(target_os = "linux")]
pub fn compare_reference(
    prefix: &str,
    appearance: Appearance,
    img: &image::RgbaImage,
) -> Result<String, String> {
    let file = format!("{prefix}-{}.png", name(appearance));
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/reference")
        .join(&file);
    let reference = image::open(&path).map_err(|_| {
        format!(
            "missing reference {}: take the ui-images artifact of the CI run and commit its {file} to crates/studio-design/tests/reference/",
            path.display()
        )
    })?;
    let reference = reference.to_rgba8();
    if (reference.width(), reference.height()) != (img.width(), img.height()) {
        return Err(format!("{file}: size differs from the reference"));
    }
    let mut diff = image::RgbaImage::new(img.width(), img.height());
    let mut differing = 0usize;
    for (x, y, p) in img.enumerate_pixels() {
        let r = reference.get_pixel(x, y);
        let bad = (0..4).any(|c| p[c].abs_diff(r[c]) > 8);
        if bad {
            differing += 1;
            diff.put_pixel(x, y, image::Rgba([255, 0, 0, 255]));
        } else {
            diff.put_pixel(x, y, image::Rgba([0, 0, 0, 255]));
        }
    }
    let total = (img.width() * img.height()) as usize;
    if differing * 1000 > total * 5 {
        if let Some(dir) = out_dir() {
            diff.save(dir.join(format!("{prefix}-{}-diff.png", name(appearance))))
                .expect("save the diff image");
        }
        return Err(format!(
            "{file}: {differing} of {total} pixels differ from the reference (limit 0.5 %)"
        ));
    }
    Ok(format!(
        "{differing} of {total} pixels differ from the reference"
    ))
}
