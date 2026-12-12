use anyhow::{Context, Result};
use sqlx::SqlitePool;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use std::{
  fs, io,
  path::{Path, PathBuf},
  str::FromStr,
  sync::Arc,
  time::Duration,
};
use tokio::sync::watch;

use crate::config::database_path;

/// The 0.2.0 schema: one baseline migration, plus any added after it.
pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

/// What a data directory's database holds, judged before migrating it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Generation {
  /// No tables yet.
  Empty,
  /// Built by this release's migrations, possibly missing newer ones.
  Current,
  /// Built by 0.1.x. It can only come across through `dopbase restore`.
  Legacy,
  /// Records migrations this binary doesn't know: a newer release made it.
  Newer,
}

/// Said whenever a 0.1.x data directory turns up where a 0.2.0 one belongs.
pub const LEGACY_DATA_MESSAGE: &str = "This data directory is from Dopbase 0.1.x. Back it up with your 0.1.x binary, then run `dopbase restore` on a fresh 0.2.0.";

/// Reads which release built the database behind `connection`.
pub async fn generation(
  connection: &mut sqlx::SqliteConnection
) -> Result<Generation, sqlx::Error> {
  let tables: Vec<String> = sqlx::query_scalar(
    "SELECT name FROM sqlite_master WHERE type = 'table' AND name IN ('_sqlx_migrations', 'admins', 'users')",
  )
  .fetch_all(&mut *connection)
  .await?;
  if tables.iter().any(|name| name == "admins") {
    return Ok(Generation::Legacy);
  }
  if !tables.iter().any(|name| name == "_sqlx_migrations") {
    return Ok(if tables.is_empty() {
      Generation::Empty
    } else {
      Generation::Current
    });
  }
  let applied: Vec<i64> = sqlx::query_scalar("SELECT version FROM _sqlx_migrations")
    .fetch_all(&mut *connection)
    .await?;
  let known = |version: &i64| {
    MIGRATOR
      .iter()
      .any(|migration| migration.version == *version)
  };
  let newest = MIGRATOR
    .iter()
    .map(|migration| migration.version)
    .max()
    .unwrap_or(0);
  if applied.iter().all(known) {
    return Ok(if applied.is_empty() && tables.len() == 1 {
      Generation::Empty
    } else {
      Generation::Current
    });
  }
  if applied.iter().any(|version| *version > newest) {
    return Ok(Generation::Newer);
  }
  Ok(Generation::Legacy)
}

/// Refuses a 0.1.x data directory before anything opens its database for
/// writing, so the directory is left exactly as it was.
///
/// The look is read-only and immutable, which creates no `-wal` or `-shm`
/// file. Immutable reads skip SQLite's locks, so a write happening at the
/// same moment can make this look fail or miss tables. That is safe here: it
/// refuses only when it finds the `admins` table or the migration history
/// only 0.1.x has, and on any error it steps aside for the regular checks
/// (the read-only startup probe and [`DbClient::migrate`]).
pub async fn refuse_legacy(url: &str) -> Result<()> {
  if url.contains(":memory:") {
    return Ok(());
  }
  let path = database_path(url)?;
  if !path.is_file() {
    return Ok(());
  }
  let options = SqliteConnectOptions::new()
    .filename(&path)
    .read_only(true)
    .immutable(true);
  // Anything this look can't read (a damaged or foreign file) is left to
  // the regular checks, which report it in their own words.
  let Ok(mut connection) = sqlx::ConnectOptions::connect(&options).await else {
    return Ok(());
  };
  let found = generation(&mut connection).await;
  sqlx::Connection::close(connection).await.ok();
  if matches!(found, Ok(Generation::Legacy)) {
    anyhow::bail!(LEGACY_DATA_MESSAGE);
  }
  Ok(())
}

/// SQLite database client backed by an async sqlx connection pool.
///
/// Cheap to clone because every clone shares the same underlying pool.
#[derive(Clone, Debug)]
pub struct DbClient {
  pool: SqlitePool,
  /// `None` for an in-memory database, which has no file to lose.
  file: Option<DatabaseFile>,
}

