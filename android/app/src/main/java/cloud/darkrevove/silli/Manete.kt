package cloud.darkrevove.silli

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import android.graphics.PointF
import android.graphics.RectF
import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.View
import kotlin.math.hypot
import kotlin.math.min
import kotlin.math.roundToInt

/**
 * Controle de Xbox na tela (modo gamer), por cima da imagem do PC. Vários dedos ao mesmo tempo:
 * cada dedo fica com o analógico em que pousou; nos botões, o dedo pode escorregar de um para
 * outro, como no controle de verdade. A cada mudança chama [muda] com o estado inteiro:
 * botões do XInput, gatilhos 0–15 (esquerdo no nibble baixo) e eixos ±127 (y para cima positivo).
 */
@SuppressLint("ViewConstructor")
class Manete(
    ctx: Context,
    private val muda: (botoes: Int, gatilhos: Int, eixos: IntArray) -> Unit,
    private val sair: () -> Unit,
) : View(ctx) {
    private class Analogico {
        var cx = 0f
        var cy = 0f
        var r = 0f
        var dx = 0f
        var dy = 0f
        var dedo = -1

        fun move(x: Float, y: Float) {
            dx = x - cx
            dy = y - cy
            val d = hypot(dx, dy)
            if (d > r) {
                dx = dx * r / d
                dy = dy * r / d
            }
        }

        fun solta() {
            dedo = -1
            dx = 0f
            dy = 0f
        }

        fun eixo(v: Float) = (v / r * 127).roundToInt().coerceIn(-127, 127)
    }

    /** Botão redondo (A, B, X, Y) ou pílula (gatilhos, LB/RB, L3/R3, Back, Start). */
    private class Botao(val nome: String, val bit: Int, val redondo: Boolean) {
        val caixa = RectF()

        fun acerta(x: Float, y: Float, folga: Float) = if (redondo) {
            hypot(x - caixa.centerX(), y - caixa.centerY()) <= caixa.width() / 2 + folga
        } else {
            x >= caixa.left - folga && x <= caixa.right + folga &&
                y >= caixa.top - folga && y <= caixa.bottom + folga
        }
    }

    private val esquerdo = Analogico()
    private val direito = Analogico()
    private val botoes = listOf(
        Botao("LT", LT, false), Botao("LB", B_LB, false), Botao("L3", B_L3, false),
        Botao("RT", RT, false), Botao("RB", B_RB, false), Botao("R3", B_R3, false),
        Botao("Back", B_BACK, false), Botao("Start", B_START, false),
        Botao("A", B_A, true), Botao("B", B_B, true), Botao("X", B_X, true), Botao("Y", B_Y, true),
    )
    private val caixaSair = RectF()
    private var dedoSair = -1

    /** Cruz (setas): centro e meia largura. */
    private var cruzX = 0f
    private var cruzY = 0f
    private var cruzR = 0f

    /** Dedos que estão nos botões (não num analógico). */
    private val dedos = HashMap<Int, PointF>()
    private var apertados = 0
    private var u = 1f

    private val fonte = ctx.resources.getFont(R.font.barlow_semibold)
    private val fundo = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
    private val traco = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE }
    private val letra = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        typeface = fonte
        textAlign = Paint.Align.CENTER
    }
    private val seta = Path()

    init {
        contentDescription = "Controle de Xbox na tela"
        isHapticFeedbackEnabled = true
    }

    override fun onSizeChanged(w: Int, h: Int, ow: Int, oh: Int) {
        val d = resources.displayMetrics.density
        // Desenhado para 740 × 360 dp (celular deitado); cresce até 25% em tela maior.
        u = d * min(1.25f, min(h / (360 * d), w / (700 * d)))
        val largura = w / u
        val altura = h / u
        val m = 16f
        fun pilula(b: Int, esq: Float, cima: Float, l: Float) =
            botoes.first { it.bit == b }.caixa.set(esq * u, cima * u, (esq + l) * u, (cima + 40) * u)
        pilula(LT, m, m, 76f)
        pilula(B_LB, m + 84, m, 76f)
        pilula(B_L3, m + 168, m, 56f)
        pilula(RT, largura - m - 76, m, 76f)
        pilula(B_RB, largura - m - 160, m, 76f)
        pilula(B_R3, largura - m - 224, m, 56f)
        pilula(B_BACK, largura / 2 - 84, altura - m - 40, 72f)
        pilula(B_START, largura / 2 + 12, altura - m - 40, 72f)
        caixaSair.set((largura / 2 - 48) * u, m * u, (largura / 2 + 48) * u, (m + 40) * u)

        esquerdo.cx = (m + 86) * u
        esquerdo.cy = altura * 0.46f * u
        esquerdo.r = 62 * u
        direito.cx = (largura - m - 196) * u
        direito.cy = (altura - m - 64) * u
        direito.r = 56 * u
        cruzX = (m + 196) * u
        cruzY = (altura - m - 64) * u
        cruzR = 62 * u

        val cx = (largura - m - 86) * u
        val cy = altura * 0.46f * u
        val r = 26 * u
        val o = 46 * u
        fun redondo(b: Int, x: Float, y: Float) =
            botoes.first { it.bit == b }.caixa.set(x - r, y - r, x + r, y + r)
        redondo(B_Y, cx, cy - o)
        redondo(B_A, cx, cy + o)
        redondo(B_X, cx - o, cy)
        redondo(B_B, cx + o, cy)
        esquerdo.solta()
        direito.solta()
    }

    @SuppressLint("ClickableViewAccessibility")
    override fun onTouchEvent(e: MotionEvent): Boolean {
        when (e.actionMasked) {
            MotionEvent.ACTION_DOWN, MotionEvent.ACTION_POINTER_DOWN -> {
                val i = e.actionIndex
                val id = e.getPointerId(i)
                val x = e.getX(i)
                val y = e.getY(i)
                val analogico = listOf(esquerdo, direito).firstOrNull {
                    it.dedo == -1 && hypot(x - it.cx, y - it.cy) <= it.r * 1.6f
                }
                when {
                    caixaSair.contains(x, y) -> dedoSair = id
                    analogico != null -> {
                        analogico.dedo = id
                        analogico.move(x, y)
                    }
                    else -> dedos[id] = PointF(x, y)
                }
            }
            MotionEvent.ACTION_MOVE -> for (i in 0 until e.pointerCount) {
                val id = e.getPointerId(i)
                val x = e.getX(i)
                val y = e.getY(i)
                if (esquerdo.dedo == id) esquerdo.move(x, y)
                if (direito.dedo == id) direito.move(x, y)
                dedos[id]?.set(x, y)
            }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_POINTER_UP -> {
                val i = e.actionIndex
                val id = e.getPointerId(i)
                if (id == dedoSair) {
                    dedoSair = -1
                    if (caixaSair.contains(e.getX(i), e.getY(i))) sair()
                }
                if (esquerdo.dedo == id) esquerdo.solta()
                if (direito.dedo == id) direito.solta()
                dedos.remove(id)
            }
            MotionEvent.ACTION_CANCEL -> soltaTudo()
        }
        recalcula()
        return true
    }

    /** Fora da tela (ou saiu do modo gamer): nada fica apertado. */
    fun soltaTudo() {
        dedos.clear()
        dedoSair = -1
        esquerdo.solta()
        direito.solta()
        recalcula()
    }

    private fun cruz(x: Float, y: Float): Int {
        val dx = x - cruzX
        val dy = y - cruzY
        val alcance = cruzR * 1.3f
        if (dx < -alcance || dx > alcance || dy < -alcance || dy > alcance) return 0
        val morto = cruzR * 0.25f
        var b = 0
        // Diagonal vale quando o dedo está entre duas setas (como na cruz de verdade).
        if (dy < -morto && -dy * 2.4f > kotlin.math.abs(dx)) b = b or B_CIMA
        if (dy > morto && dy * 2.4f > kotlin.math.abs(dx)) b = b or B_BAIXO
        if (dx < -morto && -dx * 2.4f > kotlin.math.abs(dy)) b = b or B_ESQUERDA
        if (dx > morto && dx * 2.4f > kotlin.math.abs(dy)) b = b or B_DIREITA
        return b
    }

    private fun recalcula() {
        var b = 0
        val folga = 6 * u
        for (p in dedos.values) {
            b = b or cruz(p.x, p.y)
            for (bt in botoes) if (bt.acerta(p.x, p.y, folga)) b = b or bt.bit
        }
        if (b and apertados.inv() != 0) performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY)
        apertados = b
        estado()
        invalidate()
    }

    private var enviado: IntArray? = null

    /** Manda o estado se mudou (o modo gamer repete o último sozinho, ver [ultimo]). */
    private fun estado() {
        val atual = ultimo()
        if (!atual.contentEquals(enviado)) {
            enviado = atual
            muda(atual[0], atual[1], atual.copyOfRange(2, 6))
        }
    }

    /** [botões, gatilhos, lx, ly, rx, ry]. */
    fun ultimo(): IntArray {
        val gatilhos = (if (apertados and LT != 0) 0x0F else 0) or
            (if (apertados and RT != 0) 0xF0 else 0)
        return intArrayOf(
            apertados and 0xFFFF,
            gatilhos,
            esquerdo.eixo(esquerdo.dx),
            esquerdo.eixo(-esquerdo.dy),
            direito.eixo(direito.dx),
            direito.eixo(-direito.dy),
        )
    }

    override fun onDraw(c: Canvas) {
        traco.strokeWidth = 2 * u
        letra.textSize = 15 * u
        for (a in listOf(esquerdo, direito)) {
            fundo.color = BASE
            c.drawCircle(a.cx, a.cy, a.r, fundo)
            traco.color = CONTORNO
            c.drawCircle(a.cx, a.cy, a.r, traco)
            fundo.color = if (a.dedo >= 0) APERTADO else PINO
            c.drawCircle(a.cx + a.dx, a.cy + a.dy, a.r * 0.45f, fundo)
        }
        desenhaCruz(c)
        for (b in botoes) {
            val ligado = apertados and b.bit != 0
            val raio = if (b.redondo) b.caixa.width() / 2 else b.caixa.height() / 2
            fundo.color = if (ligado) APERTADO else SOLTO
            c.drawRoundRect(b.caixa, raio, raio, fundo)
            traco.color = CONTORNO
            c.drawRoundRect(b.caixa, raio, raio, traco)
            letra.color = if (ligado) ATIVO_TEXTO else corDaLetra(b.nome)
            letra.textSize = (if (b.redondo) 20 else 15) * u
            val y = b.caixa.centerY() - (letra.descent() + letra.ascent()) / 2
            c.drawText(b.nome, b.caixa.centerX(), y, letra)
        }
        val r = caixaSair.height() / 2
        fundo.color = SOLTO_FORTE
        c.drawRoundRect(caixaSair, r, r, fundo)
        traco.color = CONTORNO
        c.drawRoundRect(caixaSair, r, r, traco)
        letra.color = TEXTO
        letra.textSize = 15 * u
        val y = caixaSair.centerY() - (letra.descent() + letra.ascent()) / 2
        c.drawText("Sair", caixaSair.centerX(), y, letra)
    }

    private fun desenhaCruz(c: Canvas) {
        val meia = 21 * u
        val raio = 10 * u
        val bracos = listOf(
            B_CIMA to RectF(cruzX - meia, cruzY - cruzR, cruzX + meia, cruzY - meia + raio),
            B_BAIXO to RectF(cruzX - meia, cruzY + meia - raio, cruzX + meia, cruzY + cruzR),
            B_ESQUERDA to RectF(cruzX - cruzR, cruzY - meia, cruzX - meia + raio, cruzY + meia),
            B_DIREITA to RectF(cruzX + meia - raio, cruzY - meia, cruzX + cruzR, cruzY + meia),
        )
        fundo.color = SOLTO
        c.drawRect(cruzX - meia, cruzY - meia, cruzX + meia, cruzY + meia, fundo)
        for ((bit, caixa) in bracos) {
            fundo.color = if (apertados and bit != 0) APERTADO else SOLTO
            c.drawRoundRect(caixa, raio, raio, fundo)
            // Setinha no meio do braço, apontando para fora.
            val (px, py) = caixa.centerX() to caixa.centerY()
            val t = 7 * u
            seta.reset()
            when (bit) {
                B_CIMA -> { seta.moveTo(px, py - t); seta.lineTo(px - t, py + t / 2); seta.lineTo(px + t, py + t / 2) }
                B_BAIXO -> { seta.moveTo(px, py + t); seta.lineTo(px - t, py - t / 2); seta.lineTo(px + t, py - t / 2) }
                B_ESQUERDA -> { seta.moveTo(px - t, py); seta.lineTo(px + t / 2, py - t); seta.lineTo(px + t / 2, py + t) }
                else -> { seta.moveTo(px + t, py); seta.lineTo(px - t / 2, py - t); seta.lineTo(px - t / 2, py + t) }
            }
            seta.close()
            fundo.color = if (apertados and bit != 0) ATIVO_TEXTO else TEXTO
            c.drawPath(seta, fundo)
        }
        traco.color = CONTORNO
        c.drawCircle(cruzX, cruzY, cruzR + 6 * u, traco)
    }

    companion object {
        // Bits do XInput (crates/tela/src/controle.rs).
        const val B_CIMA = 0x0001
        const val B_BAIXO = 0x0002
        const val B_ESQUERDA = 0x0004
        const val B_DIREITA = 0x0008
        const val B_START = 0x0010
        const val B_BACK = 0x0020
        const val B_L3 = 0x0040
        const val B_R3 = 0x0080
        const val B_LB = 0x0100
        const val B_RB = 0x0200
        const val B_A = 0x1000
        const val B_B = 0x2000
        const val B_X = 0x4000
        const val B_Y = 0x8000

        /** Gatilhos: só aqui na tela; vão no campo `gatilhos`. */
        private const val LT = 0x10000
        private const val RT = 0x20000

        // Por cima do jogo (silli/tokens.json, cores "gamer_*"): grafite translúcido com contorno
        // claro, legível em cena clara e escura; apertado = âmbar quase opaco.
        private const val SOLTO = 0x99151A20.toInt()
        private const val SOLTO_FORTE = 0xE6151A20.toInt()
        private const val BASE = 0x66151A20
        private const val PINO = 0xD99EABB7.toInt()
        private const val CONTORNO = 0xCC9EABB7.toInt()
        private const val APERTADO = 0xF2FFB35C.toInt()
        private const val ATIVO_TEXTO = 0xFF211406.toInt()
        private const val TEXTO = 0xFFF3F1EB.toInt()

        /** A, B, X e Y com as cores do controle de Xbox, em tons claros (leitura sobre o grafite). */
        private fun corDaLetra(nome: String) = when (nome) {
            "A" -> 0xFF8ADEB6.toInt()
            "B" -> 0xFFFFA39A.toInt()
            "X" -> 0xFF9BCBFF.toInt()
            "Y" -> 0xFFFFD283.toInt()
            else -> TEXTO
        }
    }
}
