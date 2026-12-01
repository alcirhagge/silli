package cloud.darkrevove.silli

import android.animation.ValueAnimator
import android.annotation.SuppressLint
import android.app.Activity
import android.app.Dialog
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.ColorFilter
import android.graphics.Paint
import android.graphics.PixelFormat
import android.graphics.drawable.Drawable
import android.os.Build
import android.util.TypedValue
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.WindowInsets
import android.view.WindowManager
import android.widget.Button
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView

/**
 * Identidade visual do silli no Android: cores, letras, medidas e componentes num lugar só.
 * A referência é o manual silli-manual-claude-code.pdf, na raiz do projeto.
 */
object Visual {
    const val AMEIXA = 0xFF380F32.toInt()
    const val CREME = 0xFFFFF9E8.toInt()
    const val MANTEIGA = 0xFFFFF195.toInt()
    const val CONECTADO = 0xFF216048.toInt()
    const val ERRO = 0xFF982B38.toInt()
    const val INDISPONIVEL = 0xFFE8DDD8.toInt()

    /** Dica dentro do campo: mais clara que o texto digitado, ainda legível. */
    private const val DICA = 0xFF745569.toInt()

    const val ALTURA = 48
    const val RAIO = 12
    const val RAIO_CARTAO = 16
    const val RELEVO = 3

    /** Largura máxima de um formulário. */
    const val FORMULARIO = 480

    fun dp(ctx: Context, v: Int): Int = (v * ctx.resources.displayMetrics.density + 0.5f).toInt()

    /** Com as animações do sistema desligadas, o botão não se move. */
    fun movimentoReduzido() = !ValueAnimator.areAnimatorsEnabled()