/// Which file a path names. Comparing it tells a deleted database apart
/// from one created again at the same path, such as by a fresh
/// `server start` after the data folder was removed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FileIdentity {
  #[cfg(unix)]
  device: u64,
  #[cfg(unix)]
  inode: u64,
}

/// Windows refuses to delete a file SQLite holds open, so there being a
/// file at the path is enough.
#[cfg(not(unix))]
fn identity(_: &fs::Metadata) -> FileIdentity {
  FileIdentity {}
}

#[cfg(unix)]
fn identity(metadata: &fs::Metadata) -> FileIdentity {
  use std::os::unix::fs::MetadataExt;
  FileIdentity {
    device: metadata.dev(),
    inode: metadata.ino(),
  }
}

/// The database file the pool opened, and whether it is gone.
///
/// Connections already open keep reading and writing a deleted file, and
/// what they write is lost when the server exits, so its being gone has to
/// be noticed and the server stopped.
#[derive(Clone, Debug)]
struct DatabaseFile {
  path: PathBuf,
  identity: FileIdentity,
  /// Shared with the pool's hook and every clone of the client, so one
  /// check that finds the file gone tells all of them.
  gone: Arc<watch::Sender<bool>>,
}

impl DatabaseFile {
  fn open(path: &Path) -> Result<Self> {
    let metadata = fs::metadata(path)
      .with_context(|| format!("failed to read database file {}", path.display()))?;
    Ok(Self {
      path: path.to_owned(),
      identity: identity(&metadata),
      gone: Arc::new(watch::Sender::new(false)),
    })
  }

  /// Whether the path still names the file opened at startup. Once it
  /// doesn't, it says so for good, even if someone puts a file back.
  fn is_present(&self) -> bool {
    if *self.gone.borrow() {
      return false;
    }
    let present = match fs::metadata(&self.path) {
      Ok(metadata) => identity(&metadata) == self.identity,
      Err(error) if error.kind() == io::ErrorKind::NotFound => false,
      // A stat that fails for another reason, such as a permission change,
      // says nothing about the file being replaced.
      Err(_) => true,
    };
    if !present {
      tracing::error!(
        path = %self.path.display(),
        "the database file was deleted or replaced while the server was running"
      );
      self.gone.send_replace(true);
    }
    present
  }
}

impl DbClient {
  /// Open a pooled connection to the SQLite database at `url`
  /// (e.g. `sqlite://./dopbase.db`). The database file is created
  /// when missing.
  pub async fn connect(url: &str) -> Result<Self> {
    let database = (!url.contains(":memory:"))
      .then(|| database_path(url))
      .transpose()?;
    if let Some(parent) = database.as_ref().and_then(|path| path.parent()) {
      fs::create_dir_all(parent)
        .with_context(|| format!("failed to create database directory {}", parent.display()))?;
    }
    let options = SqliteConnectOptions::from_str(url)?
      .journal_mode(SqliteJournalMode::Wal)
      .synchronous(SqliteSynchronous::Normal)
      .foreign_keys(true)
      .busy_timeout(Duration::from_secs(5));
    if let Some(path) = &database
      && !path.exists()
    {
      create(&options, path).await?;
    }
    let file = database.as_deref().map(DatabaseFile::open).transpose()?;

    let mut pool_options = SqlitePoolOptions::new()
      .max_connections(10)
      .acquire_timeout(Duration::from_secs(5))
      .idle_timeout(Duration::from_secs(60));
    if let Some(file) = file.clone() {
      // A connection on a deleted file would keep writing into it, so it
      // is closed instead of handed out. One stat per acquire.
      let reused = file.clone();
      pool_options = pool_options.before_acquire(move |_, _| {
        let present = reused.is_present();
        Box::pin(async move { Ok(present) })
      });
      // A new connection opens whatever file is at the path now. Once idle
      // connections have closed, that is the only place a file copied over
      // the database shows.
      pool_options = pool_options.after_connect(move |_, _| {
        let present = file.is_present();
        Box::pin(async move {
          if present {
            Ok(())
          } else {
            Err(sqlx::Error::Io(io::Error::new(
              io::ErrorKind::NotFound,
              "the database file was deleted or replaced",
            )))
          }
        })
      });
    }
    // Only `create` makes the file. A pool that made it again after it was
    // deleted would leave an empty database without its 0600 mode, which
    // the next start would fill with secrets.
    let pool = pool_options
      .connect_with(options.create_if_missing(false))
      .await?;
    Ok(Self { pool, file })
  }

