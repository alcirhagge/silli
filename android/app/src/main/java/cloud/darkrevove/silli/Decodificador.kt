package cloud.darkrevove.silli

import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaFormat
import android.os.Build
import android.util.Log
import android.view.Surface
import java.nio.ByteBuffer

/** Puxa os quadros do núcleo e desenha na superfície pelo decodificador de vídeo do aparelho. */
class Decodificador(
    private val sessao: Long,
    private val superficie: Surface,
    private val aoMudar: (largura: Int, altura: Int, monitor: Int, monitores: Int) -> Unit,
    private val aoFalhar: () -> Unit,
) : Thread("silli-video") {
    @Volatile
    private var parar = false

    private val dados: ByteBuffer = ByteBuffer.allocateDirect(MAX_QUADRO)
    private val meta = IntArray(6)
    private val info = MediaCodec.BufferInfo()
    private var codec: MediaCodec? = null
    private var formato = Triple(0, 0, 0)
    private var pendentes = 0

    /** Espera a thread sair: depois disso ninguém mais usa a superfície. */
    fun para() {
        parar = true
        join(2000)
    }

    override fun run() {
        var falhas = 0
        while (!parar) {
            try {
                Nativo.recomecaVideo(sessao)
                desenha { falhas = 0 }
                break
            } catch (e: Exception) {
                if (parar) break
                Log.w("Silli", "decodificador reiniciado: ${e.message}")
                if (++falhas > 5) {
                    aoFalhar()
                    break
                }
                solta()
                sleep(200)
            }
        }
        solta()
    }

    private fun desenha(funcionou: () -> Unit) {
        var avisado = Pair(formato, Pair(-1, -1))
        while (!parar) {
            // Com imagem a caminho, confere a saída logo; sem nada, dorme um pouco mais.
            val n = Nativo.quadro(sessao, dados, meta, if (pendentes > 0) 2 else 10)
            if (n < 0) return
            if (n > 0) {
                val novo = Triple(meta[0], meta[2], meta[3])
                if (codec == null || novo != formato) {
                    if (meta[1] == 0) {
                        Nativo.recomecaVideo(sessao)
                        continue
                    }
                    solta()
                    codec = cria(novo)
                    formato = novo
                }
                val tela = Pair(novo, Pair(meta[4], meta[5]))
                if (tela != avisado) {
                    avisado = tela
                    aoMudar(meta[2], meta[3], meta[4], meta[5])
                }
                envia(n)
            }
            if (mostra()) funcionou()
        }
    }

    private fun cria(f: Triple<Int, Int, Int>): MediaCodec {
        val mime =
            if (f.first == 2) MediaFormat.MIMETYPE_VIDEO_HEVC else MediaFormat.MIMETYPE_VIDEO_AVC
        val c = MediaCodec.createDecoderByType(mime)
        try {
            val cfg = MediaFormat.createVideoFormat(mime, f.second, f.third)
            cfg.setInteger(MediaFormat.KEY_MAX_INPUT_SIZE, MAX_QUADRO)
            cfg.setInteger(MediaFormat.KEY_PRIORITY, 0)
            if (Build.VERSION.SDK_INT >= 30) {
                val rapido = c.codecInfo.getCapabilitiesForType(mime)
                    .isFeatureSupported(MediaCodecInfo.CodecCapabilities.FEATURE_LowLatency)
                if (rapido) cfg.setInteger(MediaFormat.KEY_LOW_LATENCY, 1)
            }
            c.configure(cfg, superficie, null, 0)
            c.start()
        } catch (e: Exception) {
            c.release()
            throw e
        }
        Log.i("Silli", "vídeo $mime ${f.second}x${f.third} em ${c.name}")
        return c
    }

    private fun envia(n: Int) {
        val c = codec ?: return
        val limite = System.nanoTime() + 500_000_000L
        while (!parar) {
            val i = c.dequeueInputBuffer(5_000)
            if (i >= 0) {
                val b = checkNotNull(c.getInputBuffer(i))
                b.clear()
                check(b.remaining() >= n) { "quadro maior que o buffer" }
                dados.clear().limit(n)
                b.put(dados)
                c.queueInputBuffer(i, 0, n, System.nanoTime() / 1000, 0)
                pendentes++
                return
            }
            mostra()
            check(System.nanoTime() < limite) { "decodificador parado" }
        }
    }

    /** Mostra só a imagem mais nova que já ficou pronta. */
    private fun mostra(): Boolean {
        val c = codec ?: return false
        var ultima = -1
        while (true) {
            val i = c.dequeueOutputBuffer(info, 0)
            if (i >= 0) {
                if (ultima >= 0) c.releaseOutputBuffer(ultima, false)
                ultima = i
                pendentes = (pendentes - 1).coerceAtLeast(0)
            } else if (i == MediaCodec.INFO_TRY_AGAIN_LATER) {
                break
            }
        }
        if (ultima >= 0) c.releaseOutputBuffer(ultima, true)
        return ultima >= 0
    }

    private fun solta() {
        codec?.let { c ->
            runCatching { c.stop() }
            c.release()
        }
        codec = null
        formato = Triple(0, 0, 0)
        pendentes = 0
    }

    private companion object {
        const val MAX_QUADRO = 4 * 1024 * 1024
    }
}
