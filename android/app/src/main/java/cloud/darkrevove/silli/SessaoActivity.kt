package cloud.darkrevove.silli

import android.annotation.SuppressLint
import android.app.Activity
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.pm.ActivityInfo
import android.content.res.Configuration
import android.graphics.Color
import android.net.ConnectivityManager
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.text.TextUtils
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.SurfaceHolder
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.WindowInsets
import android.view.WindowManager
import android.view.inputmethod.InputMethodManager
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.PopupMenu
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast

/** Tela do PC. A conexão já vem pronta da MainActivity (só o número dela passa pelo Intent). */
class SessaoActivity : Activity(), SurfaceHolder.Callback {
    private val relogio = Handler(Looper.getMainLooper())
    private var sessao = 0L
    private var recadoVisto = "0"
    private var monitor = 0
    private var monitores = 1
    private var qualidade = 0
    private var confirmada = -1
    private var pediuQualidade = 0L
    private var decodificador: Decodificador? = null
    private var wifi: WifiManager.WifiLock? = null

    private val teclado = Teclado(::evento)
    private lateinit var tela: TelaRemota
    private lateinit var painel: LinearLayout
    private lateinit var paginaTeclas: FrameLayout
    private lateinit var topoTeclas: LinearLayout
    private lateinit var modsTeclas: LinearLayout
    private lateinit var fecharTeclas: Visual.Botao
    private lateinit var abc: Visual.Botao
    private val abas = ArrayList<Visual.Botao>()
    private var pagina = 0

    /** Teclado do celular aberto (só vale antes do Android 11, que não diz se ele está à vista). */
    private var tecladoSistema = false
    private lateinit var espera: TextView
    private lateinit var medidas: TextView
    private lateinit var conectadoA: TextView
    private lateinit var resumo: TextView
    private lateinit var botaoMonitor: Visual.Botao
    private lateinit var botaoTouchpad: Visual.Botao
    private lateinit var botaoDireto: Visual.Botao
    private lateinit var botaoDeitada: Visual.Botao
    private lateinit var botaoGira: Visual.Botao
    private lateinit var botaoQualidade: Visual.Botao
    private lateinit var botaoSom: Visual.Botao
    private lateinit var botaoTexto: Visual.Botao

    /** Menu da sessão: lingueta na borda direita e a gaveta que ela abre (véu + painel). */
    private lateinit var lingueta: Visual.Lingueta
    private lateinit var gaveta: FrameLayout
    private lateinit var lateral: ScrollView

    /** Modo gamer: o controle na tela (null = desligado), a camada dele e o aviso do PC. */
    private var manete: Manete? = null
    private lateinit var camadaGamer: FrameLayout
    private lateinit var avisoGamer: TextView
    private var gamerDesde = 0L
    private var controleVisto = -1
    private var avisoAte = 0L
    private var toca: TocaSom? = null
    private var somVisto = ""
    private var textoVisto = ""

    /** Hora (do Android) do último texto copiado que já foi tratado: o que veio antes fica aqui. */
    private var copiaVista = 0L

    /**
     * Marca o que está copiado agora como "já visto", sem mandar. O Android só deixa ler a área de
     * transferência com o app em foco, então a marca é feita no próximo foco (início da sessão ou
     * ao ligar a opção): o que foi copiado ANTES (uma senha, por exemplo) não vai para o PC.
     */
    private var marcarBase = true
    private val area by lazy { getSystemService(ClipboardManager::class.java) }
    private val mudouCopia = ClipboardManager.OnPrimaryClipChangedListener { mandaCopia() }
    private val botoesMod = HashMap<Int, Visual.Botao>()

    private val prefs by lazy { getSharedPreferences("opcoes", Context.MODE_PRIVATE) }

    private val confere = object : Runnable {
        override fun run() {
            val e = Nativo.le(sessao)
            if (e == null || e.fase == Nativo.FIM) {
                finish() // a tela inicial mostra o motivo
                return
            }
            if (e.recadoN != recadoVisto) {
                recadoVisto = e.recadoN
                Toast.makeText(this@SessaoActivity, e.recado, Toast.LENGTH_LONG).show()
            }
            medidas.text = "${e.nomePc} · ${e.medidas}"
            if (menuAberto()) resumo.text = e.medidas
            val nome = "Conectado a ${e.nomePc}"
            if (!conectadoA.text.endsWith(nome)) Visual.estado(conectadoA, Visual.CONECTADO, nome)
            if (e.fase == Nativo.CONECTADO && pediuQualidade == 0L) pedeQualidade()
            if (e.qualidade != confirmada) {
                confirmada = e.qualidade
                mostraQualidade()
            }
            if (e.som.isNotBlank() && e.som != somVisto) {
                somVisto = e.som
                Toast.makeText(this@SessaoActivity, e.som, Toast.LENGTH_SHORT).show()
            }
            if (e.texto != textoVisto) {
                textoVisto = e.texto
                if (e.texto.isNotBlank()) {
                    Toast.makeText(this@SessaoActivity, e.texto, Toast.LENGTH_LONG).show()
                }
            }
            Nativo.textoRecebido(sessao)?.let { recebeCopia(it) }
            // O teclado do celular pode ter sido fechado pelo próprio Android (ex.: Voltar).
            if (painel.visibility == View.VISIBLE) abc.marcado = tecladoAberto()
            manete?.let { acompanhaGamer(e, it) }
            relogio.postDelayed(this, 250)
        }
    }

