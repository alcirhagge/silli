package cloud.darkrevove.silli

import java.nio.ByteBuffer

/** Ponte com o núcleo em Rust (crates/movel/src/android.rs). */
object Nativo {
    init {
        System.loadLibrary("silli_movel")
    }

    const val MOVER = 1
    const val BOTAO = 2
    const val RODA = 3
    const val TECLA = 4
    const val TEXTO = 5
    const val MONITOR = 6
    const val CTRL_ALT_DEL = 7
    const val QUALIDADE = 8

    /** Mesma ordem de crates/tela/src/qualidade.rs (faz parte do protocolo). */
    val QUALIDADES = arrayOf("Máxima", "Alta", "Média", "Econômica")
    val MB_POR_MINUTO = intArrayOf(168, 84, 42, 17)

    /** Preferências "opcoes": a qualidade para redes com limite de dados (4G/5G) e para as demais. */
    fun chaveQualidade(comLimite: Boolean) = if (comLimite) "qualidade-dados" else "qualidade-wifi"

    const val CONECTADO = 2
    const val FIM = 3

    /** Por que acabou (`Motivo` em motor.rs). */
    const val ENCERRADA = 1
    const val FALHOU = 2
    const val SENHA_ERRADA = 3
    const val INTERROMPIDA = 4

    class Estado(
        val fase: Int,
        val aviso: String,
        val nomePc: String,
        val caminho: String,
        val recadoN: String,
        val recado: String,
        val medidas: String,
        /** Última que o PC confirmou; -1 = nenhuma (PC antigo nunca confirma). */
        val qualidade: Int,
        val motivo: Int,
    )

    /** null = essa sessão não existe mais (ex.: o Android reiniciou o app). */
    fun le(id: Long): Estado? {
        val c = estado(id).split('\u001f')
        if (c.size != 12) return null
        val medidas = "${c[6]} qps · ${c[7]} Mbps · atraso extra ${c[8]} ms · ${c[9]} perdidos"
        return Estado(c[0].toInt(), c[1], c[2], c[3], c[4], c[5], medidas, c[10].toInt(), c[11].toInt())
    }

    @JvmStatic
    external fun conecta(codigo: Int, senha: String, nome: String, pontos: String, redes: String): Long

    @JvmStatic
    external fun encerra(id: Long)

    @JvmStatic
    external fun recomecaVideo(id: Long)

    @JvmStatic
    external fun estado(id: Long): String

    @JvmStatic
    external fun quadro(id: Long, destino: ByteBuffer, meta: IntArray, esperaMs: Int): Int

    @JvmStatic
    external fun evento(id: Long, tipo: Int, a: Int, b: Int)
}
