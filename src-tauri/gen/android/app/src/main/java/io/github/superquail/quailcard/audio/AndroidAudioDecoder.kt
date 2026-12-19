package io.github.superquail.quailcard.audio

import android.media.AudioFormat
import android.media.MediaCodec
import android.media.MediaCodecList
import android.media.MediaExtractor
import android.media.MediaFormat
import android.util.Log
import java.io.File
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.math.roundToInt

/** 纯 Kotlin 的 Android 解码入口：MediaExtractor 解封装，MediaCodec 解码 AAC，再转 16k 单声道 WAV。 */
internal object AndroidAudioDecoder {
  private const val TAG = "QuailCardAudio"
  private const val POLL_TIMEOUT_US = 10_000L

  /** 以常见 AAC 配置查询系统是否有可用的解码器，供组件状态展示。 */
  fun probeAvailable(): Boolean {
    return try {
      val format = MediaFormat.createAudioFormat(MediaFormat.MIMETYPE_AUDIO_AAC, 44100, 2)
      val name = MediaCodecList(MediaCodecList.REGULAR_CODECS).findDecoderForFormat(format)
      !name.isNullOrEmpty()
    } catch (error: Exception) {
      Log.e(TAG, "AAC decoder probe failed", error)
      false
    }
  }

  /**
   * 解码一个本地 m4s/mp4 音频文件到临时 WAV。
   * 调用方必须在专用后台线程调用；取消只由 cancelled 标志从其他线程置位。
   */
  fun decode(input: File, output: File, cancelled: AtomicBoolean) {
    if (!input.isFile) {
      throw AudioDecodeException(AudioDecodeException.FAILED, "输入音频文件不存在")
    }
    var extractor: MediaExtractor? = null
    var codec: MediaCodec? = null
    try {
      val source = MediaExtractor()
      extractor = source
      source.setDataSource(input.absolutePath)
      val track = findAacTrack(source)
      val inputFormat = source.getTrackFormat(track)
      val mime = inputFormat.getString(MediaFormat.KEY_MIME)
        ?: throw AudioDecodeException(AudioDecodeException.UNSUPPORTED, "音频轨道缺少编码信息")
      source.selectTrack(track)
      val decoder = try {
        MediaCodec.createDecoderByType(mime)
      } catch (error: Exception) {
        throw AudioDecodeException(AudioDecodeException.DECODER_UNAVAILABLE, "当前设备没有可用的 AAC 解码器")
      }
      codec = decoder
      decoder.configure(inputFormat, null, null, 0)
      decoder.start()

      checkCancelled(cancelled)
      var spec = initialOutputSpec(decoder, inputFormat)
      var resampler: MonoResampler? = null
      WavWriter(output).use { writer ->
        val sink = PcmSink(writer)
        val info = MediaCodec.BufferInfo()
        var inputDone = false
        var outputDone = false
        while (!outputDone) {
          checkCancelled(cancelled)
          if (!inputDone) {
            val inputIndex = decoder.dequeueInputBuffer(POLL_TIMEOUT_US)
            if (inputIndex >= 0) {
              val inputBuffer = decoder.getInputBuffer(inputIndex)
                ?: throw AudioDecodeException(AudioDecodeException.FAILED, "音频解码器未提供输入缓冲")
              inputBuffer.clear()
              val sampleSize = source.readSampleData(inputBuffer, 0)
              if (sampleSize < 0) {
                decoder.queueInputBuffer(
                  inputIndex,
                  0,
                  0,
                  0L,
                  MediaCodec.BUFFER_FLAG_END_OF_STREAM,
                )
                inputDone = true
              } else {
                if ((source.sampleFlags and MediaExtractor.SAMPLE_FLAG_ENCRYPTED) != 0) {
                  throw AudioDecodeException(AudioDecodeException.UNSUPPORTED, "该音频受到加密保护，暂不支持解码")
                }
                val presentationTime = source.sampleTime
                decoder.queueInputBuffer(
                  inputIndex,
                  0,
                  sampleSize,
                  if (presentationTime >= 0L) presentationTime else 0L,
                  0,
                )
                source.advance()
              }
            }
          }

          val outputIndex = decoder.dequeueOutputBuffer(info, POLL_TIMEOUT_US)
          when {
            outputIndex >= 0 -> {
              val endOfStream = (info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM) != 0
              val isConfig = (info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG) != 0
              if (info.size > 0 && !isConfig) {
                val outputBuffer = decoder.getOutputBuffer(outputIndex)
                  ?: throw AudioDecodeException(AudioDecodeException.FAILED, "音频解码器未提供输出缓冲")
                outputBuffer.position(info.offset)
                outputBuffer.limit(info.offset + info.size)
                val mono = PcmConverter.toMono(outputBuffer, spec.channels, spec.encoding)
                if (mono.isNotEmpty()) {
                  val activeResampler = resampler ?: MonoResampler(spec.sampleRate).also {
                    resampler = it
                  }
                  activeResampler.push(mono, mono.size, sink)
                }
              }
              decoder.releaseOutputBuffer(outputIndex, false)
              if (endOfStream) outputDone = true
            }
            outputIndex == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED -> {
              val next = currentOutputSpec(decoder.outputFormat)
              if (writer.sampleCount > 0L) {
                if (next.sampleRate != spec.sampleRate || next.channels != spec.channels || next.encoding != spec.encoding) {
                  throw AudioDecodeException(AudioDecodeException.UNSUPPORTED, "音频解码中途改变了输出格式")
                }
              } else {
                if (next.sampleRate != spec.sampleRate) resampler = null
                spec = next
              }
            }
            outputIndex == MediaCodec.INFO_TRY_AGAIN_LATER -> {
              // 继续循环：还会检查取消并喂入更多输入。
            }
            outputIndex == MediaCodec.INFO_OUTPUT_BUFFERS_CHANGED -> {
              // 已弃用事件，输出缓冲通过 getOutputBuffer(index) 获取，无需缓存旧数组。
            }
            else -> throw AudioDecodeException(AudioDecodeException.FAILED, "音频解码器返回未知状态")
          }
        }

        checkCancelled(cancelled)
        resampler?.finish(sink)
        if (writer.sampleCount == 0L) {
          throw AudioDecodeException(AudioDecodeException.FAILED, "没有解码出有效音频")
        }
        writer.finish()
      }
    } catch (error: AudioDecodeException) {
      throw error
    } catch (error: Exception) {
      // 不把厂商异常原文（可能带内部路径）传入前端，只记录到 logcat。
      Log.e(TAG, "Android audio decode failed", error)
      throw AudioDecodeException(AudioDecodeException.FAILED, "音频解码失败")
    } finally {
      val activeCodec = codec
      if (activeCodec != null) {
        runCatching { activeCodec.stop() }
        runCatching { activeCodec.release() }
      }
      val activeExtractor = extractor
      if (activeExtractor != null) runCatching { activeExtractor.release() }
    }
  }