  /// Looks whether the database file the pool opened is still at its
  /// path. Finding it gone ends [`Self::gone`]. Always true in memory.
  pub fn check_file(&self) -> bool {
    self.file.as_ref().is_none_or(DatabaseFile::is_present)
  }

  /// Whether a check already found the database file gone. Doesn't look
  /// at the file itself.
  pub fn is_gone(&self) -> bool {
    self.file.as_ref().is_some_and(|file| *file.gone.borrow())
  }

  /// Ends once a check finds the database file deleted or replaced. Never
  /// ends for an in-memory database.
  pub fn gone(&self) -> impl Future<Output = ()> + Send + 'static {
    let receiver = self.file.as_ref().map(|file| file.gone.subscribe());
    async move {
      match receiver {
        // The sender lives as long as the pool's hook does, so an error
        // means nothing can report the file gone anymore.
        Some(mut receiver) => {
          if receiver.wait_for(|gone| *gone).await.is_err() {
            std::future::pending::<()>().await;
          }
        }
        None => std::future::pending().await,
      }
    }
  }

  /// Run the migrations embedded in the Dopbase executable. A 0.1.x
  /// database is refused untouched: it comes across through a backup and
  /// `dopbase restore`, never in place.
  pub async fn migrate(&self) -> Result<()> {
    let mut connection = self.pool.acquire().await?;
    let found = generation(&mut connection).await?;
    drop(connection);
    if found == Generation::Legacy {
      anyhow::bail!(LEGACY_DATA_MESSAGE);
    }
    MIGRATOR.run(&self.pool).await?;
    Ok(())
  }

  /// Access the underlying pool for ad-hoc queries.
  pub fn pool(&self) -> &SqlitePool {
    &self.pool
  }

  /// Verify the database is reachable.
  pub async fn ping(&self) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT 1")
      .execute(&self.pool)
      .await
      .map(|_| ())
  }

  /// Flush committed WAL pages into the main database before shutdown.
  pub async fn checkpoint(&self) -> Result<(), sqlx::Error> {
    sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)")
      .execute(&self.pool)
      .await
      .map(|_| ())
  }

  /// Gracefully close all pooled connections.
  pub async fn close(&self) {
    self.pool.close().await;
  }
}

/// Creates the database file at `path`, readable only by its owner.
async fn create(
  options: &SqliteConnectOptions,
  path: &Path,
) -> Result<()> {
  let connection = sqlx::ConnectOptions::connect(&options.clone().create_if_missing(true))
    .await
    .with_context(|| format!("failed to create database file {}", path.display()))?;
  sqlx::Connection::close(connection).await?;
  #[cfg(unix)]
  {
    use std::os::unix::fs::PermissionsExt;
    tokio::fs::set_permissions(path, fs::Permissions::from_mode(0o600))
      .await
      .with_context(|| format!("failed to secure database file {}", path.display()))?;
  }
  Ok(())
}

/// Whether a write was refused by a UNIQUE or PRIMARY KEY constraint. sqlx
/// reports the two as one kind and SQLite does not name the constraint, so
/// use this only where a taken name is the one collision that happens in
/// practice: ids are random and token hashes are SHA-256.
pub fn is_unique_violation(error: &sqlx::Error) -> bool {
  error
    .as_database_error()
    .is_some_and(|error| error.is_unique_violation())
}
