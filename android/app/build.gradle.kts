import java.util.Properties

plugins {
    id("com.android.application")
}

// A chave de assinatura fica FORA do repositório. Sem ela, só a versão de teste (debug) compila.
val assinatura = Properties().apply {
    System.getenv("SILLI_ANDROID_ASSINATURA")?.let { caminho ->
        file(caminho).takeIf { it.exists() }?.inputStream()?.use { load(it) }
    }
}

android {
    namespace = "cloud.darkrevove.silli"
    compileSdk = 36
    buildToolsVersion = "36.0.0"

    defaultConfig {
        applicationId = "cloud.darkrevove.silli"
        minSdk = 26
        targetSdk = 35
        versionCode = 11
        versionName = "1.0.0"
        ndk { abiFilters += listOf("arm64-v8a", "armeabi-v7a", "x86_64") }
    }

    signingConfigs {
        if (assinatura.containsKey("arquivo")) {
            create("silli") {
                storeFile = file(assinatura.getProperty("arquivo"))
                storePassword = assinatura.getProperty("senha")
                keyAlias = assinatura.getProperty("alias")
                keyPassword = assinatura.getProperty("senha")
            }
        }
    }

    buildTypes {
        debug {
            // Emulador + PC simulado: nunca fala com o ponto de encontro de verdade.
            applicationIdSuffix = ".teste"
            buildConfigField("String", "PONTOS", "\"10.0.2.2:47950\"")
        }
        release {
            isMinifyEnabled = false
            signingConfig = signingConfigs.findByName("silli")
            buildConfigField("String", "PONTOS", "\"187.77.224.189:47900\"")
        }
    }

    buildFeatures { buildConfig = true }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}
