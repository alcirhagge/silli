package cloud.darkrevove.silli

import android.app.Activity
import android.app.AlertDialog
import android.content.Context
import android.net.ConnectivityManager
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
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
    private lateinit var botaoMonitor: TextView
    private lateinit var botaoModo: TextView
    private lateinit var botaoQualidade: TextView
    private val botoesMod = HashMap<Int, TextView>()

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
            if (e.fase == Nativo.CONECTADO && pediuQualidade == 0L) pedeQualidade()
            if (e.qualidade != confirmada) {
                confirmada = e.qualidade
                mostraQualidade()
            }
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
                "Para trocar a qualidade, atualize o PC para o Build 19."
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
        teclado.aoMudar = {
            botoesMod.forEach { (mod, b) ->
                Visual.pinta(b, if (mod in teclado.presos) Visual.DESTAQUE else Visual.BOTAO)
            }
        }
        tela.video.holder.addCallback(this)
    }

    private fun monta() {
        tela = TelaRemota(this, teclado, ::evento)
        tela.touchpad = prefs.getBoolean("touchpad", true)
        espera = Visual.texto(this, "Esperando a imagem do PC…", 16f, Visual.FRACO).apply {
            gravity = Gravity.CENTER
        }
        medidas = Visual.texto(this, "", 12f, Visual.TEXTO).apply {
            background = Visual.caixa(context, 0xB0000000.toInt(), 8)
            val p = Visual.dp(context, 6)
            setPadding(p, p / 2, p, p / 2)
            visibility = View.GONE
        }
        val area = FrameLayout(this).apply {
            addView(tela, MATCH_PARENT, MATCH_PARENT)
            addView(espera, MATCH_PARENT, MATCH_PARENT)
            addView(
                medidas,
                FrameLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT, Gravity.TOP or Gravity.START),
            )
            val mostrar = Visual.botao(context, "☰", 0x992A303D.toInt()) {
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

        botaoMonitor = Visual.botao(this, "Monitor 1") { escolheMonitor(it) }
        botaoMonitor.visibility = View.GONE
        botaoModo = Visual.botao(this, "") {
            tela.touchpad = !tela.touchpad
            prefs.edit().putBoolean("touchpad", tela.touchpad).apply()
            mostraModo()
        }
        mostraModo()
        qualidade = prefs.getInt(chaveQualidade(), 0).coerceIn(Nativo.QUALIDADES.indices)
        botaoQualidade = Visual.botao(this, "") { escolheQualidade(it) }
        mostraQualidade()
        val acoes = linha(
            Visual.botao(this, "Teclado") { alternaTeclado() },
            botaoModo,
            Visual.botao(this, "Botão direito") { tela.cliqueDireito() },
            botaoMonitor,
            botaoQualidade,
            Visual.botao(this, "Ctrl+Alt+Del") { evento(Nativo.CTRL_ALT_DEL, 0, 0) },
            Visual.botao(this, "Medidas") {
                medidas.visibility =
                    if (medidas.visibility == View.GONE) View.VISIBLE else View.GONE
            },
            Visual.botao(this, "Ajuda") { ajuda() },
            Visual.botao(this, "Sair", 0xFF8E2F3A.toInt()) { sai() },
        )

        fun tecla(nome: String, scan: Int, vararg mods: Int) =
            Visual.botao(this, nome) { teclado.tecla(scan, *mods) }

        fun mod(nome: String, scan: Int) =
            Visual.botao(this, nome) { teclado.alterna(scan) }.also { botoesMod[scan] = it }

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
            setBackgroundColor(Visual.FUNDO)
            addView(teclas, MATCH_PARENT, WRAP_CONTENT)
            addView(acoes, MATCH_PARENT, WRAP_CONTENT)
        }
        val raiz = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setBackgroundColor(Visual.FUNDO)
            addView(area, LinearLayout.LayoutParams(MATCH_PARENT, 0, 1f))
            addView(barra, MATCH_PARENT, WRAP_CONTENT)
        }
        Visual.respeitaBarras(raiz)
        setContentView(raiz)
        tela.requestFocus()
    }

    private fun linha(vararg botoes: View) = HorizontalScrollView(this).apply {
        isHorizontalScrollBarEnabled = false
        val m = Visual.dp(context, 3)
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

    private fun ajuda() {
        AlertDialog.Builder(this)
            .setTitle("Gestos")
            .setMessage(
                "• Toque: clique\n" +
                    "• Segurar ou tocar com 2 dedos: botão direito\n" +
                    "• Tocar, tocar de novo e arrastar: arrastar ou selecionar\n" +
                    "• 2 dedos arrastando: rolar a página\n" +
                    "• Pinça: zoom\n\n" +
                    "Touchpad: o dedo empurra o cursor.\n" +
                    "Toque direto: o clique vai onde você tocar.\n\n" +
                    "Ctrl, Alt, Shift e Win valem para a próxima tecla ou clique.",
            )
            .setPositiveButton("Entendi", null)
            .show()
    }

    private fun sai() {
        AlertDialog.Builder(this)
            .setMessage("Desconectar deste PC?")
            .setPositiveButton("Desconectar") { _, _ -> abandona.run() }
            .setNegativeButton("Continuar", null)
            .show()
    }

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