    /** Uma escolha para redes com limite de dados (4G/5G) e outra para as demais (Wi-Fi). */
    private fun chaveQualidade(): String {
        val rede = getSystemService(ConnectivityManager::class.java)
        return Nativo.chaveQualidade(rede.isActiveNetworkMetered)
    }

    /** Pede sempre, até a padrão: a confirmação mostra se o PC sabe trocar. */
    private fun pedeQualidade() {
        pediuQualidade = SystemClock.elapsedRealtime()
        evento(Nativo.QUALIDADE, qualidade, 0)
    }

    private fun mostraQualidade() {
        val nome = Nativo.QUALIDADES[qualidade]
        botaoQualidade.text = if (confirmada == qualidade) "Qualidade: $nome" else "Qualidade"
    }

    private fun escolheQualidade(ancora: View) {
        val esperou = SystemClock.elapsedRealtime() - pediuQualidade > 4000
        if (confirmada < 0) {
            val aviso = if (pediuQualidade > 0 && esperou) {
                "Para trocar a qualidade, atualize o PC para o Build 19 ou mais novo."
            } else {
                "Esperando a resposta do PC…"
            }
            Toast.makeText(this, aviso, Toast.LENGTH_LONG).show()
            return
        }
        PopupMenu(this, ancora).apply {
            Nativo.QUALIDADES.forEachIndexed { i, nome ->
                menu.add(0, i, i, "$nome · até uns ${Nativo.MB_POR_MINUTO[i]} MB/min")
                    .isChecked = i == qualidade
            }
            menu.setGroupCheckable(0, true, true)
            setOnMenuItemClickListener {
                qualidade = it.itemId
                prefs.edit().putInt(chaveQualidade(), qualidade).apply()
                pedeQualidade()
                mostraQualidade()
                true
            }
            show()
        }
    }

    /** Fora da tela o PC continuaria mandando vídeo e gastando internet. */
    private val abandona = Runnable {
        Nativo.encerra(sessao)
        finish()
    }

    private fun evento(tipo: Int, a: Int, b: Int) = Nativo.evento(sessao, tipo, a, b)

    // ------------------------------------------------------------------ som do PC

    private fun somLigado() = prefs.getBoolean("som", false)

    private fun mostraSom() {
        botaoSom.marcado = somLigado()
    }

    private fun alternaSom() {
        val sim = !somLigado()
        prefs.edit().putBoolean("som", sim).apply()
        Nativo.ouvir(sessao, sim)
        somVisto = ""
        if (sim) tocaSom() else paraSom()
        mostraSom()
        val aviso = if (sim) "O som vem para o celular e o PC fica mudo." else "Som do PC desligado."
        Toast.makeText(this, aviso, Toast.LENGTH_SHORT).show()
    }

    private fun tocaSom() {
        if (toca == null) toca = TocaSom(sessao).also { it.liga() }
    }

    private fun paraSom() {
        toca?.desliga()
        toca = null
    }

    // ------------------------------------------------------------------ texto copiado

    private fun textoLigado() = prefs.getBoolean("texto", false)

    private fun mostraTexto() {
        botaoTexto.marcado = textoLigado()
    }

    private fun alternaTexto() {
        val sim = !textoLigado()
        prefs.edit().putBoolean("texto", sim).apply()
        Nativo.texto(sessao, sim)
        if (sim) {
            // O que já estava copiado antes de ligar não vai para o PC sem você copiar de novo.
            marcarBase = true
            if (hasWindowFocus()) mandaCopia()
            area.addPrimaryClipChangedListener(mudouCopia)
        } else {
            area.removePrimaryClipChangedListener(mudouCopia)
        }
        mostraTexto()
    }

    private fun horaDaCopia(): Long =
        runCatching { area.primaryClipDescription?.timestamp ?: 0L }.getOrDefault(0L)

    /** Algo novo foi copiado no celular: manda para o PC (o núcleo ignora o que veio de lá). */
    private fun mandaCopia() {
        if (!textoLigado()) return
        if (marcarBase && !hasWindowFocus()) return // sem foco o Android esconde: tenta no próximo
        val hora = horaDaCopia()
        if (marcarBase) {
            marcarBase = false
            copiaVista = hora
            return
        }
        if (hora != 0L && hora <= copiaVista) return
        val texto = runCatching {
            area.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(this)?.toString()
        }.getOrNull() ?: return
        copiaVista = hora
        Nativo.copiou(sessao, texto)
    }

    private fun recebeCopia(texto: String) {
        runCatching { area.setPrimaryClip(ClipData.newPlainText("silli", texto)) }
        copiaVista = horaDaCopia()
        if (Build.VERSION.SDK_INT < 33) {
            // A partir do Android 13 o próprio sistema mostra o que foi copiado.
            Toast.makeText(this, "Texto copiado do PC", Toast.LENGTH_SHORT).show()
        }
    }

    /** Voltou de outro app: se copiou algo lá, manda agora (o aviso do Android só vale com o app na frente). */
    override fun onWindowFocusChanged(foco: Boolean) {
        super.onWindowFocusChanged(foco)
        if (foco) {
            mandaCopia()
            // Diálogo, menu ou outro app podem ter trazido as barras do Android de volta.
            telaCheia(!tecladoNoAndroidAntigo())
        }
    }

