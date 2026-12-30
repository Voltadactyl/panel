//! Keeps passwords and keys encrypted in the database. The key for that is in a file next to the
//! panel, so that a copy of the database alone isn't enough to read them.

use std::{
    collections::BTreeMap,
    env,
    fs::{self, OpenOptions},
    io::{self, Write},
    ops::{Deref, DerefMut},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::OnceLock,
};

use base64::{Engine, engine::general_purpose::STANDARD};
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use sha2::{Digest, Sha256};
use sqlx::{
    AssertSqlSafe, Database, Decode, Encode, PgPool, Postgres, Type, encode::IsNull,
    error::BoxDynError,
};
use tokio::sync::Mutex;

/// Says how something was encrypted, in case that ever changes.
const PREFIX: &str = "v1.";
/// What's encrypted to recognize the key.
const CHECK: &str = "voltadactyl";
/// Everything that's a [`Sealed`] in the database, by table and column.
const COLUMNS: [(&str, &str); 13] = [
    ("services", "env"),
    ("sources", "token"),
    ("databases", "password"),
    ("domains", "token"),
    ("registries", "password"),
    ("stacks", "file"),
    ("buckets", "access_key"),
    ("buckets", "secret_key"),
    ("settings", "smtp_password"),
    ("settings", "captcha_secret"),
    ("wings", "token"),
    ("ssh_key", "private_key"),
    ("sftp_key", "private_key"),
];

/// The database library makes and reads values without the panel's state, so this is global.
static KEY: OnceLock<Key> = OnceLock::new();

struct Key(LessSafeKey);

impl Key {
    fn new(text: &str) -> Result<Self, BoxDynError> {
        let bytes = Sha256::digest(text.trim().as_bytes());
        let key = UnboundKey::new(&AES_256_GCM, &bytes).map_err(|_| "this key can't be used")?;
        Ok(Self(LessSafeKey::new(key)))
    }

    fn seal(&self, text: &str) -> Result<String, BoxDynError> {
        // Nothing isn't a secret, and this way the database can still tell.
        if text.is_empty() {
            return Ok(String::new());
        }
        let mut nonce = [0; NONCE_LEN];
        getrandom::fill(&mut nonce)?;
        let mut data = text.as_bytes().to_vec();
        self.0
            .seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::empty(), &mut data)
            .map_err(|_| "couldn't encrypt a secret")?;
        let sealed = [&nonce[..], &data].concat();
        Ok(format!("{PREFIX}{}", STANDARD.encode(sealed)))
    }

    fn open(&self, sealed: &str) -> Result<String, BoxDynError> {
        if sealed.is_empty() {
            return Ok(String::new());
        }
        let sealed = sealed.strip_prefix(PREFIX).ok_or("not encrypted")?;
        let mut data = STANDARD.decode(sealed)?;
        let (nonce, text) = data
            .split_first_chunk_mut::<NONCE_LEN>()
            .ok_or("an encrypted secret is too short")?;
        let text = self
            .0
            .open_in_place(Nonce::assume_unique_for_key(*nonce), Aad::empty(), text)
            .map_err(|_| "a secret was encrypted with another key")?;
        Ok(String::from_utf8(text.to_vec())?)
    }
}

/// What can be kept as a secret.
pub trait Secret: Sized {
    fn write(&self) -> Result<String, BoxDynError>;
    fn read(text: String) -> Result<Self, BoxDynError>;
}

impl Secret for String {
    fn write(&self) -> Result<String, BoxDynError> {
        Ok(self.clone())
    }

    fn read(text: String) -> Result<Self, BoxDynError> {
        Ok(text)
    }
}

impl Secret for BTreeMap<String, String> {
    fn write(&self) -> Result<String, BoxDynError> {
        Ok(serde_json::to_string(self)?)
    }

    fn read(text: String) -> Result<Self, BoxDynError> {
        if text.is_empty() {
            return Ok(Self::new());
        }
        Ok(serde_json::from_str(&text)?)
    }
}

/// Something that's only encrypted in the database.
#[derive(Clone)]
pub struct Sealed<T = String>(pub T);

impl<T> Deref for Sealed<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T> DerefMut for Sealed<T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.0
    }
}

impl<T> Type<Postgres> for Sealed<T> {
    fn type_info() -> <Postgres as Database>::TypeInfo {
        <String as Type<Postgres>>::type_info()
    }

    fn compatible(info: &<Postgres as Database>::TypeInfo) -> bool {
        <String as Type<Postgres>>::compatible(info)
    }
}

impl<T: Secret> Encode<'_, Postgres> for Sealed<T> {
    fn encode_by_ref(
        &self,
        buffer: &mut <Postgres as Database>::ArgumentBuffer,
    ) -> Result<IsNull, BoxDynError> {
        let sealed = key()?.seal(&self.0.write()?)?;
        <String as Encode<Postgres>>::encode(sealed, buffer)
    }
}

