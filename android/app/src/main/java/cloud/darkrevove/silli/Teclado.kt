package cloud.darkrevove.silli

import android.text.InputType
import android.view.KeyCharacterMap
import android.view.KeyEvent
import android.view.View
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection

/** Códigos de varredura do Windows (0x100 = tecla estendida). */
object Scan {
    const val ESC = 0x01
    const val BACKSPACE = 0x0E
    const val TAB = 0x0F
    const val ENTER = 0x1C
    const val CTRL = 0x1D
    const val SHIFT = 0x2A
    const val ALT = 0x38
    const val ESPACO = 0x39
    const val HOME = 0x147
    const val CIMA = 0x148
    const val PG_UP = 0x149
    const val ESQUERDA = 0x14B
    const val DIREITA = 0x14D
    const val END = 0x14F
    const val BAIXO = 0x150
    const val PG_DOWN = 0x151
    const val INSERT = 0x152
    const val DELETE = 0x153
    const val WIN = 0x15B

    /** F1 a F12. */
    fun f(n: Int) = if (n <= 10) 0x3A + n else 0x4C + n

    private val letras = HashMap<Char, Int>().apply {
        fun linha(s: String, inicio: Int) = s.forEachIndexed { i, c -> put(c, inicio + i) }
        linha("1234567890-=", 0x02)
        linha("qwertyuiop", 0x10)
        linha("asdfghjkl", 0x1E)
        linha("zxcvbnm,.", 0x2C)
        put(' ', ESPACO)
    }

    fun de(c: Char): Int? = letras[c.lowercaseChar()]

    /** Teclas que não viram texto. */
    fun deAndroid(k: Int): Int? = when (k) {
        KeyEvent.KEYCODE_DEL -> BACKSPACE
        KeyEvent.KEYCODE_FORWARD_DEL -> DELETE
        KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_NUMPAD_ENTER -> ENTER
        KeyEvent.KEYCODE_TAB -> TAB
        KeyEvent.KEYCODE_ESCAPE -> ESC
        KeyEvent.KEYCODE_DPAD_UP -> CIMA
        KeyEvent.KEYCODE_DPAD_DOWN -> BAIXO
        KeyEvent.KEYCODE_DPAD_LEFT -> ESQUERDA
        KeyEvent.KEYCODE_DPAD_RIGHT -> DIREITA
        KeyEvent.KEYCODE_MOVE_HOME -> HOME
        KeyEvent.KEYCODE_MOVE_END -> END
        KeyEvent.KEYCODE_PAGE_UP -> PG_UP
        KeyEvent.KEYCODE_PAGE_DOWN -> PG_DOWN
        KeyEvent.KEYCODE_INSERT -> INSERT
        in KeyEvent.KEYCODE_F1..KeyEvent.KEYCODE_F12 -> f(k - KeyEvent.KEYCODE_F1 + 1)
        else -> null
    }
}

/**
 * Manda teclas e texto. Os modificadores da barra (Ctrl, Alt…) valem só para a próxima ação e são
 * apertados e soltos junto com ela: nada fica preso no PC se a conexão cair.
 */
class Teclado(private val evento: (Int, Int, Int) -> Unit) {
    val presos = linkedSetOf<Int>()
    var aoMudar: () -> Unit = {}

    fun alterna(mod: Int) {
        if (!presos.remove(mod)) presos.add(mod)
        aoMudar()
    }

    fun esquece() {
        presos.clear()
        aoMudar()
    }

    fun com(extras: Collection<Int> = emptyList(), acao: () -> Unit) {
        val mods = (presos + extras).toList()
        mods.forEach { evento(Nativo.TECLA, it, 1) }
        acao()
        mods.asReversed().forEach { evento(Nativo.TECLA, it, 0) }
        if (presos.isNotEmpty()) esquece()
    }

    fun tecla(scan: Int, vararg extras: Int) = com(extras.toList()) {
        evento(Nativo.TECLA, scan, 1)
        evento(Nativo.TECLA, scan, 0)
    }

