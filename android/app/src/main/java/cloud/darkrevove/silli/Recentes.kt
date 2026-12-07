package cloud.darkrevove.silli

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import org.json.JSONArray
import org.json.JSONObject
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** Senhas lembradas: AES-GCM com chave que não sai do Keystore deste celular. */
private object Cofre {
    private const val NOME = "silli-senhas"
    private const val MODO = "AES/GCM/NoPadding"
    private const val TAM_IV = 12

    private fun chave(): SecretKey {
        val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (ks.getKey(NOME, null) as? SecretKey)?.let { return it }
        val uso = KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT
        val regra = KeyGenParameterSpec.Builder(NOME, uso)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .build()
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
            .apply { init(regra) }
            .generateKey()
    }

    fun guarda(senha: String): String? = runCatching {
        val c = Cipher.getInstance(MODO).apply { init(Cipher.ENCRYPT_MODE, chave()) }
        Base64.encodeToString(c.iv + c.doFinal(senha.toByteArray()), Base64.NO_WRAP)
    }.getOrNull()

    fun abre(guardada: String): String? = runCatching {
        val b = Base64.decode(guardada, Base64.NO_WRAP)
        val c = Cipher.getInstance(MODO)
        c.init(Cipher.DECRYPT_MODE, chave(), GCMParameterSpec(128, b, 0, TAM_IV))
        String(c.doFinal(b, TAM_IV, b.size - TAM_IV))
    }.getOrNull()
}

class Recente(val codigo: Int, val nome: String, internal val guardada: String?) {
    val temSenha get() = guardada != null

    fun senha(): String? = guardada?.let(Cofre::abre)

    fun json(): JSONObject =
        JSONObject().put("codigo", codigo).put("nome", nome).putOpt("senha", guardada)
}

class Recentes(ctx: Context) {
    private val prefs = ctx.getSharedPreferences("recentes", Context.MODE_PRIVATE)

    fun lista(): List<Recente> = runCatching {
        val a = JSONArray(prefs.getString("lista", "[]"))
        (0 until a.length()).map { i ->
            val o = a.getJSONObject(i)
            val senha = if (o.has("senha")) o.getString("senha") else null
            Recente(o.getInt("codigo"), o.getString("nome"), senha)
        }
    }.getOrDefault(emptyList())

    /**
     * Põe o PC no topo da lista depois de conectar.
     * - `lembrar` e senha digitada: guarda essa (troca a antiga).
     * - `lembrar` e senha vazia (entrou pedindo aceite): mantém a que já estava guardada.
     * - sem `lembrar`: esquece a senha guardada.
     * Devolve false só quando devia guardar e o Keystore falhou.
     */
    fun lembra(codigo: Int, nome: String, senha: String, lembrar: Boolean): Boolean {
        val antes = lista()
        val velha = antes.firstOrNull { it.codigo == codigo }?.guardada
        val cifrada = if (lembrar && senha.isNotEmpty()) Cofre.guarda(senha) else null
        val guardada = when {
            !lembrar -> null
            senha.isEmpty() -> velha
            else -> cifrada
        }
        val novo = Recente(codigo, nome, guardada)
        grava((listOf(novo) + antes.filter { it.codigo != codigo }).take(12))
        return !(lembrar && senha.isNotEmpty() && cifrada == null)
    }

    fun esquece(codigo: Int) = grava(lista().filter { it.codigo != codigo })

    private fun grava(l: List<Recente>) {
        val a = JSONArray()
        l.forEach { a.put(it.json()) }
        prefs.edit().putString("lista", a.toString()).apply()
    }
}
