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

class Recente(val codigo: Int, val nome: String, private val guardada: String?) {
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

    /** `senha` null = não lembrar (e esquece a que estava guardada). */
    fun lembra(codigo: Int, nome: String, senha: String?) {
        val novo = Recente(codigo, nome, senha?.let(Cofre::guarda))
        grava((listOf(novo) + lista().filter { it.codigo != codigo }).take(12))
    }

    fun esquece(codigo: Int) = grava(lista().filter { it.codigo != codigo })

    private fun grava(l: List<Recente>) {
        val a = JSONArray()
        l.forEach { a.put(it.json()) }
        prefs.edit().putString("lista", a.toString()).apply()
    }
}
