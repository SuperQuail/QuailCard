package io.github.superquail.quailcard.audio

/** 原生解码的可映射失败；errorCode 只能是 Rust 白名单里的公开错误码。 */
internal class AudioDecodeException(val errorCode: String, message: String) : Exception(message) {
  companion object {
    const val CANCELLED = "VIDEO_CANCELLED"
    const val FAILED = "VIDEO_DECODE_FAILED"
    const val UNSUPPORTED = "VIDEO_DECODE_UNSUPPORTED"
    const val DECODER_UNAVAILABLE = "VIDEO_AUDIO_DECODER_UNAVAILABLE"
  }
}
