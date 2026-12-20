use thiserror::Error;

#[derive(Debug, Error)]
pub enum AdbError {
    #[error("adb executable not found or failed to spawn: {0}")]
    Spawn(#[from] std::io::Error),

    #[error("adb command failed: {message}")]
    CommandFailed { message: String },

    #[error("failed to parse adb output: {0}")]
    Parse(String),
}
