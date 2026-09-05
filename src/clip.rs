//! Clipboard read/write, only compiled in when built with `--features clip`.
//! Kept out of the default build so the core binary has zero GUI/display
//! dependencies and always builds on headless machines and CI.

#[cfg(feature = "clip")]
pub fn read() -> Result<String, String> {
    let mut cb = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    cb.get_text().map_err(|e| e.to_string())
}

#[cfg(feature = "clip")]
pub fn write(text: &str) -> Result<(), String> {
    let mut cb = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    cb.set_text(text.to_string()).map_err(|e| e.to_string())
}

#[cfg(not(feature = "clip"))]
pub fn read() -> Result<String, String> {
    Err(
        "scrub was built without clipboard support. Rebuild with `cargo build --release --features clip`."
            .to_string(),
    )
}

#[cfg(not(feature = "clip"))]
pub fn write(_text: &str) -> Result<(), String> {
    Err(
        "scrub was built without clipboard support. Rebuild with `cargo build --release --features clip`."
            .to_string(),
    )
}
