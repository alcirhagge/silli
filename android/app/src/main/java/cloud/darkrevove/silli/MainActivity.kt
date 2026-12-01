package cloud.darkrevove.silli

import android.app.Activity
import android.app.AlertDialog
import android.content.Context
import android.content.Intent
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.text.Editable
import android.text.InputFilter
import android.text.InputType
import android.text.TextWatcher
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.widget.CheckBox
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import java.net.Inet4Address

/** Tela inicial: código, senha e recentes. */
class MainActivity : Activity() {
    private class Tentativa(val sessao: Long, val codigo: Int, val senha: String, val lembrar: Boolean)

    private val relogio = Handler(Looper.getMainLooper())
    private val recentes by lazy { Recentes(this) }
    private var tentativa: Tentativa? = null

    /** Última sessão aberta: na volta, mostra por que ela terminou. */
    private var ultima = 0L

    private lateinit var codigo: EditText
    private lateinit var senha: EditText
    private lateinit var lembrar: CheckBox
    private lateinit var botao: TextView
    private lateinit var aviso: TextView
    private lateinit var lista: LinearLayout

    private val confere = object : Runnable {
        override fun run() {
            val t = tentativa ?: return
            val e = Nativo.le(t.sessao)
            when {
                e == null || e.fase == Nativo.FIM -> {
                    tentativa = null
                    mostra(e?.aviso ?: "A conexão foi interrompida")
                }
                e.fase == Nativo.CONECTADO -> {
                    tentativa = null
                    ultima = t.sessao
                    val nome = e.nomePc.ifBlank { formata(t.codigo.toString()) }
                    val guardar = t.senha.takeIf { t.lembrar && it.isNotEmpty() }
                    recentes.lembra(t.codigo, nome, guardar)
                    senha.setText("")
                    mostra("")
                    startActivity(
                        Intent(this@MainActivity, SessaoActivity::class.java)
                            .putExtra(SessaoActivity.SESSAO, t.sessao),
                    )
                }
                else -> {
                    mostra(e.aviso)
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

        fun campo(dica: String) = EditText(this).apply {
            hint = dica
            contentDescription = dica
            setTextColor(Visual.TEXTO)
            setHintTextColor(Visual.FRACO)
            background = Visual.caixa(context, Visual.CAIXA)
            setPadding(dp(16), dp(14), dp(16), dp(14))
            importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO
            setSingleLine()
        }

        codigo = campo("Código do PC").apply {
            inputType = InputType.TYPE_CLASS_PHONE
            textSize = 22f
            filters = arrayOf(InputFilter.LengthFilter(11))
            addTextChangedListener(FormataCodigo(this))
            imeOptions = EditorInfo.IME_ACTION_NEXT
        }
        senha = campo("Senha").apply {
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
            // O modo senha troca a fonte para uma de largura fixa.
            typeface = android.graphics.Typeface.DEFAULT
            textSize = 18f
            imeOptions = EditorInfo.IME_ACTION_GO
            setOnEditorActionListener { _, _, _ ->
                if (tentativa == null) conecta()
                true
            }
        }
        lembrar = CheckBox(this).apply {
            text = "Lembrar a senha neste celular"
            setTextColor(Visual.TEXTO)
            minHeight = dp(48)
        }
        botao = Visual.botao(this, "Conectar", Visual.DESTAQUE) {
            val t = tentativa
            if (t == null) conecta() else Nativo.encerra(t.sessao)
        }
        aviso = Visual.texto(this, "", 15f, Visual.FRACO)
        lista = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }

        val coluna = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(dp(20), dp(24), dp(20), dp(24))
            fun poe(v: View, acima: Int) = addView(
                v,
                LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(acima) },
            )
            poe(Visual.texto(context, "Silli", 30f), 0)
            poe(Visual.texto(context, "Acesse seu PC pelo celular", 15f, Visual.FRACO), 2)
            poe(codigo, 24)
            poe(senha, 12)
            val semSenha = "Sem senha, alguém precisa aceitar no PC."
            poe(Visual.texto(context, semSenha, 13f, Visual.FRACO), 6)
            poe(lembrar, 4)
            poe(botao, 8)
            poe(aviso, 12)
            poe(lista, 20)
            val versao = "Versão ${BuildConfig.VERSION_NAME} (${BuildConfig.VERSION_CODE})"
            poe(Visual.texto(context, versao, 12f, Visual.FRACO), 24)
        }
        val raiz = ScrollView(this).apply {
            setBackgroundColor(Visual.FUNDO)
            isFillViewport = true
            addView(coluna)
        }
        Visual.respeitaBarras(raiz)
        setContentView(raiz)
    }