    /** Teclado do celular abrindo ou fechando (inclusive pelo voltar): liga e desliga a lupa. */
    private fun acompanhaTeclado() {
        window.decorView.setOnApplyWindowInsetsListener { v, ins ->
            val aberto = if (Build.VERSION.SDK_INT >= 30) {
                ins.isVisible(WindowInsets.Type.ime())
            } else {
                @Suppress("DEPRECATION")
                ins.systemWindowInsetBottom > v.height / 5
            }
            tela.lupa(aberto)
            if (!aberto && tecladoSistema) {
                tecladoSistema = false
                abc.marcado = false
                if (painel.visibility != View.VISIBLE && !menuAberto()) telaCheia(true)
            }
            v.onApplyWindowInsets(ins)
        }
    }

    override fun onCreate(salvo: Bundle?) {
        super.onCreate(salvo)
        sessao = intent.getLongExtra(SESSAO, 0)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        if (Build.VERSION.SDK_INT >= 28) {
            window.attributes = window.attributes.apply {
                layoutInDisplayCutoutMode =
                    WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES
            }
        }
        monta()
        window.decorView.setBackgroundColor(Color.BLACK)
        telaCheia(true)
        aplicaGiro()
        Nativo.ouvir(sessao, somLigado())
        Nativo.texto(sessao, textoLigado())
        teclado.aoMudar = {
            botoesMod.forEach { (mod, b) -> b.marcado = mod in teclado.presos }
        }
        tela.video.holder.addCallback(this)
    }

