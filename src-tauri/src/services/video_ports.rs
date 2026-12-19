//! 视频转笔记的端口定义。

use std::path::Path;

use crate::{
    error::CommandError,
    video::{
        media::{AsrEngine, CancelHandle, ProgressHandle, VideoFuture},
        transcript::Transcript,
    },
};

/// 笔记写入端口：只暴露落盘能力，不泄露文件系统细节。
pub(crate) trait VideoNotes: Send + Sync {
    /// 新建笔记并返回 Vault 内相对路径；同名自动加序号，不覆盖已有内容。
    fn write_note(&self, folder: &str, title: &str, content: &str) -> Result<String, CommandError>;
    /// 保存配图到附件目录，返回相对笔记目录可直接使用的路径。
    fn save_shot(
        &self,
        note_folder: &str,
        file_name: &str,
        bytes: &[u8],
    ) -> Result<String, CommandError>;
}

/// 在线语音识别端口（DeepSeek）；凭据解析失败延迟到真正需要转写时才报出。
pub(crate) trait CloudAsr: Send + Sync {
    /// 转写导出的 WAV；进度回调为 0-100。
    fn transcribe<'a>(
        &'a self,
        wav: &'a Path,
        cancel: CancelHandle,
        progress: ProgressHandle,
    ) -> VideoFuture<'a, Transcript>;
}

/// 媒体与语音能力集合，由组合根注入具体实现。
pub(crate) struct VideoTools<'a> {
    pub audio: &'a dyn crate::video::media::AudioExtractor,
    /// Android 没有可用的抽帧能力；缺失时抽帧入口必须拒绝而不是解引用空值。
    pub frames: Option<&'a dyn crate::video::media::FrameExtractor>,
    pub asr: &'a dyn AsrEngine,
    /// 仅当视频设置选择在线转写引擎时装配。
    pub cloud_asr: Option<&'a dyn CloudAsr>,
}