  /** 选择 AAC 音轨；存在音轨但编码不支持时与“根本没有音轨”区分。 */
  private fun findAacTrack(extractor: MediaExtractor): Int {
    var audioFallback = -1
    for (index in 0 until extractor.trackCount) {
      val mime = extractor.getTrackFormat(index).getString(MediaFormat.KEY_MIME) ?: continue
      if (mime == MediaFormat.MIMETYPE_AUDIO_AAC) return index
      if (audioFallback < 0 && mime.startsWith("audio/")) audioFallback = index
    }
    if (audioFallback >= 0) {
      throw AudioDecodeException(AudioDecodeException.UNSUPPORTED, "暂不支持该音频编码")
    }
    throw AudioDecodeException(AudioDecodeException.UNSUPPORTED, "音频文件没有可用音轨")
  }

  /** 启动后先读 decoder 的实际输出格式；查询失败才退回容器轨道格式。 */
  private fun initialOutputSpec(decoder: MediaCodec, input: MediaFormat): OutputSpec {
    return try {
      currentOutputSpec(decoder.outputFormat)
    } catch (error: AudioDecodeException) {
      try {
        currentOutputSpec(input)
      } catch (ignored: AudioDecodeException) {
        throw error
      }
    }
  }

  /** 解析并校验 PcmConverter 将要使用的输出参数，格式不受支持时立即明确失败。 */
  private fun currentOutputSpec(format: MediaFormat): OutputSpec {
    val sampleRate = readInteger(format, MediaFormat.KEY_SAMPLE_RATE, -1)
    val channels = readInteger(format, MediaFormat.KEY_CHANNEL_COUNT, -1)
    val encoding = readInteger(format, MediaFormat.KEY_PCM_ENCODING, AudioFormat.ENCODING_PCM_16BIT)
    if (sampleRate !in 8000..192000 || channels !in 1..2) {
      throw AudioDecodeException(AudioDecodeException.UNSUPPORTED, "当前音频的采样率或声道数不受支持")
    }
    if (encoding != AudioFormat.ENCODING_PCM_16BIT && encoding != AudioFormat.ENCODING_PCM_FLOAT) {
      throw AudioDecodeException(AudioDecodeException.UNSUPPORTED, "当前设备的音频输出格式不受支持")
    }
    return OutputSpec(sampleRate, channels, encoding)
  }

  /** MediaFormat 可选整数读取，缺省时使用调用方给出的安全默认值。 */
  private fun readInteger(format: MediaFormat, key: String, default: Int): Int {
    return if (format.containsKey(key)) format.getInteger(key) else default
  }

  /** 在每个解码循环检查取消；工作线程自行退出，绝不跨线程调用 codec.stop。 */
  private fun checkCancelled(cancelled: AtomicBoolean) {
    if (cancelled.get()) throw AudioDecodeException(AudioDecodeException.CANCELLED, "已停止视频任务")
  }

  /** 当前解码器输出格式的 PCM 参数。 */
  private data class OutputSpec(val sampleRate: Int, val channels: Int, val encoding: Int)

  /** 把重采样后的浮点单声道量化成 16-bit PCM 并写 WAV，裁剪而不是整数溢出。 */
  private class PcmSink(private val writer: WavWriter) : FloatBlockSink {
    private var shorts = ShortArray(0)

    override fun accept(samples: FloatArray, count: Int) {
      if (shorts.size < count) shorts = ShortArray(count)
      for (index in 0 until count) {
        val scaled = samples[index] * 32768f
        val value = when {
          scaled.isNaN() -> 0
          scaled >= 32767f -> 32767
          scaled <= -32768f -> -32768
          else -> scaled.roundToInt()
        }
        shorts[index] = value.toShort()
      }
      writer.writeSamples(shorts, count)
    }
  }
}
