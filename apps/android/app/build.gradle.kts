plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
}

android {
    namespace = "com.ruzt.browser"
    compileSdk = 35

    defaultConfig {
        applicationId = "com.ruzt.browser"
        minSdk = 26
        targetSdk = 35
        versionCode = 110
        versionName = "0.1.10"
        ndk { abiFilters += listOf("arm64-v8a", "x86_64") }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro"
            )
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions { jvmTarget = "17" }
}

dependencies {
    // Intentionally framework-only (no AndroidX): the shell stays small,
    // mirroring the desktop/reference design. WebView is the system engine.
}