    /** Texto vai em Unicode (acentos e emoji independem do layout do PC). */
    fun texto(s: CharSequence) {
        var i = 0
        while (i < s.length) {
            val c = s[i]
            val scan = if (presos.isEmpty()) null else Scan.de(c)
            val par = c.isHighSurrogate() && i + 1 < s.length && s[i + 1].isLowSurrogate()
            when {
                c == '\n' -> tecla(Scan.ENTER)
                c == '\t' -> tecla(Scan.TAB)
                scan != null -> tecla(scan)
                c.isISOControl() -> {}
                par -> {
                    val metades = intArrayOf(c.code, s[i + 1].code)
                    metades.forEach { evento(Nativo.TEXTO, it, 1) }
                    metades.forEach { evento(Nativo.TEXTO, it, 0) }
                    i++
                }
                else -> {
                    evento(Nativo.TEXTO, c.code, 1)
                    evento(Nativo.TEXTO, c.code, 0)
                }
            }
            i++
        }
    }

    /** Teclado físico ou tecla avulsa do teclado virtual. false = o Android cuida (ex.: volume). */
    fun doAndroid(e: KeyEvent): Boolean {
        val mods = buildList {
            if (e.isCtrlPressed) add(Scan.CTRL)
            if (e.isAltPressed && !e.hasModifiers(KeyEvent.META_ALT_RIGHT_ON)) add(Scan.ALT)
            if (e.isMetaPressed) add(Scan.WIN)
        }
        val shift = if (e.isShiftPressed) listOf(Scan.SHIFT) else emptyList()
        val especial = Scan.deAndroid(e.keyCode)
        val unicode = e.getUnicodeChar(e.metaState and SEM_CTRL) and
            KeyCharacterMap.COMBINING_ACCENT_MASK
        val atalho = if (mods.isEmpty()) null else Scan.de(e.getUnicodeChar(0).toChar())
        if (especial == null && atalho == null && unicode == 0) return false
        if (e.action != KeyEvent.ACTION_DOWN) return true
        when {
            especial != null -> tecla(especial, *(mods + shift).toIntArray())
            atalho != null -> tecla(atalho, *(mods + shift).toIntArray())
            else -> texto(String(Character.toChars(unicode)))
        }
        return true
    }

    /** Liga o teclado virtual: o que ele digita, corrige ou apaga vira teclas no PC. */
    fun conexao(v: View, info: EditorInfo): InputConnection {
        // Como "senha visível", o teclado não sugere, não corrige e não aprende o que é digitado.
        info.inputType = InputType.TYPE_CLASS_TEXT or
            InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD or
            InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
        info.imeOptions = EditorInfo.IME_ACTION_NONE or
            EditorInfo.IME_FLAG_NO_EXTRACT_UI or
            EditorInfo.IME_FLAG_NO_FULLSCREEN or
            EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING
        return Conexao(v)
    }

    private inner class Conexao(v: View) : BaseInputConnection(v, false) {
        /** Texto ainda em edição no teclado, que já foi mandado ao PC. */
        private var composto = ""

        private fun troca(novo: String) {
            var igual = composto.commonPrefixWith(novo).length
            // Não corta um emoji no meio.
            if (igual > 0 && composto[igual - 1].isHighSurrogate()) igual--
            apaga(composto.codePointCount(igual, composto.length))
            texto(novo.substring(igual))
        }

        private fun apaga(n: Int) = repeat(n.coerceIn(0, 200)) { tecla(Scan.BACKSPACE) }

        override fun commitText(t: CharSequence, cursor: Int): Boolean {
            troca(t.toString())
            composto = ""
            return true
        }

        override fun setComposingText(t: CharSequence, cursor: Int): Boolean {
            troca(t.toString())
            composto = t.toString()
            return true
        }

        override fun finishComposingText(): Boolean {
            composto = ""
            return true
        }

        override fun deleteSurroundingText(antes: Int, depois: Int): Boolean {
            apaga(antes)
            repeat(depois.coerceIn(0, 200)) { tecla(Scan.DELETE) }
            return true
        }

        override fun deleteSurroundingTextInCodePoints(antes: Int, depois: Int) =
            deleteSurroundingText(antes, depois)

        override fun performEditorAction(acao: Int): Boolean {
            tecla(Scan.ENTER)
            return true
        }

        override fun sendKeyEvent(e: KeyEvent): Boolean {
            composto = ""
            return doAndroid(e)
        }
    }

    private companion object {
        const val SEM_CTRL = (KeyEvent.META_CTRL_MASK or KeyEvent.META_META_MASK).inv()
    }
}
