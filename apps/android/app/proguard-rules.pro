# Ruzt: keep JNI entry points (loaded by name from Kotlin Native object).
-keepclasseswithmembernames class com.ruzt.browser.Native {
    native <methods>;
}
