//! Android 原生音频导出的轮询状态机；不依赖 Tauri/JNI，可在桌面单测。

use std::{path::Path, time::Duration};

use crate::error::CommandError;

use super::{CancelHandle, VideoFuture};

/// 相邻两次原生任务轮询的间隔；取消也在这个粒度内被发现。
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// 原生任务回报的终态；只有 `Completed` 可以进入原子发布。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NativeExportStatus {
    /// Kotlin 工作线程仍在解码。
    Running,
    /// 输出文件已关闭、可以发布。
    Completed,
    /// 原生解码失败，附带受控错误码。
    Failed(Option<String>),
    /// 工作线程确认停止并已清理半成品。
    Cancelled,
}

/// 平台桥只负责启动、轮询和取消；调度与错误映射由本模块统一处理。
pub(crate) trait NativeAudioJob: Send + Sync {
    /// 登记并启动一个导出任务；立即返回，不在期间阻塞调用线程。
    fn start<'a>(
        &'a self,
        job_id: &'a str,
        input: &'a Path,
        output: &'a Path,
    ) -> VideoFuture<'a, ()>;
    /// 查询任务终态；终端结果在 Rust 取走之前不得丢失。
    fn poll<'a>(&'a self, job_id: &'a str) -> VideoFuture<'a, NativeExportStatus>;
    /// 请求取消但不等待；调用方仍须轮询到终态后才能释放临时文件。
    fn cancel<'a>(&'a self, job_id: &'a str) -> VideoFuture<'a, ()>;
}

/// 把原生任务驱动到终态；取消后必须等 Kotlin 确认停止再返回。
pub(crate) async fn drive_export(
    native: &dyn NativeAudioJob,
    job_id: &str,
    input: &Path,
    output: &Path,
    cancel: &CancelHandle,
) -> Result<(), CommandError> {
    if cancel() {
        return Err(cancelled());
    }
    native.start(job_id, input, output).await?;
    let mut cancel_sent = false;
    loop {
        if cancel() && !cancel_sent {
            // 取消命令失败不能吞成成功；保持轮询，让工作线程自行收敛到终态。
            if let Err(error) = native.cancel(job_id).await {
                eprintln!("VIDEO_ANDROID_AUDIO_CANCEL(detail): {error}");
            }
            cancel_sent = true;
        }
        match native.poll(job_id).await? {
            NativeExportStatus::Running => tokio::time::sleep(POLL_INTERVAL).await,
            NativeExportStatus::Completed => {
                if cancel() {
                    return Err(cancelled());
                }
                return Ok(());
            }
            NativeExportStatus::Cancelled => return Err(cancelled()),
            NativeExportStatus::Failed(code) => return Err(failure(code.as_deref())),
        }
    }
}

/// 只暴露白名单终态码，未知错误统一按普通解码失败返回。
fn failure(code: Option<&str>) -> CommandError {
    match code {
        Some("VIDEO_DECODE_UNSUPPORTED") => {
            CommandError::new("VIDEO_DECODE_UNSUPPORTED", "当前设备不支持该音频格式")
        }
        Some("VIDEO_AUDIO_DECODER_UNAVAILABLE") => CommandError::new(
            "VIDEO_AUDIO_DECODER_UNAVAILABLE",
            "当前设备缺少可用的音频解码组件",
        ),
        _ => CommandError::new(
            "VIDEO_DECODE_FAILED",
            "音频解码失败，请尝试其他清晰度或稍后重试",
        ),
    }
}

/// 与流水线一致的取消错误。
fn cancelled() -> CommandError {
    CommandError::new("VIDEO_CANCELLED", "已停止视频任务")
}

#[cfg(test)]
mod tests {
    use std::{
        collections::VecDeque,
        sync::{
            atomic::{AtomicBool, AtomicUsize, Ordering},
            Arc, Mutex,
        },
    };

    use super::*;

    /// 满足原生端口的最小假实现；轮询结果由队列控制。
    struct FakeJob {
        polls: Mutex<VecDeque<NativeExportStatus>>,
        starts: AtomicUsize,
        cancels: AtomicUsize,
        poll_count: AtomicUsize,
        signal_after_poll: Option<Arc<AtomicBool>>,
        start_error: bool,
    }

    impl FakeJob {
        /// 创建没有预置取消信号的普通假任务。
        fn new(polls: impl IntoIterator<Item = NativeExportStatus>) -> Self {
            Self {
                polls: Mutex::new(polls.into_iter().collect()),
                starts: AtomicUsize::new(0),
                cancels: AtomicUsize::new(0),
                poll_count: AtomicUsize::new(0),
                signal_after_poll: None,
                start_error: false,
            }
        }
    }

    impl NativeAudioJob for FakeJob {
        /// 记录启动次数，并可模拟桥拒绝启动。
        fn start<'a>(&'a self, _: &'a str, _: &'a Path, _: &'a Path) -> VideoFuture<'a, ()> {
            self.starts.fetch_add(1, Ordering::SeqCst);
            let error = self.start_error;
            Box::pin(async move {
                if error {
                    Err(CommandError::new("VIDEO_DECODE_FAILED", "启动失败"))
                } else {
                    Ok(())
                }
            })
        }

