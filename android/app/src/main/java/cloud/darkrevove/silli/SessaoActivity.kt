package cloud.darkrevove.silli

import android.app.Activity
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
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
import android.view.SurfaceHolder
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.WindowManager
import android.view.inputmethod.InputMethodManager
import android.widget.FrameLayout
import android.widget.HorizontalScrollView
import android.widget.LinearLayout
import android.widget.PopupMenu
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
    private lateinit var barra: View
    private lateinit var teclas: View
    private lateinit var espera: TextView
    private lateinit var medidas: TextView
    private lateinit var conectadoA: TextView
    private lateinit var rodape: LinearLayout
    private lateinit var fixa: LinearLayout
    private lateinit var acoes: View
    private lateinit var botaoMonitor: Visual.Botao
    private lateinit var botaoModo: Visual.Botao
    private lateinit var botaoQualidade: Visual.Botao
    private lateinit var botaoSom: Visual.Botao
    private lateinit var botaoTexto: Visual.Botao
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
        botaoSom.text = if (somLigado()) "Som: ligado" else "Som: desligado"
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
        botaoTexto.text = if (textoLigado()) "Texto copiado: ligado" else "Texto copiado: desligado"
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
        if (foco) mandaCopia()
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
        espera = Visual.texto(this, "Esperando a imagem do PC…", Visual.CREME).apply {
            gravity = Gravity.CENTER
        }
        medidas = Visual.rotulo(this, "").apply {
            setBackgroundColor(Visual.CREME)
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
            val mostrar = botao("☰") {
                barra.visibility = if (barra.visibility == View.GONE) View.VISIBLE else View.GONE
            }
            mostrar.contentDescription = "Mostrar ou esconder a barra"
            val m = Visual.dp(context, 8)
            addView(
                mostrar,
                FrameLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT, Gravity.TOP or Gravity.END)
                    .apply { setMargins(m, m, m, m) },
            )
        }

        botaoMonitor = botao("Monitor 1") { escolheMonitor(it) }
        botaoMonitor.visibility = View.GONE
        botaoModo = botao("") {
            tela.touchpad = !tela.touchpad
            prefs.edit().putBoolean("touchpad", tela.touchpad).apply()
            mostraModo()
        }
        mostraModo()
        qualidade = prefs.getInt(chaveQualidade(), 0).coerceIn(Nativo.QUALIDADES.indices)
        botaoQualidade = botao("") { escolheQualidade(it) }
        mostraQualidade()
        botaoSom = botao("") { alternaSom() }
        mostraSom()
        botaoTexto = botao("") { alternaTexto() }
        mostraTexto()
        acoes = linha(
            botao("Teclado") { alternaTeclado() },
            botaoModo,
            botao("Botão direito") { tela.cliqueDireito() },
            botaoMonitor,
            botaoQualidade,
            botaoSom,
            botaoTexto,
            botao("Ctrl+Alt+Del") { evento(Nativo.CTRL_ALT_DEL, 0, 0) },
            botao("Medidas") {
                medidas.visibility =
                    if (medidas.visibility == View.GONE) View.VISIBLE else View.GONE
            },
            botao("Ajuda") { ajuda() },
        )
        conectadoA = Visual.texto(this, "").apply {
            maxLines = 2
            ellipsize = TextUtils.TruncateAt.END
        }
        val encerrar = Visual.principal(this, "Encerrar sessão") { sai() }
        encerrar.isFocusable = false
        fixa = LinearLayout(this).apply {
            gravity = Gravity.CENTER_VERTICAL
            val p = Visual.dp(context, 8)
            setPadding(p, p, p, 0)
            addView(conectadoA, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f))
            addView(
                encerrar,
                LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { leftMargin = p },
            )
        }
        rodape = LinearLayout(this)

        fun tecla(nome: String, scan: Int, vararg mods: Int) =
            botao(nome) { teclado.tecla(scan, *mods) }

        fun mod(nome: String, scan: Int) =
            botao(nome) { teclado.alterna(scan) }.also { botoesMod[scan] = it }

        teclas = linha(
            tecla("Esc", Scan.ESC),
            tecla("Tab", Scan.TAB),
            mod("Ctrl", Scan.CTRL),
            mod("Alt", Scan.ALT),
            mod("Shift", Scan.SHIFT),
            mod("Win", Scan.WIN),
            tecla("Menu Iniciar", Scan.WIN),
            tecla("←", Scan.ESQUERDA),
            tecla("↑", Scan.CIMA),
            tecla("↓", Scan.BAIXO),
            tecla("→", Scan.DIREITA),
            tecla("Enter", Scan.ENTER),
            tecla("Del", Scan.DELETE),
            tecla("Copiar", 0x2E, Scan.CTRL),
            tecla("Colar", 0x2F, Scan.CTRL),
            tecla("Alt+Tab", Scan.TAB, Scan.ALT),
            tecla("Home", Scan.HOME),
            tecla("End", Scan.END),
            tecla("PgUp", Scan.PG_UP),
            tecla("PgDn", Scan.PG_DOWN),
            *Array(12) { tecla("F${it + 1}", Scan.f(it + 1)) },
        )
        teclas.visibility = View.GONE

        barra = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            addView(teclas, MATCH_PARENT, WRAP_CONTENT)
            addView(rodape, MATCH_PARENT, WRAP_CONTENT)
        }
        arrumaRodape(resources.configuration)
        val raiz = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(Visual.CREME)
            addView(area, LinearLayout.LayoutParams(MATCH_PARENT, 0, 1f))
            addView(barra, MATCH_PARENT, WRAP_CONTENT)
        }
        Visual.respeitaBarras(raiz)
        setContentView(raiz)
        tela.requestFocus()
    }

    /** Sem foco: o teclado físico continua indo para o PC. */
    private fun botao(nome: String, toque: (View) -> Unit) =
        Visual.secundario(this, nome, toque).apply { isFocusable = false }

    /** Em pé, duas linhas; deitado, uma só, para sobrar altura para a imagem. */
    private fun arrumaRodape(c: Configuration) {
        val deitado = c.orientation == Configuration.ORIENTATION_LANDSCAPE
        rodape.removeAllViews()
        rodape.orientation = if (deitado) LinearLayout.HORIZONTAL else LinearLayout.VERTICAL
        rodape.gravity = Gravity.CENTER_VERTICAL
        fixa.setPadding(fixa.paddingLeft, fixa.paddingLeft, fixa.paddingRight, 0)
        if (deitado) {
            fixa.setPadding(fixa.paddingLeft, 0, fixa.paddingRight, 0)
            val largura = Visual.dp(this, 330)
            rodape.addView(acoes, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f))
            rodape.addView(fixa, LinearLayout.LayoutParams(largura, WRAP_CONTENT))
        } else {
            rodape.addView(fixa, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT))
            rodape.addView(acoes, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT))
        }
    }

    override fun onConfigurationChanged(nova: Configuration) {
        super.onConfigurationChanged(nova)
        arrumaRodape(nova)
    }

    private fun linha(vararg botoes: View) = HorizontalScrollView(this).apply {
        isHorizontalScrollBarEnabled = false
        val m = Visual.dp(context, 4)
        val dentro = LinearLayout(context)
        dentro.setPadding(m, m, m, m)
        botoes.forEach { b ->
            dentro.addView(
                b,
                LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply {
                    setMargins(m, m, m, m)
                },
            )
        }
        addView(dentro)
    }

    private fun mostraModo() {
        botaoModo.text = if (tela.touchpad) "Modo: touchpad" else "Modo: toque direto"
    }

    private fun alternaTeclado() {
        val imm = getSystemService(InputMethodManager::class.java)
        if (teclas.visibility == View.GONE) {
            teclas.visibility = View.VISIBLE
            tela.requestFocus()
            imm.showSoftInput(tela, 0)
        } else {
            teclas.visibility = View.GONE
            imm.hideSoftInputFromWindow(tela.windowToken, 0)
        }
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
            "Touchpad: o dedo empurra o cursor.\n" +
            "Toque direto: o clique vai onde você tocar.\n\n" +
            "Ctrl, Alt, Shift e Win valem para a próxima tecla ou clique.",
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
    override fun onBackPressed() = sai()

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
    }
}