    private fun letra(v: TextView, fonte: Int, tamanho: Int, linha: Int) {
        v.typeface = v.resources.getFont(fonte)
        v.setTextSize(TypedValue.COMPLEX_UNIT_SP, tamanho.toFloat())
        if (Build.VERSION.SDK_INT >= 28) {
            val m = v.resources.displayMetrics
            val altura = TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_SP, linha.toFloat(), m)
            v.lineHeight = altura.toInt()
        }
    }

    private fun novo(ctx: Context, s: String, cor: Int) = TextView(ctx).apply {
        text = s
        setTextColor(cor)
    }

    /** Título de tela: 28/34, peso 800. */
    fun titulo(ctx: Context, s: String) = novo(ctx, s, AMEIXA).apply {
        letra(this, R.font.open_sans_extrabold, 28, 34)
        if (Build.VERSION.SDK_INT >= 28) isAccessibilityHeading = true
    }

    fun subtitulo(ctx: Context, s: String) =
        novo(ctx, s, AMEIXA).apply { letra(this, R.font.open_sans_bold, 16, 24) }

    /** Corpo: 16/24. */
    fun texto(ctx: Context, s: String, cor: Int = AMEIXA) =
        novo(ctx, s, cor).apply { letra(this, R.font.open_sans_regular, 16, 24) }

    /** Rótulos e detalhes: 14/20. */
    fun rotulo(ctx: Context, s: String, cor: Int = AMEIXA) =
        novo(ctx, s, cor).apply { letra(this, R.font.open_sans_regular, 14, 20) }

    /** Ponto colorido + texto: a cor nunca informa sozinha. */
    fun estado(v: TextView, cor: Int, s: String) {
        v.setTextColor(cor)
        v.text = if (s.isEmpty()) "" else "● $s"
    }

    /** Botão: 48 dp de altura, 20 dp de lado; o principal tem mais 3 dp de relevo. */
    class Botao(ctx: Context, s: String, private val principal: Boolean) : Button(ctx) {
        private val moldura = Moldura(ctx, RAIO, if (principal) RELEVO else 0)
        private var descida = 0f
        private var animacao: ValueAnimator? = null

        /** Liga/desliga (ex.: Ctrl preso). */
        var marcado = false
            set(v) {
                field = v
                isSelected = v
                pinta()
            }

        init {
            text = s
            isAllCaps = false
            // O foco é só o anel da moldura, sem o escurecido do sistema.
            defaultFocusHighlightEnabled = false
            stateListAnimator = null
            elevation = 0f
            letra(this, R.font.open_sans_bold, 16, 24)
            gravity = Gravity.CENTER
            includeFontPadding = false
            minWidth = dp(ctx, ALTURA)
            minimumWidth = minWidth
            minHeight = dp(ctx, ALTURA) + moldura.relevo
            minimumHeight = minHeight
            background = moldura
            val lado = dp(ctx, 20)
            setPadding(lado, dp(ctx, 8), lado, dp(ctx, 8) + moldura.relevo)
            pinta()
        }

        private fun pinta() {
            moldura.fundo = when {
                !isEnabled -> INDISPONIVEL
                principal -> AMEIXA
                marcado -> MANTEIGA
                else -> CREME
            }
            moldura.borda = if (isEnabled && !principal) AMEIXA else Color.TRANSPARENT
            moldura.comRelevo = isEnabled && principal
            setTextColor(if (isEnabled && principal) CREME else AMEIXA)
            moldura.invalidateSelf()
        }

        override fun setEnabled(v: Boolean) {
            super.setEnabled(v)
            @Suppress("UNNECESSARY_SAFE_CALL", "SENSELESS_COMPARISON")
            if (moldura != null) pinta()
        }

        override fun drawableStateChanged() {
            super.drawableStateChanged()
            @Suppress("SENSELESS_COMPARISON")
            if (moldura == null) return // chamado pelo construtor da classe de cima
            val alvo = if (isPressed && isEnabled && principal) 1f else 0f
            if (movimentoReduzido()) {
                // O botão fica imóvel; só a sombra some.
                moldura.comRelevo = isEnabled && principal && !isPressed
                moldura.invalidateSelf()
                return
            }
            if (animacao?.animatedValue == alvo || (animacao == null && alvo == descida)) return
            animacao?.cancel()
            animacao = ValueAnimator.ofFloat(descida, alvo).apply {
                duration = 120
                addUpdateListener {
                    descida = it.animatedValue as Float
                    moldura.descida = descida
                    invalidate()
                }
                start()
            }
        }

        override fun onHoverEvent(e: MotionEvent): Boolean {
            if (e.action == MotionEvent.ACTION_HOVER_ENTER && isEnabled) {
                paintFlags = paintFlags or Paint.UNDERLINE_TEXT_FLAG
            } else if (e.action == MotionEvent.ACTION_HOVER_EXIT) {
                paintFlags = paintFlags and Paint.UNDERLINE_TEXT_FLAG.inv()
            }
            return super.onHoverEvent(e)
        }

        override fun onDraw(c: Canvas) {
            c.save()
            c.translate(0f, descida * moldura.relevo)
            super.onDraw(c)
            c.restore()
        }
    }

    fun principal(ctx: Context, s: String, toque: (View) -> Unit) =
        Botao(ctx, s, true).apply { setOnClickListener(toque) }

    fun secundario(ctx: Context, s: String, toque: (View) -> Unit) =
        Botao(ctx, s, false).apply { setOnClickListener(toque) }

    /** Campo com rótulo sempre visível e, se houver erro, como corrigir logo abaixo. */
    @SuppressLint("ViewConstructor")
    class Campo(ctx: Context, nome: String, dica: String) : LinearLayout(ctx) {
        private val moldura = Moldura(ctx, RAIO, 0)
        private val erro = rotulo(ctx, "", ERRO)
        val editor = EditText(ctx)

        init {
            orientation = VERTICAL
            solta(this)
            editor.apply {
                id = View.generateViewId()
                hint = dica
                setTextColor(AMEIXA)
                setHintTextColor(DICA)
                letra(this, R.font.open_sans_regular, 16, 24)
                defaultFocusHighlightEnabled = false
                background = moldura
                minHeight = dp(ctx, ALTURA)
                setPadding(dp(ctx, 16), dp(ctx, 8), dp(ctx, 16), dp(ctx, 8))
                importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO
                setSingleLine()
            }
            addView(rotulo(ctx, nome).apply { labelFor = editor.id })
            addView(
                editor,
                LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(ctx, 8) },
            )
            erro.accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
            addView(erro, LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(ctx, 8) })
            mostraErro("")
        }

        fun mostraErro(s: String) {
            erro.text = s
            erro.visibility = if (s.isEmpty()) View.GONE else View.VISIBLE
            moldura.fundo = if (isEnabled) CREME else INDISPONIVEL
            moldura.borda = if (s.isEmpty()) AMEIXA else ERRO
            moldura.invalidateSelf()
        }

        override fun setEnabled(v: Boolean) {
            super.setEnabled(v)
            editor.isEnabled = v
            mostraErro(erro.text.toString())
        }
    }

    /** Cartão comum: plano, borda de 2 dp, raio de 16 dp e 24 dp de respiro. */
    fun cartao(ctx: Context) = LinearLayout(ctx).apply {
        orientation = LinearLayout.VERTICAL
        background = Moldura(ctx, RAIO_CARTAO, 0)
        val p = dp(ctx, 24)
        setPadding(p, p, p, p)
        solta(this)
    }

    /** Faixa de abertura da marca: manteiga, sem contorno. */
    fun faixa(ctx: Context): Drawable = Moldura(ctx, RAIO_CARTAO, 0).apply {
        fundo = MANTEIGA
        borda = Color.TRANSPARENT
    }

    /** O anel de foco passa um pouco da borda de quem o desenha. */
    fun solta(v: ViewGroup) {
        v.clipChildren = false
        v.clipToPadding = false
    }

    /** Diálogo com sombra de painel sobre um fundo ameixa a 32%. Ao fechar, o foco volta sozinho. */
    fun dialogo(
        tela: Activity,
        nome: String,
        mensagem: String,
        acao: String,
        cancelar: String?,
        confirma: () -> Unit,
    ) {
        val d = Dialog(tela, R.style.Dialogo)
        val m = dp(tela, 16)
        val painel = LinearLayout(tela).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundResource(R.drawable.painel)
            val p = dp(tela, 24)
            // A sombra ocupa 4 dp à direita e 6 dp embaixo.
            setPadding(p, p, p + dp(tela, 4), p + dp(tela, 6))
            isClickable = true
            solta(this)
        }
        fun poe(v: View) = painel.addView(
            v,
            LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply {
                if (painel.childCount > 0) topMargin = m
            },
        )
        poe(titulo(tela, nome))
        poe(texto(tela, mensagem))
        poe(
            principal(tela, acao) {
                d.dismiss()
                confirma()
            },
        )
        if (cancelar != null) poe(secundario(tela, cancelar) { d.dismiss() })

        val cabe = tela.resources.displayMetrics.widthPixels - 2 * m
        val largura = minOf(cabe, dp(tela, FORMULARIO))
        // Fora da área do painel, tocar fecha; em tela baixa, o conteúdo rola.
        val fundo = FrameLayout(tela).apply {
            setPadding(m, m, m, m)
            solta(this)
            setOnClickListener { d.dismiss() }
            addView(painel, FrameLayout.LayoutParams(largura, WRAP_CONTENT, Gravity.CENTER))
        }
        val rolagem = ScrollView(tela).apply {
            isFillViewport = true
            addView(fundo)
        }
        respeitaBarras(rolagem)
        d.setContentView(rolagem)
        d.window?.apply {
            setLayout(MATCH_PARENT, MATCH_PARENT)
            clearFlags(WindowManager.LayoutParams.FLAG_DIM_BEHIND)
            if (Build.VERSION.SDK_INT >= 30) setDecorFitsSystemWindows(false)
        }
        d.show()
    }

    /** Afasta o conteúdo das barras do sistema, do recorte da câmera e do teclado. */
    fun respeitaBarras(raiz: View) {
        raiz.setOnApplyWindowInsetsListener { v, i ->
            if (Build.VERSION.SDK_INT >= 30) {
                val tipos = WindowInsets.Type.systemBars() or
                    WindowInsets.Type.displayCutout() or
                    WindowInsets.Type.ime()
                val b = i.getInsets(tipos)
                v.setPadding(b.left, b.top, b.right, b.bottom)
                WindowInsets.CONSUMED
            } else {
                @Suppress("DEPRECATION")
                v.setPadding(
                    i.systemWindowInsetLeft,
                    i.systemWindowInsetTop,
                    i.systemWindowInsetRight,
                    i.systemWindowInsetBottom,
                )
                @Suppress("DEPRECATION")
                i.consumeSystemWindowInsets()
            }
        }
    }

    /** Fundo, borda, relevo e anel de foco (3 dp de afastamento e 3 dp de traço). */
    private class Moldura(ctx: Context, raio: Int, relevo: Int) : Drawable() {
        private val um = ctx.resources.displayMetrics.density
        private val raio = raio * um
        private val pincel = Paint(Paint.ANTI_ALIAS_FLAG)
        private var focado = false
        val relevo = dp(ctx, relevo)
        var fundo = CREME
        var borda = AMEIXA
        var comRelevo = false
        var descida = 0f

        private fun caixa(c: Canvas, cor: Int, topo: Float, folga: Float, raio: Float) {
            pincel.color = cor
            val b = bounds
            c.drawRoundRect(
                b.left + folga,
                b.top + topo + folga,
                b.right - folga,
                b.bottom - relevo + topo - folga,
                raio,
                raio,
                pincel,
            )
        }

        override fun draw(c: Canvas) {
            pincel.style = Paint.Style.FILL
            if (comRelevo) caixa(c, AMEIXA, relevo.toFloat(), 0f, raio)
            val topo = descida * relevo
            caixa(c, fundo, topo, 0f, raio)
            pincel.style = Paint.Style.STROKE
            if (borda != Color.TRANSPARENT) {
                pincel.strokeWidth = 2 * um
                caixa(c, borda, topo, um, raio - um)
            }
            if (focado) {
                // O meio do traço fica a 4,5 dp, em volta do botão inteiro (com o relevo).
                pincel.strokeWidth = 3 * um
                pincel.color = AMEIXA
                val f = 4.5f * um
                val b = bounds
                val r = raio + f
                c.drawRoundRect(b.left - f, b.top - f, b.right + f, b.bottom + f, r, r, pincel)
            }
        }

        override fun isStateful() = true

        override fun onStateChange(estados: IntArray): Boolean {
            val agora = android.R.attr.state_focused in estados &&
                android.R.attr.state_window_focused in estados
            return (agora != focado).also { focado = agora }
        }

        override fun setAlpha(a: Int) {}

        override fun setColorFilter(f: ColorFilter?) {}

        @Deprecated("Exigido pela classe Drawable")
        override fun getOpacity() = PixelFormat.TRANSLUCENT
    }
}
