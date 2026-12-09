package cloud.darkrevove.silli

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.text.Editable
import android.text.InputFilter
import android.text.InputType
import android.text.TextWatcher
import android.view.Gravity
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.widget.CheckBox
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import java.net.Inet4Address

/** Tela inicial: código, senha e recentes. */
class MainActivity : Activity() {
    private class Tentativa(val sessao: Long, val codigo: Int, val senha: String, val lembrar: Boolean)

    private val relogio = Handler(Looper.getMainLooper())
    private val recentes by lazy { Recentes(this) }
    private var tentativa: Tentativa? = null

    /** Última sessão aberta: na volta, mostra por que ela terminou. */
    private var ultima = 0L

    /** Última conexão pedida, para o “Tentar novamente”. Só na memória. */
    private var repetir: Tentativa? = null

    private lateinit var campoCodigo: Visual.Campo
    private lateinit var campoSenha: Visual.Campo
    private val codigo: EditText get() = campoCodigo.editor
    private val senha: EditText get() = campoSenha.editor
    private lateinit var lembrar: CheckBox
    private lateinit var botao: Visual.Botao
    private lateinit var cancelar: Visual.Botao
    private lateinit var tentar: Visual.Botao
    private lateinit var aviso: TextView
    private lateinit var explica: TextView
    private lateinit var lista: LinearLayout
    private lateinit var novidade: LinearLayout
    private lateinit var novidadeTexto: TextView

    private val confere = object : Runnable {
        override fun run() {
            val t = tentativa ?: return
            val e = Nativo.le(t.sessao)
            when {
                e == null || e.fase == Nativo.FIM -> {
                    tentativa = null
                    when {
                        e == null -> interrompida()
                        e.motivo == Nativo.ENCERRADA -> mostra("Conexão cancelada")
                        else -> mostraFim(e)
                    }
                }
                e.fase == Nativo.CONECTADO -> {
                    tentativa = null
                    ultima = t.sessao
                    val nome = e.nomePc.ifBlank { formata(t.codigo.toString()) }
                    val guardou = recentes.lembra(t.codigo, nome, t.senha, t.lembrar)
                    if (!guardou) {
                        Toast.makeText(
                            this@MainActivity,
                            "Não consegui guardar a senha neste celular.",
                            Toast.LENGTH_LONG,
                        ).show()
                    }
                    senha.setText("")
                    mostra("")
                    startActivity(
                        Intent(this@MainActivity, SessaoActivity::class.java)
                            .putExtra(SessaoActivity.SESSAO, t.sessao),
                    )
                }
                else -> {
                    mostra(frase(e.aviso))
                    relogio.postDelayed(this, 150)
                }
            }
        }
    }

    override fun onCreate(salvo: Bundle?) {
        super.onCreate(salvo)
        // Aberto pelo "Abrir" do instalador e depois pelo ícone, o Android cria outra tela inicial
        // por cima da sessão. Fechando esta, a sessão volta.
        if (!isTaskRoot && intent.hasCategory(Intent.CATEGORY_LAUNCHER)) {
            finish()
            return
        }
        monta()
        Atualizacao.confere { mostraNovidade(it) }
        salvo?.let {
            codigo.setText(it.getString("codigo"))
            ultima = it.getLong("ultima")
        }
    }

    /** Para quando o Android recria a tela. A senha fica de fora de propósito. */
    override fun onSaveInstanceState(fora: Bundle) {
        super.onSaveInstanceState(fora)
        fora.putString("codigo", codigo.text.toString())
        fora.putLong("ultima", ultima)
    }

    private fun monta() {
        fun dp(v: Int) = Visual.dp(this, v)

        campoCodigo = Visual.Campo(this, "Código do outro PC", "000 000 000", mono = true)
        codigo.apply {
            inputType = InputType.TYPE_CLASS_PHONE
            filters = arrayOf(InputFilter.LengthFilter(11))
            addTextChangedListener(FormataCodigo(this))
            addTextChangedListener(object : TextWatcher {
                override fun beforeTextChanged(s: CharSequence, i: Int, n: Int, d: Int) {}
                override fun onTextChanged(s: CharSequence, i: Int, a: Int, n: Int) {}
                override fun afterTextChanged(e: Editable) = preencheSenha()
            })
            imeOptions = EditorInfo.IME_ACTION_NEXT
        }
        campoSenha = Visual.Campo(this, "Senha", "Opcional: sem ela, pedem para aceitar")
        senha.apply {
            val letra = typeface
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
            // O modo senha troca a letra para uma de largura fixa.
            typeface = letra
            imeOptions = EditorInfo.IME_ACTION_GO
            setOnEditorActionListener { _, _, _ ->
                if (tentativa == null) conecta()
                true
            }
        }
        lembrar = CheckBox(this).apply {
            text = "Lembrar a senha neste celular"
            setTextColor(Visual.TEXTO)
            textSize = 16f
            minHeight = dp(Visual.ALTURA)
            // Marcada de saída; a escolha de quem desmarcar vale para as próximas vezes.
            isChecked = opcoes().getBoolean(LEMBRAR, true)
            setOnCheckedChangeListener { _, sim -> opcoes().edit().putBoolean(LEMBRAR, sim).apply() }
        }
        botao = Visual.principal(this, "Conectar") { if (tentativa == null) conecta() }.icone(Visual.Icone.SETA)
        cancelar = Visual.secundario(this, "Cancelar") {
            tentativa?.let { Nativo.encerra(it.sessao) }
        }
        aviso = Visual.texto(this, "").apply {
            accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
        }
        explica = Visual.texto(this, "O PC parou de responder. Confira a internet dos dois lados.")
        tentar = Visual.secundario(this, "Tentar novamente") {
            repetir?.let { r ->
                codigo.setText(formata(r.codigo.toString()))
                senha.setText(r.senha)
                lembrar.isChecked = r.lembrar
                conecta()
            }
        }
        lista = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            Visual.solta(this)
        }

