//! 内置 ECDICT 英汉词典的只读查询。
//!
//! ecdict.db 是随应用打包的第三方词典资源（SQLite 文件格式），
//! 通过 rusqlite 以只读连接访问；它不承载任何用户数据，也不参与
//! 应用自身的文件存储体系。

use std::{
    future::Future,
    path::Path,
    pin::Pin,
    sync::{Arc, Mutex},
};

use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde::Serialize;
use tokio::sync::Mutex as AsyncMutex;

#[cfg(test)]
use uuid::Uuid;

#[cfg(target_os = "android")]
use crate::dictionary_android::{prepare_android_dictionary, DictionaryAssetHandle};
#[cfg(target_os = "android")]
use crate::dictionary_staging;
use crate::error::CommandError;
#[cfg(target_os = "android")]
use tauri::Manager;

/// 延迟初始化平台生成连接时使用的异步 future。
pub(crate) type DictionaryInitFuture =
    Pin<Box<dyn Future<Output = Result<Connection, CommandError>> + Send + 'static>>;
/// 每次真正开始准备时重新生成 future；失败后下一次查询可以再次尝试。
type DictionaryInitializer = Arc<dyn Fn() -> DictionaryInitFuture + Send + Sync>;
/// 所有查询共享的只读连接；标准 Mutex 只在阻塞线程池内短暂持有。
type SharedConnection = Arc<Mutex<Connection>>;

/// 词典已有可用连接，或仍待异步准备的初始入口。
#[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
enum DictionaryState {
    Ready(SharedConnection),
    Pending(DictionaryInitializer),
}

/// ECDICT 词典条目，字段与 stardict 表一一对应。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DictionaryEntry {
    pub word: String,
    pub phonetic: Option<String>,
    pub translation: Option<String>,
    pub definition: Option<String>,
    pub pos: Option<String>,
    pub collins: Option<i64>,
    pub oxford: Option<i64>,
    pub bnc: Option<i64>,
    pub frq: Option<i64>,
    pub exchange: Option<String>,
}

/// 内置 ECDICT 英汉词典的只读查询器。
#[derive(Clone)]
pub struct Dictionary {
    state: Arc<AsyncMutex<DictionaryState>>,
}

/// 查询单个词条的 SQL 前缀，绑定词形作为唯一参数。
const LOOKUP_SQL: &str = "SELECT word, phonetic, translation, definition, pos,
        collins, oxford, bnc, frq, exchange
 FROM stardict WHERE ";

impl Dictionary {
    /// 以只读模式打开指定路径的词典数据库。
    #[cfg_attr(target_os = "android", allow(dead_code))]
    pub fn connect(path: &Path) -> Result<Self, CommandError> {
        let connection = open_connection(path)?;
        Ok(Self {
            state: Arc::new(AsyncMutex::new(DictionaryState::Ready(Arc::new(
                Mutex::new(connection),
            )))),
        })
    }

    /// 创建首次查询时才异步准备的词典；准备失败时下一次查询可再次尝试。
    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    pub(crate) fn lazy<F>(initializer: F) -> Self
    where
        F: Fn() -> DictionaryInitFuture + Send + Sync + 'static,
    {
        Self {
            state: Arc::new(AsyncMutex::new(DictionaryState::Pending(Arc::new(
                initializer,
            )))),
        }
    }

    /// 绑定已注册的 Android 词典插件；真正复制推迟到首次查询或后台预热。
    #[cfg(target_os = "android")]
    pub(crate) fn for_android(app: &tauri::AppHandle, app_data_dir: &Path) -> Self {
        let handle = app.state::<DictionaryAssetHandle>().inner().clone();
        let target = dictionary_staging::android_dictionary_path(app_data_dir);
        Self::lazy(move || {
            let handle = handle.clone();
            let target = target.clone();
            Box::pin(async move { prepare_android_dictionary(handle, target).await })
        })
    }