    private fun mostra(s: String) {
        aviso.text = s
        val ocupado = tentativa != null
        botao.text = if (ocupado) "Cancelar" else "Conectar"
        Visual.pinta(botao, if (ocupado) Visual.BOTAO else Visual.DESTAQUE)
        listOf(codigo, senha, lembrar).forEach { it.isEnabled = !ocupado }
    }

    private fun mostraRecentes() {
        lista.removeAllViews()
        val itens = recentes.lista()
        if (itens.isEmpty()) return
        val m = Visual.dp(this, 8)
        lista.addView(Visual.texto(this, "Recentes", 14f, Visual.FRACO))
        itens.forEach { r ->
            val linha = LinearLayout(this).apply { isBaselineAligned = false }
            val extra = if (r.temSenha) " · senha salva" else ""
            val texto = "${r.nome}\n${formata(r.codigo.toString())}$extra"
            val abrir = Visual.botao(this, texto, Visual.CAIXA) {
                if (tentativa != null) return@botao
                codigo.setText(formata(r.codigo.toString()))
                val guardada = r.senha()
                senha.setText(guardada ?: "")
                lembrar.isChecked = guardada != null
                if (guardada != null) conecta() else senha.requestFocus()
            }
            abrir.gravity = android.view.Gravity.START or android.view.Gravity.CENTER_VERTICAL
            abrir.setPadding(m * 2, m, m * 2, m)
            val apagar = Visual.botao(this, "✕", Visual.CAIXA) { confirmaApagar(r) }
            apagar.contentDescription = "Remover ${r.nome}"
            linha.addView(abrir, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f))
            linha.addView(
                apagar,
                LinearLayout.LayoutParams(WRAP_CONTENT, MATCH_PARENT).apply { leftMargin = m },
            )
            lista.addView(
                linha,
                LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = m },
            )
        }
    }

    private fun confirmaApagar(r: Recente) {
        AlertDialog.Builder(this)
            .setMessage("Remover ${r.nome} dos recentes?")
            .setPositiveButton("Remover") { _, _ ->
                recentes.esquece(r.codigo)
                mostraRecentes()
            }
            .setNegativeButton("Cancelar", null)
            .show()
    }

    private fun conecta() {
        val numero = codigo.text.filter { it.isDigit() }.toString()
        if (numero.length != 9) {
            mostra("O código tem 9 números. Ele aparece no Silli do PC.")
            return
        }
        getSystemService(InputMethodManager::class.java)
            .hideSoftInputFromWindow(codigo.windowToken, 0)
        val cm = getSystemService(ConnectivityManager::class.java)
        if (!cm.isActiveNetworkMetered) {
            abre(numero.toInt(), cm)
            return
        }
        val q = getSharedPreferences("opcoes", Context.MODE_PRIVATE)
            .getInt(Nativo.chaveQualidade(true), 0)
            .coerceIn(Nativo.QUALIDADES.indices)
        val maximo = "até uns ${Nativo.MB_POR_MINUTO[0]} MB por minuto"
        AlertDialog.Builder(this)
            .setTitle("Rede com limite de dados")
            .setMessage(
                if (q == 0) {
                    "O vídeo do PC pode gastar $maximo. " +
                        "Para gastar menos, toque em Qualidade depois de conectar."
                } else {
                    "Na qualidade ${Nativo.QUALIDADES[q]}, o vídeo pode gastar até uns " +
                        "${Nativo.MB_POR_MINUTO[q]} MB por minuto. " +
                        "Se o PC ainda não tiver o Build 19, pode gastar $maximo."
                },
            )
            .setPositiveButton("Conectar assim mesmo") { _, _ -> abre(numero.toInt(), cm) }
            .setNegativeButton("Cancelar", null)
            .show()
    }

    private fun abre(numero: Int, cm: ConnectivityManager) {
        if (tentativa != null) return
        val s = senha.text.toString().trim()
        val nome = "Celular ${Build.MANUFACTURER} ${Build.MODEL}"
        val id = Nativo.conecta(numero, s, nome, BuildConfig.PONTOS, redesLocais(cm))
        if (id == 0L) {
            mostra("Não consegui abrir a conexão de rede")
            return
        }
        tentativa = Tentativa(id, numero, s, lembrar.isChecked)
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
        if (tentativa != null) {
            relogio.removeCallbacks(confere)
            relogio.post(confere)
        } else if (ultima != 0L) {
            val id = ultima
            ultima = 0
            // A despedida leva um instante; depois dela o motivo já está pronto.
            relogio.postDelayed({
                if (tentativa == null) mostra(Nativo.le(id)?.aviso.orEmpty())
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
        fun formata(s: String) = s.filter { it.isDigit() }.take(9).chunked(3).joinToString(" ")
    }
}
