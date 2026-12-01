package cloud.darkrevove.silli

import android.content.Context
import android.content.res.ColorStateList
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.os.Build
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.WindowInsets
import android.widget.TextView

/** Peças visuais comuns às duas telas. */
object Visual {
    const val FUNDO = 0xFF12141A.toInt()
    const val CAIXA = 0xFF1D212B.toInt()
    const val BOTAO = 0xFF2A303D.toInt()
    const val DESTAQUE = 0xFF2F6FE4.toInt()
    const val TEXTO = 0xFFF1F3F8.toInt()
    const val FRACO = 0xFFA3ABBD.toInt()

    fun dp(ctx: Context, v: Int): Int = (v * ctx.resources.displayMetrics.density + 0.5f).toInt()

    fun caixa(ctx: Context, cor: Int, raio: Int = 12) = GradientDrawable().apply {
        setColor(cor)
        cornerRadius = dp(ctx, raio).toFloat()
    }

    fun texto(ctx: Context, s: String, tam: Float = 16f, cor: Int = TEXTO) = TextView(ctx).apply {
        text = s
        setTextColor(cor)
        setTextSize(TypedValue.COMPLEX_UNIT_SP, tam)
    }

    fun botao(ctx: Context, s: String, cor: Int = BOTAO, toque: (View) -> Unit) =
        texto(ctx, s, 15f).apply {
            gravity = Gravity.CENTER
            minWidth = dp(ctx, 48)
            minHeight = dp(ctx, 48)
            setPadding(dp(ctx, 14), 0, dp(ctx, 14), 0)
            isClickable = true
            isFocusable = false
            pinta(this, cor)
            setOnClickListener(toque)
        }

    fun pinta(v: View, cor: Int) {
        v.background =
            RippleDrawable(ColorStateList.valueOf(0x44FFFFFF), caixa(v.context, cor), null)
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
}
