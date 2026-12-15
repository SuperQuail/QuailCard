use std::{
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};

use base64::{engine::general_purpose, Engine as _};
use reqwest::Url;
use sha2::{Digest, Sha256};

use crate::error::CommandError;

/// 单词文本的最大字符数。
const MAX_SPEECH_TEXT_CHARS: usize = 200;
/// 有道词典真人录音接口，与 TypeWords 用的是同一个源。
const YOUDAO_TTS_URL: &str = "https://dict.youdao.com/dictvoice";
/// 有道口音参数：1 英音、2 美音；本轮固定美音。
const YOUDAO_ACCENT_TYPE: &str = "2";
/// 有道请求超时：单词音频约 11 KB，4 秒足够，离线时不至于拖慢打字。
const YOUDAO_TIMEOUT: Duration = Duration::from_secs(4);
/// 有道失败后的冷却时长：期间直接返回不可用，避免每个词都白等一次超时。
const YOUDAO_COOLDOWN: Duration = Duration::from_secs(300);
/// 交给有道的最长词形：更长的文本不支持真人发音。
const YOUDAO_WORD_MAX_CHARS: usize = 64;
/// 判定音频有效的最小字节数：接口失败时可能回 200 + HTML 或极短音频。
const MIN_AUDIO_BYTES: usize = 1024;
/// 音源标识参与缓存键，换音源时与旧缓存自动隔离。
const YOUDAO_SOURCE: &str = "youdao:us";
/// 有道接口沿用的桌面浏览器标识，避免默认 UA 被判成爬虫。
const SPEECH_USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36 Edg/143.0.0.0";

/// 有道真人录音朗读服务，音频按词形缓存。
pub struct SpeechService {
    cache_dir: PathBuf,
    /// 有道接口的冷却截止时间：断网或接口异常时避免每个词都白等一次超时。
    youdao_retry_after: Mutex<Option<Instant>>,
}

impl SpeechService {
    /// 创建使用指定缓存目录的朗读服务。
    pub fn new(cache_dir: PathBuf) -> Self {
        Self {
            cache_dir,
            youdao_retry_after: Mutex::new(None),
        }
    }

    /// 合成英文单词发音：本地缓存 → 有道真人录音，成功后写入缓存。
    ///
    /// 契约：只接受英文词或短语，其余文本返回 `TTS_TEXT_UNSUPPORTED`；
    /// 音源失败或处于冷却期返回 `TTS_SOURCE_UNAVAILABLE`。原始明细只写后端日志，
    /// 前端只拿到安全错误码，由调用方决定是否回退浏览器语音。
    pub async fn synthesize(&self, text: &str) -> Result<String, CommandError> {
        let text = text.trim();
        if text.is_empty() || text.chars().count() > MAX_SPEECH_TEXT_CHARS {
            return Err(CommandError::validation("朗读文本长度必须为 1-200 个字符"));
        }
        let word = speech_text(text).ok_or_else(tts_text_unsupported)?;
        let cache_file = self.cache_file(&word);
        if cache_file.exists() {
            return read_audio_data_url(&cache_file);
        }
        if !self.should_try_youdao() {
            return Err(tts_source_unavailable());
        }
        match fetch_youdao_audio(&word).await {
            Ok(audio) => self.store_audio(&cache_file, &audio),
            Err(detail) => {
                // 原始错误只进后端日志，前端只拿到不含明细的安全错误。
                eprintln!("TTS_SOURCE_ERROR(detail): {detail}");
                self.cool_down_youdao();
                Err(tts_source_unavailable())
            }
        }
    }

    /// 写入音频缓存并返回 Data URL；缓存目录不可写时沿用既有错误码。
    fn store_audio(&self, cache_file: &Path, audio: &[u8]) -> Result<String, CommandError> {
        std::fs::create_dir_all(&self.cache_dir).map_err(io_error)?;
        std::fs::write(cache_file, audio).map_err(io_error)?;
        encode_audio_data_url(audio)
    }