    /// 返回可用连接；Android 首次调用时串行完成准备，后续查询直接复用。
    async fn connection(&self) -> Result<SharedConnection, CommandError> {
        let mut state = self.state.lock().await;
        let initializer = match &*state {
            DictionaryState::Ready(connection) => return Ok(connection.clone()),
            DictionaryState::Pending(initializer) => initializer.clone(),
        };
        let connection = initializer().await?;
        let connection = Arc::new(Mutex::new(connection));
        *state = DictionaryState::Ready(connection.clone());
        Ok(connection)
    }

    /// 供 Android 启动后的后台预热与词典查询共享同一次准备过程。
    #[cfg_attr(not(any(target_os = "android", test)), allow(dead_code))]
    pub(crate) async fn ensure_ready(&self) -> Result<(), CommandError> {
        self.connection().await.map(|_| ())
    }

    /// 精确查询单词，优先按原文匹配，其次按去掉标点后的形式匹配。
    ///
    /// SQLite 查询是阻塞操作，统一放到阻塞线程池执行，避免卡住异步运行时。
    pub async fn lookup(&self, word: &str) -> Result<Option<DictionaryEntry>, CommandError> {
        let word = word.trim().to_string();
        if word.is_empty() {
            return Ok(None);
        }
        let connection = self.connection().await?;
        tokio::task::spawn_blocking(move || {
            let guard = connection
                .lock()
                .map_err(|_| CommandError::new("DICTIONARY_ERROR", "词典查询失败"))?;
            if let Some(entry) = query_by_column(&guard, "word", &word)? {
                return Ok(Some(entry));
            }
            query_by_stripped_word(&guard, &word)
        })
        .await
        .map_err(|error| {
            eprintln!("DICTIONARY_JOIN_ERROR(detail): {error}");
            CommandError::new("DICTIONARY_ERROR", "词典查询失败")
        })?
    }

    /// 批量精确查询单词：复用单次加锁与阻塞线程，供外部词表离线批量补全。
    pub async fn lookup_batch(
        &self,
        words: Vec<String>,
    ) -> Result<Vec<Option<DictionaryEntry>>, CommandError> {
        if words.is_empty() {
            return Ok(Vec::new());
        }
        let connection = self.connection().await?;
        tokio::task::spawn_blocking(move || {
            let guard = connection
                .lock()
                .map_err(|_| CommandError::new("DICTIONARY_ERROR", "词典查询失败"))?;
            let mut results = Vec::with_capacity(words.len());
            for raw in words {
                let word = raw.trim();
                if word.is_empty() {
                    results.push(None);
                    continue;
                }
                let found = match query_by_column(&guard, "word", word)? {
                    Some(entry) => Some(entry),
                    None => query_by_stripped_word(&guard, word)?,
                };
                results.push(found);
            }
            Ok(results)
        })
        .await
        .map_err(|error| {
            eprintln!("DICTIONARY_BATCH_JOIN_ERROR(detail): {error}");
            CommandError::new("DICTIONARY_ERROR", "词典批量查询失败")
        })?
    }
}

/// 以只读模式打开真实文件系统路径；asset URI 不能传入这里。
pub(crate) fn open_connection(path: &Path) -> Result<Connection, CommandError> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    Connection::open_with_flags(path, flags).map_err(|error| {
        eprintln!("DICTIONARY_ERROR(detail): {error}");
        CommandError::new("DICTIONARY_ERROR", "词典数据库加载失败")
    })
}

/// 按指定列的等值条件查询单个词条。
fn query_by_column(
    connection: &Connection,
    column: &str,
    value: &str,
) -> Result<Option<DictionaryEntry>, CommandError> {
    let sql = format!("{LOOKUP_SQL}{column} = ?1");
    let entry = connection
        .query_row(&sql, [value], map_entry)
        .optional()
        .map_err(|error| {
            eprintln!("DICTIONARY_QUERY_ERROR(detail): {error}");
            CommandError::new("DICTIONARY_ERROR", "词典查询失败")
        })?;
    Ok(entry)
}