        fun poe(onde: LinearLayout, v: View, acima: Int) = onde.addView(
            v,
            LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(acima) },
        )
        // Uma largura de olho (10% da assinatura) livre em volta da marca.
        val marca = LinearLayout(this).apply {
            background = Visual.faixa(context)
            gravity = Gravity.CENTER_VERTICAL
            setPadding(dp(16), dp(16), dp(16), dp(16))
            val logo = ImageView(context).apply {
                setImageResource(R.drawable.logo)
                contentDescription = "silli"
            }
            addView(logo, LinearLayout.LayoutParams(dp(126), dp(40)))
            val versao = "Versão\u00a0${BuildConfig.VERSION_NAME}"
            val direita = Visual.rotulo(context, versao).apply { gravity = Gravity.END }
            addView(direita, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f))
        }
        val formulario = Visual.cartao(this).apply {
            val cabeca = LinearLayout(context).apply {
                gravity = Gravity.CENTER_VERTICAL
                addView(Visual.icone(context, Visual.Icone.ENTRAR, Visual.PRINCIPAL, 20))
                addView(
                    Visual.titulo(context, "Acessar outra tela"),
                    LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { leftMargin = dp(10) },
                )
            }
            poe(this, cabeca, 0)
            poe(this, Visual.rotulo(context, "Use o código do PC que você quer acessar."), 4)
            poe(this, campoCodigo, 16)
            poe(this, campoSenha, 16)
            poe(this, lembrar, 8)
            poe(this, botao, 16)
            poe(this, cancelar, 8)
            poe(this, aviso, 16)
            poe(this, explica, 8)
            poe(this, tentar, 8)
        }
        novidadeTexto = Visual.texto(this, "")
        novidade = Visual.cartao(this).apply {
            visibility = View.GONE
            accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
            poe(this, Visual.subtitulo(context, "Versão nova do app"), 0)
            poe(this, novidadeTexto, 8)
            val baixar = Visual.principal(context, "Baixar a versão nova") {
                runCatching {
                    startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(Atualizacao.PAGINA)))
                }
            }.icone(Visual.Icone.BAIXAR)
            poe(this, baixar, 16)
        }
        val coluna = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            Visual.solta(this)
            poe(this, marca, 0)
            poe(this, novidade, 24)
            poe(this, formulario, 24)
            poe(this, lista, 24)
        }
        // Coluna de no máximo 480 dp, no meio da tela.
        val fora = object : FrameLayout(this) {
            override fun onMeasure(w: Int, h: Int) {
                val livre = View.MeasureSpec.getSize(w) - paddingLeft - paddingRight
                coluna.layoutParams.width = minOf(livre, dp(Visual.FORMULARIO))
                super.onMeasure(w, h)
            }
        }.apply {
            setPadding(dp(16), dp(16), dp(16), dp(48))
            Visual.solta(this)
            val meio = Gravity.CENTER_HORIZONTAL
            addView(coluna, FrameLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT, meio))
        }
        val raiz = ScrollView(this).apply {
            setBackgroundColor(Visual.FUNDO)
            isFillViewport = true
            addView(fora)
        }
        Visual.respeitaBarras(raiz)
        setContentView(raiz)
        mostra("")
    }

    /** O site tem um app mais novo: mostra o cartão que leva à página de download. */
    private fun mostraNovidade(nova: Atualizacao.Nova) {
        novidadeTexto.text = "A versão ${nova.versao} já está no site. Baixe e instale por cima " +
            "desta: as conexões salvas continuam."
        novidade.visibility = View.VISIBLE
    }

    /** Aviso comum e controles de acordo com haver ou não uma tentativa em andamento. */
    private fun mostra(s: String, cor: Int = Visual.TEXTO) {
        if (cor == Visual.TEXTO) {
            aviso.setTextColor(cor)
            aviso.text = s
        } else {
            Visual.estado(aviso, cor, s)
        }
        fun aparece(v: View, sim: Boolean) {
            v.visibility = if (sim) View.VISIBLE else View.GONE
        }
        val ocupado = tentativa != null
        aparece(aviso, s.isNotEmpty())
        aparece(cancelar, ocupado)
        aparece(explica, false)
        aparece(tentar, false)
        botao.text = if (ocupado) "Conectando…" else Visual.comIcone(this, Visual.Icone.SETA, "Conectar")
        botao.isEnabled = !ocupado
        listOf(campoCodigo, campoSenha, lembrar).forEach { it.isEnabled = !ocupado }
        botoesConectar.forEach { it.isEnabled = !ocupado }
    }

    private fun mostraFim(e: Nativo.Estado) {
        when (e.motivo) {
            Nativo.SENHA_ERRADA -> {
                mostra("")
                campoSenha.mostraErro("Senha incorreta. Confira e digite de novo.")
                senha.requestFocus()
            }
            Nativo.INTERROMPIDA -> interrompida()
            Nativo.FALHOU -> mostra(frase(e.aviso), Visual.ERRO)
            else -> mostra(frase(e.aviso))
        }
    }

    private fun interrompida() {
        mostra("Conexão interrompida", Visual.ERRO)
        explica.visibility = View.VISIBLE
        tentar.visibility = if (repetir == null) View.GONE else View.VISIBLE
    }

    /** Os avisos do motor podem começar em minúscula; na tela, cada um é uma frase. */
    private fun frase(s: String) = s.replaceFirstChar { it.uppercase() }

    private val botoesConectar = ArrayList<Visual.Botao>()

    private fun mostraRecentes() {
        lista.removeAllViews()
        botoesConectar.clear()
        val itens = recentes.lista()
        if (itens.isEmpty()) return
        fun poe(onde: LinearLayout, v: View, acima: Int) = onde.addView(
            v,
            LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply {
                topMargin = Visual.dp(this@MainActivity, acima)
            },
        )
        poe(lista, Visual.titulo(this, "Conexões recentes"), 0)
        itens.forEach { r ->
            val numero = formata(r.codigo.toString())
            val acesso = if (r.temSenha) "senha salva" else "sem senha salva"
            val conectar = Visual.secundario(this, "Conectar") {
                if (tentativa != null) return@secundario
                codigo.setText(numero)
                val guardada = r.senha()
                senha.setText(guardada ?: "")
                if (guardada != null) {
                    lembrar.isChecked = true
                    conecta()
                } else {
                    senha.requestFocus()
                }
            }
            conectar.icone(Visual.Icone.SETA)
            conectar.contentDescription = "Conectar a ${r.nome}"
            conectar.isEnabled = tentativa == null
            botoesConectar.add(conectar)
            val remover = Visual.perigo(this, "Remover") { confirmaApagar(r) }.icone(Visual.Icone.LIXO)
            remover.contentDescription = "Remover ${r.nome}"
            val acoes = LinearLayout(this).apply {
                addView(conectar, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f))
                addView(
                    remover,
                    LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { leftMargin = Visual.dp(this@MainActivity, 8) },
                )
            }
            val cartao = Visual.cartao(this).apply {
                poe(this, Visual.subtitulo(context, r.nome), 0)
                poe(this, Visual.codigo(context, numero, 14), 2)
                val cor = if (r.temSenha) Visual.CONECTADO else Visual.SUAVE
                poe(this, Visual.rotulo(context, "●  $acesso", cor), 6)
                poe(this, acoes, 14)
            }
            poe(lista, cartao, 16)
        }
    }

    private fun confirmaApagar(r: Recente) = Visual.dialogo(
        this,
        "Remover conexão",
        "Remover ${r.nome} deste celular? A senha salva também será apagada.",
        "Remover",
        "Cancelar",
    ) {
        recentes.esquece(r.codigo)
        mostraRecentes()
    }

    private fun opcoes() = getSharedPreferences("opcoes", Context.MODE_PRIVATE)

    /** Código completo de um PC com senha guardada e campo vazio: a senha já vem preenchida. */
    private fun preencheSenha() {
        if (tentativa != null || senha.text.isNotEmpty()) return
        val numero = codigo.text.filter { it.isDigit() }.toString()
        if (numero.length != 9) return
        val guardada = recentes.lista().firstOrNull { it.codigo == numero.toInt() }?.senha() ?: return
        senha.setText(guardada)
        lembrar.isChecked = true
    }

    private fun conecta() {
        val numero = codigo.text.filter { it.isDigit() }.toString()
        if (numero.length != 9) {
            campoCodigo.mostraErro("Digite os 9 números que aparecem no silli do PC.")
            codigo.requestFocus()
            return
        }
        campoCodigo.mostraErro("")
        campoSenha.mostraErro("")
        getSystemService(InputMethodManager::class.java)
            .hideSoftInputFromWindow(codigo.windowToken, 0)
        val cm = getSystemService(ConnectivityManager::class.java)
        if (!cm.isActiveNetworkMetered) {
            abre(numero.toInt(), cm)
            return
        }
        val q = opcoes()
            .getInt(Nativo.chaveQualidade(true), 0)
            .coerceIn(Nativo.QUALIDADES.indices)
        val maximo = "até uns ${Nativo.MB_POR_MINUTO[0]} MB por minuto"
        Visual.dialogo(
            this,
            "Rede com limite de dados",
            if (q == 0) {
                "O vídeo do PC pode gastar $maximo. " +
                    "Para gastar menos, toque em Qualidade depois de conectar."
            } else {
                "Na qualidade ${Nativo.QUALIDADES[q]}, o vídeo pode gastar até uns " +
                    "${Nativo.MB_POR_MINUTO[q]} MB por minuto. " +
                    "Se o PC tiver o Build 18 ou anterior, pode gastar $maximo."
            },
            "Conectar assim mesmo",
            "Cancelar",
        ) { abre(numero.toInt(), cm) }
    }

    private fun abre(numero: Int, cm: ConnectivityManager) {
        if (tentativa != null) return
        val s = senha.text.toString().trim()
        val nome = "Celular ${Build.MANUFACTURER} ${Build.MODEL}"
        val id = Nativo.conecta(numero, s, nome, BuildConfig.PONTOS, redesLocais(cm))
        if (id == 0L) {
            mostra("Não consegui abrir a conexão de rede. Tente de novo.", Visual.ERRO)
            return
        }
        tentativa = Tentativa(id, numero, s, lembrar.isChecked)
        repetir = tentativa
        mostra("Procurando o PC…")
        relogio.removeCallbacks(confere)
        relogio.post(confere)
    }

    /** Só Wi-Fi e cabo: a busca local nunca sai pela rede da operadora nem por VPN. */
    private fun redesLocais(cm: ConnectivityManager): String {
        @Suppress("DEPRECATION")
        val redes = cm.allNetworks
        return redes.filter { r ->
            cm.getNetworkCapabilities(r)?.let {
                !it.hasTransport(NetworkCapabilities.TRANSPORT_VPN) &&
                    (it.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) ||
                        it.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET))
            } == true
        }
            .flatMap { cm.getLinkProperties(it)?.linkAddresses.orEmpty() }
            .filter { it.address is Inet4Address }
            .joinToString(",") { "${it.address.hostAddress}/${it.prefixLength}" }
    }

    override fun onResume() {
        super.onResume()
        mostraRecentes()
        preencheSenha()
        if (tentativa != null) {
            relogio.removeCallbacks(confere)
            relogio.post(confere)
        } else if (ultima != 0L) {
            val id = ultima
            ultima = 0
            // A despedida leva um instante; depois dela o motivo já está pronto.
            relogio.postDelayed({
                val e = Nativo.le(id)
                if (tentativa == null && e?.fase == Nativo.FIM) mostraFim(e)
            }, 500)
        }
    }

    override fun onPause() {
        super.onPause()
        relogio.removeCallbacks(confere)
        // Não deixa uma tentativa conectar sozinha com o app fora da tela.
        tentativa?.let { Nativo.encerra(it.sessao) }
    }

    /** 123456789 → "123 456 789" enquanto digita. */
    private class FormataCodigo(private val campo: EditText) : TextWatcher {
        private var mexendo = false

        override fun beforeTextChanged(s: CharSequence, i: Int, n: Int, d: Int) {}

        override fun onTextChanged(s: CharSequence, i: Int, a: Int, n: Int) {}

        override fun afterTextChanged(e: Editable) {
            if (mexendo) return
            val novo = formata(e.toString())
            if (novo == e.toString()) return
            mexendo = true
            val cursor = campo.selectionStart.coerceAtLeast(0)
            val antes = e.take(cursor).count { it.isDigit() }
            e.replace(0, e.length, novo)
            var pos = 0
            var vistos = 0
            while (pos < novo.length && vistos < antes) if (novo[pos++].isDigit()) vistos++
            campo.setSelection(pos.coerceAtMost(campo.text.length))
            mexendo = false
        }
    }

    private companion object {
        const val LEMBRAR = "lembrar_senha"

        fun formata(s: String) = s.filter { it.isDigit() }.take(9).chunked(3).joinToString(" ")
    }
}