        /// 按 FIFO 返回轮询结果，并在需要时模拟外部取消信号。
        fn poll<'a>(&'a self, _: &'a str) -> VideoFuture<'a, NativeExportStatus> {
            let status = self
                .polls
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or(NativeExportStatus::Failed(None));
            self.poll_count.fetch_add(1, Ordering::SeqCst);
            if let Some(signal) = &self.signal_after_poll {
                signal.store(true, Ordering::SeqCst);
            }
            Box::pin(async move { Ok(status) })
        }

        /// 记录取消命令次数。
        fn cancel<'a>(&'a self, _: &'a str) -> VideoFuture<'a, ()> {
            self.cancels.fetch_add(1, Ordering::SeqCst);
            Box::pin(async { Ok(()) })
        }
    }

    /// 测试用的取消句柄包装，便于观察取消次数。
    fn handle(flag: &Arc<AtomicBool>) -> CancelHandle {
        let flag = flag.clone();
        Arc::new(move || flag.load(Ordering::SeqCst))
    }

    #[tokio::test(start_paused = true)]
    /// 先 Running 后 Completed 才成功，且不发送取消。
    async fn completed_after_running_succeeds() {
        let job = FakeJob::new([NativeExportStatus::Running, NativeExportStatus::Completed]);
        let flag = Arc::new(AtomicBool::new(false));
        let result = drive_export(
            &job,
            "job",
            Path::new("in"),
            Path::new("out"),
            &handle(&flag),
        )
        .await;
        assert!(result.is_ok());
        assert_eq!(job.starts.load(Ordering::SeqCst), 1);
        assert_eq!(job.poll_count.load(Ordering::SeqCst), 2);
        assert_eq!(job.cancels.load(Ordering::SeqCst), 0);
    }

    #[tokio::test(start_paused = true)]
    /// 取消信号发出后只取消一次，并坚持轮询到 Cancelled 终态。
    async fn cancel_is_sent_once_and_waits_for_terminal_state() {
        let flag = Arc::new(AtomicBool::new(false));
        let mut job = FakeJob::new([
            NativeExportStatus::Running,
            NativeExportStatus::Running,
            NativeExportStatus::Cancelled,
        ]);
        job.signal_after_poll = Some(flag.clone());
        let result = drive_export(
            &job,
            "job",
            Path::new("in"),
            Path::new("out"),
            &handle(&flag),
        )
        .await;
        assert_eq!(result.unwrap_err().code, "VIDEO_CANCELLED");
        assert_eq!(job.cancels.load(Ordering::SeqCst), 1);
        assert_eq!(job.poll_count.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    /// 已取消时不启动原生任务，不创建任何文件。
    async fn cancelled_before_start_does_not_call_native() {
        let job = FakeJob::new([]);
        let flag = Arc::new(AtomicBool::new(true));
        let result = drive_export(
            &job,
            "job",
            Path::new("in"),
            Path::new("out"),
            &handle(&flag),
        )
        .await;
        assert_eq!(result.unwrap_err().code, "VIDEO_CANCELLED");
        assert_eq!(job.starts.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    /// 原生受控失败码原样暴露，未知码和空码降为普通解码失败。
    async fn native_failures_are_mapped_safely() {
        let flag = Arc::new(AtomicBool::new(false));
        let unsupported = FakeJob::new([NativeExportStatus::Failed(Some(
            "VIDEO_DECODE_UNSUPPORTED".into(),
        ))]);
        let error = drive_export(
            &unsupported,
            "job",
            Path::new("in"),
            Path::new("out"),
            &handle(&flag),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "VIDEO_DECODE_UNSUPPORTED");
        let unknown = FakeJob::new([NativeExportStatus::Failed(Some("secret path".into()))]);
        let error = drive_export(
            &unknown,
            "job",
            Path::new("in"),
            Path::new("out"),
            &handle(&flag),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "VIDEO_DECODE_FAILED");
        assert!(!error.message.contains("secret path"));
    }

    #[tokio::test]
    /// 启动拒绝直接传播，绝不继续轮询不存在的任务。
    async fn start_error_stops_before_polling() {
        let flag = Arc::new(AtomicBool::new(false));
        let mut job = FakeJob::new([NativeExportStatus::Completed]);
        job.start_error = true;
        let error = drive_export(
            &job,
            "job",
            Path::new("in"),
            Path::new("out"),
            &handle(&flag),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "VIDEO_DECODE_FAILED");
        assert_eq!(job.poll_count.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    /// 完成但取消已置位时不得发布成功。
    async fn completed_with_cancel_flag_is_cancelled() {
        let flag = Arc::new(AtomicBool::new(false));
        let mut job = FakeJob::new([NativeExportStatus::Completed]);
        job.signal_after_poll = Some(flag.clone());
        let error = drive_export(
            &job,
            "job",
            Path::new("in"),
            Path::new("out"),
            &handle(&flag),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "VIDEO_CANCELLED");
    }
}
