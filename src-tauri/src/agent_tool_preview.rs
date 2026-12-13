//! 工具画面仅在进程内保留小幅预览；会话文件不存图片、外部地址或可重放的读取路径。
use base64::{engine::general_purpose::STANDARD, Engine as _};
use std::{collections::VecDeque, io::Cursor, sync::Mutex};

struct Preview {
    id: String,
    session: String,
    message: String,
    index: usize,
    images: Vec<String>,
}

static CACHE: Mutex<VecDeque<Preview>> = Mutex::new(VecDeque::new());

/// 只解码受限大小的静态图像，重新编码缩略图以剥离元数据和任意尾部载荷。
fn thumbnail(encoded: &str) -> Option<String> {
    if encoded.len() > 8 * 1024 * 1024 {
        return None;
    }
    let bytes = STANDARD.decode(encoded).ok()?;
    let mut reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    if !matches!(
        reader.format()?,
        image::ImageFormat::Jpeg | image::ImageFormat::Png | image::ImageFormat::WebP
    ) {
        return None;
    }
    let mut limits = image::Limits::default();
    limits.max_image_height = Some(6000);
    limits.max_image_width = Some(6000);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let rgb = reader.decode().ok()?.thumbnail(320, 200).to_rgb8();
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 78)
        .encode_image(&rgb)
        .ok()?;
    Some(format!("data:image/jpeg;base64,{}", STANDARD.encode(bytes)))
}

/// 每次最多取四幅；缓存驱逐、解码失败和进程重启均不改变工具业务结果。
pub(super) fn store<'a>(
    session: &str,
    message: &str,
    index: usize,
    images: impl Iterator<Item = &'a str>,
) -> Option<String> {
    let images: Vec<_> = images.take(4).filter_map(thumbnail).collect();
    if images.is_empty() {
        return None;
    }
    let mut cache = CACHE.lock().ok()?;
    let id = uuid::Uuid::now_v7().to_string();
    if cache.len() >= 32 {
        cache.pop_front();
    }
    cache.push_back(Preview {
        id: id.clone(),
        session: session.into(),
        message: message.into(),
        index,
        images,
    });
    Some(id)
}

/// 不接受会话文件提供的 Data URL；命中本地生成的身份和原调用位置才可读取。
pub(super) fn load(session: &str, message: &str, index: usize, id: &str) -> Vec<String> {
    CACHE
        .lock()
        .ok()
        .and_then(|cache| {
            cache
                .iter()
                .find(|p| {
                    p.id == id && p.session == session && p.message == message && p.index == index
                })
                .map(|p| p.images.clone())
        })
        .unwrap_or_default()
}