/// 按去掉标点并小写的索引词（sw 列）查询。
fn query_by_stripped_word(
    connection: &Connection,
    word: &str,
) -> Result<Option<DictionaryEntry>, CommandError> {
    let stripped = word
        .chars()
        .filter(|character| character.is_alphanumeric())
        .collect::<String>()
        .to_lowercase();
    if stripped.is_empty() {
        return Ok(None);
    }
    query_by_column(connection, "sw", &stripped)
}

/// 把单行查询结果映射为词典条目。
fn map_entry(row: &rusqlite::Row<'_>) -> rusqlite::Result<DictionaryEntry> {
    Ok(DictionaryEntry {
        word: row.get(0)?,
        phonetic: row.get(1)?,
        translation: row.get(2)?,
        definition: row.get(3)?,
        pos: row.get(4)?,
        collins: row.get(5)?,
        oxford: row.get(6)?,
        bnc: row.get(7)?,
        frq: row.get(8)?,
        exchange: row.get(9)?,
    })
}

#[cfg(test)]
/// 为测试连接创建最小 ECDICT 表与两条固定词条，避免依赖真实 851MB 词典。
fn initialize_test_dictionary(connection: &Connection) {
    connection
        .execute_batch(
            "CREATE TABLE stardict (
                word TEXT PRIMARY KEY NOT NULL COLLATE NOCASE,
                sw TEXT NOT NULL,
                phonetic TEXT,
                translation TEXT,
                definition TEXT,
                pos TEXT,
                collins INTEGER,
                oxford INTEGER,
                bnc INTEGER,
                frq INTEGER,
                exchange TEXT
            );
            INSERT INTO stardict (word, sw, phonetic, translation, definition, bnc, frq)
             VALUES ('ephemeral', 'ephemeral', 'i''fem?r?l', 'a. 短暂的',
                     'lasting a very short time', 15628, 14116),
                    ('look up', 'lookup', NULL, '查阅',
                     'search for information', NULL, NULL);",
        )
        .expect("初始化词典数据失败");
}

#[cfg(test)]
impl Dictionary {
    /// 创建带简化词条的临时文件词典实例，供各模块测试复用。
    ///
    /// 保留旧名称以最小化调用方改动；rusqlite 无法用内存库跨连接共享，
    /// 改为临时文件实现。
    pub(crate) async fn connect_memory_for_test() -> Dictionary {
        let path = std::env::temp_dir().join(format!("qc-dict-{}.db", Uuid::now_v7()));
        let connection = Connection::open(&path).expect("创建临时词典失败");
        initialize_test_dictionary(&connection);
        drop(connection);
        Dictionary::connect(&path).expect("打开临时词典失败")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[tokio::test]
    #[ignore = "依赖本地真实词典文件，仅在开发环境手动运行"]
    /// 验证真实 ECDICT 文件的只读连接与查询。
    async fn verify_real_dictionary_file() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/ecdict.db");
        let dictionary = Dictionary::connect(&path).expect("连接真实词典失败");
        let entry = dictionary
            .lookup("ephemeral")
            .await
            .expect("查询失败")
            .expect("未找到词条");
        assert_eq!(entry.word, "ephemeral");
        assert!(entry.translation.is_some());
    }

    #[tokio::test]
    /// 大小写不敏感地查找到词条并返回完整字段。
    async fn lookup_finds_word_case_insensitively() {
        let dictionary = Dictionary::connect_memory_for_test().await;
        let entry = dictionary
            .lookup("EPHEMERAL")
            .await
            .expect("查询失败")
            .expect("未找到词条");
        assert_eq!(entry.word, "ephemeral");
        assert_eq!(entry.bnc, Some(15628));
        assert_eq!(entry.translation.as_deref(), Some("a. 短暂的"));
    }

