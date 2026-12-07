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
import android.graphics.Path
import android.graphics.PixelFormat
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.drawable.Drawable
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.InsetDrawable
import android.os.Build
import android.util.TypedValue
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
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

    /** Fundo das teclas do painel de teclas (texto ameixa por cima: contraste de 12:1). */
    const val TECLA = 0xFFF2E4CC.toInt()
    const val TECLA_APERTADA = 0xFFE2CCA8.toInt()

    const val ALTURA = 48

    /** Tecla do painel: um pouco mais baixa que o botão, como no teclado do celular. */
    const val ALTURA_TECLA = 44

    /** Raio maior que qualquer botão: vira pílula (e círculo, se for quadrado). */
    const val PILULA = 999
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

    /**
     * Tipos de botão. Todos são pílulas (cantos inteiramente redondos) e têm 48 dp de altura,
     * menos a tecla, que tem 44 dp para caber mais linhas acima do teclado do celular.
     */
    enum class Tipo {
        /** Ameixa com relevo: a ação principal da tela. */
        PRINCIPAL,

        /** Creme com contorno: as demais ações. */
        SECUNDARIO,

        /** Tecla do painel de teclas e abas: fundo bege, sem contorno; marcada fica ameixa. */
        TECLA,
    }

    /** Botão: 48 dp de altura, 20 dp de lado; o principal tem mais 3 dp de relevo. */
    class Botao(ctx: Context, s: String, private val tipo: Tipo) : Button(ctx) {
        private val principal = tipo == Tipo.PRINCIPAL
        private val moldura = Moldura(ctx, PILULA, if (principal) RELEVO else 0)
        private val um = ctx.resources.displayMetrics.density
        private val lado = dp(ctx, if (tipo == Tipo.TECLA) 8 else 20)
        private val traco = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
            strokeWidth = 2 * um
            strokeCap = Paint.Cap.ROUND
            strokeJoin = Paint.Join.ROUND
        }
        private val caminho = Path()
        private var descida = 0f
        private var animacao: ValueAnimator? = null

        /** Liga/desliga (ex.: Ctrl preso, som ligado). */
        var marcado = false
            set(v) {
                field = v
                isSelected = v
                pinta()
            }

        /**
         * Liga/desliga com uma bolinha à esquerda: vazia = desligado, cheia com um visto = ligado.
         * Assim o estado não depende só da cor.
         */
        var interruptor = false
            set(v) {
                field = v
                acerta()
            }

        /** Abre um menu: desenha uma seta para baixo depois do texto. */
        var seta = false
            set(v) {
                field = v
                acerta()
            }

        init {
            text = s
            isAllCaps = false
            // O foco é só o anel da moldura, sem o escurecido do sistema.
            defaultFocusHighlightEnabled = false
            stateListAnimator = null
            elevation = 0f
            if (tipo == Tipo.TECLA) {
                letra(this, R.font.open_sans_bold, 14, 20)
            } else {
                letra(this, R.font.open_sans_bold, 16, 24)
            }
            gravity = Gravity.CENTER
            includeFontPadding = false
            maxLines = 1
            val altura = dp(ctx, if (tipo == Tipo.TECLA) ALTURA_TECLA else ALTURA)
            minWidth = altura
            minimumWidth = minWidth
            minHeight = altura + moldura.relevo
            minimumHeight = minHeight
            background = moldura
            acerta()
            pinta()
        }

        private fun acerta() {
            val esquerda = lado + if (interruptor) dp(context, 26) else 0
            val direita = lado + if (seta) dp(context, 18) else 0
            setPadding(esquerda, dp(context, 4), direita, dp(context, 4) + moldura.relevo)
            invalidate()
        }

        private fun pinta() {
            val marcadoTecla = tipo == Tipo.TECLA && marcado
            moldura.fundo = when {
                !isEnabled -> INDISPONIVEL
                principal -> AMEIXA
                marcadoTecla -> AMEIXA
                isPressed && tipo == Tipo.TECLA -> TECLA_APERTADA
                isPressed -> TECLA
                marcado -> MANTEIGA
                tipo == Tipo.TECLA -> TECLA
                else -> CREME
            }
            val contorno = isEnabled && tipo == Tipo.SECUNDARIO
            moldura.borda = if (contorno) AMEIXA else Color.TRANSPARENT
            moldura.comRelevo = isEnabled && principal
            val claro = isEnabled && (principal || marcadoTecla)
            setTextColor(if (claro) CREME else AMEIXA)
            moldura.invalidateSelf()
            invalidate()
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
            if (!principal) {
                pinta()
                return
            }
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
            val meio = (height - moldura.relevo) / 2f
            traco.color = currentTextColor
            if (interruptor) {
                // Bolinha de 18 dp: vazia (desligado) ou cheia com um visto (ligado).
                val r = 9 * um
                val x = lado + r
                if (marcado) {
                    traco.style = Paint.Style.FILL
                    c.drawCircle(x, meio, r, traco)
                    traco.style = Paint.Style.STROKE
                    traco.color = MANTEIGA
                    caminho.reset()
                    caminho.moveTo(x - 4 * um, meio)
                    caminho.lineTo(x - 1 * um, meio + 3 * um)
                    caminho.lineTo(x + 4.5f * um, meio - 3.5f * um)
                    c.drawPath(caminho, traco)
                } else {
                    c.drawCircle(x, meio, r - um, traco)
                }
            }
            if (seta) {
                val x = width - lado - 7 * um
                traco.color = currentTextColor
                caminho.reset()
                caminho.moveTo(x - 5 * um, meio - 2.5f * um)
                caminho.lineTo(x, meio + 2.5f * um)
                caminho.lineTo(x + 5 * um, meio - 2.5f * um)
                c.drawPath(caminho, traco)
            }
            c.restore()
        }
    }

    fun principal(ctx: Context, s: String, toque: (View) -> Unit) =
        Botao(ctx, s, Tipo.PRINCIPAL).apply { setOnClickListener(toque) }

    fun secundario(ctx: Context, s: String, toque: (View) -> Unit) =
        Botao(ctx, s, Tipo.SECUNDARIO).apply { setOnClickListener(toque) }

    /** Tecla do painel de teclas (ou aba dele). */
    fun tecla(ctx: Context, s: String, toque: (View) -> Unit) =
        Botao(ctx, s, Tipo.TECLA).apply {
            setOnClickListener(toque)
            // Setas e ⌫ vêm de outra fonte, bem menor: no mesmo tamanho a tecla parece vazia.
            if (s.length == 1 && !s[0].isLetterOrDigit()) {
                setTextSize(TypedValue.COMPLEX_UNIT_SP, 22f)
            }
        }

    /**
     * Grade de teclas do mesmo tamanho (44 dp de altura, larguras iguais), [colunas] por linha,
     * com 6 dp entre elas. Uma linha incompleta fica com o mesmo tamanho de tecla das outras.
     */
    fun grade(ctx: Context, teclas: List<View>, colunas: Int, alturaDp: Int = ALTURA_TECLA) =
        LinearLayout(ctx).apply {
        orientation = LinearLayout.VERTICAL
        val vao = dp(ctx, if (alturaDp == ALTURA_TECLA) 6 else 8)
        val altura = dp(ctx, alturaDp)
        teclas.chunked(colunas).forEachIndexed { i, pedaco ->
            val linha = LinearLayout(ctx)
            pedaco.forEachIndexed { j, t ->
                linha.addView(
                    t,
                    LinearLayout.LayoutParams(0, altura, 1f).apply {
                        if (j > 0) leftMargin = vao
                    },
                )
            }
            repeat(colunas - pedaco.size) {
                linha.addView(
                    View(ctx),
                    LinearLayout.LayoutParams(0, 0, 1f).apply { leftMargin = vao },
                )
            }
            addView(
                linha,
                LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply {
                    if (i > 0) topMargin = vao
                },
            )
        }
    }

    /** Campo com rótulo sempre visível e, se houver erro, como corrigir logo abaixo. */
    @SuppressLint("ViewConstructor")
    class Campo(ctx: Context, nome: String, dica: String) : LinearLayout(ctx) {
        private val moldura = Moldura(ctx, PILULA, 0)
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
                setPadding(dp(ctx, 20), dp(ctx, 8), dp(ctx, 20), dp(ctx, 8))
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

    /** Véu sobre a imagem atrás da gaveta: ameixa a 32%, como atrás do diálogo. */
    const val VEU = 0x52380F32

    /**
     * Gaveta que sai da borda direita: creme, cantos de 16 dp do lado de dentro e borda ameixa
     * de 2 dp só no lado de dentro (as outras ficam fora da tela).
     */
    fun gaveta(ctx: Context): Drawable {
        val r = dp(ctx, RAIO_CARTAO).toFloat()
        val b = dp(ctx, 2)
        val forma = GradientDrawable().apply {
            cornerRadii = floatArrayOf(r, r, 0f, 0f, 0f, 0f, r, r)
            setColor(CREME)
            setStroke(b, AMEIXA)
        }
        return InsetDrawable(forma, 0, -b, -b, -b)
    }

    /**
     * Lingueta presa na borda direita da imagem: tocar ou puxar para a esquerda abre o menu da
     * sessão; arrastar para cima ou para baixo muda o lugar dela (guardado em [lugar], 0 a 1).
     * A área de toque (40 × 88 dp) é maior que o desenho (24 × 64 dp).
     */
    @SuppressLint("ViewConstructor")
    class Lingueta(
        ctx: Context,
        var lugar: Float,
        private val abre: () -> Unit,
        private val mudou: (Float) -> Unit,
    ) : View(ctx) {
        private val um = ctx.resources.displayMetrics.density
        private val folga = ViewConfiguration.get(ctx).scaledTouchSlop
        private val pincel = Paint(Paint.ANTI_ALIAS_FLAG)
        private val seta = Path()
        private val caixa = RectF()
        private var x0 = 0f
        private var y0 = 0f
        private var base = 0f

        /** 0 = ainda não sabe, 1 = mudando de lugar, 2 = puxou (já abriu). */
        private var gesto = 0

        init {
            contentDescription = "Abrir o menu da sessão"
            isClickable = true
            isFocusable = false
            setOnClickListener { abre() }
        }

        private fun alcance() = ((parent as? View)?.height ?: 0) - height

        private fun poe() {
            translationY = (lugar * alcance()).coerceAtLeast(0f)
        }

        override fun onLayout(mudou: Boolean, l: Int, t: Int, r: Int, b: Int) {
            super.onLayout(mudou, l, t, r, b)
            poe()
            // O gesto de voltar do Android não rouba o toque da lingueta.
            if (Build.VERSION.SDK_INT >= 29) systemGestureExclusionRects = listOf(Rect(0, 0, width, height))
        }

        override fun onDraw(c: Canvas) {
            val w = width.toFloat()
            val h = height.toFloat()
            val r = 12 * um
            caixa.set(w - 24 * um, (h - 64 * um) / 2, w + r, (h + 64 * um) / 2)
            pincel.style = Paint.Style.FILL
            pincel.color = if (isPressed) AMEIXA else 0xE6380F32.toInt()
            c.drawRoundRect(caixa, r, r, pincel)
            pincel.style = Paint.Style.STROKE
            pincel.strokeWidth = 1.5f * um
            pincel.color = 0x99FFF9E8.toInt()
            c.drawRoundRect(caixa, r, r, pincel)
            // Seta para a esquerda: "puxe para cá".
            val cx = caixa.left + 12 * um
            val cy = h / 2
            pincel.strokeWidth = 2.5f * um
            pincel.strokeCap = Paint.Cap.ROUND
            pincel.strokeJoin = Paint.Join.ROUND
            pincel.color = CREME
            seta.reset()
            seta.moveTo(cx + 3 * um, cy - 7 * um)
            seta.lineTo(cx - 3 * um, cy)
            seta.lineTo(cx + 3 * um, cy + 7 * um)
            c.drawPath(seta, pincel)
        }

        @SuppressLint("ClickableViewAccessibility")
        override fun onTouchEvent(e: MotionEvent): Boolean {
            when (e.actionMasked) {
                MotionEvent.ACTION_DOWN -> {
                    x0 = e.rawX
                    y0 = e.rawY
                    base = translationY
                    gesto = 0
                }
                MotionEvent.ACTION_MOVE -> {
                    val dx = e.rawX - x0
                    val dy = e.rawY - y0
                    if (gesto == 0) {
                        if (-dx > folga * 2 && -dx > kotlin.math.abs(dy)) {
                            gesto = 2
                            isPressed = false
                            abre()
                        } else if (kotlin.math.abs(dy) > folga) {
                            gesto = 1
                            isPressed = true
                        }
                    }
                    if (gesto == 1) {
                        val a = alcance()
                        translationY = (base + dy).coerceIn(0f, a.toFloat().coerceAtLeast(0f))
                        if (a > 0) lugar = translationY / a
                        invalidate()
                    }
                    if (gesto != 0) return true
                }
                MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> if (gesto != 0) {
                    isPressed = false
                    if (gesto == 1) mudou(lugar)
                    invalidate()
                    return true
                }
            }
            return super.onTouchEvent(e)
        }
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

        /** Raio de verdade: nunca mais que meia altura (a pílula não deforma). */
        private fun raioReal(): Float =
            minOf(raio, (bounds.height() - relevo) / 2f, bounds.width() / 2f)

        private fun caixa(c: Canvas, cor: Int, topo: Float, folga: Float, menos: Float) {
            pincel.color = cor
            val b = bounds
            val r = (raioReal() - menos).coerceAtLeast(0f)
            c.drawRoundRect(
                b.left + folga,
                b.top + topo + folga,
                b.right - folga,
                b.bottom - relevo + topo - folga,
                r,
                r,
                pincel,
            )
        }

        override fun draw(c: Canvas) {
            pincel.style = Paint.Style.FILL
            if (comRelevo) caixa(c, AMEIXA, relevo.toFloat(), 0f, 0f)
            val topo = descida * relevo
            caixa(c, fundo, topo, 0f, 0f)
            pincel.style = Paint.Style.STROKE
            if (borda != Color.TRANSPARENT) {
                pincel.strokeWidth = 2 * um
                caixa(c, borda, topo, um, um)
            }
            if (focado) {
                // O meio do traço fica a 4,5 dp, em volta do botão inteiro (com o relevo).
                pincel.strokeWidth = 3 * um
                pincel.color = AMEIXA
                val f = 4.5f * um
                val b = bounds
                val r = raioReal() + f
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
