package cloud.darkrevove.silli

import android.os.Handler
import android.os.Looper
import java.net.HttpURLConnection
import java.net.URL

/**
 * Avisa que saiu um app mais novo. O Android não deixa o app se atualizar sozinho fora da loja:
 * o aviso só leva à página de download, e quem instala é a pessoa (mesma assinatura, por cima).
 *
 * O site publica `android-versao.txt` com `codigo=<versionCode>` e `versao=<versionName>`. Só
 * HTTPS, até 1 KB, uma consulta por abertura do app; sem internet ou arquivo torto, não aparece nada.
 */
object Atualizacao {
    const val ARQUIVO = "https://darkrevove.cloud/silli/android-versao.txt"
    const val PAGINA = "https://darkrevove.cloud/silli/"

    data class Nova(val codigo: Int, val versao: String)

    /** `codigo=5` / `versao=0.5.0` → Nova, se for mais nova que `atual`. */
    fun le(texto: String, atual: Int): Nova? {
        val campos = texto.lineSequence()
            .mapNotNull { l -> l.split('=', limit = 2).takeIf { it.size == 2 } }
            .associate { (k, v) -> k.trim() to v.trim() }
        val codigo = campos["codigo"]?.toIntOrNull() ?: return null
        val versao = campos["versao"]?.takeIf { v ->
            v.length in 1..16 && v.all { it.isDigit() || it == '.' }
        } ?: return null
        return if (codigo > atual) Nova(codigo, versao) else null
    }

    fun confere(achou: (Nova) -> Unit) {
        val principal = Handler(Looper.getMainLooper())
        Thread {
            val nova = runCatching {
                val c = URL(ARQUIVO).openConnection() as HttpURLConnection
                try {
                    c.connectTimeout = 5000
                    c.readTimeout = 5000
                    c.useCaches = false
                    if (c.responseCode != 200) return@runCatching null
                    val bytes = c.inputStream.use { it.readNBytesCompat(1024) }
                    le(String(bytes, Charsets.UTF_8), BuildConfig.VERSION_CODE)
                } finally {
                    c.disconnect()
                }
            }.getOrNull()
            if (nova != null) principal.post { achou(nova) }
        }.apply { isDaemon = true }.start()
    }

    /** `readNBytes` só existe a partir do Android 13. */
    private fun java.io.InputStream.readNBytesCompat(max: Int): ByteArray {
        val saida = java.io.ByteArrayOutputStream()
        val buf = ByteArray(256)
        while (saida.size() < max) {
            val n = read(buf, 0, minOf(buf.size, max - saida.size()))
            if (n < 0) break
            saida.write(buf, 0, n)
        }
        return saida.toByteArray()
    }
}