    #[tokio::test]
    /// 带空格或标点的词通过去掉非字母数字的索引词匹配。
    async fn lookup_falls_back_to_stripped_word() {
        let dictionary = Dictionary::connect_memory_for_test().await;
        let entry = dictionary
            .lookup("look-up")
            .await
            .expect("查询失败")
            .expect("未找到词条");
        assert_eq!(entry.word, "look up");
        assert_eq!(entry.translation.as_deref(), Some("查阅"));
    }

    #[tokio::test]
    /// 词典中不存在的词返回空结果。
    async fn lookup_returns_none_for_missing_word() {
        let dictionary = Dictionary::connect_memory_for_test().await;
        let entry = dictionary
            .lookup("nonexistentwordxyz")
            .await
            .expect("查询失败");
        assert!(entry.is_none());
    }

    #[tokio::test]
    /// 延迟词典只在第一次查询准备连接，后续查询与预热复用同一个连接。
    async fn lazy_dictionary_initializes_once_and_is_reused() {
        let calls = Arc::new(AtomicUsize::new(0));
        let initializer_calls = calls.clone();
        let dictionary = Dictionary::lazy(move || {
            initializer_calls.fetch_add(1, Ordering::SeqCst);
            Box::pin(async {
                let connection = Connection::open_in_memory().expect("打开内存词典失败");
                initialize_test_dictionary(&connection);
                Ok(connection)
            })
        });

        let first = dictionary.lookup("EPHEMERAL").await.unwrap().unwrap();
        let second = dictionary.lookup("look-up").await.unwrap().unwrap();
        dictionary.ensure_ready().await.unwrap();

        assert_eq!(first.word, "ephemeral");
        assert_eq!(second.word, "look up");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    /// 延迟准备失败后状态不能变为就绪，下一次查询必须能够重试并成功。
    async fn lazy_dictionary_retries_after_initialization_failure() {
        let calls = Arc::new(AtomicUsize::new(0));
        let initializer_calls = calls.clone();
        let dictionary = Dictionary::lazy(move || {
            let attempt = initializer_calls.fetch_add(1, Ordering::SeqCst) + 1;
            Box::pin(async move {
                if attempt == 1 {
                    return Err(CommandError::new("TEST_INIT_FAILED", "暂时失败"));
                }
                let connection = Connection::open_in_memory().expect("打开内存词典失败");
                initialize_test_dictionary(&connection);
                Ok(connection)
            })
        });

        let first = dictionary.lookup("ephemeral").await;
        assert!(matches!(first, Err(error) if error.code == "TEST_INIT_FAILED"));

        let second = dictionary.lookup("ephemeral").await.unwrap().unwrap();
        assert_eq!(second.word, "ephemeral");
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    /// 并发查询共享同一个准备过程，不能各复制并打开一份词典。
    async fn lazy_dictionary_concurrent_lookups_share_one_initialization() {
        let calls = Arc::new(AtomicUsize::new(0));
        let gate = Arc::new(tokio::sync::Notify::new());
        let initializer_calls = calls.clone();
        let initializer_gate = gate.clone();
        let dictionary = Dictionary::lazy(move || {
            initializer_calls.fetch_add(1, Ordering::SeqCst);
            let gate = initializer_gate.clone();
            Box::pin(async move {
                gate.notified().await;
                let connection = Connection::open_in_memory().expect("打开内存词典失败");
                initialize_test_dictionary(&connection);
                Ok(connection)
            })
        });

        let first_dictionary = dictionary.clone();
        let first = tokio::spawn(async move { first_dictionary.lookup("ephemeral").await });
        while calls.load(Ordering::SeqCst) == 0 {
            tokio::task::yield_now().await;
        }
        let second_dictionary = dictionary.clone();
        let second = tokio::spawn(async move { second_dictionary.lookup("EPHEMERAL").await });
        tokio::task::yield_now().await;

        assert_eq!(calls.load(Ordering::SeqCst), 1);
        gate.notify_one();

        assert_eq!(first.await.unwrap().unwrap().unwrap().word, "ephemeral");
        assert_eq!(second.await.unwrap().unwrap().unwrap().word, "ephemeral");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }
}
