package cloud.darkrevove.silli

import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioTrack
import android.os.Build

/**
 * Toca o som do PC. O núcleo (crates/movel/src/som.rs) entrega PCM de 10 ms já decodificado e
 * desembaralhado; aqui só sai pelo alto-falante. Sem som na fila, toca silêncio: a escrita
 * bloqueante marca o ritmo e a fila do núcleo segura o atraso em no máximo ~150 ms.
 */
class TocaSom(private val sessao: Long) {
    @Volatile
    private var rodando = false
    private var fio: Thread? = null

    fun liga() {
        if (fio != null) return
        rodando = true
        fio = Thread({ toca() }, "silli-som").apply {
            priority = Thread.MAX_PRIORITY
            start()
        }
    }

    fun desliga() {
        rodando = false
        fio?.join(500)
        fio = null
    }

    private fun toca() {
        val taxa = 48_000
        val canais = AudioFormat.CHANNEL_OUT_STEREO
        val minimo = AudioTrack.getMinBufferSize(taxa, canais, AudioFormat.ENCODING_PCM_16BIT)
        // ~40 ms no aparelho, além da fila do núcleo.
        val bytes = maxOf(minimo, Nativo.AMOSTRAS_SOM * 2 * 4)
        val faixa = runCatching {
            AudioTrack.Builder()
                .setAudioAttributes(
                    AudioAttributes.Builder()
                        .setUsage(AudioAttributes.USAGE_MEDIA)
                        .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                        .build(),
                )
                .setAudioFormat(
                    AudioFormat.Builder()
                        .setSampleRate(taxa)
                        .setChannelMask(canais)
                        .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                        .build(),
                )
                .setBufferSizeInBytes(bytes)
                .setTransferMode(AudioTrack.MODE_STREAM)
                .apply {
                    if (Build.VERSION.SDK_INT >= 26) {
                        setPerformanceMode(AudioTrack.PERFORMANCE_MODE_LOW_LATENCY)
                    }
                }
                .build()
        }.getOrNull() ?: return
        val buf = ShortArray(Nativo.AMOSTRAS_SOM)
        val silencio = ShortArray(Nativo.AMOSTRAS_SOM)
        try {
            faixa.play()
            while (rodando) {
                val pedaco = if (Nativo.som(sessao, buf)) buf else silencio
                if (faixa.write(pedaco, 0, pedaco.size) < 0) break
            }
        } finally {
            runCatching { faixa.stop() }
            faixa.release()
        }
    }
}
