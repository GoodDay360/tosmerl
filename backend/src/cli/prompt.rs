use std::{fmt, io::IsTerminal};

#[derive(Debug)]
pub enum PromptError {
    NotTerminal,
    Mismatch,
    Io(std::io::Error),
}

impl fmt::Display for PromptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotTerminal => {
                write!(
                    f,
                    "user create requires an interactive terminal for hidden password input"
                )
            }
            Self::Mismatch => write!(f, "passwords do not match"),
            Self::Io(error) => write!(f, "could not read password: {error}"),
        }
    }
}

impl std::error::Error for PromptError {}

/// Hidden password prompt from the controlling terminal. Blank means a
/// passwordless user; non-blank is prompted twice. Never accepts a password
/// argument, env var, or piped stdin.
pub fn prompt_new_user_password() -> Result<Option<String>, PromptError> {
    if !std::io::stdin().is_terminal() {
        return Err(PromptError::NotTerminal);
    }
    let first = rpassword::prompt_password("Password (leave blank for a passwordless user): ")
        .map_err(PromptError::Io)?;
    if first.is_empty() {
        return Ok(None);
    }
    let second = rpassword::prompt_password("Repeat password: ").map_err(PromptError::Io)?;
    if first != second {
        return Err(PromptError::Mismatch);
    }
    Ok(Some(first))
}
