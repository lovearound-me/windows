use crate::limits::{self, Wait};

/// Everything a call to Firebase Auth or the server can end with.
#[derive(Debug, Clone)]
pub enum Error {
    /// No session, or it can no longer be refreshed.
    SignedOut,
    /// A Firebase Auth error code, e.g. "TOKEN_EXPIRED".
    Firebase(String),
    /// The server answered with this status and its `code` (else its `error` text).
    Status(u16, String),
    /// 429: a limit; try again in this many seconds, if the server said.
    TooMany(Option<u64>),
    /// No answer at all.
    Network,
}

impl Error {
    /// Errors after which the stored session is useless.
    pub fn ends_session(&self) -> bool {
        match self {
            Error::SignedOut => true,
            Error::Firebase(code) => ["TOKEN_EXPIRED", "USER_DISABLED", "USER_NOT_FOUND", "INVALID_REFRESH_TOKEN", "INVALID_GRANT_TYPE"]
                .iter()
                .any(|p| code.starts_with(p)),
            _ => false,
        }
    }

    pub fn status(&self) -> u16 {
        match self {
            Error::Status(code, _) => *code,
            Error::TooMany(_) => 429,
            _ => 0,
        }
    }

    /// What the person reads.
    pub fn message(&self) -> String {
        match self {
            Error::SignedOut => tr!("Нужно войти заново"),
            Error::Network => tr!("Нет связи, проверь интернет"),
            Error::TooMany(retry_after) => too_many(*retry_after),
            Error::Firebase(code) => {
                let code = code.split(' ').next().unwrap_or(code);
                match code {
                    "TOO_MANY_ATTEMPTS_TRY_LATER" => tr!("Слишком много попыток, попробуй чуть позже"),
                    "USER_DISABLED" => tr!("Этот аккаунт отключён"),
                    "BAD_CALLBACK" => tr!("Вход не завершился, попробуй ещё раз"),
                    _ => tr!("Не получилось войти ({code})", code = code),
                }
            }
            Error::Status(status, text) => match (status, text.as_str()) {
                (400, "own_code") => tr!("Это твоя собственная ссылка"),
                (400, "code") => tr!("Не похоже на ссылку-приглашение"),
                (409, "book_full") => tr!("В списке уже 200 человек"),
                // Refused even with a token Firebase has just renewed: the
                // fault is on the server's side, and signing out would not mend it.
                (401, _) => tr!("Сервер не принял вход, попробуй чуть позже"),
                (404, _) => tr!("Не нашли"),
                (409, "no_token") => tr!("Подключи заново по коду"),
                (409, "too_many_devices") => tr!("Устройств уже много, отключи лишние"),
                (409, "too_many_close") => tr!("Рядом уже 12 человек: сначала убери кого-нибудь."),
                (409, _) => tr!("Уже есть в списке"),
                (429, _) => too_many(None),
                _ => tr!("Сервер не ответил, попробуй ещё раз"),
            },
        }
    }
}

impl Error {
    /// Why a sign-in did not finish, in words, for the sign-in screen's block.
    pub fn sign_in_reason(&self) -> String {
        match self {
            Error::Firebase(code) if code == "BAD_CALLBACK" => tr!("Браузер вернул ссылку, но приложение её не приняло."),
            Error::Network => tr!("Не было связи с сервером входа."),
            Error::Firebase(code) if code.starts_with("TOO_MANY_ATTEMPTS") || code.starts_with("USER_DISABLED") => self.message(),
            Error::Firebase(code) => {
                tr!("Сервер входа не принял вход ({code}).", code = code.split(' ').next().unwrap_or(code))
            }
            Error::TooMany(_) => self.message(),
            _ => tr!("Сервер входа не принял вход ({code}).", code = format!("{self:?}")),
        }
    }
}

/// What a 429 says, by how long the server asks to wait.
pub fn too_many(retry_after: Option<u64>) -> String {
    match limits::wait(retry_after) {
        Wait::Minute => tr!("Слишком много попыток, попробуй через минуту"),
        Wait::Minutes => tr!("Слишком много попыток, попробуй через несколько минут"),
        Wait::Hour => tr!("Слишком много попыток, попробуй через час"),
    }
}

impl From<reqwest::Error> for Error {
    fn from(_: reqwest::Error) -> Self {
        Error::Network
    }
}

pub type Result<T> = std::result::Result<T, Error>;