    private fun monta() {
        tela = TelaRemota(this, teclado, ::evento)
        tela.touchpad = prefs.getBoolean("touchpad", true)
        espera = Visual.texto(this, "Esperando a imagem do PC…", Visual.TEXTO).apply {
            gravity = Gravity.CENTER
        }
        medidas = Visual.rotulo(this, "").apply {
            setBackgroundColor(Visual.SUPERFICIE)
            val p = Visual.dp(context, 8)
            setPadding(p, p, p, p)
            visibility = View.GONE
        }
        val area = FrameLayout(this).apply {
            setBackgroundColor(Color.BLACK)
            addView(tela, MATCH_PARENT, MATCH_PARENT)
            addView(espera, MATCH_PARENT, MATCH_PARENT)
            addView(
                medidas,
                FrameLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT, Gravity.TOP or Gravity.START),
            )
            val m = Visual.dp(context, 8)
            avisoGamer = Visual.rotulo(context, "").apply {
                background = Visual.faixa(context)
                gravity = Gravity.CENTER
                val p = Visual.dp(context, 12)
                setPadding(2 * p, p, 2 * p, p)
                accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
                visibility = View.GONE
            }
            camadaGamer = FrameLayout(context).apply {
                visibility = View.GONE
                addView(
                    avisoGamer,
                    FrameLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT, Gravity.TOP or Gravity.CENTER_HORIZONTAL)
                        .apply { setMargins(4 * m, 10 * m, 4 * m, 0) },
                )
            }
            addView(camadaGamer, MATCH_PARENT, MATCH_PARENT)
            lingueta = Visual.Lingueta(
                context,
                prefs.getFloat("lingueta", 0.3f),
                ::abreMenu,
            ) { prefs.edit().putFloat("lingueta", it).apply() }
            addView(
                lingueta,
                FrameLayout.LayoutParams(Visual.dp(context, 40), Visual.dp(context, 88), Gravity.TOP or Gravity.END),
            )
            gaveta = FrameLayout(context).apply {
                setBackgroundColor(Visual.VEU)
                visibility = View.GONE
                setOnClickListener { fechaMenu() }
            }
            addView(gaveta, MATCH_PARENT, MATCH_PARENT)
        }

        montaMenu()
        montaPainel()
        acompanhaTeclado()
        painel.setBackgroundColor(Visual.SUPERFICIE)
        val raiz = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(Color.BLACK)
            addView(area, LinearLayout.LayoutParams(MATCH_PARENT, 0, 1f))
            addView(painel, MATCH_PARENT, WRAP_CONTENT)
        }
        Visual.respeitaBarras(raiz)
        setContentView(raiz)
        tela.requestFocus()
        val vezes = prefs.getInt("dica_lingueta", 0)
        if (vezes < 3) {
            prefs.edit().putInt("dica_lingueta", vezes + 1).apply()
            Toast.makeText(this, "Menu da sessão: toque ou puxe a lingueta na borda direita.", Toast.LENGTH_LONG)
                .show()
        }
    }

    // ------------------------------------------------------------------ menu da sessão

    /**
     * Gaveta da direita, de cima para baixo: PC conectado e medidas; mouse (touchpad ou toque
     * direto); ações; monitor e qualidade; tela (deitada ou girando); som, texto e medidas;
     * ajuda e encerrar.
     */
    private fun montaMenu() {
        val ctx = this
        val vao = Visual.dp(ctx, 8)
        conectadoA = Visual.subtitulo(ctx, "").apply {
            maxLines = 2
            ellipsize = TextUtils.TruncateAt.END
        }
        resumo = Visual.rotulo(ctx, "")
        val fechar = Visual.tecla(ctx, "") { fechaMenu() }.icone(Visual.Icone.FECHAR).apply {
            isFocusable = false
            contentDescription = "Fechar o menu"
        }
        val topo = LinearLayout(ctx).apply {
            gravity = Gravity.CENTER_VERTICAL
            addView(conectadoA, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f))
            addView(fechar, LinearLayout.LayoutParams(Visual.dp(ctx, Visual.ALTURA), Visual.dp(ctx, Visual.ALTURA)))
        }

        botaoTouchpad = opcao("Touchpad") { mudaModo(true) }.icone(Visual.Icone.TOUCHPAD)
        botaoDireto = opcao("Toque direto") { mudaModo(false) }.icone(Visual.Icone.MAO)
        mostraModo()
        botaoDeitada = opcao("Deitada") { mudaGiro(false) }
        botaoGira = opcao("Gira com o celular") { mudaGiro(true) }
        mostraGiro()

        botaoMonitor = botao("Monitor 1") { escolheMonitor(it) }.apply { seta = true }
        botaoMonitor.visibility = View.GONE
        qualidade = prefs.getInt(chaveQualidade(), 0).coerceIn(Nativo.QUALIDADES.indices)
        botaoQualidade = botao("") { escolheQualidade(it) }.apply { seta = true }
        mostraQualidade()
        botaoSom = botao("Som do PC") { alternaSom() }.apply { interruptor = true }
        mostraSom()
        botaoTexto = botao("Texto copiado") { alternaTexto() }.apply { interruptor = true }
        mostraTexto()
        val botaoMedidas = botao("Medidas na tela") {}
        botaoMedidas.interruptor = true
        botaoMedidas.setOnClickListener {
            medidas.visibility = if (medidas.visibility == View.GONE) View.VISIBLE else View.GONE
            botaoMedidas.marcado = medidas.visibility == View.VISIBLE
        }
        val acoes = Visual.grade(
            ctx,
            listOf(
                botao("Teclado") { fechaMenu(); abreTexto() }.icone(Visual.Icone.TECLADO),
                botao("Teclas do PC") { fechaMenu(); abreTeclas() }.icone(Visual.Icone.COMANDO),
                botao("Botão direito") { fechaMenu(); tela.cliqueDireito() }.icone(Visual.Icone.CLIQUE),
                botao("Modo gamer") { fechaMenu(); entraGamer() }.icone(Visual.Icone.GAMER),
            ),
            2,
            Visual.ALTURA,
        )
        val ctrlAltDel = botao("Ctrl+Alt+Del") { fechaMenu(); evento(Nativo.CTRL_ALT_DEL, 0, 0) }
        val encerrar = Visual.perigo(ctx, "Encerrar sessão") { sai() }
            .icone(Visual.Icone.SAIR)
            .apply { isFocusable = false }

        val coluna = LinearLayout(ctx).apply {
            orientation = LinearLayout.VERTICAL
            val p = Visual.dp(ctx, 16)
            setPadding(p, p, p, p)
            Visual.solta(this)
        }
        fun poe(v: View, antes: Int = vao) = coluna.addView(
            v,
            LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply {
                if (coluna.childCount > 0) topMargin = antes
            },
        )
        fun secao(nome: String) = poe(Visual.rotuloForte(ctx, nome, Visual.SUAVE).apply {
            if (Build.VERSION.SDK_INT >= 28) isAccessibilityHeading = true
        }, 3 * vao)
        poe(topo)
        poe(resumo, 0)
        secao("Mouse")
        poe(Visual.grade(ctx, listOf(botaoTouchpad, botaoDireto), 2))
        secao("Ações")
        poe(acoes)
        poe(ctrlAltDel)
        secao("Imagem")
        poe(botaoMonitor)
        poe(botaoQualidade)
        poe(Visual.grade(ctx, listOf(botaoDeitada, botaoGira), 2))
        secao("Opções")
        poe(botaoSom)
        poe(botaoTexto)
        poe(botaoMedidas)
        poe(botao("Ajuda") { ajuda() }.icone(Visual.Icone.AJUDA), 3 * vao)
        poe(encerrar)

        lateral = ScrollView(ctx).apply {
            background = Visual.gaveta(ctx)
            isClickable = true // tocar no painel não fecha a gaveta
            isVerticalScrollBarEnabled = false
            addView(coluna)
        }
        gaveta.addView(lateral, FrameLayout.LayoutParams(larguraMenu(), MATCH_PARENT, Gravity.END))
    }

    /** Escolha de um par (ex.: Touchpad / Toque direto): marcada = ameixa. */
    private fun opcao(nome: String, toque: () -> Unit) = Visual.tecla(this, nome) { toque() }.apply {
        isFocusable = false
        ellipsize = TextUtils.TruncateAt.END
    }

    private fun larguraMenu(): Int {
        val tela = resources.displayMetrics.widthPixels
        return minOf(Visual.dp(this, 360), tela - Visual.dp(this, 48))
    }

    private fun menuAberto() = gaveta.visibility == View.VISIBLE

    private fun abreMenu() {
        if (menuAberto() || manete != null) return
        if (painel.visibility == View.VISIBLE) fechaTeclas()
        tela.soltaTudo()
        resumo.text = Nativo.le(sessao)?.medidas ?: ""
        lateral.layoutParams = (lateral.layoutParams as FrameLayout.LayoutParams).apply { width = larguraMenu() }
        gaveta.visibility = View.VISIBLE
        lingueta.visibility = View.INVISIBLE
        if (!Visual.movimentoReduzido()) {
            gaveta.alpha = 0f
            gaveta.animate().alpha(1f).setDuration(160).start()
            lateral.translationX = larguraMenu().toFloat()
            lateral.animate().translationX(0f).setDuration(200).start()
        }
    }

    private fun fechaMenu() {
        if (!menuAberto()) return
        gaveta.animate().cancel()
        lateral.animate().cancel()
        gaveta.alpha = 1f
        lateral.translationX = 0f
        gaveta.visibility = View.GONE
        if (manete == null) lingueta.visibility = View.VISIBLE
        tela.requestFocus()
    }

    private fun mudaModo(touchpad: Boolean) {
        tela.touchpad = touchpad
        prefs.edit().putBoolean("touchpad", touchpad).apply()
        mostraModo()
    }

    private fun mostraModo() {
        botaoTouchpad.marcado = tela.touchpad
        botaoDireto.marcado = !tela.touchpad
    }

    /** Deitada (padrão: a tela do PC é larga) ou girando com o celular. */
    private fun giraSozinha() = prefs.getBoolean("gira", false)

    private fun mudaGiro(gira: Boolean) {
        prefs.edit().putBoolean("gira", gira).apply()
        mostraGiro()
        aplicaGiro()
    }

    private fun mostraGiro() {
        botaoDeitada.marcado = !giraSozinha()
        botaoGira.marcado = giraSozinha()
    }

    private fun aplicaGiro() {
        requestedOrientation = if (giraSozinha()) {
            ActivityInfo.SCREEN_ORIENTATION_FULL_USER
        } else {
            ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
        }
    }

    /**
     * Antes do Android 11, o teclado do celular não empurra a tela quando as barras estão
     * escondidas: com o painel de teclas aberto, elas voltam.
     */
    private fun tecladoNoAndroidAntigo() = Build.VERSION.SDK_INT < 30 && tecladoSistema

    // ------------------------------------------------------------------ modo gamer

    /** O celular vira um controle de Xbox: deitado, tela cheia, controle por cima da imagem. */
    private fun entraGamer() {
        if (manete != null) return
        fechaMenu()
        if (painel.visibility == View.VISIBLE) fechaTeclas()
        tela.soltaTudo()
        val m = Manete(
            this,
            { b, g, e -> Nativo.manete(sessao, b, g, e[0], e[1], e[2], e[3]) },
            ::saiGamer,
        )
        manete = m
        camadaGamer.addView(m, 0, FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT))
        camadaGamer.visibility = View.VISIBLE
        lingueta.visibility = View.GONE
        requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
        gamerDesde = SystemClock.elapsedRealtime()
        controleVisto = -1
        Nativo.controle(sessao, true)
        avisaGamer("Ligando o controle no PC…", 0)
    }

    private fun saiGamer() {
        val m = manete ?: return
        m.soltaTudo() // o PC recebe o controle solto antes de tirá-lo
        Nativo.controle(sessao, false)
        camadaGamer.removeView(m)
        manete = null
        camadaGamer.visibility = View.GONE
        avisoGamer.visibility = View.GONE
        lingueta.visibility = View.VISIBLE
        aplicaGiro()
    }

    private fun avisaGamer(texto: String, ms: Long) {
        avisoGamer.text = texto
        avisoGamer.visibility = View.VISIBLE
        avisoAte = if (ms > 0) SystemClock.elapsedRealtime() + ms else 0L
    }

    /** A cada 250 ms: resposta do PC e o estado repetido (parado, o PC solta tudo em 1 s). */
    private fun acompanhaGamer(e: Nativo.Estado, m: Manete) {
        val agora = SystemClock.elapsedRealtime()
        if (e.controle != controleVisto) {
            controleVisto = e.controle
            when (e.controle) {
                Nativo.CONTROLE_PRONTO -> avisaGamer("Controle de Xbox ligado no PC", 2500)
                Nativo.CONTROLE_SEM_DRIVER -> avisaGamer(
                    "Falta o driver do controle no PC. Instale o silli de novo nele " +
                        "(Build 25 ou mais novo): o instalador põe o driver.",
                    0,
                )
                Nativo.CONTROLE_ERRO ->
                    avisaGamer("O PC não conseguiu ligar o controle (${e.controleErro}).", 0)
            }
        }
        if (e.controle == Nativo.CONTROLE_ESPERANDO && agora - gamerDesde > 4000) {
            avisaGamer("Para o modo gamer, atualize o PC para o Build 25 ou mais novo.", 0)
        }
        if (e.controle == Nativo.CONTROLE_PRONTO) {
            val u = m.ultimo()
            Nativo.manete(sessao, u[0], u[1], u[2], u[3], u[4], u[5])
        }
        if (avisoAte in 1..agora) {
            avisoAte = 0L
            avisoGamer.visibility = View.GONE
        }
    }

    @Suppress("DEPRECATION")
    private fun telaCheia(sim: Boolean) {
        if (Build.VERSION.SDK_INT >= 30) {
            val c = window.insetsController ?: return
            if (sim) {
                c.systemBarsBehavior =
                    android.view.WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
                c.hide(WindowInsets.Type.systemBars())
            } else {
                c.show(WindowInsets.Type.systemBars())
            }
        } else {
            window.decorView.systemUiVisibility = if (sim) {
                View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY or View.SYSTEM_UI_FLAG_FULLSCREEN or
                    View.SYSTEM_UI_FLAG_HIDE_NAVIGATION or View.SYSTEM_UI_FLAG_LAYOUT_STABLE
            } else {
                0
            }
        }
    }

    // ------------------------------------------------------------------ painel de teclas

    /**
     * Painel acima do teclado do celular: abas (Setas, F1–F12, Atalhos), "abc" (teclado do
     * celular) e "Fechar"; embaixo, Ctrl/Alt/Shift/Win/Esc/Tab sempre à vista e as teclas da aba.
     */
    private fun montaPainel() {
        abas.clear()
        NOMES_ABAS.forEachIndexed { i, nome ->
            abas += Visual.tecla(this, nome) { mostraPagina(i) }.apply {
                isFocusable = false
                contentDescription = "Teclas: $nome"
            }
        }
        abc = Visual.tecla(this, "abc") { abreTexto() }.apply {
            isFocusable = false
            contentDescription = "Trocar para o teclado do celular"
        }
        fecharTeclas = Visual.tecla(this, "Fechar") { fechaTeclas() }.apply {
            isFocusable = false
            contentDescription = "Fechar as teclas"
        }
        topoTeclas = LinearLayout(this).apply { gravity = Gravity.CENTER_VERTICAL }
        modsTeclas = Visual.grade(
            this,
            listOf(
                mod("Ctrl", Scan.CTRL),
                mod("Alt", Scan.ALT),
                mod("Shift", Scan.SHIFT),
                mod("Win", Scan.WIN),
                tecla("Esc", Scan.ESC),
                tecla("Tab", Scan.TAB),
            ),
            6,
        )
        paginaTeclas = FrameLayout(this)
        painel = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            val p = Visual.dp(context, 8)
            setPadding(p, p, p, p)
            visibility = View.GONE
        }
        arrumaPainel()
        mostraPagina(prefs.getInt("aba_teclas", 0).coerceIn(NOMES_ABAS.indices))
    }

    /**
     * Em pé: abas; Ctrl/Alt/Shift/Win/Esc/Tab; teclas da aba. Deitado, o teclado do celular
     * ocupa quase tudo: abas e Ctrl… dividem a primeira linha e o painel fica com duas.
     */
    private fun arrumaPainel() {
        val largo = largo()
        val vao = Visual.dp(this, 6)
        topoTeclas.removeAllViews()
        painel.removeAllViews()
        abas.forEachIndexed { i, a ->
            topoTeclas.addView(
                a,
                LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply {
                    if (i > 0) leftMargin = vao
                },
            )
        }
        if (largo) {
            topoTeclas.addView(
                modsTeclas,
                LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f).apply {
                    leftMargin = 3 * vao
                    rightMargin = 3 * vao
                },
            )
        } else {
            topoTeclas.addView(View(this), LinearLayout.LayoutParams(0, 0, 1f))
        }
        topoTeclas.addView(abc, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT))
        topoTeclas.addView(
            fecharTeclas,
            LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { leftMargin = vao },
        )
        painel.addView(topoTeclas, MATCH_PARENT, WRAP_CONTENT)
        if (!largo) {
            painel.addView(
                modsTeclas,
                LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = 2 * vao },
            )
        }
        painel.addView(
            paginaTeclas,
            LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = vao },
        )
    }

    /** Em pé, 6 teclas por linha (duas linhas); deitado ou em tablet, uma linha só. */
    private fun largo() = resources.configuration.screenWidthDp >= 600

    private fun mostraPagina(i: Int) {
        pagina = i
        prefs.edit().putInt("aba_teclas", i).apply()
        abas.forEachIndexed { j, a -> a.marcado = j == i }
        val largo = largo()
        val (teclas, colunas) = when (i) {
            0 -> if (largo) {
                listOf(
                    repete("←", Scan.ESQUERDA, "Seta para a esquerda"),
                    repete("↑", Scan.CIMA, "Seta para cima"),
                    repete("↓", Scan.BAIXO, "Seta para baixo"),
                    repete("→", Scan.DIREITA, "Seta para a direita"),
                    tecla("Home", Scan.HOME),
                    tecla("End", Scan.END),
                    repete("PgUp", Scan.PG_UP, "Page Up"),
                    repete("PgDn", Scan.PG_DOWN, "Page Down"),
                    tecla("Ins", Scan.INSERT, descricao = "Insert"),
                    repete("Del", Scan.DELETE, "Delete"),
                    repete("⌫", Scan.BACKSPACE, "Apagar"),
                    tecla("Enter", Scan.ENTER),
                ) to 12
            } else {
                // Duas linhas com as setas em "T" invertido, como no teclado do PC.
                listOf(
                    tecla("Home", Scan.HOME),
                    repete("↑", Scan.CIMA, "Seta para cima"),
                    tecla("End", Scan.END),
                    repete("PgUp", Scan.PG_UP, "Page Up"),
                    tecla("Ins", Scan.INSERT, descricao = "Insert"),
                    repete("⌫", Scan.BACKSPACE, "Apagar"),
                    repete("←", Scan.ESQUERDA, "Seta para a esquerda"),
                    repete("↓", Scan.BAIXO, "Seta para baixo"),
                    repete("→", Scan.DIREITA, "Seta para a direita"),
                    repete("PgDn", Scan.PG_DOWN, "Page Down"),
                    repete("Del", Scan.DELETE, "Delete"),
                    tecla("Enter", Scan.ENTER),
                ) to 6
            }
            1 -> List(12) { tecla("F${it + 1}", Scan.f(it + 1)) } to (if (largo) 12 else 6)
            else -> listOf(
                tecla("Copiar", Scan.de('c')!!, Scan.CTRL, descricao = "Copiar (Ctrl+C)"),
                tecla("Colar", Scan.de('v')!!, Scan.CTRL, descricao = "Colar (Ctrl+V)"),
                tecla("Recortar", Scan.de('x')!!, Scan.CTRL, descricao = "Recortar (Ctrl+X)"),
                tecla("Desfazer", Scan.de('z')!!, Scan.CTRL, descricao = "Desfazer (Ctrl+Z)"),
                tecla("Alt+Tab", Scan.TAB, Scan.ALT, descricao = "Trocar de janela (Alt+Tab)"),
                tecla("Alt+F4", Scan.f(4), Scan.ALT, descricao = "Fechar a janela (Alt+F4)"),
                tecla("Win+D", Scan.de('d')!!, Scan.WIN, descricao = "Área de trabalho (Win+D)"),
                tecla("Iniciar", Scan.WIN, descricao = "Menu Iniciar"),
            ) to (if (largo) 8 else 4)
        }
        paginaTeclas.removeAllViews()
        paginaTeclas.addView(Visual.grade(this, teclas, colunas), MATCH_PARENT, WRAP_CONTENT)
    }

    private fun toque(v: View) = v.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)

    private fun tecla(nome: String, scan: Int, vararg mods: Int, descricao: String? = null) =
        Visual.tecla(this, nome) {
            toque(it)
            teclado.tecla(scan, *mods)
        }.apply {
            isFocusable = false
            if (descricao != null) contentDescription = descricao
        }

    /** Segurar repete (setas, apagar…), com os modificadores que estavam marcados no começo. */
    @SuppressLint("ClickableViewAccessibility")
    private fun repete(nome: String, scan: Int, descricao: String): View {
        var pelotoque = false
        var mods = IntArray(0)
        val deNovo = object : Runnable {
            override fun run() {
                teclado.tecla(scan, *mods)
                relogio.postDelayed(this, 60)
            }
        }
        // O clique só manda quando não veio do dedo (ex.: leitor de tela): o dedo já mandou ao descer.
        val b = Visual.tecla(this, nome) {
            if (pelotoque) pelotoque = false else teclado.tecla(scan)
        }
        b.isFocusable = false
        b.contentDescription = descricao
        b.setOnTouchListener { v, e ->
            when (e.actionMasked) {
                MotionEvent.ACTION_DOWN -> {
                    pelotoque = true
                    mods = teclado.presos.toIntArray()
                    toque(v)
                    teclado.tecla(scan)
                    relogio.postDelayed(deNovo, 400)
                }
                MotionEvent.ACTION_UP -> relogio.removeCallbacks(deNovo)
                MotionEvent.ACTION_CANCEL -> {
                    relogio.removeCallbacks(deNovo)
                    pelotoque = false
                }
            }
            false
        }
        return b
    }

    private fun mod(nome: String, scan: Int) = Visual.tecla(this, nome) {
        toque(it)
        teclado.alterna(scan)
    }.also {
        it.isFocusable = false
        it.marcado = scan in teclado.presos
        botoesMod[scan] = it
    }

    private fun tecladoAberto(): Boolean {
        if (Build.VERSION.SDK_INT >= 30) {
            val i = window.decorView.rootWindowInsets
            if (i != null) return i.isVisible(WindowInsets.Type.ime())
        }
        return tecladoSistema
    }

    private fun mostraTecladoSistema(sim: Boolean) {
        val imm = getSystemService(InputMethodManager::class.java)
        tecladoSistema = sim
        if (sim) {
            tela.requestFocus()
            imm.showSoftInput(tela, 0)
        } else {
            imm.hideSoftInputFromWindow(tela.windowToken, 0)
        }
        abc.marcado = sim
    }

    /** Teclas do PC (Ctrl, F1–F12, setas, atalhos), sem o teclado do celular. */
    private fun abreTeclas() {
        if (tecladoSistema || tecladoAberto()) mostraTecladoSistema(false)
        painel.visibility = View.VISIBLE
        telaCheia(true)
    }

    /**
     * Teclado do celular para digitar, sem o painel de teclas: os dois juntos deixavam a imagem
     * minúscula. Ctrl/Alt/Shift presos no painel continuam valendo aqui.
     */
    private fun abreTexto() {
        painel.visibility = View.GONE
        tecladoSistema = true
        if (tecladoNoAndroidAntigo()) telaCheia(false)
        mostraTecladoSistema(true)
    }

    private fun fechaTeclas() {
        mostraTecladoSistema(false)
        painel.visibility = View.GONE
        telaCheia(true)
    }

    /** Sem foco: o teclado físico continua indo para o PC. */
    private fun botao(nome: String, toque: (View) -> Unit) =
        Visual.secundario(this, nome, toque).apply { isFocusable = false }

    override fun onConfigurationChanged(nova: Configuration) {
        super.onConfigurationChanged(nova)
        if (menuAberto()) {
            lateral.layoutParams = (lateral.layoutParams as FrameLayout.LayoutParams).apply { width = larguraMenu() }
        }
        arrumaPainel()
        mostraPagina(pagina)
    }

    private fun escolheMonitor(ancora: View) {
        PopupMenu(this, ancora).apply {
            repeat(monitores) { menu.add(0, it, it, "Monitor ${it + 1}") }
            setOnMenuItemClickListener {
                tela.soltaTudo()
                evento(Nativo.MONITOR, it.itemId, 0)
                true
            }
            show()
        }
    }

    private fun ajuda() = Visual.dialogo(
        this,
        "Gestos",
        "• Toque: clique\n" +
            "• Segurar ou tocar com 2 dedos: botão direito\n" +
            "• Tocar, tocar de novo e arrastar: arrastar ou selecionar\n" +
            "• 2 dedos arrastando: rolar a página\n" +
            "• Pinça: zoom\n\n" +
            "Menu: toque na lingueta da borda direita ou puxe-a para a esquerda. " +
            "Arraste a lingueta para cima ou para baixo para mudá-la de lugar.\n\n" +
            "Touchpad: o dedo empurra o cursor.\n" +
            "Toque direto: o clique vai onde você tocar.\n\n" +
            "Teclado: abre o teclado do celular para digitar; a imagem aproxima onde o " +
            "cursor está. Teclas do PC: setas, F1 a F12 e atalhos (\"abc\" troca para o " +
            "teclado do celular).\n" +
            "Segurar uma seta ou ⌫ repete.\n" +
            "Ctrl, Alt, Shift e Win valem para a próxima tecla ou clique.\n\n" +
            "Modo gamer: o celular vira um controle de Xbox no PC (o PC precisa do " +
            "Build 25 ou mais novo). Sair ou Voltar desliga.",
        "Entendi",
        null,
    ) {}

    private fun sai() = Visual.dialogo(
        this,
        "Encerrar sessão",
        "Desconectar deste PC?",
        "Encerrar sessão",
        "Continuar",
    ) { abandona.run() }

    @Deprecated("O gesto novo de voltar está desligado no manifesto")
    override fun onBackPressed() {
        when {
            manete != null -> saiGamer()
            menuAberto() -> fechaMenu()
            painel.visibility == View.VISIBLE -> fechaTeclas()
            else -> sai()
        }
    }

    override fun surfaceCreated(h: SurfaceHolder) {
        decodificador?.para()
        decodificador = Decodificador(
            sessao,
            h.surface,
            { w, a, m, n -> runOnUiThread { mudouVideo(w, a, m, n) } },
            { runOnUiThread { falhouVideo() } },
        ).also { it.start() }
    }

    override fun surfaceChanged(h: SurfaceHolder, formato: Int, w: Int, a: Int) {}

    override fun surfaceDestroyed(h: SurfaceHolder) {
        decodificador?.para()
        decodificador = null
    }

    private fun mudouVideo(w: Int, h: Int, m: Int, n: Int) {
        espera.visibility = View.GONE
        if (m != monitor) tela.soltaTudo()
        monitor = m
        monitores = n
        tela.tamanho(w, h)
        botaoMonitor.text = "Monitor ${m + 1}"
        botaoMonitor.visibility = if (n > 1) View.VISIBLE else View.GONE
    }

    private fun falhouVideo() {
        espera.text = "Este celular não conseguiu mostrar o vídeo do PC."
        espera.visibility = View.VISIBLE
    }

    override fun onStart() {
        super.onStart()
        relogio.removeCallbacks(abandona)
        relogio.post(confere)
        if (somLigado()) tocaSom()
        if (textoLigado()) area.addPrimaryClipChangedListener(mudouCopia)
        @Suppress("DEPRECATION")
        val modo = if (Build.VERSION.SDK_INT >= 29) {
            WifiManager.WIFI_MODE_FULL_LOW_LATENCY
        } else {
            WifiManager.WIFI_MODE_FULL_HIGH_PERF
        }
        wifi = runCatching {
            applicationContext.getSystemService(WifiManager::class.java)
                .createWifiLock(modo, "silli:sessao")
                .apply { acquire() }
        }.getOrNull()
    }

    override fun onPause() {
        super.onPause()
        tela.soltaTudo()
        manete?.soltaTudo()
    }

    override fun onStop() {
        super.onStop()
        relogio.removeCallbacks(confere)
        paraSom()
        area.removePrimaryClipChangedListener(mudouCopia)
        wifi?.let { if (it.isHeld) it.release() }
        wifi = null
        if (!isFinishing) relogio.postDelayed(abandona, 10_000)
    }

    override fun onDestroy() {
        relogio.removeCallbacksAndMessages(null)
        // O Android pode recriar a tela (ex.: mudou o tema do sistema): a sessão continua.
        if (!isChangingConfigurations) Nativo.encerra(sessao)
        super.onDestroy()
    }

    companion object {
        const val SESSAO = "sessao"
        private val NOMES_ABAS = listOf("Setas", "F1–F12", "Atalhos")
    }
}