    /// 计算音频的缓存文件名：音源与词形共同决定。
    fn cache_file(&self, text: &str) -> PathBuf {
        let mut hasher = Sha256::new();
        hasher.update(YOUDAO_SOURCE.as_bytes());
        hasher.update(b"\0");
        hasher.update(text.as_bytes());
        let digest = hasher.finalize();
        self.cache_dir.join(format!("{}.mp3", hex_first(&digest)))
    }

    /// 有道是否值得尝试：冷却期内直接跳过，避免断网时整批预取逐词等超时。
    fn should_try_youdao(&self) -> bool {
        cooldown_elapsed(Instant::now(), *self.lock_cooldown())
    }

    /// 记录一次有道失败，进入冷却期。
    fn cool_down_youdao(&self) {
        *self.lock_cooldown() = Some(Instant::now() + YOUDAO_COOLDOWN);
    }

    /// 冷却时间的互斥访问；锁中毒时沿用内部值，语音不应因一次 panic 永久失效。
    fn lock_cooldown(&self) -> std::sync::MutexGuard<'_, Option<Instant>> {
        self.youdao_retry_after
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// 去掉首尾标点：句末的问号、句号不该影响词形，也不该被带进请求。
fn strip_surrounding_punctuation(text: &str) -> &str {
    text.trim()
        .trim_matches(|character: char| {
            !(character.is_ascii_alphanumeric()
                || character == '\''
                || character == '-'
                || character == ' ')
        })
        .trim()
}

/// 交给有道真人录音的文本：去掉首尾标点后仍是纯英文词或短语时才返回。
///
/// 中文、整句与含数字符号的文本返回 None——有道对这类输入会回中文腔或无关音频，
/// 不做真人录音，由调用方回退浏览器语音。
fn speech_text(text: &str) -> Option<String> {
    let cleaned = strip_surrounding_punctuation(text);
    let length = cleaned.chars().count();
    if length == 0 || length > YOUDAO_WORD_MAX_CHARS {
        return None;
    }
    let mut has_letter = false;
    for character in cleaned.chars() {
        if character.is_ascii_alphabetic() {
            has_letter = true;
            continue;
        }
        if character == ' ' || character == '\'' || character == '-' {
            continue;
        }
        return None;
    }
    // 全是连字符或撇号时没有可朗读的词形，不能交给有道。
    if !has_letter
        || cleaned.starts_with('-')
        || cleaned.ends_with('-')
        || cleaned.starts_with('\'')
        || cleaned.ends_with('\'')
    {
        return None;
    }
    Some(cleaned.to_string())
}

/// 冷却是否已经结束：没有记录过失败时总是值得再试一次。
fn cooldown_elapsed(now: Instant, deadline: Option<Instant>) -> bool {
    match deadline {
        None => true,
        Some(value) => now >= value,
    }
}

/// 响应的类型与长度是否真的是一段音频。
///
/// 有道失败时会回 200 + HTML 或极短音频，只看状态码会把脏数据写进缓存。
fn is_audio_payload(content_type: &str, bytes: usize) -> bool {
    content_type.to_ascii_lowercase().starts_with("audio/") && bytes >= MIN_AUDIO_BYTES
}

/// 拉取有道词典的真人发音；失败返回只用于后端日志的明细。
async fn fetch_youdao_audio(word: &str) -> Result<Vec<u8>, String> {
    let mut url = Url::parse(YOUDAO_TTS_URL).map_err(|error| format!("端点地址无效：{error}"))?;
    // 查询串交给 Url 编码，空格与撇号不会破坏请求。
    url.query_pairs_mut()
        .append_pair("audio", word)
        .append_pair("type", YOUDAO_ACCENT_TYPE);
    let client = reqwest::Client::builder()
        .timeout(YOUDAO_TIMEOUT)
        .build()
        .map_err(|error| format!("客户端构建失败：{error}"))?;
    let response = client
        .get(url)
        .header(reqwest::header::USER_AGENT, SPEECH_USER_AGENT)
        .send()
        .await
        .map_err(|error| format!("请求失败：{error}"))?;
    if !response.status().is_success() {
        return Err(format!("状态码 {}", response.status()));
    }
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let audio = response
        .bytes()
        .await
        .map_err(|error| format!("读取响应失败：{error}"))?;
    if !is_audio_payload(&content_type, audio.len()) {
        return Err(format!(
            "响应不是音频：{content_type} / {} 字节",
            audio.len()
        ));
    }
    Ok(audio.to_vec())
}

/// 读取缓存音频并编码为浏览器可直接播放的 Data URL。
fn read_audio_data_url(path: &Path) -> Result<String, CommandError> {
    let audio = std::fs::read(path).map_err(io_error)?;
    encode_audio_data_url(&audio)
}

/// 将音频字节编码为 Data URL。
fn encode_audio_data_url(audio: &[u8]) -> Result<String, CommandError> {
    Ok(format!(
        "data:audio/mpeg;base64,{}",
        general_purpose::STANDARD.encode(audio)
    ))
}

/// 将文件系统错误转换为用户可读错误。
fn io_error(error: std::io::Error) -> CommandError {
    CommandError::provider("TTS_CACHE_FAILED", format!("语音缓存读写失败：{error}"))
}

/// 不支持的朗读文本：只有纯英文单词与短语具备真人录音。
fn tts_text_unsupported() -> CommandError {
    CommandError::provider("TTS_TEXT_UNSUPPORTED", "当前仅支持英文单词或短语的真人发音")
}

/// 有道真人录音不可用：请求失败或仍处于冷却期。
fn tts_source_unavailable() -> CommandError {
    CommandError::provider(
        "TTS_SOURCE_UNAVAILABLE",
        "真人发音服务暂时不可用，请稍后重试",
    )
}

/// 将摘要字节转换为十六进制字符串。
fn hex_first(digest: &[u8]) -> String {
    digest
        .iter()
        .take(16)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    /// 缓存文件名由音源与词形共同决定：同词稳定，不同词不互相覆盖。
    fn builds_stable_cache_file_name() {
        let service = SpeechService::new(PathBuf::from("cache"));
        let first = service.cache_file("hello");
        let second = service.cache_file("hello");
        let other_word = service.cache_file("world");
        assert_eq!(first, second);
        assert_ne!(first, other_word);
        assert!(first.extension().is_some_and(|ext| ext == "mp3"));
    }

    #[test]
    /// 英文词与短语走真人录音，中文、整句与含数字的文本不支持。
    fn selects_youdao_for_english_words() {
        assert_eq!(speech_text("ephemeral"), Some("ephemeral".to_string()));
        assert_eq!(speech_text("in terms of"), Some("in terms of".to_string()));
        assert_eq!(speech_text("don't"), Some("don't".to_string()));
        assert_eq!(speech_text("ephemeral."), Some("ephemeral".to_string()));
        assert_eq!(speech_text("  hello  "), Some("hello".to_string()));
        for text in [
            "你好",
            "B2",
            "hello world 123",
            "a".repeat(65).as_str(),
            "-",
            "''",
        ] {
            assert_eq!(speech_text(text), None, "不应交给有道：{text}");
        }
    }

    #[test]
    /// 首尾标点被剥掉，词形本身保持原样。
    fn strips_surrounding_punctuation() {
        assert_eq!(strip_surrounding_punctuation("  ephemeral?  "), "ephemeral");
        assert_eq!(strip_surrounding_punctuation("\"frugal\""), "frugal");
        assert_eq!(strip_surrounding_punctuation("don't"), "don't");
        assert_eq!(strip_surrounding_punctuation("well-known"), "well-known");
    }

    #[test]
    /// 有道请求把空格与撇号交给 URL 编码，解析回来仍是原词形。
    fn builds_youdao_url_with_encoding() {
        let mut url = Url::parse(YOUDAO_TTS_URL).expect("端点地址应可解析");
        url.query_pairs_mut()
            .append_pair("audio", "in terms of")
            .append_pair("type", YOUDAO_ACCENT_TYPE);
        let pairs: Vec<(String, String)> = url
            .query_pairs()
            .map(|(key, value)| (key.into_owned(), value.into_owned()))
            .collect();
        assert_eq!(
            pairs,
            vec![
                ("audio".to_string(), "in terms of".to_string()),
                ("type".to_string(), "2".to_string()),
            ]
        );
        assert!(url.as_str().starts_with(YOUDAO_TTS_URL));
    }

    #[test]
    /// 只有真正的音频响应才允许写缓存：HTML 或过短内容一律拒绝。
    fn accepts_only_audio_payloads() {
        assert!(is_audio_payload("audio/mpeg", MIN_AUDIO_BYTES));
        assert!(is_audio_payload("Audio/MP3", MIN_AUDIO_BYTES + 1));
        assert!(!is_audio_payload(
            "text/html; charset=utf-8",
            MIN_AUDIO_BYTES * 4
        ));
        assert!(!is_audio_payload("audio/mpeg", MIN_AUDIO_BYTES - 1));
        assert!(!is_audio_payload("", 0));
    }

    #[test]
    /// 冷却期内跳过有道，冷却结束后重新尝试。
    fn cooldown_blocks_youdao() {
        let now = Instant::now();
        assert!(cooldown_elapsed(now, None));
        assert!(!cooldown_elapsed(now, Some(now + YOUDAO_COOLDOWN)));
        assert!(cooldown_elapsed(
            now + YOUDAO_COOLDOWN,
            Some(now + YOUDAO_COOLDOWN)
        ));
    }

    #[tokio::test]
    /// 冷却期内的词不会再触发有道请求：断网时整批预取不会逐词等待超时。
    async fn skips_youdao_during_cooldown() {
        let service = SpeechService::new(PathBuf::from("cache"));
        assert!(service.should_try_youdao());
        service.cool_down_youdao();
        assert!(!service.should_try_youdao());
    }

    #[tokio::test]
    /// 冷却期内直接返回不可用错误，不发起网络请求。
    async fn returns_unavailable_during_cooldown() {
        let service = SpeechService::new(PathBuf::from("cache"));
        service.cool_down_youdao();
        let error = service
            .synthesize("ephemeral")
            .await
            .expect_err("冷却期不应发起请求");
        assert_eq!(error.code, "TTS_SOURCE_UNAVAILABLE");
    }

    #[tokio::test]
    /// 中文与整句不送真人录音接口，返回稳定的不支持错误码。
    async fn rejects_text_without_real_person_audio() {
        let service = SpeechService::new(PathBuf::from("cache"));
        let error = service
            .synthesize("你好")
            .await
            .expect_err("非英文词不应送真人录音");
        assert_eq!(error.code, "TTS_TEXT_UNSUPPORTED");
        let sentence = service
            .synthesize("hello world 123")
            .await
            .expect_err("含数字的整句不应送真人录音");
        assert_eq!(sentence.code, "TTS_TEXT_UNSUPPORTED");
    }

    #[test]
    /// 超长文本被拒绝，避免滥用发音接口。
    fn rejects_overlong_text() {
        let service = SpeechService::new(PathBuf::from("cache"));
        let long = "x".repeat(201);
        let error = tokio::runtime::Runtime::new()
            .expect("创建运行时失败")
            .block_on(service.synthesize(&long))
            .expect_err("超长文本不应合成");
        assert_eq!(error.code, "VALIDATION_ERROR");
    }

    #[tokio::test]
    #[ignore = "依赖有道在线服务，仅在开发环境手动运行"]
    /// 真实拉取一个单词的真人录音，确认接口与校验规则可用。
    async fn fetches_youdao_audio_over_network() {
        let audio = fetch_youdao_audio("ephemeral")
            .await
            .expect("有道发音拉取失败");
        assert!(audio.len() >= MIN_AUDIO_BYTES);
    }
}
