package io.github.superquail.quailcard.audio

import android.app.Activity
import android.util.Log
import androidx.appcompat.app.AppCompatActivity
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.Executors
import java.util.concurrent.RejectedExecutionException
import java.util.concurrent.atomic.AtomicBoolean

/** startExport 的请求；路径只能来自 Rust 组合根，前端无权直接调用插件命令。 */
@InvokeArg
class AudioStartExportArgs {
  lateinit var jobId: String
  lateinit var inputPath: String
  lateinit var outputPath: String
}

/** pollExport / cancelExport 只带任务标识。 */
@InvokeArg
class AudioJobArgs {
  lateinit var jobId: String
}

/**
 * Android 音频解码的 Tauri 插件壳。
 *
 * @Command 经 Tauri 主线程分发，所以这里只解析/校验和投递任务，绝不在命令内解码。
 * 解码在单线程后台执行器上进行，取消通过原子标志通知工作线程自行收敛。
 */
@TauriPlugin
class AudioDecodePlugin(private val activity: Activity) : Plugin(activity) {
  private val jobs = ConcurrentHashMap<String, ExportJob>()
  private val executor = Executors.newSingleThreadExecutor { runnable ->
    Thread(runnable, "QuailCardAudioDecode").apply { isDaemon = true }
  }

  /** 查询系统 AAC 解码器；命令本身不做繁重工作，可用于组件状态刷新。 */
  @Command
  fun probeDecoder(invoke: Invoke) {
    try {
      val result = JSObject()
      result.put("available", AndroidAudioDecoder.probeAvailable())
      invoke.resolve(result)
    } catch (error: Exception) {
      Log.e(TAG, "AAC decoder probe failed", error)
      invoke.reject("系统音频解码器探测失败")
    }
  }

  /** 登记并投递导出任务后立刻返回；真实错误通过 pollExport 的终态返回。 */
  @Command
  fun startExport(invoke: Invoke) {
    val args = try {
      invoke.parseArgs(AudioStartExportArgs::class.java)
    } catch (error: Exception) {
      invoke.reject("无法读取音频导出参数")
      return
    }
    val input = File(args.inputPath)
    val output = File(args.outputPath)
    if (args.jobId.isBlank() || !input.isAbsolute || !input.isFile) {
      invoke.reject("输入音频文件不存在")
      return
    }
    if (!output.isAbsolute || output.parentFile?.isDirectory != true) {
      invoke.reject("输出音频路径不可用")
      return
    }
    val job = ExportJob(args.jobId, input, output)
    if (jobs.putIfAbsent(args.jobId, job) != null) {
      invoke.reject("音频导出任务标识重复")
      return
    }
    try {
      executor.execute { runJob(job) }
    } catch (error: RejectedExecutionException) {
      jobs.remove(args.jobId, job)
      invoke.reject("音频解码任务队列已关闭")
      return
    }
    invoke.resolve()
  }

  /** 返回任务状态；终端结果首次被读取后从表中移除，避免任务表无限增长。 */
  @Command
  fun pollExport(invoke: Invoke) {
    val args = try {
      invoke.parseArgs(AudioJobArgs::class.java)
    } catch (error: Exception) {
      invoke.reject("无法读取音频导出参数")
      return
    }
    val job = jobs[args.jobId]
    if (job == null) {
      invoke.resolve(failureResult())
      return
    }
    val state = job.state
    val result = JSObject()
    result.put("state", state)
    job.errorCode?.let { result.put("errorCode", it) }
    if (state != STATE_RUNNING) jobs.remove(args.jobId, job)
    invoke.resolve(result)
  }

  /** 只置取消标志，不碰 codec；工作线程在下一个循环安全停止并清理临时输出。 */
  @Command
  fun cancelExport(invoke: Invoke) {
    val args = try {
      invoke.parseArgs(AudioJobArgs::class.java)
    } catch (error: Exception) {
      invoke.reject("无法读取音频导出参数")
      return
    }
    jobs[args.jobId]?.cancelled?.set(true)
    invoke.resolve()
  }

  /** 工作线程入口：所有异常都收敛为稳定终态，绝不让 Kotlin 异常泄露到前端。 */
  private fun runJob(job: ExportJob) {
    if (job.cancelled.get()) {
      job.state = STATE_CANCELLED
      return
    }
    try {
      AndroidAudioDecoder.decode(job.input, job.output, job.cancelled)
      if (job.cancelled.get()) {
        job.output.delete()
        job.state = STATE_CANCELLED
      } else {
        job.state = STATE_COMPLETED
      }
    } catch (error: AudioDecodeException) {
      job.output.delete()
      if (error.errorCode == AudioDecodeException.CANCELLED) {
        job.state = STATE_CANCELLED
      } else {
        job.errorCode = error.errorCode
        job.state = STATE_FAILED
      }
    } catch (error: Exception) {
      job.output.delete()
      Log.e(TAG, "Android audio export failed", error)
      job.errorCode = AudioDecodeException.FAILED
      job.state = STATE_FAILED
    } catch (error: Throwable) {
      // OOM 等 Error 也必须收敛终态，否则 Rust 轮询会永远看不到结果。
      job.output.delete()
      Log.e(TAG, "Android audio export failed with an error", error)
      job.errorCode = AudioDecodeException.FAILED
      job.state = STATE_FAILED
    }
  }

  /** Activity 销毁时通知所有工作线程取消；插件实例随后不再接收新任务。 */
  override fun onDestroy(activity: AppCompatActivity) {
    for (job in jobs.values) job.cancelled.set(true)
    executor.shutdown()
    super.onDestroy(activity)
  }

  /** 未知任务按失败返回，保证调用方不会在无限轮询中卡住。 */
  private fun failureResult(): JSObject {
    val result = JSObject()
    result.put("state", STATE_FAILED)
    result.put("errorCode", AudioDecodeException.FAILED)
    return result
  }

  /** 单个导出任务的可变状态；state 与 errorCode 在写终态前先保持一致。 */
  private class ExportJob(
    val id: String,
    val input: File,
    val output: File,
  ) {
    val cancelled = AtomicBoolean(false)
    @Volatile var state: String = STATE_RUNNING
    @Volatile var errorCode: String? = null
  }

  companion object {
    private const val TAG = "QuailCardAudio"
    private const val STATE_RUNNING = "running"
    private const val STATE_COMPLETED = "completed"
    private const val STATE_FAILED = "failed"
    private const val STATE_CANCELLED = "cancelled"
  }
}
