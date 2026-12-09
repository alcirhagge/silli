package cloud.darkrevove.silli

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Path
import android.view.HapticFeedbackConstants
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.SurfaceView
import android.view.View
import android.view.ViewConfiguration
import android.view.ViewGroup
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import kotlin.math.abs
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min

/**
 * Vídeo do PC + gestos:
 *  - 1 dedo: move (touchpad) ou toca direto · toque = clique · segurar = botão direito
 *  - toque e, em seguida, tocar e arrastar = arrastar com o botão esquerdo
 *  - 2 dedos: arrastar = rolar · pinça = zoom · toque = botão direito
 *
 * O vídeo não traz o cursor do PC, então ele é desenhado aqui.
 */
@SuppressLint("ViewConstructor")
class TelaRemota(
    ctx: Context,
    private val teclado: Teclado,
    private val evento: (Int, Int, Int) -> Unit,
) : ViewGroup(ctx) {
    val video = SurfaceView(ctx)
    private val ponteiro = Ponteiro(ctx)
    var touchpad = true

    private var vw = 0
    private var vh = 0
    private var zoom = 1f
    private var tx = 0f
    private var ty = 0f

    /** Teclado do celular aberto: a imagem aproxima em volta do cursor, onde o texto entra. */
    private var lupa = false
    private var lupaPendente = false
    private var zoomAntes = 1f

    /** Cursor, em pixels da tela do PC. */
    private var cx = 0f
    private var cy = 0f
    private var enviado = Pair(-1, -1)

    private val folga = ViewConfiguration.get(ctx).scaledTouchSlop.toFloat()
    private val passoRoda = Visual.dp(ctx, 12).toFloat()

    private enum class Dois { INDEFINIDO, ROLAR, ZOOM }

    private var dedos = 0
    private var moveu = false
    private var segurou = false
    private var podeArrastar = false
    private var arrastando = false
    private var inicioX = 0f
    private var inicioY = 0f
    private var antesX = 0f
    private var antesY = 0f
    private var toqueEm = 0L
    private var toqueX = 0f
    private var toqueY = 0f
    private var dois = Dois.INDEFINIDO
    private var distInicio = 0f
    private var distAntes = 0f
    private var rodaX = 0f
    private var rodaY = 0f

    private val aoSegurar = Runnable {
        segurou = true
        performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
        if (!touchpad) leva(inicioX, inicioY)
        clica(DIREITO)
    }

    init {
        setBackgroundColor(Color.BLACK)
        isFocusable = true
        isFocusableInTouchMode = true
        defaultFocusHighlightEnabled = false
        addView(video)
        addView(ponteiro)
    }

    /** Tamanho da tela do PC. Com outra resolução, volta o zoom e centraliza o cursor. */
    fun tamanho(w: Int, h: Int) {
        if (w == vw && h == vh) return
        vw = w
        vh = h
        zoom = 1f
        cx = w / 2f
        cy = h / 2f
        enviado = Pair(-1, -1)
        requestLayout()
    }

    fun cliqueDireito() = clica(DIREITO)

    /**
     * Liga ao abrir o teclado do celular: a área da imagem encolhe, então aproxima até encher a
     * largura (pelo menos 2×) com o cursor no meio. Ao fechar, volta ao zoom de antes.
     */
    fun lupa(liga: Boolean) {
        if (liga == lupa) return
        lupa = liga
        if (liga) {
            zoomAntes = zoom
            lupaPendente = true
        } else {
            zoom = zoomAntes
        }
        requestLayout()
    }

    private fun aproxima() {
        val cheio = (width / vw.toFloat()) / encaixe()
        zoom = max(cheio, LUPA).coerceAtMost(MAX_ZOOM)
        tx = width / 2f - cx * escala()
        ty = height / 2f - cy * escala()
    }

    /** Solta o que estiver apertado (app saiu da frente, sessão fechando…). */
    fun soltaTudo() {
        removeCallbacks(aoSegurar)
        soltaArrasto()
        teclado.esquece()
    }

    private fun encaixe() = min(width / vw.toFloat(), height / vh.toFloat())

    private fun escala() = encaixe() * zoom

    override fun onMeasure(wSpec: Int, hSpec: Int) {
        val w = MeasureSpec.getSize(wSpec)
        val h = MeasureSpec.getSize(hSpec)
        setMeasuredDimension(w, h)
    }

    override fun onLayout(mudou: Boolean, l: Int, t: Int, r: Int, b: Int) {
        val w = r - l
        val h = b - t
        var fw = w
        var fh = h
        if (vw > 0 && w > 0 && h > 0) {
            fw = (vw * encaixe()).toInt().coerceAtLeast(1)
            fh = (vh * encaixe()).toInt().coerceAtLeast(1)
        }
        poe(video, fw, fh)
        poe(ponteiro, w, h)
        video.pivotX = 0f
        video.pivotY = 0f
        // O teclado abre aos poucos: refaz a lupa a cada tamanho novo enquanto ela vale.
        if (lupa && (mudou || lupaPendente) && vw > 0 && w > 0 && h > 0) {
            lupaPendente = false
            aproxima()
        }
        acompanha()
    }

    private fun poe(v: View, w: Int, h: Int) {
        v.measure(
            MeasureSpec.makeMeasureSpec(w, MeasureSpec.EXACTLY),
            MeasureSpec.makeMeasureSpec(h, MeasureSpec.EXACTLY),
        )
        v.layout(0, 0, w, h)
    }

    private fun posiciona() {
        if (vw == 0 || width == 0 || height == 0) return
        fun limita(pos: Float, conteudo: Float, area: Int) =
            if (conteudo <= area) (area - conteudo) / 2 else pos.coerceIn(area - conteudo, 0f)
        tx = limita(tx, vw * escala(), width)
        ty = limita(ty, vh * escala(), height)
        video.scaleX = zoom
        video.scaleY = zoom
        video.translationX = tx
        video.translationY = ty
        ponteiro.x0 = tx + cx * escala()
        ponteiro.y0 = ty + cy * escala()
        ponteiro.visivel = true
        ponteiro.invalidate()
    }

    /** Com zoom, a imagem anda junto para o cursor não sumir. */
    private fun acompanha() {
        if (vw == 0 || width == 0 || height == 0) return
        fun segue(pos: Float, cursor: Float, area: Int): Float {
            val margem = area * 0.15f
            val ponto = pos + cursor * escala()
            return pos + (ponto.coerceIn(margem, area - margem) - ponto)
        }
        tx = segue(tx, cx, width)
        ty = segue(ty, cy, height)
        posiciona()
    }

    private fun vaiPara(x: Float, y: Float) {
        if (vw == 0) return
        cx = x.coerceIn(0f, vw - 1f)
        cy = y.coerceIn(0f, vh - 1f)
        val p = Pair(cx.toInt(), cy.toInt())
        if (p != enviado) {
            enviado = p
            evento(Nativo.MOVER, p.first, p.second)
        }
    }

    /** Leva o cursor ao ponto tocado. */
    private fun leva(x: Float, y: Float) {
        if (vw == 0) return
        vaiPara((x - tx) / escala(), (y - ty) / escala())
        posiciona()
    }

    private fun clica(botao: Int) {
        if (vw == 0) return
        // Garante a posição mesmo se este for o primeiro gesto da sessão.
        vaiPara(cx, cy)
        teclado.com {
            evento(Nativo.BOTAO, botao, 1)
            evento(Nativo.BOTAO, botao, 0)
        }
    }

    private fun soltaArrasto() {
        if (arrastando) evento(Nativo.BOTAO, ESQUERDO, 0)
        arrastando = false
    }

    @SuppressLint("ClickableViewAccessibility")
    override fun onTouchEvent(e: MotionEvent): Boolean {
        if (vw == 0) return true
        when (e.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                dedos = 1
                moveu = false
                segurou = false
                inicioX = e.x
                inicioY = e.y
                antesX = e.x
                antesY = e.y
                podeArrastar = e.eventTime - toqueEm < ViewConfiguration.getDoubleTapTimeout() &&
                    hypot(e.x - toqueX, e.y - toqueY) < folga * 6
                postDelayed(aoSegurar, ViewConfiguration.getLongPressTimeout().toLong())
            }
            MotionEvent.ACTION_POINTER_DOWN -> {
                removeCallbacks(aoSegurar)
                soltaArrasto()
                dedos = max(dedos, e.pointerCount)
                if (e.pointerCount == 2) comecaDois(e)
            }
            MotionEvent.ACTION_MOVE ->
                if (e.pointerCount == 2 && dedos == 2) {
                    moveDois(e)
                } else if (dedos == 1 && !segurou) {
                    moveUm(e)
                }
            MotionEvent.ACTION_UP -> {
                removeCallbacks(aoSegurar)
                if (arrastando) {
                    soltaArrasto()
                } else if (!moveu && !segurou) {
                    if (dedos == 1) {
                        if (!touchpad) leva(e.x, e.y)
                        clica(ESQUERDO)
                        toqueEm = e.eventTime
                        toqueX = e.x
                        toqueY = e.y
                    } else if (dedos == 2) {
                        if (!touchpad) leva(inicioX, inicioY)
                        clica(DIREITO)
                    }
                }
            }
            MotionEvent.ACTION_CANCEL -> {
                removeCallbacks(aoSegurar)
                soltaArrasto()
            }
        }
        return true
    }

    private fun moveUm(e: MotionEvent) {
        if (!moveu) {
            if (hypot(e.x - inicioX, e.y - inicioY) < folga) return
            moveu = true
            removeCallbacks(aoSegurar)
            if (podeArrastar) {
                if (touchpad) vaiPara(cx, cy) else leva(inicioX, inicioY)
                evento(Nativo.BOTAO, ESQUERDO, 1)
                arrastando = true
            }
        }
        val dx = e.x - antesX
        val dy = e.y - antesY
        antesX = e.x
        antesY = e.y
        when {
            touchpad -> {
                vaiPara(cx + dx * VELOCIDADE / escala(), cy + dy * VELOCIDADE / escala())
                acompanha()
            }
            arrastando || zoom == 1f -> leva(e.x, e.y)
            else -> {
                tx += dx
                ty += dy
                posiciona()
            }
        }
    }

    private fun comecaDois(e: MotionEvent) {
        dois = Dois.INDEFINIDO
        distInicio = distancia(e)
        distAntes = distInicio
        inicioX = (e.getX(0) + e.getX(1)) / 2
        inicioY = (e.getY(0) + e.getY(1)) / 2
        antesX = inicioX
        antesY = inicioY
        rodaX = 0f
        rodaY = 0f
        // Se o primeiro dedo já tinha andado, ainda vale rolar ou dar zoom, mas não é mais toque.
    }

    private fun distancia(e: MotionEvent) =
        hypot(e.getX(0) - e.getX(1), e.getY(0) - e.getY(1)).coerceAtLeast(1f)

    private fun moveDois(e: MotionEvent) {
        val mx = (e.getX(0) + e.getX(1)) / 2
        val my = (e.getY(0) + e.getY(1)) / 2
        val dist = distancia(e)
        if (dois == Dois.INDEFINIDO) {
            dois = when {
                abs(dist - distInicio) > folga * 2 -> Dois.ZOOM
                hypot(mx - inicioX, my - inicioY) > folga -> Dois.ROLAR
                else -> return
            }
            moveu = true
            if (dois == Dois.ROLAR) {
                if (touchpad) vaiPara(cx, cy) else leva(inicioX, inicioY)
            }
        }
        val dx = mx - antesX
        val dy = my - antesY
        if (dois == Dois.ZOOM) {
            val novo = (zoom * dist / distAntes).coerceIn(1f, MAX_ZOOM)
            tx = mx - (mx - tx) * novo / zoom + dx
            ty = my - (my - ty) * novo / zoom + dy
            zoom = novo
            posiciona()
        } else {
            rodaX += dx
            rodaY += dy
            // Como no celular: o conteúdo acompanha os dedos.
            val py = (rodaY / passoRoda).toInt()
            val px = (rodaX / passoRoda).toInt()
            if (py != 0 || px != 0) {
                rodaY -= py * passoRoda
                rodaX -= px * passoRoda
                evento(Nativo.RODA, py * RODA_POR_PASSO, -px * RODA_POR_PASSO)
            }
        }
        distAntes = dist
        antesX = mx
        antesY = my
    }

    override fun onCheckIsTextEditor() = true

    override fun onCreateInputConnection(info: EditorInfo): InputConnection =
        teclado.conexao(this, info)

    override fun onKeyDown(codigo: Int, e: KeyEvent) =
        (codigo != KeyEvent.KEYCODE_BACK && teclado.doAndroid(e)) || super.onKeyDown(codigo, e)

    override fun onKeyUp(codigo: Int, e: KeyEvent) =
        (codigo != KeyEvent.KEYCODE_BACK && teclado.doAndroid(e)) || super.onKeyUp(codigo, e)

    private class Ponteiro(ctx: Context) : View(ctx) {
        var x0 = 0f
        var y0 = 0f
        var visivel = false
        private val seta = Path().apply {
            moveTo(0f, 0f)
            lineTo(0f, 17f)
            lineTo(4f, 13.4f)
            lineTo(6.6f, 19f)
            lineTo(9.2f, 17.8f)
            lineTo(6.7f, 12.4f)
            lineTo(12f, 12f)
            close()
        }
        private val dentro = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = Color.WHITE }
        private val borda = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = Color.BLACK
            style = Paint.Style.STROKE
            strokeWidth = 1.6f
            strokeJoin = Paint.Join.ROUND
        }

        override fun onDraw(c: Canvas) {
            if (!visivel) return
            val d = resources.displayMetrics.density
            c.translate(x0, y0)
            c.scale(d, d)
            c.drawPath(seta, dentro)
            c.drawPath(seta, borda)
        }
    }

    private companion object {
        const val ESQUERDO = 0
        const val DIREITO = 1
        const val VELOCIDADE = 1.2f
        const val MAX_ZOOM = 6f

        /** Zoom mínimo da lupa do teclado. */
        private const val LUPA = 2f
        const val RODA_POR_PASSO = 40
    }
}