impl<'r, T: Secret> Decode<'r, Postgres> for Sealed<T> {
    fn decode(value: <Postgres as Database>::ValueRef<'r>) -> Result<Self, BoxDynError> {
        let sealed = <&str as Decode<Postgres>>::decode(value)?;
        T::read(key()?.open(sealed)?).map(Self)
    }
}

fn key() -> Result<&'static Key, BoxDynError> {
    KEY.get().ok_or_else(|| "there's no key yet".into())
}

/// Where the key is, unless it's in the environment.
fn key_file() -> PathBuf {
    env::var_os("VOLTADACTYL_KEY_FILE").map_or_else(|| "secret.key".into(), PathBuf::from)
}

fn read_key(path: &Path) -> Result<Option<String>, BoxDynError> {
    if let Ok(key) = env::var("VOLTADACTYL_SECRET_KEY")
        && !key.trim().is_empty()
    {
        if key.trim().len() < 32 {
            return Err("VOLTADACTYL_SECRET_KEY needs at least 32 characters".into());
        }
        return Ok(Some(key));
    }
    match fs::read_to_string(path) {
        Ok(key) if key.trim().len() < 32 => {
            Err(format!("{} doesn't hold a key", path.display()).into())
        }
        Ok(key) => Ok(Some(key)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("couldn't read {}: {error}", path.display()).into()),
    }
}

fn make_key(path: &Path) -> Result<String, BoxDynError> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes)?;
    let key = STANDARD.encode(bytes);
    let save = || {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)?;
        writeln!(file, "{key}")?;
        file.sync_all()
    };
    save().map_err(|error| format!("couldn't save a key in {}: {error}", path.display()))?;
    Ok(key)
}

/// Gets the key ready, and encrypts what isn't yet. Has to run before anything uses a [`Sealed`].
pub async fn unlock(db: &PgPool) -> Result<(), BoxDynError> {
    // Tests open several panels at once.
    static TURN: Mutex<()> = Mutex::const_new(());
    let _turn = TURN.lock().await;

    let check: Option<String> = sqlx::query_scalar("SELECT secret_check FROM settings")
        .fetch_one(db)
        .await?;
    let path = key_file();
    if KEY.get().is_none() {
        let text = match read_key(&path)? {
            Some(key) => key,
            // A new key can't read what the old one encrypted.
            None if check.is_some() => return Err(lost(&path)),
            None => make_key(&path)?,
        };
        let _ = KEY.set(Key::new(&text)?);
    }
    let key = key()?;
    if let Some(check) = check {
        return match key.open(&check) {
            Ok(text) if text == CHECK => Ok(()),
            _ => Err(lost(&path)),
        };
    }

    let mut transaction = db.begin().await?;
    let mut changed = Vec::new();
    for (table, column) in COLUMNS {
        let select = format!("SELECT DISTINCT {column} FROM {table} WHERE {column} <> ''");
        let secrets: Vec<String> = sqlx::query_scalar(AssertSqlSafe(select))
            .fetch_all(&mut *transaction)
            .await?;
        for secret in secrets {
            let update = format!("UPDATE {table} SET {column} = $1 WHERE {column} = $2");
            sqlx::query(AssertSqlSafe(update))
                .bind(key.seal(&secret)?)
                .bind(secret)
                .execute(&mut *transaction)
                .await?;
            changed.push(table);
        }
    }
    sqlx::query("UPDATE settings SET secret_check = $1")
        .bind(key.seal(CHECK)?)
        .execute(&mut *transaction)
        .await?;
    transaction.commit().await?;

    changed.dedup();
    for table in changed {
        // Otherwise the old rows stay in the database's files for a while.
        let clean = format!("VACUUM FULL {table}");
        if let Err(error) = sqlx::query(AssertSqlSafe(clean)).execute(db).await {
            tracing::warn!(%error, table, "couldn't clean up after encrypting secrets");
        }
    }
    Ok(())
}

fn lost(path: &Path) -> BoxDynError {
    format!(
        "this isn't the key that the passwords in the database were encrypted with. Put the right \
         one back in {}, or in VOLTADACTYL_SECRET_KEY",
        path.display()
    )
    .into()
}

#[cfg(test)]
mod tests {
    use super::Key;

    #[test]
    fn only_the_same_key_opens_a_secret() {
        let key = Key::new("one").unwrap();
        let sealed = key.seal("hunter2").unwrap();
        assert!(!sealed.contains("hunter2"));
        assert_ne!(sealed, key.seal("hunter2").unwrap());
        // Files usually end with a new line.
        let same = Key::new("one\n").unwrap();
        assert_eq!(same.open(&sealed).unwrap(), "hunter2");
        assert!(Key::new("two").unwrap().open(&sealed).is_err());
        assert!(key.open("hunter2").is_err());
        assert!(key.open(&sealed.replace("v1.", "v1.A")).is_err());
        assert_eq!(key.open(&key.seal("").unwrap()).unwrap(), "");
    }
}
